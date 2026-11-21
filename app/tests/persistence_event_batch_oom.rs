use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

#[path = "../src/persistence/event_batch.rs"]
mod event_batch;

struct FailingAllocator;

thread_local! {
    static FAIL_BATCH_GROWTH: Cell<bool> = const { Cell::new(false) };
    static FAIL_BATCH_REALLOCATION: Cell<bool> = const { Cell::new(false) };
}

static FAILURE_INJECTED: AtomicBool = AtomicBool::new(false);
static REALLOCATION_FAILURE_INJECTED: AtomicBool = AtomicBool::new(false);

unsafe impl GlobalAlloc for FailingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let fail = FAIL_BATCH_GROWTH.with(|flag| {
            if flag.get() && layout.size() == std::mem::size_of::<u64>() * 16 {
                flag.set(false);
                FAILURE_INJECTED.store(true, Ordering::SeqCst);
                true
            } else {
                false
            }
        });
        if fail { std::ptr::null_mut() } else { unsafe { System.alloc(layout) } }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let fail = FAIL_BATCH_REALLOCATION.with(|flag| {
            if flag.get() && size == std::mem::size_of::<u64>() * 32 {
                flag.set(false);
                REALLOCATION_FAILURE_INJECTED.store(true, Ordering::SeqCst);
                true
            } else {
                false
            }
        });
        if fail { std::ptr::null_mut() } else { unsafe { System.realloc(ptr, layout, size) } }
    }
}

#[global_allocator]
static ALLOCATOR: FailingAllocator = FailingAllocator;

#[test]
fn allocation_failure_preserves_unread_events_for_next_batch() {
    let (sender, receiver) = std::sync::mpsc::sync_channel(16);
    for value in 0..12_u64 {
        sender.send(value).expect("event should be queued");
    }
    let first = receiver.recv().expect("first event should exist");
    FAIL_BATCH_GROWTH.with(|flag| flag.set(true));
    let first_batch = event_batch::collect_events(first, &receiver, 16);
    assert!(FAILURE_INJECTED.load(Ordering::SeqCst));
    assert_eq!(first_batch.as_slice(), &(0..8).collect::<Vec<_>>());

    let next = receiver.recv().expect("remaining event should stay queued");
    let second_batch = event_batch::collect_events(next, &receiver, 16);
    assert_eq!(second_batch.as_slice(), &(8..12).collect::<Vec<_>>());
}

#[test]
fn reallocation_failure_preserves_unread_events_for_next_batch() {
    let (sender, receiver) = std::sync::mpsc::sync_channel(32);
    for value in 0..25_u64 {
        sender.send(value).expect("event should be queued");
    }
    let first = receiver.recv().expect("first event should exist");
    FAIL_BATCH_REALLOCATION.with(|flag| flag.set(true));
    let first_batch = event_batch::collect_events(first, &receiver, 32);
    assert!(REALLOCATION_FAILURE_INJECTED.load(Ordering::SeqCst));
    assert_eq!(first_batch.as_slice(), &(0..16).collect::<Vec<_>>());

    let next = receiver.recv().expect("remaining event should stay queued");
    let second_batch = event_batch::collect_events(next, &receiver, 32);
    assert_eq!(second_batch.as_slice(), &(16..25).collect::<Vec<_>>());
}
