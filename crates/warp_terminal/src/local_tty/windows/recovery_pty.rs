use std::ffi::OsStr;
use std::io;

use mio::{Interest, Poll, Token};

use super::mio_channel;
use super::recovery_bridge::RecoveryBridge;
use super::recovery_client::RecoveryClient;
use super::recovery_launch::RecoveryEndpoint;
use crate::local_tty::event_loop::{PTY_TOKEN, SIGNALS_TOKEN};
use crate::local_tty::{ChildEvent, EventedPty, EventedReadWrite};
use crate::writeable_pty::Message;

pub(super) struct RecoveryPty {
    bridge: RecoveryBridge,
    pid: u32,
}

impl RecoveryPty {
    pub fn connect(endpoint: &RecoveryEndpoint, events: mio_channel::Sender<Message>, redraw: Option<&crate::SizeInfo>) -> io::Result<Self> {
        let mut client = RecoveryClient::connect(OsStr::new(&endpoint.pipe_name), &endpoint.token, 0, 15_000)?;
        if let Some(size) = redraw {
            let columns = size.columns.clamp(1, i16::MAX as usize) as u16;
            let rows = size.rows.clamp(1, i16::MAX as usize) as u16;
            let alternate_columns = if columns == i16::MAX as u16 { columns - 1 } else { columns + 1 };
            client.resize(alternate_columns, rows)?;
            client.resize(columns, rows)?;
        }
        let pid = client.pid();
        let bridge = RecoveryBridge::new(client, events)?;
        Ok(Self { bridge, pid })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn lost_bytes(&self) -> u64 {
        self.bridge.lost_bytes()
    }
}

impl EventedReadWrite for RecoveryPty {
    type Reader = mio::windows::NamedPipe;
    type Writer = mio::windows::NamedPipe;

    fn register(&mut self, poll: &Poll, interest: Interest) -> io::Result<()> {
        poll.registry().register(&mut self.bridge.pipe, PTY_TOKEN, interest)
    }

    fn reregister(&mut self, poll: &Poll, interest: Interest) -> io::Result<()> {
        poll.registry().reregister(&mut self.bridge.pipe, PTY_TOKEN, interest)
    }

    fn deregister(&mut self, poll: &Poll) -> io::Result<()> {
        poll.registry().deregister(&mut self.bridge.pipe)
    }

    fn reader(&mut self) -> &mut Self::Reader {
        &mut self.bridge.pipe
    }

    fn read_token(&self) -> Token {
        PTY_TOKEN
    }

    fn writer(&mut self) -> &mut Self::Writer {
        &mut self.bridge.pipe
    }

    fn write_token(&self) -> Token {
        PTY_TOKEN
    }
}

impl EventedPty for RecoveryPty {
    fn child_event_token(&self) -> Token {
        SIGNALS_TOKEN
    }

    fn next_child_event(&mut self) -> Option<ChildEvent> {
        None
    }

    fn on_resize(&mut self, size: &crate::SizeInfo) {
        let columns = size.columns.clamp(1, i16::MAX as usize) as u16;
        let rows = size.rows.clamp(1, i16::MAX as usize) as u16;
        let _ = self.bridge.resize(columns, rows);
    }

    fn kill(self) -> anyhow::Result<()> {
        self.bridge.close().map_err(Into::into)
    }
}
