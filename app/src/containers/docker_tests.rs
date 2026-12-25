use super::*;

const INSPECT: &str = r#"[{
    "Id": "3f9a1c2e",
    "RestartCount": 2,
    "State": {
        "Status": "running",
        "ExitCode": 0,
        "Error": "",
        "StartedAt": "2026-12-03T12:03:02.1Z",
        "Health": {
            "Status": "healthy",
            "Log": [
                {"Start": "2026-12-03T14:17:20Z", "ExitCode": 0, "Output": "accepting connections\n"},
                {"Start": "2026-12-03T14:17:30Z", "ExitCode": 0, "Output": "accepting connections\n"}
            ]
        }
    },
    "Config": {
        "Image": "postgres:17-alpine",
        "Env": ["POSTGRES_USER=fixture", "POSTGRES_PASSWORD=secret", "EMPTY"],
        "Labels": {"com.docker.compose.depends_on": "redis:service_started:false,db:service_healthy:true"},
        "Healthcheck": {"Test": ["CMD-SHELL", "pg_isready -U fixture"]}
    },
    "NetworkSettings": {
        "Ports": {
            "5432/tcp": [{"HostIp": "0.0.0.0", "HostPort": "5432"}, {"HostIp": "::", "HostPort": "5432"}],
            "8080/tcp": null
        }
    },
    "Mounts": [
        {"Type": "volume", "Name": "fixture_pgdata", "Source": "/var/lib/docker/volumes/x", "Destination": "/var/lib/postgresql/data"},
        {"Type": "bind", "Source": "D:\\fixture\\db\\init", "Destination": "/docker-entrypoint-initdb.d"}
    ]
}]"#;

#[test]
fn parses_inspect_output() {
    let details = parse_inspect(INSPECT).unwrap();
    assert_eq!(details.image, "postgres:17-alpine");
    assert_eq!(details.restart_count, 2);
    assert_eq!(details.error, None);
    assert_eq!(
        details.env,
        [
            ("POSTGRES_USER".to_owned(), "fixture".to_owned()),
            ("POSTGRES_PASSWORD".to_owned(), "secret".to_owned()),
            ("EMPTY".to_owned(), String::new()),
        ]
    );
    assert_eq!(details.ports.len(), 1);
    assert_eq!(details.ports[0].host_port, "5432");
    assert_eq!(details.mounts[0].source, "fixture_pgdata");
    assert_eq!(details.mounts[1].kind, "bind");
    let health = details.health.unwrap();
    assert_eq!(health.status, "healthy");
    assert_eq!(health.test.as_deref(), Some("pg_isready -U fixture"));
    assert_eq!(health.checks[0].at, "2026-12-03T14:17:30Z");
    assert_eq!(health.checks[0].output, "accepting connections");
    assert_eq!(details.compose_depends_on, ["redis", "db"]);
}

#[test]
fn rejects_invalid_inspect_output() {
    assert!(parse_inspect("[]").is_none());
    assert!(parse_inspect("not json").is_none());
}

#[test]
fn parses_stats_output() {
    let stats = parse_stats("3.20%\t148MiB / 512MiB\t28.91%\t1.4MB / 300kB\t0B / 0B\t7\n").unwrap();
    assert_eq!(stats.cpu, "3.20%");
    assert_eq!(stats.memory, "148MiB / 512MiB");
    assert_eq!(stats.pids, "7");
    assert!(parse_stats("").is_none());
}

#[test]
fn removal_forces_running_containers() {
    assert_eq!(ContainerAction::Remove.arguments(), ["rm", "-f"]);
}

#[test]
fn standalone_compose_keeps_the_arguments() {
    assert_eq!(
        standalone_form("docker compose -f infra.yml up -d db"),
        "docker-compose -f infra.yml up -d db"
    );
    assert_eq!(standalone_form("docker  compose up"), "docker-compose up");
    assert_eq!(standalone_form("docker run compose"), "docker run compose");
}

#[test]
fn log_lines_survive_bytes_that_are_not_utf8() {
    let lines: Vec<String> = futures::executor::block_on(
        log_lines(&b"ol\xe1\r\n\xff\xfe\nfim"[..])
            .map(|line| line.unwrap())
            .collect(),
    );
    assert_eq!(lines, ["ol\u{fffd}\r", "\u{fffd}\u{fffd}", "fim"]);
}
