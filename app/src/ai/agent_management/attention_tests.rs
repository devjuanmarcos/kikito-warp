use super::*;

const LONG: Duration = Duration::from_secs(10);

const NEWS: [Activity; 4] = [
    Activity::NeedsPermission,
    Activity::NeedsAnswer,
    Activity::Finished,
    Activity::Failed,
];

fn moment(activity: Activity) -> Moment<'static> {
    Moment {
        activity,
        prompt: Some("Corrija o teste"),
        held: LONG,
        still_busy: false,
        watched: false,
        announced: None,
    }
}

fn announced(activity: Activity, age: Duration) -> Option<Announced> {
    Some(Announced {
        activity,
        prompt: Some("Corrija o teste".to_owned()),
        age,
    })
}

#[test]
fn announces_when_the_agent_needs_the_person() {
    for activity in NEWS {
        assert_eq!(
            decide(&moment(activity)),
            Decision::Announce,
            "{activity:?}"
        );
    }
}

#[test]
fn work_and_interruptions_tell_nothing() {
    for activity in [Activity::Working, Activity::Interrupted] {
        assert_eq!(
            decide(&moment(activity)),
            Decision::Withdraw,
            "{activity:?}"
        );
    }
}

#[test]
fn a_pause_is_not_the_end() {
    let pause = Moment {
        held: Duration::from_secs(1),
        ..moment(Activity::Finished)
    };
    assert_eq!(decide(&pause), Decision::Wait(Duration::from_secs(2)));
}

#[test]
fn a_request_settles_sooner_than_an_end() {
    let held = Duration::from_millis(1500);
    let request = Moment {
        held,
        ..moment(Activity::NeedsPermission)
    };
    let end = Moment {
        held,
        ..moment(Activity::Finished)
    };
    assert_eq!(decide(&request), Decision::Announce);
    assert!(matches!(decide(&end), Decision::Wait(_)));
}

#[test]
fn an_end_with_work_in_progress_keeps_waiting() {
    let busy = Moment {
        still_busy: true,
        ..moment(Activity::Finished)
    };
    assert!(matches!(decide(&busy), Decision::Wait(_)));
}

#[test]
fn a_request_does_not_depend_on_the_session_being_idle() {
    let busy = Moment {
        still_busy: true,
        ..moment(Activity::NeedsPermission)
    };
    assert_eq!(decide(&busy), Decision::Announce);
}

#[test]
fn a_watched_terminal_is_only_recorded() {
    for activity in NEWS {
        let watched = Moment {
            watched: true,
            ..moment(activity)
        };
        assert_eq!(decide(&watched), Decision::Record, "{activity:?}");
    }
}

#[test]
fn repetitions_are_joined() {
    for activity in NEWS {
        let repeated = Moment {
            announced: announced(activity, LONG),
            ..moment(activity)
        };
        assert_eq!(decide(&repeated), Decision::Merge, "{activity:?}");
    }
}

#[test]
fn other_news_an_old_notice_or_another_prompt_announce_again() {
    let another_kind = Moment {
        announced: announced(Activity::Finished, LONG),
        ..moment(Activity::NeedsPermission)
    };
    let old = Moment {
        announced: announced(Activity::Finished, REPEAT_WINDOW),
        ..moment(Activity::Finished)
    };
    let another_prompt = Moment {
        prompt: Some("Agora publique"),
        announced: announced(Activity::Finished, LONG),
        ..moment(Activity::Finished)
    };
    for moment in [another_kind, old, another_prompt] {
        assert_eq!(decide(&moment), Decision::Announce);
    }
}

#[test]
fn an_answered_request_does_not_join_the_next_one() {
    assert!(!outlives_work(Activity::NeedsPermission, false));
    assert!(!outlives_work(Activity::NeedsAnswer, false));
    assert!(outlives_work(Activity::Finished, false));
    assert!(!outlives_work(Activity::Finished, true));
}
