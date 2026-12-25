use super::*;

#[test]
fn work_waits_for_a_place() {
    let folder = tempfile::tempdir().unwrap();
    let take = |patience| wait(folder.path(), || 2, Duration::from_millis(patience));
    let first = take(0).unwrap();
    let second = take(0).unwrap();
    assert!(take(60).is_none());
    thread::scope(|scope| {
        let waiting = scope.spawn(|| take(5000));
        thread::sleep(Duration::from_millis(50));
        drop(first);
        assert!(waiting.join().unwrap().is_some());
    });
    drop(second);
}
