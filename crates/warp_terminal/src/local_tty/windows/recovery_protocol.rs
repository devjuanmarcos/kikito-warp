use std::fmt;
use std::io::{self, Read, Write};

pub(super) const MAX_PAYLOAD: usize = 64 * 1024;

#[derive(PartialEq, Eq)]
pub(super) enum Request {
    Attach { token: [u8; 32], cursor: u64 },
    Input(Vec<u8>),
    Resize { columns: u16, rows: u16 },
    Poll { max_bytes: u32 },
    ReplayBoundary,
    Close,
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Attach { cursor, .. } => f
                .debug_struct("Attach")
                .field("token", &"<redacted>")
                .field("cursor", cursor)
                .finish(),
            Self::Input(bytes) => f.debug_tuple("Input").field(&bytes.len()).finish(),
            Self::Resize { columns, rows } => f
                .debug_struct("Resize")
                .field("columns", columns)
                .field("rows", rows)
                .finish(),
            Self::Poll { max_bytes } => f.debug_struct("Poll").field("max_bytes", max_bytes).finish(),
            Self::ReplayBoundary => f.write_str("ReplayBoundary"),
            Self::Close => f.write_str("Close"),
        }
    }
}

impl Request {
    pub fn write_to(&self, writer: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Attach { token, cursor } => {
                writer.write_all(&[1])?;
                writer.write_all(token)?;
                writer.write_all(&cursor.to_le_bytes())
            }
            Self::Input(bytes) => {
                check_payload_len(bytes.len())?;
                writer.write_all(&[2])?;
                write_payload(writer, bytes)
            }
            Self::Resize { columns, rows } => {
                writer.write_all(&[3])?;
                writer.write_all(&columns.to_le_bytes())?;
                writer.write_all(&rows.to_le_bytes())
            }
            Self::Close => writer.write_all(&[4]),
            Self::ReplayBoundary => writer.write_all(&[6]),
            Self::Poll { max_bytes } => {
                check_poll_size(*max_bytes)?;
                writer.write_all(&[5])?;
                writer.write_all(&max_bytes.to_le_bytes())
            }
        }
    }

    pub fn read_from(reader: &mut impl Read) -> io::Result<Self> {
        match read_array::<1>(reader)?[0] {
            1 => Ok(Self::Attach {
                token: read_array(reader)?,
                cursor: u64::from_le_bytes(read_array(reader)?),
            }),
            2 => Ok(Self::Input(read_payload(reader)?)),
            3 => Ok(Self::Resize {
                columns: u16::from_le_bytes(read_array(reader)?),
                rows: u16::from_le_bytes(read_array(reader)?),
            }),
            4 => Ok(Self::Close),
            6 => Ok(Self::ReplayBoundary),
            5 => {
                let max_bytes = u32::from_le_bytes(read_array(reader)?);
                check_poll_size(max_bytes)?;
                Ok(Self::Poll { max_bytes })
            }
            _ => Err(invalid_data("unknown recovery request")),
        }
    }
}

#[derive(PartialEq, Eq)]
pub(super) enum Response {
    Attached { shell_pid: u32 },
    Output { offset: u64, bytes: Vec<u8> },
    Gap { from: u64, to: u64 },
    Exited { exit_code: Option<u32> },
    ReplayBoundary { end: u64 },
}

impl fmt::Debug for Response {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Attached { shell_pid } => f.debug_struct("Attached").field("shell_pid", shell_pid).finish(),
            Self::Output { offset, bytes } => f
                .debug_struct("Output")
                .field("offset", offset)
                .field("length", &bytes.len())
                .finish(),
            Self::Gap { from, to } => f.debug_struct("Gap").field("from", from).field("to", to).finish(),
            Self::Exited { exit_code } => f.debug_struct("Exited").field("exit_code", exit_code).finish(),
            Self::ReplayBoundary { end } => f.debug_struct("ReplayBoundary").field("end", end).finish(),
        }
    }
}

impl Response {
    pub fn write_to(&self, writer: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Attached { shell_pid } => {
                writer.write_all(&[1])?;
                writer.write_all(&shell_pid.to_le_bytes())
            }
            Self::ReplayBoundary { end } => {
                writer.write_all(&[5])?;
                writer.write_all(&end.to_le_bytes())
            }
            Self::Output { offset, bytes } => {
                check_payload_len(bytes.len())?;
                writer.write_all(&[2])?;
                writer.write_all(&offset.to_le_bytes())?;
                write_payload(writer, bytes)
            }
            Self::Gap { from, to } => {
                writer.write_all(&[3])?;
                writer.write_all(&from.to_le_bytes())?;
                writer.write_all(&to.to_le_bytes())
            }
            Self::Exited { exit_code } => {
                writer.write_all(&[4])?;
                match exit_code {
                    Some(code) => {
                        writer.write_all(&[1])?;
                        writer.write_all(&code.to_le_bytes())
                    }
                    None => writer.write_all(&[0]),
                }
            }
        }
    }

    pub fn read_from(reader: &mut impl Read) -> io::Result<Self> {
        match read_array::<1>(reader)?[0] {
            1 => Ok(Self::Attached {
                shell_pid: u32::from_le_bytes(read_array(reader)?),
            }),
            5 => Ok(Self::ReplayBoundary { end: u64::from_le_bytes(read_array(reader)?) }),
            2 => Ok(Self::Output {
                offset: u64::from_le_bytes(read_array(reader)?),
                bytes: read_payload(reader)?,
            }),
            3 => Ok(Self::Gap {
                from: u64::from_le_bytes(read_array(reader)?),
                to: u64::from_le_bytes(read_array(reader)?),
            }),
            4 => match read_array::<1>(reader)?[0] {
                0 => Ok(Self::Exited { exit_code: None }),
                1 => Ok(Self::Exited { exit_code: Some(u32::from_le_bytes(read_array(reader)?)) }),
                _ => Err(invalid_data("invalid recovery exit status")),
            },
            _ => Err(invalid_data("unknown recovery response")),
        }
    }
}

fn read_array<const N: usize>(reader: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn invalid_data(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn check_payload_len(len: usize) -> io::Result<()> {
    if len > MAX_PAYLOAD {
        return Err(invalid_data("recovery payload exceeds limit"));
    }
    Ok(())
}

fn check_poll_size(len: u32) -> io::Result<()> {
    if len == 0 || len as usize > MAX_PAYLOAD {
        return Err(invalid_data("invalid recovery poll size"));
    }
    Ok(())
}

fn write_payload(writer: &mut impl Write, payload: &[u8]) -> io::Result<()> {
    check_payload_len(payload.len())?;
    writer.write_all(&(payload.len() as u32).to_le_bytes())?;
    writer.write_all(payload)
}

fn read_payload(reader: &mut impl Read) -> io::Result<Vec<u8>> {
    let len = u32::from_le_bytes(read_array(reader)?) as usize;
    check_payload_len(len)?;
    let mut payload = Vec::new();
    payload
        .try_reserve_exact(len)
        .map_err(|_| io::Error::from(io::ErrorKind::OutOfMemory))?;
    payload.resize(len, 0);
    reader.read_exact(&mut payload)?;
    Ok(payload)
}

#[cfg(test)]
#[path = "recovery_protocol_tests.rs"]
mod tests;
