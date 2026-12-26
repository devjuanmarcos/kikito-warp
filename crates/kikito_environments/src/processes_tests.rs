use super::*;

const KIKITO: u32 = 10;
const SHELL: u32 = 20;
const RUNNER: u32 = 30;
const SERVER: u32 = 40;
const EDITOR: u32 = 50;

/// A Kikito with a shell that runs `dotnet run` and also opened an editor.
fn processes(kikito_is_open: bool) -> Processes {
    let mut all = vec![
        (SHELL, Some(KIKITO), 2, "powershell.exe"),
        (RUNNER, Some(SHELL), 3, "dotnet.exe"),
        (SERVER, Some(RUNNER), 4, "Api.exe"),
        (EDITOR, Some(SHELL), 5, "Code.exe"),
    ];
    if kikito_is_open {
        all.push((KIKITO, None, 1, "warp-oss.exe"));
    }
    known(&all)
}

fn known(all: &[(u32, Option<u32>, u64, &str)]) -> Processes {
    let known = all.iter().map(|(pid, parent, started, name)| {
        let known = Known {
            parent: *parent,
            started: *started,
            name: (*name).to_owned(),
        };
        (*pid, known)
    });
    Processes(known.collect())
}

fn marked(pid: u32) -> Option<Mark> {
    (pid != KIKITO).then(|| Mark {
        kikito: KIKITO,
        service: "api|/loja".to_owned(),
    })
}

#[test]
fn finds_what_a_closed_kikito_left_running() {
    let leftover = Some(Leftover {
        shell: SHELL,
        command: RUNNER,
    });
    assert_eq!(
        processes(false).leftover(SERVER, "api|/loja", marked),
        leftover
    );

    // Another process already has the number of the closed one.
    let mut reused = processes(false);
    let other = Known {
        parent: None,
        started: 9,
        name: "outro.exe".to_owned(),
    };
    reused.0.insert(KIKITO, other);
    assert_eq!(reused.leftover(SERVER, "api|/loja", marked), leftover);
}

#[test]
fn leaves_alone_what_is_not_a_leftover_of_the_service() {
    let left = processes(false);
    assert_eq!(processes(true).leftover(SERVER, "api|/loja", marked), None);
    assert_eq!(left.leftover(SERVER, "site|/loja", marked), None);
    assert_eq!(left.leftover(SERVER, "api|/loja", |_| None), None);

    let editor_alone = known(&[(EDITOR, Some(99), 5, "Code.exe")]);
    assert_eq!(editor_alone.leftover(EDITOR, "api|/loja", marked), None);
}

fn portless(processes: &Processes, service: &str) -> Vec<u32> {
    let mut ending = processes.portless_leftovers(&processes.orphans(), service, marked);
    ending.sort_unstable();
    ending
}

#[test]
fn finds_a_service_without_a_port_and_spares_the_editor() {
    let left = processes(false);
    assert_eq!(portless(&left, "api|/loja"), [SHELL, RUNNER, SERVER]);
    assert!(portless(&left, "site|/loja").is_empty());
    assert!(portless(&processes(true), "api|/loja").is_empty());

    let only_the_editor = known(&[
        (SHELL, Some(KIKITO), 2, "powershell.exe"),
        (EDITOR, Some(SHELL), 5, "Code.exe"),
    ]);
    assert!(portless(&only_the_editor, "api|/loja").is_empty());
}

#[test]
fn ending_the_command_spares_the_rest_of_the_terminal() {
    let mut ending = processes(false).below(RUNNER);
    ending.sort_unstable();
    assert_eq!(ending, [RUNNER, SERVER]);
}

#[test]
fn goes_up_to_the_tool_that_runs_the_server_and_no_further() {
    assert_eq!(processes(true).first_runner(SERVER), RUNNER);

    let by_an_editor = known(&[
        (EDITOR, None, 1, "devenv.exe"),
        (SERVER, Some(EDITOR), 2, "Api.exe"),
    ]);
    assert_eq!(by_an_editor.first_runner(SERVER), SERVER);
}

#[test]
fn a_loop_of_parents_ends() {
    let looped = known(&[(1, Some(2), 1, "a"), (2, Some(1), 1, "b")]);
    assert_eq!(looped.line(1), [1, 2]);
}

#[test]
fn the_mark_is_read_back() {
    let (name, value) = service_mark("api", Path::new("/loja"));
    assert_eq!(name, MARK);
    assert_eq!(
        Mark::parse(&value),
        Some(Mark {
            kikito: std::process::id(),
            service: identity("api", Path::new("/loja")),
        })
    );
}

#[test]
#[allow(clippy::disallowed_types)]
fn ends_a_real_program_only_while_it_is_the_same() {
    let mut command = if cfg!(windows) {
        let mut command = std::process::Command::new("ping");
        command.args(["-n", "60", "127.0.0.1"]);
        command
    } else {
        let mut command = std::process::Command::new("sleep");
        command.arg("60");
        command
    };
    let mut child = command.stdout(std::process::Stdio::null()).spawn().unwrap();
    end_program(child.id(), "outro").unwrap();
    assert!(child.try_wait().unwrap().is_none());

    // A program that ended stays listed until its parent asks for the result.
    let (pid, program) = (child.id(), if cfg!(windows) { "PING.EXE" } else { "sleep" });
    let waiting = std::thread::spawn(move || child.wait().unwrap());
    let name = Processes::read(&mut System::new()).0[&pid].name.clone();
    assert!(name.eq_ignore_ascii_case(program));
    end_program(pid, &name).unwrap();
    assert!(!waiting.join().unwrap().success());
}
