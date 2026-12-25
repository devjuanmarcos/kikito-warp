use super::super::variables::Scope;
use super::*;

fn socket() -> Socket {
    let mut secrets = Scope::default();
    secrets.hide("senha-da-conta");
    Socket {
        id: 1,
        state: SocketState::Connecting,
        outgoing: None,
        task: None,
        address: "ws://localhost:4000/avisos".to_owned(),
        environment: "Local".to_owned(),
        entries: VecDeque::new(),
        last_entry: 0,
        selected: None,
        received: 0,
        sent: 0,
        opened_at: None,
        session: Scope::default(),
        secrets,
        scroll: ClippedScrollStateHandle::default(),
    }
}

fn payload(text: &str) -> Payload {
    Payload {
        text: text.to_owned(),
        size: text.len(),
    }
}

#[test]
fn messages_never_show_what_came_from_the_session() {
    let mut socket = socket();
    socket.apply(Event::Opened {
        hidden: vec!["token-da-sessao".to_owned()],
    });
    assert!(socket.is_active());
    socket.apply(Event::Sent(payload("entrar senha-da-conta")));
    socket.apply(Event::Received(payload("bem-vindo token-da-sessao")));
    let shown: Vec<&str> = socket
        .entries
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    assert!(shown[0].contains("ws://localhost:4000/avisos"));
    assert!(shown[1].starts_with("entrar") && !shown[1].contains("senha-da-conta"));
    assert!(shown[2].starts_with("bem-vindo") && !shown[2].contains("token-da-sessao"));
    assert!(socket.summary().ends_with("1 recebida · 1 enviada"));

    socket.apply(Event::Closed("O servidor encerrou a conexão.".to_owned()));
    assert!(!socket.is_active());
    assert!(socket.transcript().contains("↑ entrar"));
}

#[test]
fn the_oldest_messages_leave_a_long_conversation() {
    let mut socket = socket();
    for number in 0..MAX_ENTRIES + 5 {
        socket.apply(Event::Received(payload(&number.to_string())));
    }
    assert_eq!(socket.entries.len(), MAX_ENTRIES);
    assert_eq!(socket.entries[0].text, "5");
    assert_eq!(socket.received, MAX_ENTRIES + 5);
}
