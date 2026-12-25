//! Decides when an agent deserves to interrupt the person.

use std::time::Duration;

/// How long a request must stay open: some are approved by a rule right after they appear.
const REQUEST_SETTLE: Duration = Duration::from_secs(1);
/// How long an agent must stay stopped: it often goes on by itself with a queued message or with
/// the result of a background task.
const STOP_SETTLE: Duration = Duration::from_secs(3);
/// How long the same news from the same agent counts as a repetition.
const REPEAT_WINDOW: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Activity {
    Working,
    NeedsPermission,
    NeedsAnswer,
    Finished,
    Failed,
    /// Stopped by the person, who therefore already knows.
    Interrupted,
}

impl Activity {
    pub(super) fn is_request(self) -> bool {
        match self {
            Self::NeedsPermission | Self::NeedsAnswer => true,
            Self::Working | Self::Finished | Self::Failed | Self::Interrupted => false,
        }
    }
}

/// The last notice shown for an agent.
#[derive(Clone, Debug)]
pub(super) struct Announced {
    pub activity: Activity,
    pub prompt: Option<String>,
    pub age: Duration,
}

#[derive(Clone, Debug)]
pub(super) struct Moment<'a> {
    pub activity: Activity,
    /// What the person asked for in this turn.
    pub prompt: Option<&'a str>,
    /// How long the agent has been in this activity.
    pub held: Duration,
    /// Whether the session still reports work in progress after announcing its end.
    pub still_busy: bool,
    /// Whether the person has this terminal in front of them.
    pub watched: bool,
    pub announced: Option<Announced>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Decision {
    /// Nothing to tell, and an earlier notice no longer holds.
    Withdraw,
    /// Too early to know. Decide again after this time.
    Wait(Duration),
    /// Keep in the list as already seen.
    Record,
    /// Update the notice of this agent without interrupting again.
    Merge,
    Announce,
}

pub(super) fn decide(moment: &Moment) -> Decision {
    let settle = match moment.activity {
        Activity::Working | Activity::Interrupted => return Decision::Withdraw,
        Activity::NeedsPermission | Activity::NeedsAnswer => REQUEST_SETTLE,
        Activity::Finished | Activity::Failed => STOP_SETTLE,
    };
    if moment.held < settle {
        return Decision::Wait(settle - moment.held);
    }
    if moment.activity == Activity::Finished && moment.still_busy {
        return Decision::Wait(STOP_SETTLE);
    }
    if moment.watched {
        return Decision::Record;
    }
    let repeated = moment.announced.as_ref().is_some_and(|announced| {
        announced.activity == moment.activity
            && announced.prompt.as_deref() == moment.prompt
            && announced.age < REPEAT_WINDOW
    });
    if repeated {
        Decision::Merge
    } else {
        Decision::Announce
    }
}

/// Whether the last notice still counts for joining repetitions once the agent works again. A
/// request only ends when someone answers it, so the next one is news.
pub(super) fn outlives_work(announced: Activity, watched: bool) -> bool {
    !watched && !announced.is_request()
}

#[cfg(test)]
#[path = "attention_tests.rs"]
mod tests;
