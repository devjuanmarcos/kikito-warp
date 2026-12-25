use std::io::{Read, Write};
use std::net::TcpStream;

use futures::executor::block_on;

use super::*;
use crate::model::{Environment, Variable};
use crate::test_server::{ok, serve};
use crate::variables::ValueSource;

struct NoValues;

impl ValueSource for NoValues {
    fn secret(&self, _: &str, _: &str) -> Option<String> {
        None
    }

    fn chained(&self, _: &str) -> Option<String> {
        None
    }
}

fn config(server: &str) -> OAuth2Config {
    OAuth2Config {
        authorize_url: format!("{server}/authorize?tenant=a"),
        token_url: format!("{server}/token"),
        client_id: "kikito".to_owned(),
        scope: "openid pedidos:ler".to_owned(),
        ..Default::default()
    }
}

fn client(config: &OAuth2Config) -> Client {
    Client::resolve(config, &Scope::default()).unwrap()
}

/// What a browser would do with `address`; returns the status line and the page.
fn visit(address: &str) -> String {
    let url = Url::parse(address).unwrap();
    let mut stream = TcpStream::connect(url.socket_addrs(|| None).unwrap()[0]).unwrap();
    let target = &url[url::Position::BeforePath..];
    write!(stream, "GET {target} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

fn query(address: &str, name: &str) -> String {
    Url::parse(address)
        .unwrap()
        .query_pairs()
        .find(|(key, _)| key == name)
        .unwrap()
        .1
        .into_owned()
}

#[test]
fn a_browser_login_checks_the_state_and_proves_the_verifier() {
    let (server, received) = serve(vec![ok(
        r#"{"access_token":"at-1","refresh_token":"rt-1","expires_in":3600,"token_type":"bearer"}"#,
    )]);
    let login = Login::start(client(&config(&server))).unwrap();
    let url = login.url().to_owned();
    assert_eq!(query(&url, "tenant"), "a");
    assert_eq!(query(&url, "response_type"), "code");
    assert_eq!(query(&url, "code_challenge_method"), "S256");
    let back = query(&url, "redirect_uri");
    assert!(back.starts_with("http://127.0.0.1:"), "{back}");
    let state = query(&url, "state");

    let browser = std::thread::spawn({
        let back = back.clone();
        move || {
            let icon = back.replace("/callback", "/favicon.ico");
            // A connection the browser opens in advance must not hold the login.
            let port = Url::parse(&back).unwrap().port().unwrap();
            let _idle = TcpStream::connect(("127.0.0.1", port)).unwrap();
            [
                visit(&icon),
                visit(&format!("{back}?code=forjado&state=errado")),
                visit(&format!("{back}?code=forjado")),
                visit(&format!("{back}?code=c%2F1&state={state}")),
            ]
        }
    });
    let token = block_on(login.finish(Duration::from_secs(20))).unwrap();
    assert_eq!(token.access_token, "at-1");
    assert_eq!(token.refresh_token.as_deref(), Some("rt-1"));
    let left = token.expires_at.unwrap() - now();
    assert!((3590..=3600).contains(&left), "{left}");

    let [icon, wrong, missing, right] = browser.join().unwrap();
    assert!(icon.starts_with("HTTP/1.1 404"));
    assert!(wrong.starts_with("HTTP/1.1 400") && !wrong.contains("forjado"));
    assert!(missing.starts_with("HTTP/1.1 400"));
    assert!(right.starts_with("HTTP/1.1 200") && right.contains("Login recebido"));
    assert!(!right.contains("c/1") && right.contains("no-store"));

    let received = received.join().unwrap().remove(0);
    let form: BTreeMap<String, String> =
        form_urlencoded::parse(received.lines().last().unwrap().as_bytes())
            .into_owned()
            .collect();
    assert_eq!(form["grant_type"], "authorization_code");
    assert_eq!(form["code"], "c/1");
    assert_eq!(form["redirect_uri"], back);
    assert_eq!(form["client_id"], "kikito");
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&form["code_verifier"]));
    assert_eq!(query(&url, "code_challenge"), challenge);
}

#[test]
fn a_refused_login_says_why() {
    let login = Login::start(client(&config("http://localhost:1"))).unwrap();
    let back = query(login.url(), "redirect_uri");
    let state = query(login.url(), "state");
    let browser = std::thread::spawn(move || {
        visit(&format!(
            "{back}?error=access_denied&error_description=Sem+acesso%0A<b>&state={state}"
        ))
    });
    let error = block_on(login.finish(Duration::from_secs(20))).unwrap_err();
    assert!(error.contains("Sem acesso <b> (access_denied)"), "{error}");
    assert!(!browser.join().unwrap().contains("Sem acesso"));
}

#[test]
fn a_login_nobody_finishes_ends() {
    let login = Login::start(client(&config("http://localhost:1"))).unwrap();
    let error = block_on(login.finish(Duration::from_millis(50))).unwrap_err();
    assert!(error.contains("não terminou a tempo"), "{error}");
}

#[test]
fn the_browser_only_comes_back_to_this_computer() {
    for address in [
        "http://127.0.0.1/volta",
        "http://localhost:8080/callback",
        "http://[::1]:9000/",
    ] {
        assert!(is_loopback_redirect(address), "{address}");
    }
    for address in [
        "https://oauth.exemplo.com/callback",
        "http://192.168.0.10/callback",
        "http://localhost.exemplo.com/",
        "https://localhost/callback",
        "kikito://callback",
        "",
    ] {
        assert!(!is_loopback_redirect(address), "{address}");
    }
    let mut config = config("http://localhost:1");
    config.redirect_url = "http://0.0.0.0/callback".to_owned();
    assert!(Login::start(client(&config)).is_err());

    config.redirect_url = "http://localhost/volta".to_owned();
    let login = Login::start(client(&config)).unwrap();
    let back = query(login.url(), "redirect_uri");
    assert!(back.starts_with("http://localhost:") && back.ends_with("/volta"));
}

#[test]
fn a_login_page_that_is_not_web_never_opens() {
    let mut config = config("http://localhost:1");
    for address in [
        "file:///c:/windows/system32/calc.exe",
        "javascript:alert(1)",
        "",
    ] {
        config.authorize_url = address.to_owned();
        assert!(Login::start(client(&config)).is_err(), "{address}");
    }
}

#[test]
fn client_credentials_send_the_secret_where_asked() {
    let answer = ok(r#"{"access_token":"at","expires_in":"60"}"#);
    let (server, received) = serve(vec![answer.clone(), answer]);
    let mut config = config(&server);
    config.grant = OAuth2Grant::ClientCredentials;
    config.client_secret = "s&gredo".to_owned();
    let token = block_on(client(&config).client_credentials()).unwrap();
    assert!(token.expires_at.is_some() && token.refresh_token.is_none());
    config.client_auth = OAuth2ClientAuth::Body;
    block_on(client(&config).client_credentials()).unwrap();

    let received = received.join().unwrap();
    let basic = STANDARD.encode("kikito:s%26gredo");
    assert!(
        received[0].contains(&format!("Basic {basic}")),
        "{}",
        received[0]
    );
    assert!(!received[0].contains("client_secret"));
    assert!(received[1].contains("client_secret=s%26gredo"));
    assert!(received[1].contains("scope=openid+pedidos%3Aler"));
}

#[test]
fn a_refusal_does_not_repeat_the_secret() {
    let (server, received) = serve(vec![
        "400 Bad Request\n\n{\"error\":\"invalid_grant\",\"error_description\":\"rt-velho e s3gredo não valem\"}"
            .to_owned(),
        "500 Internal Server Error\n\nrt-velho".to_owned(),
    ]);
    let mut config = config(&server);
    config.client_secret = "s3gredo".to_owned();
    let refusal = block_on(client(&config).refresh("rt-velho")).unwrap_err();
    assert!(refusal.is_final);
    assert!(!refusal.message.contains("s3gredo") && !refusal.message.contains("rt-velho"));
    let failure = block_on(client(&config).refresh("rt-velho")).unwrap_err();
    assert!(!failure.is_final);
    assert_eq!(failure.message, "O servidor do token respondeu 500.");
    received.join().unwrap();
}

#[test]
fn a_refresh_keeps_the_old_refresh_token_when_there_is_no_other() {
    let (server, received) = serve(vec![ok(r#"{"access_token":"novo"}"#)]);
    let token = block_on(client(&config(&server)).refresh("rt-1")).unwrap();
    assert_eq!(token.refresh_token.as_deref(), Some("rt-1"));
    assert_eq!(token.expires_at, None);
    assert!(received.join().unwrap()[0].contains("grant_type=refresh_token"));
}

#[test]
fn the_expiry_comes_from_the_jwt_when_the_server_does_not_say() {
    let payload = URL_SAFE_NO_PAD.encode(r#"{"exp":1900000000}"#);
    let body = format!(r#"{{"access_token":"cabeca.{payload}.assinatura"}}"#);
    let token = parse_token(200, body.as_bytes(), 0).unwrap();
    assert_eq!(token.expires_at, Some(1_900_000_000));
    assert!(token.is_fresh(1_899_999_000) && !token.is_fresh(1_899_999_980));
}

#[test]
fn tokens_that_cannot_be_used_are_refused() {
    for body in [
        "",
        "<html>",
        r#"{"access_token":""}"#,
        r#"{"access_token":"a\r\nX-Outro: 1"}"#,
        r#"{"access_token":"a","token_type":"mac"}"#,
    ] {
        assert!(parse_token(200, body.as_bytes(), 0).is_err(), "{body}");
    }
}

#[test]
fn missing_values_are_named_and_only_the_secret_can_wait() {
    let mut base = Environment::new("base", "Base");
    base.variables.push(Variable {
        name: "authUrl".to_owned(),
        value: "http://localhost:1".to_owned(),
        ..Default::default()
    });
    let scope = Scope::build(Some(&base), None, &NoValues);
    let mut config = config("{{authUrl}}");
    config.client_secret = "{{clientSecret}}".to_owned();
    let waiting = Client::resolve(&config, &scope).unwrap();
    let refusal = block_on(waiting.refresh("rt")).unwrap_err();
    assert!(
        refusal.message.contains("clientSecret"),
        "{}",
        refusal.message
    );

    config.client_secret = "outro".to_owned();
    assert_eq!(
        Client::resolve(&config, &scope).unwrap().key(),
        waiting.key()
    );
    config.client_id = "{{clientId}}".to_owned();
    let error = Client::resolve(&config, &scope).err().unwrap();
    assert!(error.contains("clientId"), "{error}");
}

#[test]
fn debug_text_has_no_token() {
    let token = Token {
        access_token: "at-secreto".to_owned(),
        refresh_token: Some("rt-secreto".to_owned()),
        expires_at: None,
    };
    assert!(!format!("{token:?}").contains("secreto"));
}
