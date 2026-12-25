use chrono::Utc;

use super::*;

fn container(name: &str) -> ContainerSummary {
    ContainerSummary {
        id: format!("{name}-id"),
        name: name.to_owned(),
        image: "postgres:17-alpine".to_owned(),
        state: ContainerState::Running,
        status: "Up 12 minutes".to_owned(),
        ports: Vec::new(),
        compose_project: None,
        compose_working_dir: None,
        compose_service: None,
        kikito_project: None,
    }
}

fn projects() -> Vec<ProjectRef> {
    vec![
        ProjectRef {
            id: 1,
            name: "fixture".to_owned(),
            path_key: r"d:\fixture".to_owned(),
        },
        ProjectRef {
            id: 2,
            name: "admin-panel".to_owned(),
            path_key: r"d:\admin-panel".to_owned(),
        },
        ProjectRef {
            id: 3,
            name: "api".to_owned(),
            path_key: r"d:\fixture\api".to_owned(),
        },
    ]
}

#[test]
fn parses_ps_lines_with_compose_labels() {
    let line = "3f9a\tfixture-postgres\tpostgres:17-alpine\trunning\tUp 2 hours (healthy)\t\
                0.0.0.0:5432->5432/tcp, [::]:5432->5432/tcp\tfixture\tD:\\fixture\tpostgres\t";
    let parsed = parse_ps_line(line).unwrap();
    assert_eq!(parsed.name, "fixture-postgres");
    assert_eq!(parsed.state, ContainerState::Running);
    assert_eq!(parsed.compose_project.as_deref(), Some("fixture"));
    assert_eq!(parsed.compose_working_dir.as_deref(), Some(r"D:\fixture"));
    assert_eq!(parsed.compose_service.as_deref(), Some("postgres"));
    assert_eq!(parsed.kikito_project, None);
    assert_eq!(parsed.ports.len(), 1);
    assert_eq!(parsed.ports[0].label(), "localhost:5432 → 5432/tcp");
    assert_eq!(primary_port(&parsed).as_deref(), Some(":5432"));
}

#[test]
fn ignores_malformed_ps_lines() {
    assert!(parse_ps_line("").is_none());
    assert!(parse_ps_line("only\ttwo").is_none());
    assert_eq!(
        parse_ps_output("a\tb\tc\texited\tExited (0) 1 hour ago\t\n\n").len(),
        1
    );
}

#[test]
fn skips_unpublished_ports() {
    assert!(parse_ports("5432/tcp").is_empty());
    let ports = parse_ports("127.0.0.1:8025->8025/tcp, 1025/tcp");
    assert_eq!(ports.len(), 1);
    assert_eq!(ports[0].local_address(), "127.0.0.1:8025");
}

#[test]
fn words_running_and_stopped_statuses_in_portuguese() {
    assert_eq!(
        status_label(ContainerState::Running, "Up 12 minutes"),
        "rodando · há 12 min"
    );
    assert_eq!(
        status_label(ContainerState::Running, "Up About an hour"),
        "rodando · há 1 h"
    );
    assert_eq!(
        status_label(ContainerState::Running, "Up 2 hours (healthy)"),
        "rodando · saudável"
    );
    assert_eq!(
        status_label(ContainerState::Exited, "Exited (0) 2 hours ago"),
        "parado há 2 h"
    );
    assert_eq!(
        status_label(ContainerState::Exited, "Exited (137) 3 days ago"),
        "saiu com erro (137) há 3 dias"
    );
    assert_eq!(
        status_label(ContainerState::Created, "Created"),
        "criado, nunca iniciado"
    );
}

#[test]
fn compose_folder_picks_the_innermost_project() {
    let projects = projects();
    assert_eq!(project_for_path_key(r"d:\fixture", &projects), Some(1));
    assert_eq!(
        project_for_path_key(r"d:\fixture\infra", &projects),
        Some(1)
    );
    assert_eq!(
        project_for_path_key(r"d:\fixture\api\db", &projects),
        Some(3)
    );
    assert_eq!(project_for_path_key(r"d:\fixture-old", &projects), None);
}

#[test]
fn manual_links_override_automatic_rules() {
    let projects = projects();
    let mut postgres = container("fixture-postgres");
    postgres.compose_project = Some("fixture".to_owned());
    let mut links = ContainerLinks::default();
    assert_eq!(
        resolve_project(&postgres, Some(r"d:\fixture"), &links, &projects),
        Some((1, Association::Compose))
    );

    links.set("fixture-postgres", None);
    assert_eq!(
        resolve_project(&postgres, Some(r"d:\fixture"), &links, &projects),
        None
    );

    links.set("fixture-postgres", Some(2));
    assert_eq!(
        resolve_project(&postgres, Some(r"d:\fixture"), &links, &projects),
        Some((2, Association::Manual))
    );

    links.set("fixture-postgres", Some(99));
    assert_eq!(
        resolve_project(&postgres, Some(r"d:\fixture"), &links, &projects),
        None
    );
}

#[test]
fn label_names_a_project_by_name_or_id() {
    let projects = projects();
    let mut mail = container("mailpit");
    mail.kikito_project = Some("Admin-Panel".to_owned());
    assert_eq!(
        automatic_project(&mail, None, &projects),
        Some((2, Association::Label))
    );
    mail.kikito_project = Some("3".to_owned());
    assert_eq!(
        automatic_project(&mail, None, &projects),
        Some((3, Association::Label))
    );
}

#[test]
fn links_can_be_set_and_removed() {
    let mut links = ContainerLinks::default();
    links.set("minio", Some(1));
    links.set("minio", Some(2));
    assert_eq!(links.get("minio"), Some(Some(2)));
    assert_eq!(links.links.len(), 1);
    links.remove("minio");
    assert_eq!(links.get("minio"), None);
    links.set("pgadmin", None);
    assert_eq!(links.get("pgadmin"), Some(None));
    links.remove("pgadmin");
    assert!(links.links.is_empty());
}

fn row(name: &str, project: Option<ProjectId>, compose: Option<&str>) -> ContainerRow {
    let mut container = container(name);
    container.compose_project = compose.map(str::to_owned);
    ContainerRow {
        container,
        project: project.map(|project| (project, Association::Compose)),
    }
}

#[test]
fn all_scope_groups_by_project_then_compose() {
    let projects = projects();
    let rows = vec![
        row("minio", None, None),
        row("admin-db", Some(2), Some("admin")),
        row("fixture-redis", Some(1), Some("fixture")),
        row("fixture-api", Some(1), Some("fixture")),
        row("legacy-db", None, Some("legacy")),
    ];
    let groups = group_rows(&rows, Scope::All, Some(&projects[0]), &projects, "");
    let titles: Vec<&str> = groups.iter().map(|group| group.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "fixture · este projeto",
            "admin-panel",
            "Sem projeto",
            "Sem projeto · legacy"
        ]
    );
    assert_eq!(groups[0].rows[0].container.name, "fixture-api");
    assert!(groups.iter().all(|group| group.show_header));
}

#[test]
fn project_scope_shows_compose_headers_only_when_mixed() {
    let projects = projects();
    let rows = vec![
        row("fixture-api", Some(1), Some("fixture")),
        row("fixture-redis", Some(1), Some("fixture")),
        row("admin-db", Some(2), Some("admin")),
    ];
    let groups = group_rows(&rows, Scope::Project, Some(&projects[0]), &projects, "");
    assert_eq!(groups.len(), 1);
    assert!(!groups[0].show_header);
    assert_eq!(groups[0].rows.len(), 2);

    let mut mixed = rows.clone();
    mixed.push(row("mailpit", Some(1), None));
    let groups = group_rows(&mixed, Scope::Project, Some(&projects[0]), &projects, "");
    assert_eq!(groups.len(), 2);
    assert!(groups.iter().all(|group| group.show_header));
    assert_eq!(groups[0].title, "Avulsos");
}

#[test]
fn filter_matches_name_image_and_compose_project() {
    let projects = projects();
    let rows = vec![
        row("fixture-api", Some(1), Some("fixture")),
        row("minio", None, None),
    ];
    let groups = group_rows(&rows, Scope::All, None, &projects, "MIN");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].rows[0].container.name, "minio");
    assert!(group_rows(&rows, Scope::Project, None, &projects, "").is_empty());
}

#[test]
fn summaries_count_linked_and_running_containers() {
    let projects = projects();
    let mut stopped = row("mailpit", Some(1), None);
    stopped.container.state = ContainerState::Exited;
    let rows = vec![
        row("fixture-api", Some(1), None),
        stopped,
        row("minio", None, None),
    ];
    assert_eq!(
        summary_line(&rows, Scope::Project, Some(&projects[0])),
        "fixture · 2 vinculados · 1 rodando"
    );
    assert_eq!(
        summary_line(&rows, Scope::All, Some(&projects[0])),
        "Docker local · 3 containers · 2 rodando"
    );
}

#[test]
fn via_label_names_the_association() {
    assert_eq!(row("a", Some(1), Some("x")).via_label(), "compose");
    assert_eq!(row("a", None, Some("x")).via_label(), "compose · x");
    assert_eq!(row("a", None, None).via_label(), "sem projeto");
    let mut manual = row("a", None, None);
    manual.project = Some((1, Association::Manual));
    assert_eq!(manual.via_label(), "manual");
}

#[test]
fn shortens_log_timestamps() {
    assert_eq!(
        format_log_line("2026-12-03T14:02:11.123456789Z LOG:  ready", &Utc),
        "14:02:11  LOG:  ready"
    );
    assert_eq!(
        format_log_line("no timestamp here", &Utc),
        "no timestamp here"
    );
}

#[test]
fn filters_logs_by_regex_text_and_errors() {
    let lines: Vec<String> = [
        "14:02:11  LOG: ready",
        "14:12:40  ERROR: duplicate key",
        "14:12:41  STATEMENT: INSERT (1042)",
    ]
    .iter()
    .map(|line| line.to_string())
    .collect();
    assert_eq!(
        filter_log_lines(&lines, "", true),
        ["14:12:40  ERROR: duplicate key"]
    );
    assert_eq!(filter_log_lines(&lines, "insert|ready", false).len(), 2);
    assert_eq!(filter_log_lines(&lines, "(1042", false).len(), 1);
}

#[test]
fn classifies_port_conflicts() {
    assert_eq!(
        classify_failure(
            "Error response from daemon: driver failed programming external connectivity: \
             Bind for 0.0.0.0:5432 failed: port is already allocated"
        ),
        FailureKind::PortInUse("0.0.0.0:5432".to_owned())
    );
    assert_eq!(
        classify_failure(
            "Error response from daemon: ports are not available: exposing port TCP \
             0.0.0.0:6379 -> 0.0.0.0:0: listen tcp 0.0.0.0:6379: bind: Only one usage"
        ),
        FailureKind::PortInUse("0.0.0.0:6379".to_owned())
    );
    assert_eq!(
        classify_failure("Error response from daemon: No such container: abc"),
        FailureKind::NoSuchContainer
    );
    assert_eq!(classify_failure("boom"), FailureKind::Other);
    assert_eq!(port_of_address("[::]:5432"), "5432");
}

#[test]
fn finds_the_container_holding_a_port() {
    let mut legacy = row("pg-legado", Some(2), None);
    legacy.container.ports = parse_ports("0.0.0.0:5432->5432/tcp");
    let mut own = row("fixture-postgres", Some(1), None);
    own.container.state = ContainerState::Exited;
    own.container.ports = parse_ports("0.0.0.0:5432->5432/tcp");
    let rows = vec![own.clone(), legacy];
    assert_eq!(
        container_holding_port(&rows, "5432", &own.container.id)
            .map(|row| row.container.name.as_str()),
        Some("pg-legado")
    );
}

#[test]
fn shortens_errors_and_masks_secrets() {
    assert_eq!(
        short_error("Error response from daemon: No such container: x\nmore"),
        "No such container: x"
    );
    assert!(is_secret_key("POSTGRES_PASSWORD"));
    assert!(is_secret_key("STRIPE_KEY"));
    assert!(!is_secret_key("POSTGRES_DB"));
}

#[test]
fn classifies_port_conflicts_of_newer_engines() {
    for (binding, address) in [
        ("for 0.0.0.0:5432:172.17.0.2:5432/tcp:", "0.0.0.0:5432"),
        ("for [::]:5432:[fd00::2]:5432/tcp:", "[::]:5432"),
        ("0.0.0.0:5432/tcp:", "0.0.0.0:5432"),
        ("for 0.0.0.0:5432:", "0.0.0.0:5432"),
    ] {
        let error = format!(
            "Error response from daemon: failed to set up container networking: driver failed \
             programming external connectivity on endpoint db: failed to bind host port {binding} \
             address already in use"
        );
        assert_eq!(
            classify_failure(&error),
            FailureKind::PortInUse(address.to_owned())
        );
    }
}

#[test]
fn a_published_range_holds_each_of_its_ports() {
    let mut range = row("faixa", Some(2), None);
    range.container.ports = parse_ports("0.0.0.0:8000-8005->8000-8005/tcp");
    let rows = [range];
    for port in ["8000", "8002", "8005"] {
        assert!(
            container_holding_port(&rows, port, "outro").is_some(),
            "{port}"
        );
    }
    for port in ["7999", "8006", "x"] {
        assert!(
            container_holding_port(&rows, port, "outro").is_none(),
            "{port}"
        );
    }
}

#[test]
fn unreadable_logs_are_retried_less_and_less() {
    assert_eq!(log_retry_delay(0), Duration::ZERO);
    assert!(log_retry_delay(1) < log_retry_delay(2));
    assert_eq!(log_retry_delay(3), log_retry_delay(u32::MAX));
}
