use subtle::ConstantTimeEq;

use super::recovery_buffer::{AppendError, ReadError, RecoveryBuffer, RecoveryRead};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum AttachError {
    Unauthorized,
    AlreadyAttached,
    FutureCursor,
    LeaseExhausted,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum SessionReadError {
    NotAttached,
    FutureCursor,
}

struct Connection {
    lease: u64,
    cursor: u64,
}

pub(super) struct RecoverySession {
    token: [u8; 32],
    buffer: RecoveryBuffer,
    connection: Option<Connection>,
    last_lease: u64,
    exit_code: Option<Option<u32>>,
}

impl RecoverySession {
    #[cfg(test)]
    pub fn new(token: [u8; 32], output_limit: usize) -> Self {
        Self::with_prefix(token, output_limit, 0)
    }

    pub fn with_prefix(token: [u8; 32], output_limit: usize, prefix_limit: usize) -> Self {
        Self {
            token,
            buffer: RecoveryBuffer::with_prefix(output_limit, prefix_limit),
            connection: None,
            last_lease: 0,
            exit_code: None,
        }
    }

    pub fn attach(&mut self, token: &[u8; 32], cursor: u64) -> Result<u64, AttachError> {
        if !bool::from(self.token.ct_eq(token)) {
            return Err(AttachError::Unauthorized);
        }
        if self.connection.is_some() {
            return Err(AttachError::AlreadyAttached);
        }
        self.buffer
            .read_from(cursor, &mut [])
            .map_err(|ReadError::FutureCursor| AttachError::FutureCursor)?;
        let lease = self.last_lease.checked_add(1).ok_or(AttachError::LeaseExhausted)?;
        self.last_lease = lease;
        self.connection = Some(Connection { lease, cursor });
        Ok(lease)
    }

    pub fn detach(&mut self, lease: u64) -> bool {
        if self.owns(lease) {
            self.connection = None;
            true
        } else {
            false
        }
    }

    pub fn owns(&self, lease: u64) -> bool {
        self.connection.as_ref().is_some_and(|connection| connection.lease == lease)
    }

    pub fn append(&mut self, bytes: &[u8]) -> Result<(), AppendError> {
        self.buffer.append(bytes)
    }

    pub fn output_end(&self) -> u64 {
        self.buffer.end()
    }

    pub fn finish(&mut self, exit_code: Option<u32>) {
        self.exit_code = Some(exit_code);
    }

    pub fn exit_code(&self) -> Option<Option<u32>> {
        self.exit_code
    }

    pub fn available(&self, lease: u64) -> Result<u64, SessionReadError> {
        let connection = self.connection.as_ref()
            .filter(|connection| connection.lease == lease)
            .ok_or(SessionReadError::NotAttached)?;
        self.buffer.end().checked_sub(connection.cursor).ok_or(SessionReadError::FutureCursor)
    }

    pub fn read(&mut self, lease: u64, output: &mut [u8]) -> Result<RecoveryRead, SessionReadError> {
        let connection = self
            .connection
            .as_mut()
            .filter(|connection| connection.lease == lease)
            .ok_or(SessionReadError::NotAttached)?;
        let read = self
            .buffer
            .read_from(connection.cursor, output)
            .map_err(|ReadError::FutureCursor| SessionReadError::FutureCursor)?;
        connection.cursor = read.next;
        Ok(read)
    }
}

#[cfg(test)]
#[path = "recovery_session_tests.rs"]
mod tests;
