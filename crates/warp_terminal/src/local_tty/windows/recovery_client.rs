use std::fmt;
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::time::Duration;

use instant::Instant;
use windows::Win32::System::Pipes::WaitNamedPipeW;
use windows::core::PCWSTR;

use super::recovery_protocol::{MAX_PAYLOAD, Request, Response};

#[derive(PartialEq, Eq)]
pub(super) enum ClientEvent {
    Output { offset: u64, bytes: Vec<u8> },
    Gap { from: u64, to: u64 },
    Exited { exit_code: Option<u32> },
}

impl fmt::Debug for ClientEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Output { offset, bytes } => f
                .debug_struct("Output")
                .field("offset", offset)
                .field("length", &bytes.len())
                .finish(),
            Self::Gap { from, to } => f.debug_struct("Gap").field("from", from).field("to", to).finish(),
            Self::Exited { exit_code } => f.debug_struct("Exited").field("exit_code", exit_code).finish(),
        }
    }
}

pub(super) struct RecoveryClient<S> {
    stream: S,
    pid: u32,
    cursor: u64,
    pending_acknowledgement: Option<u64>,
    failed: bool,
}

impl RecoveryClient<File> {
    pub fn connect(name: &OsStr, token: &[u8; 32], cursor: u64, timeout_ms: u32) -> io::Result<Self> {
        let mut wide: Vec<u16> = name.encode_wide().collect();
        if wide.contains(&0) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        wide.push(0);
        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let wait_ms = remaining.as_millis().clamp(1, u32::MAX as u128) as u32;
            let result = if unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), wait_ms) }.as_bool() {
                OpenOptions::new().read(true).write(true).open(name)
            } else {
                Err(io::Error::last_os_error())
            };
            match result {
                Ok(stream) => return Self::attach(stream, token, cursor),
                Err(error) if matches!(error.raw_os_error(), Some(2 | 121 | 231)) => {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Err(io::Error::new(io::ErrorKind::TimedOut, "terminal host did not become available"));
                    }
                    std::thread::sleep(remaining.min(Duration::from_millis(25)));
                }
                Err(error) => return Err(error),
            }
        }
    }
}

impl<S: Read + Write> RecoveryClient<S> {
    pub fn attach(mut stream: S, token: &[u8; 32], cursor: u64) -> io::Result<Self> {
        Request::Attach { token: *token, cursor }.write_to(&mut stream)?;
        let Response::Attached { shell_pid } = Response::read_from(&mut stream)? else {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        };
        if shell_pid == 0 {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        Ok(Self { stream, pid: shell_pid, cursor, pending_acknowledgement: None, failed: false })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    #[allow(dead_code)]
    pub fn replay_boundary(&mut self) -> io::Result<u64> {
        if self.pending_acknowledgement.is_some() {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        self.send(Request::ReplayBoundary)?;
        let response = Response::read_from(&mut self.stream).inspect_err(|_| self.failed = true)?;
        match response {
            Response::ReplayBoundary { end } if end >= self.cursor => Ok(end),
            _ => {
                self.failed = true;
                Err(io::Error::from(io::ErrorKind::InvalidData))
            }
        }
    }

    #[cfg(test)]
    pub fn cursor(&self) -> u64 {
        self.cursor
    }

    pub fn send_input(&mut self, bytes: Vec<u8>) -> io::Result<()> {
        if bytes.len() > MAX_PAYLOAD {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        self.send(Request::Input(bytes))
    }

    pub fn resize(&mut self, columns: u16, rows: u16) -> io::Result<()> {
        if columns == 0 || rows == 0 || columns > i16::MAX as u16 || rows > i16::MAX as u16 {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        self.send(Request::Resize { columns, rows })
    }

    pub fn close(mut self) -> io::Result<()> {
        self.send(Request::Close)
    }

    pub fn poll(&mut self, max_bytes: u32) -> io::Result<ClientEvent> {
        if self.pending_acknowledgement.is_some() {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        if max_bytes == 0 || max_bytes as usize > MAX_PAYLOAD {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        self.send(Request::Poll { max_bytes })?;
        let response = Response::read_from(&mut self.stream).inspect_err(|_| self.failed = true)?;
        match response {
            Response::Output { offset, bytes }
                if offset == self.cursor && bytes.len() <= max_bytes as usize =>
            {
                let Some(next) = offset.checked_add(bytes.len() as u64) else {
                    self.failed = true;
                    return Err(io::Error::from(io::ErrorKind::InvalidData));
                };
                if !bytes.is_empty() {
                    self.pending_acknowledgement = Some(next);
                }
                Ok(ClientEvent::Output { offset, bytes })
            }
            Response::Gap { from, to } if from == self.cursor && to > from => {
                self.pending_acknowledgement = Some(to);
                Ok(ClientEvent::Gap { from, to })
            }
            Response::Exited { exit_code } => Ok(ClientEvent::Exited { exit_code }),
            Response::Output { .. } | Response::Gap { .. } | Response::Attached { .. } | Response::ReplayBoundary { .. } => {
                self.failed = true;
                Err(io::Error::from(io::ErrorKind::InvalidData))
            }
        }
    }

    pub fn acknowledge(&mut self, cursor: u64) -> io::Result<()> {
        if self.pending_acknowledgement != Some(cursor) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        self.cursor = cursor;
        self.pending_acknowledgement = None;
        Ok(())
    }

    fn send(&mut self, request: Request) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        request.write_to(&mut self.stream).inspect_err(|_| self.failed = true)
    }
}

#[cfg(test)]
#[path = "recovery_client_tests.rs"]
mod tests;
