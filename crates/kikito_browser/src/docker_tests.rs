use serde_json::json;

use super::*;

/// A process that runs for about 30 seconds, printing at its start on Windows.
fn long_command() -> Command {
    #[cfg(windows)]
    {
        let mut command = Command::new("ping");
        command.args(["-n", "30", "127.0.0.1"]);
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = Command::new("sleep");
        command.arg("30");
        command
    }
}

fn echo_command() -> Command {
    #[cfg(windows)]
    {
        let mut command = Command::new("cmd");
        command.args(["/C", "echo pronto"]);
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = Command::new("echo");
        command.arg("pronto");
        command
    }
}

#[test]
fn a_command_that_does_not_end_is_killed_at_the_timeout() {
    let started = Instant::now();
    let finished = run_with_timeout(long_command(), Duration::from_millis(500)).unwrap();
    assert!(matches!(finished, Finished::TimedOut(_)));
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_finished_command_returns_its_output() {
    let Finished::Exited(output) =
        run_with_timeout(echo_command(), Duration::from_secs(20)).unwrap()
    else {
        panic!("expected the command to finish");
    };
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "pronto");
}

#[test]
fn exec_rejects_options_in_place_of_names() {
    let container = exec(&json!({ "container": "--privileged", "command": ["id"] })).unwrap_err();
    assert!(container.contains("container inválido"), "{container}");
    let workdir =
        exec(&json!({ "container": "db", "workdir": "--user=0", "command": ["id"] })).unwrap_err();
    assert!(workdir.contains("workdir inválido"), "{workdir}");
}

#[test]
fn log_streams_are_merged_in_order() {
    let stdout = "2026-12-05T10:00:01.1Z um\n2026-12-05T10:00:03.1Z três\ncontinua\n";
    let stderr = "2026-12-05T10:00:02.1Z dois\n";
    assert_eq!(
        merge_by_time(stdout, stderr),
        [
            "2026-12-05T10:00:01.1Z um",
            "[stderr] 2026-12-05T10:00:02.1Z dois",
            "2026-12-05T10:00:03.1Z três",
            "continua",
        ]
    );
}

#[test]
fn containers_are_filtered_by_name_image_and_project() {
    let list = "web\tnginx\tUp\t80\tloja\nbanco\tpostgres\tUp\t5432\t\n";
    assert_eq!(filter_rows(list, "").len(), 2);
    assert_eq!(filter_rows(list, "LOJA").len(), 1);
    assert_eq!(filter_rows(list, "postgres").len(), 1);
    assert!(filter_rows(list, "5432").is_empty());
}

#[test]
fn a_part_of_the_configuration_is_reached_by_path() {
    let value = json!({ "State": { "Status": "running" }, "Mounts": [{ "Type": "bind" }] });
    assert_eq!(part_at(&value, "State.Status").unwrap(), "running");
    assert_eq!(part_at(&value, "Mounts.0.Type").unwrap(), "bind");
    assert!(
        part_at(&value, "State.Nada")
            .unwrap_err()
            .contains("Status")
    );
}

#[test]
fn removing_needs_confirmation() {
    let error = control(&json!({ "container": "x", "operation": "remove" })).unwrap_err();
    assert!(error.contains("confirm: true"), "{error}");
}
