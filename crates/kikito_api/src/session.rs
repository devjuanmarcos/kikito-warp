//! Sends requests with the login of the environment they run in, for the API tab and the agents.

use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

use futures::lock::Mutex;
use url::Url;

use super::cookies::{CookieJar, CookieKey};
use super::http::{self, ApiResponse, PreparedRequest};
use super::model::{OAuth2Grant, RequestAuth};
use super::oauth::{self, Client, Login, Token};
use super::storage;
use super::variables::Scope;

/// Key of an environment in the files that keep logins.
pub fn place(collection: &str, environment: &str) -> String {
    format!("{collection}/{environment}")
}

/// One environment of one collection, with what its servers gave to this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub project: PathBuf,
    pub place: String,
}

pub struct Sent {
    /// The request as it went, credentials and kept cookies included.
    pub prepared: PreparedRequest,
    pub result: Result<ApiResponse, String>,
    /// Values that came from the session and must not be shown.
    pub hidden: Vec<String>,
}

fn sensitive(jar: &CookieJar, now: i64) -> Vec<String> {
    jar.alive(now)
        .filter(|cookie| cookie.is_sensitive())
        .map(|cookie| cookie.value.clone())
        .collect()
}

impl Session {
    pub fn new(project: PathBuf, collection: &str, environment: &str) -> Self {
        Self {
            project,
            place: place(collection, environment),
        }
    }

    /// `prepared` with the token `auth` asks for and the cookies its address gets, and the values
    /// that must not be shown.
    pub(crate) async fn authorize(
        &self,
        auth: &RequestAuth,
        scope: &Scope,
        mut prepared: PreparedRequest,
    ) -> Result<(PreparedRequest, Vec<String>), String> {
        let mut hidden = Vec::new();
        if let Some(token) = self.token_for(auth, scope, &prepared).await? {
            prepared
                .headers
                .push(("Authorization".to_owned(), format!("Bearer {token}")));
            hidden.push(token);
        }
        let (jar, now) = (self.cookies(), oauth::now());
        if let Ok(url) = Url::parse(&prepared.url)
            && prepared.header("cookie").is_none()
            && let Some(cookies) = jar.header_for(&url, now)
        {
            prepared.headers.push(("Cookie".to_owned(), cookies));
        }
        hidden.extend(sensitive(&jar, now));
        Ok((prepared, hidden))
    }

    /// Sends `prepared` with the cookies of the environment, getting or renewing the token `auth`
    /// asks for.
    pub async fn send(
        &self,
        auth: &RequestAuth,
        scope: &Scope,
        prepared: PreparedRequest,
        timeout: Duration,
    ) -> Sent {
        let has_own_cookies = prepared.header("cookie").is_some();
        let (shown, mut hidden) = match self.authorize(auth, scope, prepared.clone()).await {
            Ok(authorized) => authorized,
            Err(error) => {
                return Sent {
                    prepared,
                    result: Err(error),
                    hidden: Vec::new(),
                };
            }
        };
        let mut request = shown.clone();
        if !has_own_cookies {
            // A redirect may need others, so they are chosen again at each step.
            request
                .headers
                .retain(|(name, _)| !name.eq_ignore_ascii_case("cookie"));
        }
        let now = oauth::now();
        let mut jar = self.cookies();
        let mut result = http::execute_with_cookies(request, timeout, Some(&mut jar), now).await;
        hidden.extend(sensitive(&jar, now));
        if let Ok(response) = &result
            && let Err(error) = self.keep_cookies(response, now)
        {
            result = Err(error);
        }
        Sent {
            prepared: shown,
            result,
            hidden,
        }
    }

    pub fn cookies(&self) -> CookieJar {
        storage::load_cookies(&self.project)
            .remove(&self.place)
            .unwrap_or_default()
    }

    /// Repeats what `response` set on the jar as it is now: another request may have changed it
    /// meanwhile.
    fn keep_cookies(&self, response: &ApiResponse, now: i64) -> Result<(), String> {
        let steps = response.cookie_steps();
        if steps.is_empty() {
            return Ok(());
        }
        self.change_cookies(|jar| {
            for (address, headers) in steps {
                if let Ok(url) = Url::parse(address) {
                    headers
                        .iter()
                        .for_each(|header| jar.receive(header, &url, now));
                }
            }
        })
    }

    fn change_cookies(&self, change: impl FnOnce(&mut CookieJar)) -> Result<(), String> {
        storage::update_cookies(&self.project, |cookies| {
            change(cookies.entry(self.place.clone()).or_default());
        })
        .map(|_| ())
        .map_err(|error| format!("Os cookies não foram guardados: {error:#}"))
    }

    pub fn clear_cookies(&self) -> Result<(), String> {
        self.change_cookies(|jar| *jar = CookieJar::default())
    }

    pub fn remove_cookie(&self, key: &CookieKey) -> Result<(), String> {
        self.change_cookies(|jar| jar.remove(key))
    }

    async fn token_for(
        &self,
        auth: &RequestAuth,
        scope: &Scope,
        prepared: &PreparedRequest,
    ) -> Result<Option<String>, String> {
        match auth {
            RequestAuth::OAuth2(config) if prepared.header("authorization").is_none() => {
                let client = Client::resolve(config, scope)?;
                Ok(Some(self.token(&client).await?.access_token))
            }
            RequestAuth::OAuth2(_)
            | RequestAuth::None
            | RequestAuth::Bearer { .. }
            | RequestAuth::Basic { .. } => Ok(None),
        }
    }

    fn stored(&self, client: &Client) -> Option<Token> {
        storage::load_tokens(&self.project)
            .remove(&self.place)?
            .remove(&client.key())
    }

    fn store(&self, client: &Client, token: &Token) -> Result<(), String> {
        storage::update_tokens(&self.project, |tokens| {
            tokens
                .entry(self.place.clone())
                .or_default()
                .insert(client.key(), token.clone());
        })
        .map(|_| ())
        .map_err(|error| format!("O token não foi guardado: {error:#}"))
    }

    /// A token good to use now.
    async fn token(&self, client: &Client) -> Result<Token, String> {
        if let Some(token) = self.stored(client)
            && token.is_fresh(oauth::now())
        {
            return Ok(token);
        }
        self.renewed(client, None).await
    }

    /// Changes the token for a new one, even if it is still good.
    pub async fn renew(&self, client: &Client) -> Result<Token, String> {
        let current = self.stored(client).map(|token| token.access_token);
        self.renewed(client, current.as_deref()).await
    }

    /// A fresh token other than `unwanted`.
    async fn renewed(&self, client: &Client, unwanted: Option<&str>) -> Result<Token, String> {
        // Requests sent together would spend the same refresh token, which works once.
        static RENEWING: LazyLock<Mutex<()>> = LazyLock::new(Mutex::default);
        let _guard = RENEWING.lock().await;
        let usable = |token: &Token| {
            token.is_fresh(oauth::now()) && Some(token.access_token.as_str()) != unwanted
        };
        let stored = self.stored(client);
        if let Some(token) = stored.clone().filter(usable) {
            return Ok(token);
        }
        let token = match client.grant {
            OAuth2Grant::ClientCredentials => client
                .client_credentials()
                .await
                .map_err(|refusal| refusal.message)?,
            OAuth2Grant::AuthorizationCode => {
                let stored = stored.ok_or(
                    "Falta entrar: abra a requisição na aba API, vá em Auth e clique em Entrar \
                     pelo navegador.",
                )?;
                let Some(refresh_token) = &stored.refresh_token else {
                    return Err(
                        "O servidor não deu renovação para este token. Entre de novo pela aba \
                         Auth da requisição."
                            .to_owned(),
                    );
                };
                match client.refresh(refresh_token).await {
                    Ok(token) => token,
                    Err(refusal) => {
                        // The app and the agents' servers are separate processes.
                        if let Some(token) = self.stored(client).filter(usable) {
                            return Ok(token);
                        }
                        if refusal.is_final {
                            let spent = Token {
                                refresh_token: None,
                                ..stored
                            };
                            self.store(client, &spent)?;
                        }
                        return Err(format!(
                            "O token não foi renovado. {} Se continuar, entre de novo pela aba \
                             Auth da requisição.",
                            refusal.message
                        ));
                    }
                }
            }
        };
        self.store(client, &token)?;
        Ok(token)
    }

    /// Finishes a browser login and keeps its token.
    pub async fn log_in(&self, client: &Client, login: Login) -> Result<(), String> {
        let token = login.finish(oauth::LOGIN_TIMEOUT).await?;
        self.store(client, &token)
    }

    pub fn log_out(&self, client: &Client) -> Result<(), String> {
        storage::update_tokens(&self.project, |tokens| {
            if let Some(tokens) = tokens.get_mut(&self.place) {
                tokens.remove(&client.key());
            }
        })
        .map(|_| ())
        .map_err(|error| format!("{error:#}"))
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
