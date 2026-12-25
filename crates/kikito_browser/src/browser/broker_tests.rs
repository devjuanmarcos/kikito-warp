use super::*;
use crate::browser::testing::Client;

fn on_github() -> bool {
    cfg!(windows) && std::env::var_os("GITHUB_ACTIONS").is_some()
}

#[test]
fn a_page_waits_for_a_place_and_only_its_owner_reaches_it() {
    if !on_github() {
        return;
    }
    let profile = tempfile::tempdir().unwrap();
    let broker = Broker::with_limit(profile.path(), 1).unwrap();
    let first = Client::connect(&broker.address).unwrap();
    let second = Client::connect(&broker.address).unwrap();
    let opened = first.ask("open", json!({})).unwrap();
    let target = opened["targetId"].as_str().unwrap().to_owned();
    second
        .ask("close", json!({ "targetId": target }))
        .unwrap_err();
    assert_eq!(second.ask("list", json!({})).unwrap(), json!([]));

    let waiting = thread::spawn(move || second.ask("open", json!({})));
    thread::sleep(Duration::from_millis(500));
    assert!(!waiting.is_finished());
    first.ask("close", json!({ "targetId": target })).unwrap();
    waiting.join().unwrap().unwrap();
    broker.close();
}

#[test]
fn a_page_connection_speaks_only_to_its_page() {
    if !on_github() {
        return;
    }
    let profile = tempfile::tempdir().unwrap();
    let broker = Broker::with_limit(profile.path(), 4).unwrap();
    let client = Client::connect(&broker.address).unwrap();
    let opened = client.ask("open", json!({})).unwrap();
    let address = client.page_address(opened["targetId"].as_str().unwrap());
    let (mut incoming, outgoing) = wire::dial(&address).unwrap();
    let mut ask = |method: &str| -> Value {
        let command = json!({ "id": 1, "method": method, "params": { "expression": "6 * 7" } });
        outgoing.send(command.to_string()).unwrap();
        serde_json::from_str(&incoming.next().unwrap()).unwrap()
    };
    assert_eq!(ask("Runtime.evaluate")["result"]["result"]["value"], 42);
    assert!(ask("Target.getTargets")["error"].is_object());
    client.ask("reset", json!({})).unwrap();
    // The browser may say goodbye before the connection ends.
    assert!((0..5).any(|_| incoming.next().is_none()));

    let (base, _) = broker.address.rsplit_once('/').unwrap();
    assert!(wire::dial(&format!("{base}/outra/agente")).is_err());
    broker.close();
}
