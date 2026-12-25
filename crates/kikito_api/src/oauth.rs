//! OAuth 2.0: the browser login (authorization code with PKCE), client credentials and renewal.
//!
//! The browser is the user's own, as RFC 8252 asks, and comes back to a listener on this
//! computer that lives only while the login does.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_compat::Compat;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use futures::StreamExt;
use futures::future::select_all;
use futures::stream::FuturesUnordered;
use rand::RngCore;
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use url::{Host, Url, form_urlencoded};

use super::http;
use super::model::{OAuth2ClientAuth, OAuth2Config, OAuth2Grant};
use super::variables::{REDACTED, Scope};

/// How long the user has to finish the login in the browser.
pub const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// A token this close to the end may expire on the way to the server.
const EXPIRY_MARGIN: i64 = 30;
const DEFAULT_PATH: &str = "/callback";
const ANSWER_LIMIT: usize = 1024 * 1024;
const MAX_REASON: usize = 300;
const MAX_CALLBACK_HEAD: usize = 16 * 1024;
const CALLBACK_READ_TIMEOUT: Duration = Duration::from_secs(10);
/// Browsers open spare connections; more than this is not a browser.
const MAX_CONNECTIONS: usize = 16;

/// Tokens by place (see `session::place`) and then by [`Client::key`].
pub type TokenStore = BTreeMap<String, BTreeMap<String, Token>>;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    pub access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// Unix seconds; `None` when the server does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Token")
            .field("renews", &self.refresh_token.is_some())
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

impl Token {
    pub fn is_fresh(&self, now: i64) -> bool {
        self.expires_at
            .is_none_or(|expires_at| now + EXPIRY_MARGIN < expires_at)
    }
}

/// Unix seconds.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

/// Why the token endpoint gave no token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The server answered that the code or the refresh token is no longer good.
    pub is_final: bool,
    pub message: String,
}

impl From<String> for Refusal {
    fn from(message: String) -> Self {
        Self {
            is_final: false,
            message,
        }
    }
}

/// An [`OAuth2Config`] with its variables resolved.
#[derive(Clone, PartialEq, Eq)]
pub struct Client {
    pub grant: OAuth2Grant,
    authorize_url: String,
    token_url: String,
    client_id: String,
    /// `Err` names the variables without a value: a stored token works without them.
    client_secret: Result<String, String>,
    scope: String,
    audience: String,
    redirect_url: String,
    client_auth: OAuth2ClientAuth,
}

impl Client {
    pub fn resolve(config: &OAuth2Config, scope: &Scope) -> Result<Self, String> {
        let mut undefined = Vec::new();
        let mut resolve = |text: &str| {
            let substituted = scope.substitute(text.trim());
            for name in substituted.undefined {
                if !undefined.contains(&name) {
                    undefined.push(name);
                }
            }
            substituted.text
        };
        let client = Self {
            grant: config.grant,
            authorize_url: resolve(&config.authorize_url),
            token_url: resolve(&config.token_url),
            client_id: resolve(&config.client_id),
            scope: resolve(&config.scope),
            audience: resolve(&config.audience),
            redirect_url: resolve(&config.redirect_url),
            client_secret: {
                let secret = scope.substitute(config.client_secret.trim());
                if secret.undefined.is_empty() {
                    Ok(secret.text)
                } else {
                    Err(secret.undefined.join(", "))
                }
            },
            client_auth: config.client_auth,
        };
        if !undefined.is_empty() {
            return Err(format!(
                "Faltam valores para o login OAuth 2.0: {}.",
                undefined.join(", ")
            ));
        }
        web_address(&client.token_url, "URL do token")?;
        if client.client_id.is_empty() {
            return Err("Preencha o Client ID do login OAuth 2.0.".to_owned());
        }
        Ok(client)
    }

    /// What tells one login from another. The secret stays out of it: changing the secret does
    /// not end a login, and agents use a login without knowing the secret.
    pub fn key(&self) -> String {
        let grant = match self.grant {
            OAuth2Grant::AuthorizationCode => "code",
            OAuth2Grant::ClientCredentials => "client",
        };
        let identity = json!([
            grant,
            self.authorize_url,
            self.token_url,
            self.client_id,
            self.scope,
            self.audience
        ]);
        URL_SAFE_NO_PAD.encode(Sha256::digest(identity.to_string()))
    }

    pub async fn client_credentials(&self) -> Result<Token, Refusal> {
        let mut form = vec![("grant_type", "client_credentials")];
        if !self.scope.is_empty() {
            form.push(("scope", &self.scope));
        }
        if !self.audience.is_empty() {
            form.push(("audience", &self.audience));
        }
        self.request_token(form).await
    }

    pub async fn refresh(&self, refresh_token: &str) -> Result<Token, Refusal> {
        let mut token = self
            .request_token(vec![
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
            ])
            .await?;
        // Without a new one the old one goes on.
        token
            .refresh_token
            .get_or_insert_with(|| refresh_token.to_owned());
        Ok(token)
    }

    async fn exchange(
        &self,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
    ) -> Result<Token, Refusal> {
        self.request_token(vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", verifier),
        ])
        .await
    }

    async fn request_token(&self, form: Vec<(&str, &str)>) -> Result<Token, Refusal> {
        let mut form: Vec<(&str, &str)> = form;
        let secret = self.client_secret.as_deref().map_err(|names| {
            format!("Falta o valor de {names}, o client secret do login OAuth 2.0.")
        })?;
        let mut request = http::client()
            .post(&self.token_url)
            .header("Accept", "application/json")
            .header("Content-Type", "application/x-www-form-urlencoded");
        if secret.is_empty() {
            form.push(("client_id", &self.client_id));
        } else {
            match self.client_auth {
                OAuth2ClientAuth::Header => {
                    let encode = |text: &str| -> String {
                        form_urlencoded::byte_serialize(text.as_bytes()).collect()
                    };
                    let credentials = format!("{}:{}", encode(&self.client_id), encode(secret));
                    request = request.header(
                        "Authorization",
                        format!("Basic {}", STANDARD.encode(credentials)),
                    );
                }
                OAuth2ClientAuth::Body => {
                    form.push(("client_id", &self.client_id));
                    form.push(("client_secret", secret));
                }
            }
        }
        let body = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(&form)
            .finish();
        let sent: Vec<&str> = form
            .iter()
            .filter(|(name, _)| matches!(*name, "code" | "code_verifier" | "refresh_token"))
            .map(|(_, value)| *value)
            .chain([secret])
            .filter(|value| !value.is_empty())
            .collect();
        let (status, answer) = Compat::new(async move {
            let describe = |error| http::describe_error(error, http::REQUEST_TIMEOUT);
            let mut response = request.body(body).send().await.map_err(describe)?;
            let mut answer = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(describe)? {
                if http::append_up_to(&mut answer, &chunk, ANSWER_LIMIT) {
                    break;
                }
            }
            Ok::<_, String>((response.status().as_u16(), answer))
        })
        .await?;
        parse_token(status, &answer, now()).map_err(|mut refusal| {
            // Some servers repeat what they received.
            for value in sent {
                refusal.message = refusal.message.replace(value, REDACTED);
            }
            refusal
        })
    }
}

fn web_address(address: &str, name: &str) -> Result<Url, String> {
    if address.is_empty() {
        return Err(format!("Preencha a {name} do login OAuth 2.0."));
    }
    let url = Url::parse(address).map_err(|error| format!("{name} inválida: {error}."))?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err(format!(
            "{name} inválida: precisa começar com http:// ou https://."
        ));
    }
    Ok(url)
}

/// `text` from a server, short and in one line.
fn reason(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_REASON)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn describe_refusal(error: &str, description: Option<&str>) -> String {
    match description.map(reason).filter(|text| !text.is_empty()) {
        Some(description) => format!(
            "O servidor de login recusou: {description} ({})",
            reason(error)
        ),
        None => format!("O servidor de login recusou: {}", reason(error)),
    }
}

fn parse_token(status: u16, body: &[u8], now: i64) -> Result<Token, Refusal> {
    let answer: Value = serde_json::from_slice(body).unwrap_or_default();
    let text = |name: &str| answer.get(name).and_then(Value::as_str);
    if let Some(error) = text("error") {
        return Err(Refusal {
            is_final: error == "invalid_grant",
            message: describe_refusal(error, text("error_description")),
        });
    }
    if !(200..300).contains(&status) {
        return Err(format!("O servidor do token respondeu {status}.").into());
    }
    let access_token = text("access_token")
        .filter(|token| !token.is_empty())
        .ok_or_else(|| "A resposta do servidor não tem access_token.".to_owned())?;
    if !access_token.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err("O token recebido tem caracteres inválidos."
            .to_owned()
            .into());
    }
    if let Some(kind) = text("token_type")
        && !kind.eq_ignore_ascii_case("bearer")
    {
        return Err(format!(
            "O servidor deu um token do tipo {}; só Bearer é aceito.",
            reason(kind)
        )
        .into());
    }
    let lifetime = answer.get("expires_in").and_then(|value| {
        value
            .as_f64()
            .or_else(|| value.as_str()?.trim().parse().ok())
    });
    Ok(Token {
        expires_at: lifetime
            .map(|seconds| now.saturating_add(seconds as i64))
            .or_else(|| jwt_expiry(access_token)),
        access_token: access_token.to_owned(),
        refresh_token: text("refresh_token")
            .filter(|token| !token.is_empty())
            .map(str::to_owned),
    })
}

fn jwt_expiry(token: &str) -> Option<i64> {
    let payload = token.split('.').nth(1)?;
    let payload = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let claims: Value = serde_json::from_slice(&payload).ok()?;
    claims.get("exp")?.as_f64().map(|exp| exp as i64)
}

/// Whether the browser can come back to `address` without leaving this computer.
pub fn is_loopback_redirect(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| {
        url.scheme() == "http"
            && match url.host() {
                Some(Host::Domain(name)) => name == "localhost",
                Some(Host::Ipv4(ip)) => ip.is_loopback(),
                Some(Host::Ipv6(ip)) => ip.is_loopback(),
                None => false,
            }
    })
}

fn random_text() -> String {
    let mut bytes = [0; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn same_text(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0, |all, (a, b)| all | (a ^ b))
            == 0
}

struct Callback {
    listeners: Vec<TcpListener>,
    /// Exactly as sent to the server, which compares it as text.
    redirect_uri: String,
    path: String,
}

impl Callback {
    fn listen(redirect_url: &str) -> Result<Self, String> {
        if !redirect_url.is_empty() && !is_loopback_redirect(redirect_url) {
            return Err(
                "O endereço de retorno precisa ser http://127.0.0.1 ou http://localhost: o login \
                 só volta para este computador."
                    .to_owned(),
            );
        }
        let address = if redirect_url.is_empty() {
            format!("http://127.0.0.1{DEFAULT_PATH}")
        } else {
            redirect_url.to_owned()
        };
        let url = Url::parse(&address).map_err(|error| error.to_string())?;
        if url.query().is_some() || url.fragment().is_some() {
            return Err("O endereço de retorno não pode ter ? nem #.".to_owned());
        }
        let ip = match url.host() {
            Some(Host::Ipv4(ip)) => IpAddr::V4(ip),
            Some(Host::Ipv6(ip)) => IpAddr::V6(ip),
            Some(Host::Domain(_)) | None => IpAddr::V4(Ipv4Addr::LOCALHOST),
        };
        let bind = |ip: IpAddr, port: u16| {
            let listener = TcpListener::bind(SocketAddr::new(ip, port))?;
            listener.set_nonblocking(true)?;
            Ok::<_, std::io::Error>(listener)
        };
        let listener = bind(ip, url.port().unwrap_or_default())
            .map_err(|error| format!("Não foi possível esperar o login em {address}: {error}."))?;
        let port = listener
            .local_addr()
            .map_err(|error| error.to_string())?
            .port();
        let mut listeners = vec![listener];
        // Browsers may try the IPv6 address of this name first.
        if matches!(url.host(), Some(Host::Domain(_))) {
            listeners.extend(bind(IpAddr::V6(Ipv6Addr::LOCALHOST), port).ok());
        }
        let redirect_uri = match (url.port(), url.host_str()) {
            (None, Some(host)) => format!("http://{host}:{port}{}", url.path()),
            (Some(_), _) | (None, None) => address,
        };
        Ok(Self {
            listeners,
            redirect_uri,
            path: url.path().to_owned(),
        })
    }
}

/// What the browser brought.
#[derive(Debug, PartialEq, Eq)]
enum Arrival {
    /// Not the callback, such as the page's icon.
    Elsewhere,
    /// The callback of another login, or a forged one.
    Unknown,
    Code(String),
    Refused(String),
}

/// A browser login in progress.
pub struct Login {
    client: Client,
    callback: Callback,
    url: String,
    state: String,
    verifier: String,
}

impl Login {
    /// Starts to listen; the user then has to open [`url`](Self::url).
    pub fn start(client: Client) -> Result<Self, String> {
        let mut url = web_address(&client.authorize_url, "URL de login")?;
        let callback = Callback::listen(&client.redirect_url)?;
        let (state, verifier) = (random_text(), random_text());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("response_type", "code")
                .append_pair("client_id", &client.client_id)
                .append_pair("redirect_uri", &callback.redirect_uri)
                .append_pair("state", &state)
                .append_pair("code_challenge", &challenge)
                .append_pair("code_challenge_method", "S256");
            if !client.scope.is_empty() {
                query.append_pair("scope", &client.scope);
            }
            if !client.audience.is_empty() {
                query.append_pair("audience", &client.audience);
            }
        }
        Ok(Self {
            url: url.to_string(),
            client,
            callback,
            state,
            verifier,
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// Waits for the browser to come back and trades the code for a token. Dropping it cancels
    /// the login and stops listening.
    pub async fn finish(mut self, timeout: Duration) -> Result<Token, String> {
        let listeners = std::mem::take(&mut self.callback.listeners);
        let code = Compat::new(async {
            tokio::time::timeout(timeout, self.wait_for_code(listeners))
                .await
                .map_err(|_| {
                    "O login não terminou a tempo. Clique em Entrar para tentar de novo.".to_owned()
                })?
        })
        .await?;
        self.client
            .exchange(&code, &self.verifier, &self.callback.redirect_uri)
            .await
            .map_err(|refusal| refusal.message)
    }

    async fn wait_for_code(&self, listeners: Vec<TcpListener>) -> Result<String, String> {
        let listeners = listeners
            .into_iter()
            .map(tokio::net::TcpListener::from_std)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("Não foi possível esperar o login: {error}."))?;
        let mut visits = FuturesUnordered::new();
        loop {
            let next = select_all(listeners.iter().map(|listener| Box::pin(listener.accept())));
            tokio::select! {
                (accepted, _, _) = next => match accepted {
                    Ok((stream, _)) => {
                        if visits.len() < MAX_CONNECTIONS {
                            visits.push(self.receive(stream));
                        }
                    }
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                },
                Some(arrival) = visits.next(), if !visits.is_empty() => match arrival {
                    Some(Arrival::Code(code)) => return Ok(code),
                    Some(Arrival::Refused(reason)) => return Err(reason),
                    Some(Arrival::Elsewhere | Arrival::Unknown) | None => {}
                },
            }
        }
    }

    async fn receive(&self, mut stream: TcpStream) -> Option<Arrival> {
        let head = tokio::time::timeout(CALLBACK_READ_TIMEOUT, read_head(&mut stream))
            .await
            .ok()??;
        let arrival = self.read_callback(&head);
        let (status, title, text) = match &arrival {
            Arrival::Elsewhere => ("404 Not Found", "Nada aqui", "Volte ao Kikito Terminal."),
            Arrival::Unknown => (
                "400 Bad Request",
                "Este login não é o que o Kikito espera",
                "Volte ao Kikito Terminal e clique em Entrar de novo.",
            ),
            Arrival::Code(_) => (
                "200 OK",
                "Login recebido",
                "Pode fechar esta aba e voltar ao Kikito Terminal.",
            ),
            Arrival::Refused(_) => (
                "200 OK",
                "O login não terminou",
                "Volte ao Kikito Terminal para ver o motivo.",
            ),
        };
        // Nothing from the address goes to the page.
        let page = format!(
            "<!doctype html><html lang=\"pt-BR\"><meta charset=\"utf-8\"><title>{title}</title>\
             <body style=\"font:16px system-ui;margin:20vh auto;max-width:28em;text-align:center\">\
             <h1 style=\"font-size:22px\">{title}</h1><p>{text}</p></body></html>"
        );
        let answer = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
             Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\n\
             Connection: close\r\n\r\n{page}",
            page.len()
        );
        // The login goes on even if the browser does not wait for the page.
        let _ = tokio::time::timeout(CALLBACK_READ_TIMEOUT, async {
            stream.write_all(answer.as_bytes()).await?;
            stream.shutdown().await
        })
        .await;
        Some(arrival)
    }

    fn read_callback(&self, head: &str) -> Arrival {
        let mut parts = head.lines().next().unwrap_or_default().split(' ');
        let (Some("GET"), Some(target)) = (parts.next(), parts.next()) else {
            return Arrival::Elsewhere;
        };
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path != self.callback.path {
            return Arrival::Elsewhere;
        }
        let field = |wanted: &str| {
            form_urlencoded::parse(query.as_bytes())
                .find(|(name, _)| name == wanted)
                .map(|(_, value)| value.into_owned())
        };
        if !field("state").is_some_and(|state| same_text(&state, &self.state)) {
            return Arrival::Unknown;
        }
        if let Some(error) = field("error") {
            let description = field("error_description");
            return Arrival::Refused(describe_refusal(&error, description.as_deref()));
        }
        match field("code").filter(|code| !code.is_empty()) {
            Some(code) => Arrival::Code(code),
            None => Arrival::Refused("O servidor de login não mandou o código.".to_owned()),
        }
    }
}

async fn read_head(stream: &mut TcpStream) -> Option<String> {
    let mut head = Vec::new();
    let mut chunk = [0; 2048];
    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 || head.len() + read > MAX_CALLBACK_HEAD {
            return None;
        }
        head.extend_from_slice(&chunk[..read]);
    }
    String::from_utf8(head).ok()
}

#[cfg(test)]
#[path = "oauth_tests.rs"]
mod tests;
