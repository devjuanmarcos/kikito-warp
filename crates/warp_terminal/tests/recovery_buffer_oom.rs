#![cfg(windows)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

#[path = "../src/local_tty/windows/recovery_buffer.rs"]
mod recovery_buffer;

thread_local! {
    static FAIL_ALLOCATION: Cell<bool> = const { Cell::new(false) };
}

struct FailingAllocator;

unsafe impl GlobalAlloc for FailingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if FAIL_ALLOCATION.try_with(Cell::get).unwrap_or(false) {
            std::ptr::null_mut()
        } else {
            unsafe { System.alloc(layout) }
        }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if FAIL_ALLOCATION.try_with(Cell::get).unwrap_or(false) {
            std::ptr::null_mut()
        } else {
            unsafe { System.realloc(ptr, layout, size) }
        }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: FailingAllocator = FailingAllocator;

#[test]
fn failed_growth_keeps_latest_bytes_and_reports_gap() {
    use recovery_buffer::{AppendError, RecoveryBuffer};

    let mut buffer = RecoveryBuffer::new(8192);
    buffer.append(b"previous").unwrap();
    let input = vec![b'x'; 4096];
    FAIL_ALLOCATION.with(|flag| flag.set(true));
    let result = buffer.append(&input);
    FAIL_ALLOCATION.with(|flag| flag.set(false));

    assert_eq!(result, Err(AppendError::AllocationFailed));
    let mut output = [0; 8192];
    let read = buffer.read_from(0, &mut output).unwrap();
    assert!(read.lost_bytes > 0);
    assert!(read.len > 0);
    assert_eq!(read.next, 4104);
    assert!(output[..read.len].iter().all(|byte| *byte == b'x'));
}
