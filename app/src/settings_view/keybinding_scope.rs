//! Decides whether two keymap context predicates can match the same focused view, so the
//! shortcuts page only reports conflicts between bindings that can actually collide.

use warpui::keymap::ContextPredicate;

/// Beyond this many disjunctive clauses a predicate is treated as matching anywhere.
const MAX_CLAUSES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Literal {
    Has(&'static str),
    Lacks(&'static str),
    Is(&'static str, &'static str),
    IsNot(&'static str, &'static str),
}

/// A conjunction of literals; a predicate becomes a disjunction of these.
type Clause = Vec<Literal>;

/// Whether some single view context could satisfy both predicates. Every view's context contains
/// its own name, so clauses that require different view names never meet.
pub(super) fn contexts_overlap(a: &ContextPredicate, b: &ContextPredicate) -> bool {
    let (Some(a), Some(b)) = (clauses(a, false), clauses(b, false)) else {
        return true;
    };
    a.iter()
        .any(|left| b.iter().any(|right| clauses_overlap(left, right)))
}

fn clauses(predicate: &ContextPredicate, negated: bool) -> Option<Vec<Clause>> {
    let clauses = match predicate {
        ContextPredicate::Identifier(name) => vec![vec![if negated {
            Literal::Lacks(name)
        } else {
            Literal::Has(name)
        }]],
        ContextPredicate::Equal(key, value) => vec![vec![if negated {
            Literal::IsNot(key, value)
        } else {
            Literal::Is(key, value)
        }]],
        ContextPredicate::NotEqual(key, value) => vec![vec![if negated {
            Literal::Is(key, value)
        } else {
            Literal::IsNot(key, value)
        }]],
        ContextPredicate::Not(inner) => clauses(inner, !negated)?,
        ContextPredicate::And(left, right) if !negated => {
            conjoin(clauses(left, false)?, clauses(right, false)?)?
        }
        ContextPredicate::And(left, right) => disjoin(clauses(left, true)?, clauses(right, true)?)?,
        ContextPredicate::Or(left, right) if !negated => {
            disjoin(clauses(left, false)?, clauses(right, false)?)?
        }
        ContextPredicate::Or(left, right) => conjoin(clauses(left, true)?, clauses(right, true)?)?,
        ContextPredicate::Just(value) if *value != negated => vec![Vec::new()],
        ContextPredicate::Just(_) => Vec::new(),
    };
    Some(clauses)
}

fn conjoin(left: Vec<Clause>, right: Vec<Clause>) -> Option<Vec<Clause>> {
    if left.len() * right.len() > MAX_CLAUSES {
        return None;
    }
    Some(
        left.iter()
            .flat_map(|l| {
                right
                    .iter()
                    .map(move |r| l.iter().chain(r).copied().collect())
            })
            .collect(),
    )
}

fn disjoin(mut left: Vec<Clause>, right: Vec<Clause>) -> Option<Vec<Clause>> {
    if left.len() + right.len() > MAX_CLAUSES {
        return None;
    }
    left.extend(right);
    Some(left)
}

fn clauses_overlap(left: &Clause, right: &Clause) -> bool {
    let names = |clause: &Clause| {
        clause
            .iter()
            .filter_map(|literal| match literal {
                Literal::Has(name) => Some(*name),
                Literal::Lacks(_) | Literal::Is(..) | Literal::IsNot(..) => None,
            })
            .collect::<Vec<_>>()
    };
    let (left_names, right_names) = (names(left), names(right));
    // A clause naming no identifier applies in any view.
    let same_view = left_names.is_empty()
        || right_names.is_empty()
        || left_names.iter().any(|name| right_names.contains(name));
    let combined: Vec<_> = left.iter().chain(right).collect();
    same_view
        && !combined.iter().any(|a| {
            combined.iter().any(|b| match (a, b) {
                (Literal::Has(x), Literal::Lacks(y)) => x == y,
                (Literal::Is(k1, v1), Literal::IsNot(k2, v2)) => k1 == k2 && v1 == v2,
                (Literal::Is(k1, v1), Literal::Is(k2, v2)) => k1 == k2 && v1 != v2,
                _ => false,
            })
        })
}

#[cfg(test)]
#[path = "keybinding_scope_tests.rs"]
mod tests;
