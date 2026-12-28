use super::*;
use crate::containers::ContainerState;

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
fn reads_only_the_rows_not_read_yet() {
    let rows = Rows {
        oldest: 10,
        screen: 40,
        end: 60,
    };
    assert_eq!(first_unread(None, false, rows, 100), 10);
    assert_eq!(first_unread(Some(55), false, rows, 100), 55);
    assert_eq!(first_unread(Some(60), false, rows, 100), 60);
    // Rows that left the scrollback before they were read are gone.
    assert_eq!(first_unread(Some(3), false, rows, 100), 10);
    assert_eq!(first_unread(None, false, rows, 5), 55);
    // After a cleared screen, and at the end of a command that leaves fewer rows.
    assert_eq!(first_unread(Some(70), false, rows, 100), 40);
    assert_eq!(first_unread(Some(70), true, rows, 100), 60);
}

fn container(name: &str, folder: &Path, compose_service: &str) -> ContainerSummary {
    ContainerSummary {
        id: name.to_owned(),
        name: name.to_owned(),
        image: "postgres:16".to_owned(),
        state: ContainerState::Running,
        status: "Up 1 minute".to_owned(),
        ports: Vec::new(),
        compose_project: None,
        compose_working_dir: Some(folder.display().to_string()),
        compose_service: Some(compose_service.to_owned()),
        kikito_project: None,
    }
}

#[test]
fn finds_the_containers_a_service_started() {
    let folder = std::env::temp_dir();
    let elsewhere = folder.join("pasta-que-nao-existe");
    let containers = [
        container("loja-db-1", &folder, "db"),
        container("loja-cache-1", &folder, "cache"),
        container("outra-db-1", &elsewhere, "db"),
    ];
    let found = |command: &str| {
        let service = Service {
            command: command.to_owned(),
            ..service(ServiceKind::Container, Ready::Port)
        };
        containers_of(&service, &folder, command, &containers)
            .into_iter()
            .map(|(container, label)| (container.name.clone(), label))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        found("docker compose up -d db"),
        [("loja-db-1".to_owned(), None)]
    );
    assert_eq!(
        found("docker compose up -d"),
        [
            ("loja-db-1".to_owned(), Some("db".to_owned())),
            ("loja-cache-1".to_owned(), Some("cache".to_owned())),
        ]
    );
    assert_eq!(
        found("docker start outra-db-1"),
        [("outra-db-1".to_owned(), None)]
    );
    assert!(found("docker run -d postgres").is_empty());
}

#[test]
fn waits_for_everything_it_starts_after() {
    let api = service(ServiceKind::Command, Ready::Port);
    assert!(!can_start(&api, |_| None));
    assert!(!can_start(&api, |_| Some(Phase::Starting)));
    assert!(can_start(&api, |_| Some(Phase::Ready)));
    assert!(can_start(&api, |_| Some(external())));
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
fn a_service_that_was_only_slow_still_gets_ready() {
    let folder = Path::new("pasta-que-nao-existe");
    let step = |service: &Service, phase: &Phase, timed_out, waited, progress| {
        next_step(
            service,
            phase,
            timed_out,
            Duration::from_secs(waited),
            progress,
            folder,
        )
    };
    let failed = Phase::Failed {
        message: "Não ficou pronto em 60 s.".to_owned(),
        install: None,
    };
    let preparation = service(ServiceKind::Preparation, Ready::Finished);
    assert_eq!(
        step(
            &preparation,
            &Phase::Starting,
            false,
            61,
            CommandProgress::Running
        ),
        Step::TimeOut
    );
    assert_eq!(
        step(&preparation, &failed, true, 90, finished(0)),
        Step::Become(Phase::Ready)
    );
    assert_eq!(
        step(&preparation, &failed, false, 90, finished(0)),
        Step::Keep
    );
    let container = service(ServiceKind::Container, Ready::Healthy);
    assert_eq!(
        step(&container, &failed, true, 90, finished(0)),
        Step::Probe
    );
    assert_eq!(
        step(&container, &failed, false, 90, finished(0)),
        Step::Keep
    );
}

fn run_with(restarts: u32) -> ServiceRun {
    let mut service = service(ServiceKind::Command, Ready::Port);
    service.restarts = restarts;
    ServiceRun {
        id: 1,
        place: 1_u64.into(),
        service,
        phase: Phase::Starting,
        ports: Ports::new(),
        started: Instant::now(),
        timed_out: false,
        probing: false,
        install_first: None,
        terminal: None,
        ready_since: None,
        restarts: Restarts::default(),
        previous_block: None,
        read_until: None,
    }
}

fn failure(install: Option<&str>) -> Phase {
    Phase::Failed {
        message: "Parou com o código 1.".to_owned(),
        install: install.map(str::to_owned),
    }
}

#[test]
fn restarts_a_few_times_with_growing_waits() {
    let short = Some(Duration::from_secs(5));
    let mut restarts = Restarts::default();
    let waits: Vec<_> = [short, None, short, short]
        .into_iter()
        .map(|up_for| restarts.after_fall(3, up_for).map(|wait| wait.as_secs()))
        .collect();
    assert_eq!(waits, [Some(2), Some(4), Some(8), None]);
    assert_eq!(restarts.falls, 3);

    assert!(restarts.after_fall(3, Some(STABLE_AFTER)).is_some());
    assert_eq!(restarts.used, 1);
    restarts.used = 9;
    assert_eq!(restarts.after_fall(10, short), Some(LONGEST_RESTART_DELAY));
}

#[test]
fn only_an_unexpected_fall_restarts() {
    let mut run = run_with(3);
    run.fall(failure(None), false);
    assert_eq!(run.phase, failure(None), "nunca ficou pronto");

    run.get_ready();
    run.fall(failure(None), true);
    assert!(matches!(&run.phase, Phase::Failed { message, .. } if message == INTERRUPTED));

    run.get_ready();
    run.fall(failure(Some("npm install")), false);
    assert_eq!(run.phase, failure(Some("npm install")));

    run.get_ready();
    run.fall(failure(None), false);
    assert!(matches!(run.phase, Phase::Restarting { attempt: 1, .. }));

    let mut off = run_with(0);
    off.get_ready();
    off.fall(failure(None), false);
    assert_eq!(off.phase, failure(None));
    assert_eq!(off.restarts.falls, 1);
}

#[test]
fn goes_back_to_the_folder_of_the_service() {
    let folder = tempfile::tempdir().unwrap();
    let inside = folder.path().join("api");
    std::fs::create_dir(&inside).unwrap();
    let commands = |current: Option<&Path>| {
        let current = current.map(|current| current.to_string_lossy().into_owned());
        commands_in(folder.path(), current.as_deref(), "npm run dev".to_owned())
    };
    assert_eq!(commands(None), ["npm run dev"]);
    assert_eq!(commands(Some(folder.path())), ["npm run dev"]);
    let moved = commands(Some(&inside));
    assert_eq!(moved.len(), 2);
    assert!(moved[0].starts_with("cd '"));
}

#[test]
fn an_environment_uses_only_the_same_definition() {
    let api = service(ServiceKind::Command, Ready::Port);
    let place = Place::from(1_u64);
    let active = ActiveEnvironment {
        place,
        folder: PathBuf::new(),
        environment: Environment {
            services: vec![api.clone()],
            ..Environment::default()
        },
    };
    let mut other_port = api.clone();
    other_port.port = Some(4000);
    assert!(active.uses(place, &other_port));
    let mut other_command = api.clone();
    other_command.command = "npm start".to_owned();
    assert!(!active.uses(place, &other_command));
    assert!(!active.uses(2_u64.into(), &api));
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
        overall(&[ready.clone(), Some(external())]),
        Overall::Running { total: 2 }
    );
    assert_eq!(
        overall(&[ready.clone(), Some(Phase::DockerClosed)]),
        Overall::Attention
    );
}

#[test]
fn a_service_the_user_stopped_is_left_out_of_the_summary() {
    let ready = Some(Phase::Ready);
    let stopped = Some(Phase::Stopped);
    assert_eq!(
        overall(&[ready, stopped.clone()]),
        Overall::Running { total: 1 }
    );
    assert_eq!(overall(&[stopped]), Overall::Running { total: 0 });
}

fn external() -> Phase {
    Phase::External {
        program: "node.exe".to_owned(),
        pid: 1,
    }
}

#[test]
fn only_what_the_kikito_runs_can_be_stopped() {
    assert!(Phase::Ready.can_stop());
    assert!(Phase::Starting.can_stop());
    assert!(!external().can_stop());
    assert!(!Phase::Stopped.can_stop());
    assert!(!Phase::Waiting.can_stop());
}

#[test]
fn a_project_shows_its_most_urgent_environment() {
    let running = Overall::Running { total: 2 };
    let starting = Overall::Starting { ready: 0, total: 1 };
    assert_eq!(Overall::most_urgent([].into_iter()), None);
    assert_eq!(
        Overall::most_urgent([running, starting].into_iter()),
        Some(starting)
    );
    assert_eq!(
        Overall::most_urgent([starting, Overall::Attention, running].into_iter()),
        Some(Overall::Attention)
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

fn existing_container() -> Service {
    Service {
        command: "docker start loja-mysql".to_owned(),
        ..service(ServiceKind::Command, Ready::Port)
    }
}

#[test]
fn starting_an_existing_container_may_end_the_command() {
    let folder = Path::new("pasta-que-nao-existe");
    assert_eq!(
        next_step(
            &existing_container(),
            &Phase::Starting,
            false,
            Duration::from_secs(1),
            finished(0),
            folder,
        ),
        Step::Probe
    );
    assert!(matches!(
        phase_after(&existing_container(), finished(1), folder),
        Some(Phase::Failed { .. })
    ));
}

#[test]
fn follows_the_container_stopped_and_started_elsewhere() {
    let mysql = existing_container();
    let running = HashSet::from(["loja-mysql".to_owned()]);
    let stopped = Phase::ContainerStopped {
        container: "loja-mysql".to_owned(),
    };
    assert_eq!(phase_from_containers(&mysql, &Phase::Ready, &running), None);
    assert_eq!(
        phase_from_containers(&mysql, &Phase::Ready, &HashSet::new()),
        Some(stopped.clone())
    );
    assert_eq!(
        phase_from_containers(&mysql, &stopped, &running),
        Some(Phase::Ready)
    );
    assert_eq!(
        phase_from_containers(&mysql, &Phase::Starting, &HashSet::new()),
        None
    );
    let api = service(ServiceKind::Command, Ready::Port);
    assert_eq!(
        phase_from_containers(&api, &Phase::Ready, &HashSet::new()),
        None
    );
}

/// Needs Docker and an existing container: `KIKITO_LAB_CONTAINER=name:port`.
#[test]
#[ignore = "uses a real container"]
fn a_running_container_does_not_block_its_own_service() {
    let lab = std::env::var("KIKITO_LAB_CONTAINER").unwrap();
    let (name, port) = lab.split_once(':').unwrap();
    let port: u16 = port.parse().unwrap();
    let check = |command: String| {
        let service = Service {
            command,
            port: Some(port),
            ..service(ServiceKind::Command, Ready::Port)
        };
        let ports = Ports::from([(service.name.clone(), port)]);
        warpui::r#async::block_on(preflight(
            service,
            std::env::temp_dir(),
            ports,
            Vec::new(),
            Duration::ZERO,
        ))
    };
    assert_eq!(check(format!("docker start {name}")), Preflight::Go);
    assert!(matches!(
        check("docker start outro".to_owned()),
        Preflight::Stop(Phase::Busy { .. })
    ));
}

#[test]
fn only_the_end_of_the_output_is_kept() {
    assert_eq!(last_lines("um\ndois  \ntrês\n\n", 2), "dois\ntrês");
    assert_eq!(last_lines("um", 5), "um");
    assert_eq!(last_lines("", 5), "");
}
