use super::*;

#[test]
fn allocation_failure_preserves_recent_output_within_existing_capacity() {
    let mut buffer = RecoveryBuffer::new(64);
    buffer.append(b"previous").unwrap();
    let capacity = buffer.bytes.capacity().min(buffer.limit);
    let input = vec![b'x'; capacity + 4];
    let end = buffer.end() + input.len() as u64;

    buffer.retain_within_capacity(&input, end);
    let mut output = vec![0; capacity];
    let read = buffer.read_from(0, &mut output).unwrap();
    assert_eq!(read.lost_bytes, end - capacity as u64);
    assert_eq!(read.next, end);
    assert_eq!(output, vec![b'x'; capacity]);
}

#[test]
fn allocation_failure_retains_previous_output_when_space_allows() {
    let mut buffer = RecoveryBuffer::new(64);
    buffer.append(b"previous").unwrap();
    let capacity = buffer.bytes.capacity().min(buffer.limit);
    buffer.retain_within_capacity(b"new", 11);

    let expected = b"previousnew";
    let expected = &expected[expected.len().saturating_sub(capacity)..];
    let mut output = vec![0; capacity];
    let read = buffer.read_from(0, &mut output).unwrap();
    assert_eq!(read.lost_bytes, 11 - expected.len() as u64);
    assert_eq!(&output[..read.len], expected);
    assert_eq!(read.next, 11);
}

#[test]
fn reconnect_reads_only_bytes_not_previously_delivered() {
    let mut buffer = RecoveryBuffer::new(8);
    buffer.append(b"hello").unwrap();
    let mut output = [0; 8];

    let first = buffer.read_from(0, &mut output).unwrap();
    assert_eq!(&output[..first.len], b"hello");
    assert_eq!(first.next, 5);
    assert_eq!(first.lost_bytes, 0);

    buffer.append(b" world").unwrap();
    let second = buffer.read_from(first.next, &mut output).unwrap();
    assert_eq!(&output[..second.len], b" world");
    assert_eq!(second.next, 11);
    assert_eq!(second.lost_bytes, 0);
}

#[test]
fn reconnect_reports_overwritten_bytes_before_returning_the_tail() {
    let mut buffer = RecoveryBuffer::new(4);
    buffer.append(b"abcdef").unwrap();
    let mut output = [0; 8];

    let read = buffer.read_from(0, &mut output).unwrap();
    assert_eq!(&output[..read.len], b"cdef");
    assert_eq!(read.next, 6);
    assert_eq!(read.lost_bytes, 2);
}

#[test]
fn reconnect_supports_partial_reads_after_buffer_wraparound() {
    let mut buffer = RecoveryBuffer::new(4);
    buffer.append(b"abc").unwrap();
    buffer.append(b"def").unwrap();
    let mut output = [0; 2];

    let first = buffer.read_from(2, &mut output).unwrap();
    assert_eq!(&output, b"cd");
    assert_eq!(first.next, 4);
    assert_eq!(first.lost_bytes, 0);

    let second = buffer.read_from(first.next, &mut output).unwrap();
    assert_eq!(&output, b"ef");
    assert_eq!(second.next, 6);
    assert_eq!(second.lost_bytes, 0);
}

#[test]
fn reconnect_rejects_a_cursor_beyond_the_latest_output() {
    let mut buffer = RecoveryBuffer::new(4);
    buffer.append(b"abc").unwrap();
    assert_eq!(buffer.read_from(4, &mut [0; 4]), Err(ReadError::FutureCursor));
}

#[test]
fn zero_capacity_reports_all_output_as_lost() {
    let mut buffer = RecoveryBuffer::new(0);
    buffer.append(b"abc").unwrap();
    let read = buffer.read_from(0, &mut [0; 4]).unwrap();
    assert_eq!(read.len, 0);
    assert_eq!(read.next, 3);
    assert_eq!(read.lost_bytes, 3);
}

#[test]
fn reconnect_retains_bootstrap_before_a_gap_and_the_recent_tail() {
    let mut buffer = RecoveryBuffer::with_prefix(4, 3);
    buffer.append(b"ab").unwrap();
    buffer.append(b"cdefghij").unwrap();
    let mut output = [0; 16];
    let prefix = buffer.read_from(0, &mut output).unwrap();
    assert_eq!(&output[..prefix.len], b"abc");
    assert_eq!(prefix.next, 3);
    let tail = buffer.read_from(prefix.next, &mut output).unwrap();
    assert_eq!(tail.lost_bytes, 3);
    assert_eq!(&output[..tail.len], b"ghij");
    assert_eq!(tail.next, 10);
}

#[test]
fn overlapping_prefix_and_tail_do_not_duplicate_bytes() {
    let mut buffer = RecoveryBuffer::with_prefix(4, 3);
    buffer.append(b"abcde").unwrap();
    let mut output = [0; 16];
    let prefix = buffer.read_from(0, &mut output).unwrap();
    assert_eq!(&output[..prefix.len], b"abc");
    let tail = buffer.read_from(prefix.next, &mut output).unwrap();
    assert_eq!(tail.lost_bytes, 0);
    assert_eq!(&output[..tail.len], b"de");
}
