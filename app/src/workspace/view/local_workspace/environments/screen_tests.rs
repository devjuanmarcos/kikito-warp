use super::*;

fn failed() -> Phase {
    Phase::Failed {
        message: "saiu com código 1".to_owned(),
        install: None,
    }
}

#[test]
fn opens_on_the_service_with_a_problem() {
    let services = [
        ("Banco", Some(Phase::Ready)),
        ("API", Some(failed())),
        ("Site", Some(Phase::Waiting)),
    ];
    assert_eq!(first_to_show(services.into_iter()), Some("API"));
}

#[test]
fn opens_on_the_first_service_when_all_is_well() {
    let running = [("Banco", Some(Phase::Ready)), ("API", Some(Phase::Stopped))];
    assert_eq!(first_to_show(running.into_iter()), Some("Banco"));
    let stopped = [("Banco", None), ("API", None)];
    assert_eq!(first_to_show(stopped.into_iter()), Some("Banco"));
    assert_eq!(first_to_show(std::iter::empty()), None);
}
