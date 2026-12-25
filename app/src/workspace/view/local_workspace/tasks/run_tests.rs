use kikito_environments::TaskTool;

use super::*;

const SECOND: Duration = Duration::from_secs(1);

fn observed(progress: CommandProgress) -> Observed {
    Observed {
        progress,
        interrupted: false,
        is_free: true,
        running_for: SECOND,
        stopping_for: Duration::ZERO,
    }
}

fn finished(code: i32) -> CommandProgress {
    CommandProgress::Finished { code, error: None }
}

#[test]
fn a_run_goes_from_starting_to_its_result() {
    let step = |phase: &Phase, progress| next_step(phase, 0, observed(progress));
    assert_eq!(step(&Phase::Starting, CommandProgress::NotYet), Step::Keep);
    assert_eq!(
        step(&Phase::Starting, CommandProgress::Running),
        Step::Become(Phase::Running)
    );
    assert_eq!(
        step(&Phase::Running, finished(0)),
        Step::Become(Phase::Passed { took: SECOND })
    );
    assert_eq!(
        step(&Phase::Running, finished(1)),
        Step::Become(Phase::Failed {
            took: SECOND,
            error: None
        })
    );
    assert_eq!(
        step(&Phase::Running, finished(130)),
        Step::Become(Phase::Interrupted)
    );
}

#[test]
fn repeating_waits_for_the_previous_run_to_end() {
    let again = Phase::Stopping { again: true };
    let running = |interruptions, stopping_for| {
        let observed = Observed {
            is_free: false,
            stopping_for,
            ..observed(CommandProgress::Running)
        };
        next_step(&again, interruptions, observed)
    };
    assert_eq!(running(0, Duration::ZERO), Step::Interrupt);
    assert_eq!(running(1, GRACE / 2), Step::Keep);
    assert_eq!(running(1, GRACE), Step::Interrupt);
    assert_eq!(running(3, GRACE * 3), Step::CloseTerminal);

    let ended = |is_free, stopping_for| {
        let observed = Observed {
            is_free,
            stopping_for,
            ..observed(finished(130))
        };
        next_step(&again, 1, observed)
    };
    assert_eq!(ended(true, SECOND), Step::RunAgain);
    assert_eq!(ended(false, SECOND), Step::Keep);
    assert_eq!(ended(false, PROMPT_TIMEOUT * 2), Step::CloseTerminal);
}

#[test]
fn a_stopped_task_does_not_run_again() {
    let stop = Phase::Stopping { again: false };
    assert_eq!(
        next_step(&stop, 1, observed(finished(1))),
        Step::Become(Phase::Interrupted)
    );
    assert_eq!(
        next_step(&stop, 0, observed(CommandProgress::NotYet)),
        Step::CloseTerminal
    );
}

fn repeating_task() -> Repeat {
    let file = TaskFile {
        tool: TaskTool::Node,
        path: "web/package.json".to_owned(),
        folder: PathBuf::from("/projeto/web"),
        tasks: Vec::new(),
        fingerprint: String::new(),
        problem: None,
    };
    let task = TaskId {
        file: file.path.clone(),
        command: "npm run test".to_owned(),
    };
    Repeat::new(PathBuf::from("/projeto"), task, file)
}

#[test]
fn only_files_of_its_folder_repeat_a_task() {
    let mut repeat = repeating_task();
    assert!(repeat.wants(&[PathBuf::from("/projeto/web/src/a.ts")]));
    assert!(!repeat.wants(&[PathBuf::from("/projeto/api/a.go")]));
    repeat.paused = Some(String::new());
    assert!(!repeat.wants(&[PathBuf::from("/projeto/web/src/a.ts")]));
}

#[test]
fn a_task_that_triggers_itself_is_paused() {
    let mut repeat = repeating_task();
    let start = Instant::now();
    for second in 0..MOST_REPEATS as u32 {
        assert!(repeat.allow(start + SECOND * second));
    }
    assert!(!repeat.allow(start + SECOND * 20));
    assert!(repeat.paused.is_some());

    let mut calm = repeating_task();
    for turn in 0..40 {
        assert!(calm.allow(start + SECOND * 10 * turn));
    }
}
