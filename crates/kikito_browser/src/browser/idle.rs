//! Page connections kept between calls, so that a call does not have to look for its page and
//! connect to it again.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::{PageTarget, Session, Socket};

const MAX_IDLE: usize = 32;

struct Idle {
    target: PageTarget,
    socket: Socket,
    next_id: u64,
}

/// The least recently used first.
static IDLE: Mutex<VecDeque<Idle>> = Mutex::new(VecDeque::new());

fn lock() -> MutexGuard<'static, VecDeque<Idle>> {
    IDLE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn keep(target: PageTarget, socket: Socket, next_id: u64) {
    let mut idle = lock();
    // Two calls may have used the page at once, and one connection is enough.
    idle.retain(|idle| idle.target.id != target.id);
    idle.push_back(Idle {
        target,
        socket,
        next_id,
    });
    if idle.len() > MAX_IDLE {
        idle.pop_front();
    }
}

/// The connection to `target` left by an earlier call, if it still works.
pub(super) fn take(target: &str) -> Option<Session> {
    let idle = {
        let mut idle = lock();
        let place = idle.iter().position(|idle| idle.target.id == target)?;
        idle.remove(place)?
    };
    let mut session = Session::over(idle.target, idle.socket, idle.next_id);
    // What arrived meanwhile is old, except that the page crashed or closed.
    while session.receive(Duration::ZERO).ok()?.is_some() {}
    if session.crashed {
        return None;
    }
    session.kept = true;
    Some(session)
}

pub(super) fn forget(target: &str) {
    lock().retain(|idle| idle.target.id != target);
}

pub(super) fn forget_all() {
    lock().clear();
}
