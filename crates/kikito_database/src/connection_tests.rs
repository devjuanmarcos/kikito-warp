use super::*;

pub(crate) fn sample(host: &str) -> Connection {
    Connection {
        file: "api/.env".to_owned(),
        variable: "DATABASE_URL".to_owned(),
        engine: Engine::Postgres,
        host: host.to_owned(),
        port: 5432,
        user: "loja".to_owned(),
        database: "loja".to_owned(),
        password: Secret::new("segredo-forte".to_owned()),
        tls: Tls::Off,
    }
}

#[test]
fn the_password_never_shows_up_in_debug_output() {
    let connection = sample("localhost");
    assert!(!format!("{connection:?}").contains("segredo-forte"));
    assert!(!format!("{connection:#?}").contains("segredo-forte"));
}

#[test]
fn the_password_is_removed_from_messages() {
    let secret = Secret::new("segredo-forte".to_owned());
    assert_eq!(secret.scrub("falhou: segredo-forte!"), "falhou: ***!");
    assert_eq!(Secret::default().scrub("falhou"), "falhou");
}

#[test]
fn only_this_computer_is_local() {
    for host in ["localhost", "LOCALHOST", "127.0.0.1", "127.0.1.1", "::1"] {
        assert!(sample(host).is_local(), "{host}");
        assert!(!sample(host).may_be_production(), "{host}");
    }
    for host in [
        "db.exemplo.com",
        "192.168.0.10",
        "10.0.0.2",
        "0.0.0.0",
        "localhost.exemplo.com",
        "127.0.0.1.exemplo.com",
        "db",
    ] {
        assert!(!sample(host).is_local(), "{host}");
        assert!(sample(host).may_be_production(), "{host}");
    }
}

#[test]
fn a_production_file_is_suspect_even_on_this_computer() {
    let mut connection = sample("localhost");
    connection.file = "api/.env.production".to_owned();
    assert!(connection.may_be_production());
    connection.file = "produtos/.env".to_owned();
    assert!(!connection.may_be_production());
}

#[test]
fn an_ipv6_address_keeps_its_brackets() {
    assert_eq!(sample("::1").address(), "[::1]:5432");
    assert_eq!(sample("localhost").address(), "localhost:5432");
}
