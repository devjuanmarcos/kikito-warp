use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::io::FromRawHandle;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use mio::{Events, Interest, Poll, Token};

use super::mio_channel;
use super::pipes;
use super::recovery_client::{ClientEvent, RecoveryClient};
use crate::writeable_pty::Message;

const PIPE_TOKEN: Token = Token(0);
const POLL_INTERVAL: Duration = Duration::from_millis(20);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
const RUNNING: u8 = 0;
const CLOSE: u8 = 1;
const DISCONNECT: u8 = 2;

pub(super) struct RecoveryBridge {
    pub pipe: mio::windows::NamedPipe,
    control: Arc<BridgeControl>,
}

struct BridgeControl {
    state: AtomicU8,
    resize: Mutex<Option<(u16, u16)>>,
    lost_bytes: AtomicU64,
    finished: Mutex<Option<io::Result<()>>>,
    finished_changed: Condvar,
}

impl RecoveryBridge {
    pub fn new(client: RecoveryClient<File>, events: mio_channel::Sender<Message>) -> io::Result<Self> {
        let pipes::DuplexPipe { client: client_handle, server: server_handle } =
            pipes::create_async_anonymous_pipe().map_err(io::Error::other)?;
        let pipe = unsafe { mio::windows::NamedPipe::from_raw_handle(server_handle.0.cast()) };
        let mut bridge_pipe = unsafe { mio::windows::NamedPipe::from_raw_handle(client_handle.0.cast()) };
        let mut poll = Poll::new()?;
        poll.registry().register(&mut bridge_pipe, PIPE_TOKEN, Interest::READABLE | Interest::WRITABLE)?;
        let control = Arc::new(BridgeControl {
            state: AtomicU8::new(RUNNING),
            resize: Mutex::new(None),
            lost_bytes: AtomicU64::new(0),
            finished: Mutex::new(None),
            finished_changed: Condvar::new(),
        });
        let thread_control = control.clone();
        thread::Builder::new().name("recovery-pty-bridge".to_owned()).spawn(move || {
            let result = run(&mut poll, &mut bridge_pipe, client, &thread_control, events.clone());
            if result.is_err() && thread_control.state.load(Ordering::Acquire) == RUNNING {
                let _ = events.send(Message::PtyDisconnected);
            }
            if let Ok(mut finished) = thread_control.finished.lock() {
                *finished = Some(result);
                thread_control.finished_changed.notify_all();
            }
        })?;
        Ok(Self { pipe, control })
    }

    pub fn resize(&self, columns: u16, rows: u16) -> io::Result<()> {
        let mut resize = self.control.resize.lock().map_err(|_| io::Error::other("recovery bridge lock poisoned"))?;
        *resize = Some((columns, rows));
        Ok(())
    }

    pub fn lost_bytes(&self) -> u64 {
        self.control.lost_bytes.load(Ordering::Acquire)
    }

    pub fn close(&self) -> io::Result<()> {
        self.control.state.store(CLOSE, Ordering::Release);
        let finished = self.control.finished.lock().map_err(|_| io::Error::other("recovery bridge lock poisoned"))?;
        let (mut finished, _) = self.control.finished_changed
            .wait_timeout_while(finished, CLOSE_TIMEOUT, |result| result.is_none())
            .map_err(|_| io::Error::other("recovery bridge lock poisoned"))?;
        finished.take().unwrap_or_else(|| Err(io::Error::new(io::ErrorKind::TimedOut, "terminal close timed out")))
    }
}

impl Drop for RecoveryBridge {
    fn drop(&mut self) {
        let _ = self.control.state.compare_exchange(RUNNING, DISCONNECT, Ordering::AcqRel, Ordering::Acquire);
    }
}

fn run(
    poll: &mut Poll,
    pipe: &mut mio::windows::NamedPipe,
    mut client: RecoveryClient<File>,
    control: &BridgeControl,
    events_tx: mio_channel::Sender<Message>,
) -> io::Result<()> {
    let mut events = Events::with_capacity(4);
    let mut readable = false;
    let mut writable = false;
    let mut input = [0; 8192];
    let mut pending: Option<(Vec<u8>, usize, Option<u64>)> = None;

    loop {
        match control.state.load(Ordering::Acquire) {
            CLOSE => return client.close(),
            DISCONNECT => return Ok(()),
            RUNNING => {}
            _ => return Err(io::Error::other("invalid recovery bridge state")),
        }
        if let Some((columns, rows)) = control.resize.lock().map_err(|_| io::Error::other("recovery bridge lock poisoned"))?.take() {
            client.resize(columns, rows)?;
        }
        while readable {
            match pipe.read(&mut input) {
                Ok(0) => return finish(client, control),
                Ok(len) => {
                    let mut bytes = Vec::new();
                    bytes.try_reserve_exact(len).map_err(io::Error::other)?;
                    bytes.extend_from_slice(&input[..len]);
                    client.send_input(bytes)?;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => readable = false,
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return finish(client, control),
                Err(error) => return Err(error),
            }
        }
        if pending.is_none() {
            match client.poll(8192)? {
                ClientEvent::Output { offset, bytes } if !bytes.is_empty() => {
                    let next = offset + bytes.len() as u64;
                    pending = Some((bytes, 0, Some(next)));
                }
                ClientEvent::Output { .. } => {}
                ClientEvent::Gap { from, to } => {
                    if control.lost_bytes.fetch_add(to - from, Ordering::AcqRel) == 0 {
                        let _ = events_tx.send(Message::RecoveryOutputLost(to - from));
                    }
                    client.acknowledge(to)?;
                    // A retained fragment can end inside a control sequence.
                    let mut cancel = Vec::new();
                    cancel.try_reserve_exact(1).map_err(io::Error::other)?;
                    cancel.push(0x18);
                    pending = Some((cancel, 0, None));
                }
                ClientEvent::Exited { .. } => {
                    let _ = events_tx.send(Message::ChildExited);
                    return Ok(());
                }
            }
        }
        while writable {
            let Some((bytes, written, next)) = pending.as_mut() else { break };
            match pipe.write(&bytes[*written..]) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero)),
                Ok(len) => {
                    *written += len;
                    if *written == bytes.len() {
                        if let Some(next) = next {
                            client.acknowledge(*next)?;
                        }
                        pending = None;
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => writable = false,
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return finish(client, control),
                Err(error) => return Err(error),
            }
        }
        poll.poll(&mut events, Some(POLL_INTERVAL))?;
        for event in &events {
            if event.token() == PIPE_TOKEN {
                readable |= event.is_readable();
                writable |= event.is_writable();
            }
        }
    }
}

fn finish(client: RecoveryClient<File>, control: &BridgeControl) -> io::Result<()> {
    if control.state.load(Ordering::Acquire) == CLOSE {
        client.close()
    } else {
        Ok(())
    }
}
