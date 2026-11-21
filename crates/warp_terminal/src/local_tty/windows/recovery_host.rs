use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use instant::Instant;
use mio::{Events, Interest, Poll};

use super::recovery_connection::Action;
use super::recovery_dispatch::CommandSink;
use super::recovery_session::RecoverySession;
use super::{DirectPty, PtyOptions, PtySpawnResult, mio_channel};
use crate::local_tty::event_loop::{CHANNEL_TOKEN, PTY_TOKEN};
use crate::local_tty::spawner::{DirectPtyHandle, PtySpawnInfo};
use crate::local_tty::{EventedPty, EventedReadWrite};
use crate::writeable_pty::Message;

const INPUT_QUEUE_LIMIT: usize = 8;
const EXIT_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

pub(super) struct HostSender {
    sender: Option<SyncSender<Action>>,
    events: mio_channel::Sender<Message>,
    closing: Arc<AtomicBool>,
    wake_pending: Arc<AtomicBool>,
}

impl CommandSink for HostSender {
    fn send(&self, action: Action) -> io::Result<()> {
        if matches!(&action, Action::Close) {
            self.closing.store(true, Ordering::Release);
            return self.wake();
        }
        self.sender
            .as_ref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::BrokenPipe))?
            .send(action)
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "terminal host is unavailable"))?;
        self.wake()
    }
}

impl HostSender {
    fn wake(&self) -> io::Result<()> {
        if self.wake_pending.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        if self.events.send(Message::Input(std::borrow::Cow::Borrowed(&[]))).is_err() {
            self.wake_pending.store(false, Ordering::Release);
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        Ok(())
    }
}

impl Drop for HostSender {
    fn drop(&mut self) {
        drop(self.sender.take());
        let _ = self.wake();
    }
}

pub(super) struct RecoveryHost {
    pub pid: u32,
    pub commands: HostSender,
    pub thread: JoinHandle<io::Result<()>>,
}

impl RecoveryHost {
    pub fn spawn(
        options: PtyOptions,
        session: Arc<Mutex<RecoverySession>>,
        changed: Arc<Condvar>,
    ) -> anyhow::Result<Self> {
        #[cfg(feature = "integration_tests")]
        if warp_core::channel::ChannelState::channel() == warp_core::channel::Channel::Integration {
            return Self::spawn_with(options, session, changed, |options, events| {
                super::spawn_with_flags(options, events, windows::Win32::System::Threading::PROCESS_CREATION_FLAGS(0))
            });
        }
        Self::spawn_with(options, session, changed, super::spawn)
    }

    #[cfg(test)]
    pub(super) fn spawn_for_test(
        options: PtyOptions,
        session: Arc<Mutex<RecoverySession>>,
        changed: Arc<Condvar>,
    ) -> anyhow::Result<Self> {
        Self::spawn_with(options, session, changed, |options, events| {
            super::spawn_with_flags(options, events, windows::Win32::System::Threading::PROCESS_CREATION_FLAGS(0))
        })
    }

    fn spawn_with(
        options: PtyOptions,
        session: Arc<Mutex<RecoverySession>>,
        changed: Arc<Condvar>,
        spawn: impl FnOnce(PtyOptions, mio_channel::Sender<Message>) -> Result<PtySpawnInfo, super::PtySpawnError>,
    ) -> anyhow::Result<Self> {
        let mut poll = Poll::new()?;
        let (events_tx, mut events_rx) = mio_channel::channel();
        let host_events = events_tx.clone();
        let (commands_tx, commands_rx) = mpsc::sync_channel(INPUT_QUEUE_LIMIT);
        let closing = Arc::new(AtomicBool::new(false));
        let closing_for_thread = closing.clone();
        let wake_pending = Arc::new(AtomicBool::new(false));
        let wake_pending_for_thread = wake_pending.clone();
        let mut pending = VecDeque::new();
        pending.try_reserve_exact(INPUT_QUEUE_LIMIT)?;
        let size = options.size;
        let PtySpawnInfo {
            result: PtySpawnResult { pty_handle, pipe, conpty_api, child_exit_watcher },
            child,
        } = spawn(options, events_tx)?;
        let mut pty = DirectPty {
            child_exit_watcher,
            handle: Box::new(DirectPtyHandle { child }),
            pty_handle,
            pipe,
            token: PTY_TOKEN,
            conpty_api,
            pty_closed: false,
        };
        let pid = pty.get_pid();
        pty.register(&poll, Interest::READABLE | Interest::WRITABLE)?;
        poll.registry().register(&mut events_rx, CHANNEL_TOKEN, Interest::READABLE)?;

        let shared = HostShared { session, changed, closing: closing_for_thread, wake_pending: wake_pending_for_thread };
        let thread = thread::Builder::new()
            .name("recovery-pty-host".to_owned())
            .spawn(move || run(&mut poll, pty, events_rx, commands_rx, pending, size, shared))?;
        Ok(Self {
            pid,
            commands: HostSender { sender: Some(commands_tx), events: host_events, closing, wake_pending },
            thread,
        })
    }
}

struct PendingInput {
    bytes: Vec<u8>,
    written: usize,
}

struct HostShared {
    session: Arc<Mutex<RecoverySession>>,
    changed: Arc<Condvar>,
    closing: Arc<AtomicBool>,
    wake_pending: Arc<AtomicBool>,
}

fn run(
    poll: &mut Poll,
    mut pty: DirectPty,
    events_rx: mio_channel::Receiver<Message>,
    commands: Receiver<Action>,
    mut pending: VecDeque<PendingInput>,
    mut size: crate::SizeInfo,
    shared: HostShared,
) -> io::Result<()> {
    let result = run_loop(poll, &mut pty, &events_rx, &commands, &mut pending, &mut size, &shared);
    if let Ok(mut session) = shared.session.lock() {
        session.finish(None);
        shared.changed.notify_all();
    }
    if matches!(&result, Ok(HostEnd::CloseRequested)) {
        pty.kill().map_err(io::Error::other)?;
    }
    result.map(|_| ())
}

#[derive(PartialEq, Eq)]
enum HostEnd {
    ChildExited,
    CloseRequested,
}

fn run_loop(
    poll: &mut Poll,
    pty: &mut DirectPty,
    events_rx: &mio_channel::Receiver<Message>,
    commands: &Receiver<Action>,
    pending: &mut VecDeque<PendingInput>,
    size: &mut crate::SizeInfo,
    shared: &HostShared,
) -> io::Result<HostEnd> {
    let mut events = Events::with_capacity(8);
    let mut can_read = false;
    let mut can_write = false;
    let mut child_exited_at = None;
    let mut buffer = [0; 8192];

    loop {
        if shared.closing.load(Ordering::Acquire) {
            return Ok(HostEnd::CloseRequested);
        }
        while pending.len() < INPUT_QUEUE_LIMIT {
            match commands.try_recv() {
                Ok(Action::Input(bytes)) if !bytes.is_empty() => {
                    pending.push_back(PendingInput { bytes, written: 0 });
                }
                Ok(Action::Input(_)) => {}
                Ok(Action::Resize { columns, rows }) => {
                    *size = size.with_rows_and_columns(rows as usize, columns as usize);
                    pty.on_resize(size);
                }
                Ok(Action::Close) => return Ok(HostEnd::CloseRequested),
                Ok(Action::Reply(_)) => return Err(io::Error::other("unexpected recovery reply")),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(HostEnd::CloseRequested),
            }
        }
        let queue_was_full = pending.len() == INPUT_QUEUE_LIMIT;

        while can_read {
            match pty.reader().read(&mut buffer) {
                Ok(0) => return Ok(HostEnd::ChildExited),
                Ok(len) => {
                    let mut session = shared.session.lock().map_err(|_| io::Error::other("recovery session lock poisoned"))?;
                    let _ = session.append(&buffer[..len]);
                    shared.changed.notify_all();
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => can_read = false,
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Ok(HostEnd::ChildExited),
                Err(error) => return Err(error),
            }
        }

        while can_write {
            let Some(input) = pending.front_mut() else { break };
            match pty.writer().write(&input.bytes[input.written..]) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::WriteZero, "terminal input was not written")),
                Ok(len) => {
                    input.written += len;
                    if input.written == input.bytes.len() {
                        pending.pop_front();
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => can_write = false,
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Ok(HostEnd::ChildExited),
                Err(error) => return Err(error),
            }
        }

        if child_exited_at.is_some_and(|at: Instant| at.elapsed() >= EXIT_DRAIN_TIMEOUT) {
            return Ok(HostEnd::ChildExited);
        }
        if queue_was_full && pending.len() < INPUT_QUEUE_LIMIT {
            continue;
        }
        let timeout = child_exited_at.map(|_| Duration::from_millis(100));
        poll.poll(&mut events, timeout)?;
        for event in &events {
            match event.token() {
                PTY_TOKEN => {
                    can_read |= event.is_readable();
                    can_write |= event.is_writable();
                }
                CHANNEL_TOKEN => {
                    while let Ok(message) = events_rx.try_recv() {
                        match message {
                            Message::ChildExited => {
                                child_exited_at.get_or_insert_with(Instant::now);
                                can_read = true;
                            }
                            Message::Input(_) => shared.wake_pending.store(false, Ordering::Release),
                            Message::Resize(_) | Message::Shutdown | Message::PtyDisconnected | Message::RecoveryOutputLost(_) => {
                                return Err(io::Error::other("unexpected recovery event"));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
#[path = "recovery_host_tests.rs"]
mod tests;
