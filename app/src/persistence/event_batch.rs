use std::sync::mpsc::Receiver;

use smallvec::SmallVec;

pub(super) fn collect_events<T>(first: T, receiver: &Receiver<T>, limit: usize) -> SmallVec<[T; 8]> {
    let mut events = SmallVec::new();
    events.push(first);
    while events.len() < limit {
        if events.try_reserve(1).is_err() {
            break;
        }
        match receiver.try_recv() {
            Ok(event) => events.push(event),
            Err(_) => break,
        }
    }
    events
}
