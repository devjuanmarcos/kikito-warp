use std::io::{self, Read, Write};

use bincode::Options;
use serde::Serialize;
use serde::de::DeserializeOwned;

const MAGIC: [u8; 4] = *b"KPT1";
const MAX_BOOTSTRAP_BYTES: usize = 1024 * 1024;

pub(super) fn write_message(writer: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let size = bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .with_limit(MAX_BOOTSTRAP_BYTES as u64)
        .serialized_size(value)
        .map_err(|error| to_io_error(*error))?;
    if size > MAX_BOOTSTRAP_BYTES as u64 {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    writer.write_all(&MAGIC)?;
    writer.write_all(&(size as u32).to_le_bytes())?;
    bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .with_limit(size)
        .serialize_into(writer, value)
        .map_err(|error| to_io_error(*error))
}

pub(super) fn read_message<T: DeserializeOwned>(reader: &mut impl Read) -> io::Result<T> {
    let mut magic = [0; 4];
    reader.read_exact(&mut magic)?;
    if magic != MAGIC {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let mut size = [0; 4];
    reader.read_exact(&mut size)?;
    let size = u32::from_le_bytes(size) as usize;
    if size > MAX_BOOTSTRAP_BYTES {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let mut payload = reader.take(size as u64);
    let value = bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .with_limit(size as u64)
        .deserialize_from(&mut payload)
        .map_err(|error| to_io_error(*error))?;
    if payload.limit() != 0 {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    Ok(value)
}

fn to_io_error(error: bincode::ErrorKind) -> io::Error {
    match error {
        bincode::ErrorKind::Io(error) => error,
        bincode::ErrorKind::InvalidUtf8Encoding(_)
        | bincode::ErrorKind::InvalidBoolEncoding(_)
        | bincode::ErrorKind::InvalidCharEncoding
        | bincode::ErrorKind::InvalidTagEncoding(_)
        | bincode::ErrorKind::DeserializeAnyNotSupported
        | bincode::ErrorKind::SizeLimit
        | bincode::ErrorKind::SequenceMustHaveLength
        | bincode::ErrorKind::Custom(_) => io::Error::from(io::ErrorKind::InvalidData),
    }
}

#[cfg(test)]
#[path = "recovery_bootstrap_tests.rs"]
mod tests;
