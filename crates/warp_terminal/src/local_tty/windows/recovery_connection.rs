use std::fmt;
use std::sync::{Arc, Mutex};

#[cfg(test)]
use super::recovery_buffer::RecoveryRead;
use super::recovery_protocol::{MAX_PAYLOAD, Request, Response};
use super::recovery_session::{AttachError, RecoverySession, SessionReadError};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ConnectionError {
    Attach(AttachError),
    NotAttached,
    InvalidSize,
    InvalidPollSize,
    AllocationFailed,
    Read(SessionReadError),
    Poisoned,
}

#[derive(PartialEq, Eq)]
pub(super) enum Action {
    Reply(Response),
    Input(Vec<u8>),
    Resize { columns: u16, rows: u16 },
    Close,
}

impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Reply(response) => f.debug_tuple("Reply").field(response).finish(),
            Self::Input(bytes) => f.debug_tuple("Input").field(&bytes.len()).finish(),
            Self::Resize { columns, rows } => f
                .debug_struct("Resize")
                .field("columns", columns)
                .field("rows", rows)
                .finish(),
            Self::Close => f.write_str("Close"),
        }
    }
}

pub(super) struct RecoveryConnection {
    session: Arc<Mutex<RecoverySession>>,
    shell_pid: u32,
    lease: Option<u64>,
    replay_boundary: Option<u64>,
}

impl RecoveryConnection {
    pub fn new(session: Arc<Mutex<RecoverySession>>, shell_pid: u32) -> Self {
        Self {
            session,
            shell_pid,
            lease: None,
            replay_boundary: None,
        }
    }

    pub fn handle(&mut self, request: Request) -> Result<Action, ConnectionError> {
        match request {
            Request::Attach { token, cursor } => {
                let mut session = self.session.lock().map_err(|_| ConnectionError::Poisoned)?;
                let lease = session.attach(&token, cursor).map_err(ConnectionError::Attach)?;
                self.replay_boundary = Some(session.output_end());
                self.lease = Some(lease);
                Ok(Action::Reply(Response::Attached { shell_pid: self.shell_pid }))
            }
            Request::ReplayBoundary => {
                self.ensure_attached()?;
                let end = self.replay_boundary.ok_or(ConnectionError::NotAttached)?;
                Ok(Action::Reply(Response::ReplayBoundary { end }))
            }
            Request::Input(bytes) => {
                self.ensure_attached()?;
                Ok(Action::Input(bytes))
            }
            Request::Resize { columns, rows } => {
                self.ensure_attached()?;
                if columns == 0 || rows == 0 || columns > i16::MAX as u16 || rows > i16::MAX as u16 {
                    return Err(ConnectionError::InvalidSize);
                }
                Ok(Action::Resize { columns, rows })
            }
            Request::Close => {
                self.ensure_attached()?;
                Ok(Action::Close)
            }
            Request::Poll { max_bytes } => {
                if max_bytes == 0 || max_bytes as usize > MAX_PAYLOAD {
                    return Err(ConnectionError::InvalidPollSize);
                }
                let lease = self.lease.ok_or(ConnectionError::NotAttached)?;
                let mut session = self.session.lock().map_err(|_| ConnectionError::Poisoned)?;
                let gap = session.read(lease, &mut []).map_err(ConnectionError::Read)?;
                if gap.lost_bytes != 0 {
                    return Ok(Action::Reply(Response::Gap {
                        from: gap.next - gap.lost_bytes,
                        to: gap.next,
                    }));
                }
                let available = session.available(lease).map_err(ConnectionError::Read)?;
                let length = available.min(max_bytes as u64) as usize;
                let mut bytes = Vec::new();
                bytes.try_reserve_exact(length).map_err(|_| ConnectionError::AllocationFailed)?;
                bytes.resize(length, 0);
                let read = session.read(lease, &mut bytes).map_err(ConnectionError::Read)?;
                bytes.truncate(read.len);
                if bytes.is_empty()
                    && let Some(exit_code) = session.exit_code()
                {
                    return Ok(Action::Reply(Response::Exited { exit_code }));
                }
                Ok(Action::Reply(Response::Output { offset: read.next - read.len as u64, bytes }))
            }
        }
    }

    #[cfg(test)]
    pub fn read_output(&mut self, output: &mut [u8]) -> Result<RecoveryRead, ConnectionError> {
        let lease = self.lease.ok_or(ConnectionError::NotAttached)?;
        self.session
            .lock()
            .map_err(|_| ConnectionError::Poisoned)?
            .read(lease, output)
            .map_err(ConnectionError::Read)
    }

    fn ensure_attached(&self) -> Result<(), ConnectionError> {
        let lease = self.lease.ok_or(ConnectionError::NotAttached)?;
        if self.session.lock().map_err(|_| ConnectionError::Poisoned)?.owns(lease) {
            Ok(())
        } else {
            Err(ConnectionError::NotAttached)
        }
    }
}

impl Drop for RecoveryConnection {
    fn drop(&mut self) {
        if let Some(lease) = self.lease
            && let Ok(mut session) = self.session.lock()
        {
            session.detach(lease);
        }
    }
}

#[cfg(test)]
#[path = "recovery_connection_tests.rs"]
mod tests;
