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
fn renaming_a_service_keeps_its_links() {
    let mut environment = chatbot();
    environment.rename_service(1, "Backend");
    environment.validate().unwrap();
    let front = &environment.services[0];
    assert_eq!(front.after, ["Backend"]);
    assert_eq!(
        front.variables["API_URL"],
        "http://localhost:{Backend.porta}/api"
    );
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
