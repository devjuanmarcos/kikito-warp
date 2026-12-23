use super::*;

fn service(kind: ServiceKind, ready: Ready) -> Service {
    Service {
        name: "API".to_owned(),
        kind,
        command: "npm run dev".to_owned(),
        ready,
        after: vec!["Banco".to_owned()],
        ..Service::default()
    }
}

fn finished(code: i32) -> CommandProgress {
    CommandProgress::Finished { code, error: None }
}

#[test]
fn waits_for_everything_it_starts_after() {
    let api = service(ServiceKind::Command, Ready::Port);
    assert!(!can_start(&api, |_| None));
    assert!(!can_start(&api, |_| Some(Phase::Starting)));
    assert!(can_start(&api, |_| Some(Phase::Ready)));
    assert!(can_start(&api, |_| Some(Phase::External)));
}

#[test]
fn a_command_that_ends_failed_but_a_preparation_is_done() {
    let folder = Path::new("pasta-que-nao-existe");
    let command = service(ServiceKind::Command, Ready::Port);
    assert!(matches!(
        phase_after(&command, finished(0), folder),
        Some(Phase::Failed { .. })
    ));
    assert_eq!(
        phase_after(&command, CommandProgress::Running, folder),
        None
    );
    let preparation = service(ServiceKind::Preparation, Ready::Finished);
    assert_eq!(
        phase_after(&preparation, finished(0), folder),
        Some(Phase::Ready)
    );
    assert_eq!(
        phase_after(&preparation, finished(2), folder),
        Some(Phase::Failed {
            message: "Parou com o código 2.".to_owned(),
            install: None
        })
    );
    let container = service(ServiceKind::Container, Ready::Healthy);
    assert_eq!(phase_after(&container, finished(0), folder), None);
    let script = service(ServiceKind::Command, Ready::Opened);
    assert_eq!(
        phase_after(&script, CommandProgress::Running, folder),
        Some(Phase::Ready)
    );
}

#[test]
fn summarizes_the_environment() {
    let ready = Some(Phase::Ready);
    let waiting = Some(Phase::Waiting);
    assert_eq!(
        overall(&[ready.clone(), waiting]),
        Overall::Starting { ready: 1, total: 2 }
    );
    assert_eq!(
        overall(&[ready.clone(), Some(Phase::External)]),
        Overall::Running { total: 2 }
    );
    assert_eq!(
        overall(&[ready, Some(Phase::DockerClosed)]),
        Overall::Attention
    );
}

#[test]
fn picks_the_line_that_explains_the_failure() {
    let output =
        "> nest start\n\nError: Cannot find module '@nestjs/core'\n    at x.js:1\nNode v24\n";
    assert_eq!(
        error_line(output).as_deref(),
        Some("Error: Cannot find module '@nestjs/core'")
    );
    assert_eq!(error_line("a\nfim\n\n").as_deref(), Some("fim"));
    assert_eq!(error_line(" \n"), None);
    let docker =
        "unknown shorthand flag: 'd' in -d\n\nUsage:  docker [OPTIONS]\n\nRun 'docker --help'\n";
    assert_eq!(
        error_line(docker).as_deref(),
        Some("unknown shorthand flag: 'd' in -d")
    );
}
