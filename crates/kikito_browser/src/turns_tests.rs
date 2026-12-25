use super::*;

fn on(pages: &[&str]) -> Needs {
    Needs {
        pages: pages.iter().map(|page| (*page).to_owned()).collect(),
        ..Needs::default()
    }
}

fn follows() -> Needs {
    Needs {
        follows: true,
        ..Needs::default()
    }
}

fn opens() -> Needs {
    Needs {
        opens: true,
        ..Needs::default()
    }
}

fn is_blocked(turn: &Turn<'_>) -> bool {
    turn.is_blocked(&turn.queue.lock())
}

#[test]
fn pages_are_independent_and_each_keeps_its_order() {
    let queue = Queue::default();
    let first = queue.enter(on(&["a"]), None);
    let second = queue.enter(on(&["a"]), None);
    let other = queue.enter(on(&["b"]), None);
    let both = queue.enter(on(&["a", "b"]), None);
    assert!(!is_blocked(&first));
    assert!(is_blocked(&second));
    assert!(!is_blocked(&other));
    assert!(is_blocked(&both));
    drop(first);
    assert!(!is_blocked(&second));
    drop(second);
    assert!(is_blocked(&both));
    drop(other);
    assert!(!is_blocked(&both));
}

#[test]
fn the_current_page_and_its_id_are_the_same_page() {
    let queue = Queue::default();
    let current = Some("a".to_owned());
    let unnamed = queue.enter(follows(), current.clone());
    assert_eq!(unnamed.page().as_deref(), Some("a"));
    assert!(is_blocked(&queue.enter(on(&["a"]), current.clone())));
    assert!(!is_blocked(&queue.enter(on(&["b"]), current.clone())));
    drop(unnamed);
    let named = queue.enter(on(&["a"]), current.clone());
    assert_eq!(named.page(), None);
    assert!(is_blocked(&queue.enter(follows(), current)));
}

#[test]
fn opening_holds_only_the_calls_that_go_by_the_current_page() {
    let queue = Queue::default();
    let current = Some("a".to_owned());
    let opening = queue.enter(opens(), current.clone());
    assert!(!is_blocked(&queue.enter(opens(), current.clone())));
    assert!(!is_blocked(&queue.enter(on(&["a"]), current.clone())));
    let next = queue.enter(follows(), current);
    assert!(is_blocked(&next));
    assert_eq!(next.page(), None);
    drop(opening);
    assert!(!is_blocked(&next));
}

#[test]
fn tools_outside_the_browser_run_beside_it_one_at_a_time() {
    let queue = Queue::default();
    let other = Needs {
        other_tools: true,
        ..Needs::default()
    };
    let _first = queue.enter(other.clone(), None);
    assert!(is_blocked(&queue.enter(other, None)));
    assert!(!is_blocked(&queue.enter(on(&["a"]), None)));
}

#[test]
fn closing_everything_waits_and_is_waited_for() {
    let queue = Queue::default();
    let page = queue.enter(on(&["a"]), None);
    let closing = queue.enter(Needs::everything(), None);
    let after = queue.enter(on(&["b"]), None);
    assert!(is_blocked(&closing) && is_blocked(&after));
    drop(page);
    assert!(!is_blocked(&closing) && is_blocked(&after));
}
