use std::io::{Cursor, ErrorKind};

use super::*;

#[test]
fn bootstrap_round_trip_preserves_binary_data() {
    let mut wire = Vec::new();
    write_message(&mut wire, &vec![0_u8, 27, 128, 255]).unwrap();
    assert_eq!(read_message::<Vec<u8>>(&mut Cursor::new(wire)).unwrap(), vec![0, 27, 128, 255]);
}

#[test]
fn bootstrap_rejects_wrong_version_and_oversized_frames() {
    assert_eq!(read_message::<Vec<u8>>(&mut Cursor::new(b"BAD!".to_vec())).unwrap_err().kind(), ErrorKind::InvalidData);
    let mut oversized = b"KPT1".to_vec();
    oversized.extend_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(read_message::<Vec<u8>>(&mut Cursor::new(oversized)).unwrap_err().kind(), ErrorKind::InvalidData);
}

#[test]
fn bootstrap_rejects_truncated_or_extra_payload() {
    let mut wire = Vec::new();
    write_message(&mut wire, &7_u32).unwrap();
    wire.pop();
    assert!(read_message::<u32>(&mut Cursor::new(wire)).is_err());

    let mut wire = b"KPT1".to_vec();
    wire.extend_from_slice(&5_u32.to_le_bytes());
    wire.extend_from_slice(&[7, 0, 0, 0, 42]);
    assert_eq!(read_message::<u32>(&mut Cursor::new(wire)).unwrap_err().kind(), ErrorKind::InvalidData);
}

#[test]
fn bootstrap_rejects_oversized_output_before_writing_any_bytes() {
    let mut wire = Vec::new();
    let value = vec![0_u8; MAX_BOOTSTRAP_BYTES + 1];
    assert_eq!(write_message(&mut wire, &value).unwrap_err().kind(), ErrorKind::InvalidData);
    assert!(wire.is_empty());
}
