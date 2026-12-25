//! Sends requests with the login of the environment they run in, for the API tab and the agents.

use std::path::PathBuf;
use std::time::Duration;

use futures::lock::Mutex;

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
    /// The request as it went, credentials included.
    pub prepared: PreparedRequest,
    pub result: Result<ApiResponse, String>,
    /// Values that came from the session and must not be shown.
    pub hidden: Vec<String>,
}

impl Session {
    pub fn new(project: PathBuf, collection: &str, environment: &str) -> Self {
        Self {
            project,
            place: place(collection, environment),
        }
    }

    /// Sends `prepared`, getting or renewing the token `auth` asks for.
    pub async fn send(
        &self,
        auth: &RequestAuth,
        scope: &Scope,
        mut prepared: PreparedRequest,
        timeout: Duration,
    ) -> Sent {
        let mut hidden = Vec::new();
        match self.token_for(auth, scope, &prepared).await {
            Ok(None) => {}
            Ok(Some(token)) => {
                prepared
                    .headers
                    .push(("Authorization".to_owned(), format!("Bearer {token}")));
                hidden.push(token);
            }
            Err(error) => {
                return Sent {
                    prepared,
                    result: Err(error),
                    hidden,
                };
            }
        }
        Sent {
            result: http::execute_within(prepared.clone(), timeout).await,
            prepared,
            hidden,
        }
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
        static RENEWING: Mutex<()> = Mutex::new(());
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
