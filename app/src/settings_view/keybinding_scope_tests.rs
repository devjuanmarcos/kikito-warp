use warpui::keymap::ContextPredicate::{self, And, Equal, Identifier, Just, Not, NotEqual, Or};

use super::contexts_overlap;

fn and(a: ContextPredicate, b: ContextPredicate) -> ContextPredicate {
    And(Box::new(a), Box::new(b))
}

fn or(a: ContextPredicate, b: ContextPredicate) -> ContextPredicate {
    Or(Box::new(a), Box::new(b))
}

fn not(a: ContextPredicate) -> ContextPredicate {
    Not(Box::new(a))
}

#[test]
fn different_views_do_not_overlap() {
    assert!(!contexts_overlap(
        &Identifier("Workspace"),
        &and(Identifier("Terminal"), Identifier("BlockSelected")),
    ));
}

#[test]
fn same_view_overlaps_unless_mutually_exclusive() {
    let terminal = Identifier("Terminal");
    assert!(contexts_overlap(
        &terminal,
        &and(Identifier("Terminal"), Identifier("AltScreen"))
    ));
    assert!(!contexts_overlap(
        &and(Identifier("Terminal"), Identifier("AltScreen")),
        &and(Identifier("Terminal"), not(Identifier("AltScreen"))),
    ));
    assert!(!contexts_overlap(
        &and(Identifier("Editor"), Equal("mode", "vim")),
        &and(Identifier("Editor"), Equal("mode", "emacs")),
    ));
    assert!(!contexts_overlap(
        &and(Identifier("Editor"), Equal("mode", "vim")),
        &and(Identifier("Editor"), NotEqual("mode", "vim")),
    ));
}

#[test]
fn disjunctions_and_negations_are_expanded() {
    let either = or(Identifier("Workspace"), Identifier("Terminal"));
    assert!(contexts_overlap(&either, &Identifier("Terminal")));
    assert!(!contexts_overlap(&either, &Identifier("Browser")));
    // !(Terminal && !AltScreen) == !Terminal || AltScreen
    let negated = not(and(Identifier("Terminal"), not(Identifier("AltScreen"))));
    assert!(contexts_overlap(
        &negated,
        &and(Identifier("Terminal"), Identifier("AltScreen"))
    ));
}

#[test]
fn unconditional_predicates() {
    assert!(contexts_overlap(&Just(true), &Identifier("Terminal")));
    assert!(!contexts_overlap(&Just(false), &Identifier("Terminal")));
    assert!(contexts_overlap(
        &not(Identifier("Terminal")),
        &Identifier("Workspace")
    ));
}
