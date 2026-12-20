use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

#[test]
fn concurrent_lookups_for_the_same_key_share_one_load() {
    let cache = SharedLookupCache::<&str, usize>::new(Duration::from_secs(60));
    let loads = Arc::new(AtomicUsize::new(0));
    let load = || {
        let loads = loads.clone();
        async move { Some(loads.fetch_add(1, Ordering::SeqCst)) }.boxed()
    };

    let first = cache.get_or_load("key", load);
    let second = cache.get_or_load("key", load);
    let other = cache.get_or_load("other", load);

    assert_eq!(*futures::executor::block_on(first).unwrap(), 0);
    assert_eq!(*futures::executor::block_on(second).unwrap(), 0);
    assert_eq!(*futures::executor::block_on(other).unwrap(), 1);
    assert_eq!(loads.load(Ordering::SeqCst), 2);
}

#[test]
fn failed_lookups_are_retried() {
    let cache = SharedLookupCache::<&str, usize>::new(Duration::from_secs(60));

    let failed = cache.get_or_load("key", || async { None }.boxed());
    assert!(futures::executor::block_on(failed).is_none());

    let retried = cache.get_or_load("key", || async { Some(7) }.boxed());
    assert_eq!(*futures::executor::block_on(retried).unwrap(), 7);
}

#[test]
fn expired_lookups_are_reloaded() {
    let cache = SharedLookupCache::<&str, usize>::new(Duration::ZERO);

    let first = cache.get_or_load("key", || async { Some(1) }.boxed());
    assert_eq!(*futures::executor::block_on(first).unwrap(), 1);

    let second = cache.get_or_load("key", || async { Some(2) }.boxed());
    assert_eq!(*futures::executor::block_on(second).unwrap(), 2);
}
