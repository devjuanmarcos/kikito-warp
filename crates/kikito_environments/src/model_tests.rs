use super::*;

const CHATBOT: &str = r#"
ambientes:
- nome: Chatbot completo
  servicos:
  - nome: Dashboard
    pasta: chatbot-frontend
    comando: pnpm run dev -p {porta}
    porta: 3013
    depois_de: [API]
    pronto: /
    variaveis:
      API_URL: http://localhost:{API.porta}/api
  - nome: API
    pasta: chatbot-api
    comando: pnpm run start:dev
    porta: 3012
    depois_de: [Banco]
    pronto: /api/health
    variaveis:
      PORT: "{porta}"
      CORS_ORIGIN: http://localhost:{Dashboard.porta}
      LIMITE: 10
      DEBUG: true
  - nome: Banco
    tipo: container
    comando: docker compose up -d db
    porta: 5547
"#;

fn chatbot() -> Environment {
    let mut project: Project = serde_yaml::from_str(CHATBOT).unwrap();
    project.environments.remove(0)
}

#[test]
fn starts_after_what_each_service_waits_for() {
    let environment = chatbot();
    environment.validate().unwrap();
    let order: Vec<&str> = environment
        .start_order()
        .unwrap()
        .iter()
        .map(|service| service.name.as_str())
        .collect();
    assert_eq!(order, ["Banco", "API", "Dashboard"]);
}

#[test]
fn only_a_command_restarts_by_itself_and_a_few_times() {
    let mut environment = chatbot();
    assert!(
        !serde_yaml::to_string(&environment)
            .unwrap()
            .contains("reiniciar")
    );
    let set = |environment: &mut Environment, name: &str, restarts| {
        environment
            .services
            .iter_mut()
            .find(|service| service.name == name)
            .unwrap()
            .restarts = restarts;
    };
    set(&mut environment, "API", 3);
    environment.validate().unwrap();
    assert!(
        serde_yaml::to_string(&environment)
            .unwrap()
            .contains("reiniciar: 3")
    );
    set(&mut environment, "API", 11);
    assert!(environment.validate().is_err());
    set(&mut environment, "API", 0);
    set(&mut environment, "Banco", 1);
    assert!(environment.validate().is_err());
}

#[test]
fn a_changed_port_reaches_whoever_points_at_it() {
    let environment = chatbot();
    let ports = environment.ports(&Ports::from([("API".to_owned(), 4000)]));
    let front = environment.service("Dashboard").unwrap();
    assert_eq!(front.command_line(&ports), "pnpm run dev -p 3013");
    assert_eq!(
        front.environment_variables(&ports)["API_URL"],
        "http://localhost:4000/api"
    );
    let api = environment.service("API").unwrap();
    assert_eq!(api.environment_variables(&ports)["PORT"], "4000");
    assert_eq!(
        api.address(&ports).as_deref(),
        Some("http://localhost:4000/api/health")
    );
    assert_eq!(
        environment.port_dependents("Dashboard"),
        [("API", vec!["CORS_ORIGIN"])]
    );
    assert!(!environment.service("Banco").unwrap().uses_own_port());
}

#[test]
fn hand_written_scalars_become_text() {
    let environment = chatbot();
    let api = environment.service("API").unwrap();
    assert_eq!(api.variables["LIMITE"], "10");
    assert_eq!(api.variables["DEBUG"], "true");
}

#[test]
fn saved_yaml_reads_back_the_same() {
    let project = Project {
        environments: vec![chatbot()],
    };
    let yaml = serde_yaml::to_string(&project).unwrap();
    assert_eq!(serde_yaml::from_str::<Project>(&yaml).unwrap(), project);
}

#[test]
fn validation_names_the_problem() {
    let broken = |change: fn(&mut Environment)| {
        let mut environment = chatbot();
        change(&mut environment);
        environment.validate().unwrap_err().to_string()
    };
    assert!(broken(|e| e.services[2].after = vec!["Dashboard".to_owned()]).contains("ordem"));
    assert!(broken(|e| e.services[1].after = vec!["Redis".to_owned()]).contains("Redis"));
    assert!(broken(|e| e.services[1].port = None).contains("API"));
    assert!(broken(|e| e.services[1].name = "banco".to_owned()).contains("dois serviços"));
    assert!(broken(|e| e.services[0].command = " ".to_owned()).contains("comando"));
    assert!(broken(|e| e.services[0].ready = Ready::Finished).contains("Preparação"));
    assert!(broken(|e| e.services.clear()).contains("pelo menos um"));
}

#[test]
fn unknown_fields_and_readiness_are_refused() {
    assert!(serde_yaml::from_str::<Project>("ambiente: []").is_err());
    let service = "nome: A\ncomando: x\npronto: talvez";
    assert!(serde_yaml::from_str::<Service>(service).is_err());
}

#[test]
fn compose_up_becomes_stop() {
    assert_eq!(
        compose_stop_arguments("docker compose -f infra.yml up -d db redis").unwrap(),
        ["compose", "-f", "infra.yml", "stop", "db", "redis"]
    );
    assert_eq!(compose_stop_arguments("docker run -d postgres"), None);
    assert_eq!(
        compose_stop_arguments("docker compose up -d; rm -rf x"),
        None
    );
    assert_eq!(compose_stop_arguments("docker compose ps"), None);
}

#[test]
fn compose_up_tells_which_services_it_starts() {
    assert_eq!(
        compose_services("docker compose -f infra.yml up -d db redis").unwrap(),
        ["db", "redis"]
    );
    assert!(compose_services("docker compose up -d").unwrap().is_empty());
    assert_eq!(compose_services("docker start db"), None);
}

#[test]
fn renaming_a_service_keeps_its_links() {
    let mut environment = chatbot();
    assert_eq!(environment.rename_service(1, "Backend", None), None);
    environment.validate().unwrap();
    let front = &environment.services[0];
    assert_eq!(front.after, ["Backend"]);
    assert_eq!(
        front.variables["API_URL"],
        "http://localhost:{Backend.porta}/api"
    );
}

#[test]
fn typing_through_an_empty_or_taken_name_keeps_the_links() {
    let mut environment = chatbot();
    let mut referred = None;
    for typed in ["AP", "", "D", "Dashboard", "Dashboard API"] {
        referred = environment.rename_service(1, typed, referred);
    }
    assert_eq!(referred, None);
    environment.validate().unwrap();
    assert_eq!(environment.services[0].after, ["Dashboard API"]);
    assert_eq!(
        environment.services[1].variables["CORS_ORIGIN"],
        "http://localhost:{Dashboard.porta}"
    );
}

#[test]
fn notices_an_environment_changed_by_someone_else() {
    let known = chatbot();
    let mut project = Project {
        environments: vec![known.clone()],
    };
    assert_eq!(project.changed_since(&known), None);
    project.environments[0].services[1].command = "npm start".to_owned();
    assert!(project.changed_since(&known).is_some());
    project.environments.clear();
    assert_eq!(project.changed_since(&known), None);
}

#[test]
fn neighbor_folders_are_resolved() {
    let service = Service {
        folder: "../api".to_owned(),
        ..Service::default()
    };
    assert_eq!(
        service.working_folder(Path::new("raiz/web")),
        Path::new("raiz/api")
    );
}

#[test]
fn a_command_that_leaves_containers_running_is_a_container() {
    let service = |command: &str| Service {
        name: "Banco".to_owned(),
        command: command.to_owned(),
        ..Service::default()
    };
    for (command, containers) in [
        ("docker start loja-mysql", &["loja-mysql"][..]),
        (
            "docker container start banco cache_1",
            &["banco", "cache_1"],
        ),
        ("docker restart banco", &["banco"]),
        ("docker compose -f a.yml up -d", &[]),
        ("docker run -d --name banco mysql:8", &[]),
    ] {
        let service = service(command);
        assert_eq!(service.kind, ServiceKind::Command);
        assert_eq!(service.runs_as(), ServiceKind::Container, "{command}");
        assert_eq!(service.containers(), containers, "{command}");
    }
    for command in [
        "docker start -a banco",
        "docker start",
        "docker start banco && npm run dev",
        "docker compose up",
        "docker logs -f banco",
        "npm run dev",
    ] {
        let service = service(command);
        assert_eq!(service.runs_as(), ServiceKind::Command, "{command}");
        assert!(service.containers().is_empty(), "{command}");
    }
    let migration = Service {
        kind: ServiceKind::Preparation,
        ..service("docker start banco")
    };
    assert_eq!(migration.runs_as(), ServiceKind::Preparation);
}
