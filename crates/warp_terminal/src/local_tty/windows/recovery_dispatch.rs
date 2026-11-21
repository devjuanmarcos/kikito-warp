use std::io::{self, Read, Write};
use std::sync::mpsc::SyncSender;

use super::recovery_connection::{Action, RecoveryConnection};
use super::recovery_protocol::Request;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ConnectionEnd {
    Disconnected,
    CloseRequested,
}

pub(super) trait CommandSink {
    fn send(&self, action: Action) -> io::Result<()>;
}

impl CommandSink for SyncSender<Action> {
    fn send(&self, action: Action) -> io::Result<()> {
        SyncSender::send(self, action)
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "terminal host is unavailable"))
    }
}

pub(super) fn serve_connection(
    stream: &mut (impl Read + Write),
    mut connection: RecoveryConnection,
    host: &impl CommandSink,
) -> io::Result<ConnectionEnd> {
    loop {
        let request = match Request::read_from(stream) {
            Ok(request) => request,
            Err(error) if matches!(error.kind(), io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe) => {
                return Ok(ConnectionEnd::Disconnected);
            }
            Err(error) => return Err(error),
        };
        let action = connection
            .handle(request)
            .map_err(|_| io::Error::from(io::ErrorKind::PermissionDenied))?;
        match action {
            Action::Reply(response) => response.write_to(stream)?,
            Action::Input(_) | Action::Resize { .. } => host.send(action)?,
            Action::Close => {
                host.send(action)?;
                return Ok(ConnectionEnd::CloseRequested);
            }
        }
    }
}

#[cfg(test)]
#[path = "recovery_dispatch_tests.rs"]
mod tests;
