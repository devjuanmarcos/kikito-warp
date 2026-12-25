//! Auth tab of the API client and the OAuth 2.0 login behind it.

use futures::FutureExt;
use futures::future::BoxFuture;
use warp_core::ui::Icon;
use warpui::r#async::SpawnedFutureHandle;
use warpui::elements::new_scrollable::{ScrollableAppearance, SingleAxisConfig};
use warpui::elements::{
    Border, ChildView, Container, Element, Expanded, Fill as ElementFill, NewScrollable,
    ParentElement, ScrollbarWidth,
};
use warpui::{AppContext, ViewContext, ViewHandle};
use warpui_extras::secure_storage::AppContextExt;

use super::model::{
    OAuth2ClientAuth, OAuth2Config, OAuth2Grant, RequestAuth, Variable, VariableKind,
};
use super::oauth::{self, Client, Login, Token};
use super::session::{Session, place};
use super::storage;
use super::variables::referenced_names;
use super::view::{
    ApiClientAction, ApiClientView, AuthKind, MenuKind, code_text, secret_key, set_line,
};
use super::view_request::{below_left, with_menu};
use super::view_style::{
    ButtonKind, ERROR_TEXT, MenuEntry, MenuItem, PASS_TEXT, button, by_width, column, dot, field,
    fixed_width, label, menu, paragraph, radius, rgb, row, spacer, strong, wrapping_row,
};
use crate::appearance::Appearance;
use crate::editor::EditorView;

/// Below this width the buttons of the login go under its text.
const STACKED_LOGIN: f32 = 640.;
const LABEL_WIDTH: f32 = 96.;
const WARNING_TEXT: u32 = 0xF0C062;
const CLIENT_SECRET: &str = "clientSecret";

/// Fields of an OAuth 2.0 configuration.
pub(super) struct OAuth2Form {
    grant: OAuth2Grant,
    client_auth: OAuth2ClientAuth,
    authorize_url: ViewHandle<EditorView>,
    token_url: ViewHandle<EditorView>,
    client_id: ViewHandle<EditorView>,
    client_secret: ViewHandle<EditorView>,
    scope: ViewHandle<EditorView>,
    audience: ViewHandle<EditorView>,
    redirect_url: ViewHandle<EditorView>,
}

impl OAuth2Form {
    pub(super) fn new(ctx: &mut ViewContext<ApiClientView>) -> Self {
        let mut line =
            |placeholder: &str| ApiClientView::single_line(ctx, placeholder, true, false);
        Self {
            grant: OAuth2Grant::default(),
            client_auth: OAuth2ClientAuth::default(),
            authorize_url: line("https://login.exemplo.com/authorize"),
            token_url: line("https://login.exemplo.com/token"),
            client_id: line("{{clientId}}"),
            scope: line("openid profile"),
            audience: line("opcional"),
            redirect_url: line("http://127.0.0.1/callback, em uma porta livre"),
            client_secret: ApiClientView::password_line(ctx, "vazio para cliente público"),
        }
    }

    pub(super) fn editors(&self) -> [&ViewHandle<EditorView>; 7] {
        [
            &self.authorize_url,
            &self.token_url,
            &self.client_id,
            &self.client_secret,
            &self.scope,
            &self.audience,
            &self.redirect_url,
        ]
    }

    pub(super) fn config(&self, app: &AppContext) -> OAuth2Config {
        let text =
            |editor: &ViewHandle<EditorView>| editor.as_ref(app).buffer_text(app).trim().to_owned();
        OAuth2Config {
            grant: self.grant,
            authorize_url: text(&self.authorize_url),
            token_url: text(&self.token_url),
            client_id: text(&self.client_id),
            client_secret: text(&self.client_secret),
            scope: text(&self.scope),
            audience: text(&self.audience),
            redirect_url: text(&self.redirect_url),
            client_auth: self.client_auth,
        }
    }

    pub(super) fn load(&mut self, config: &OAuth2Config, ctx: &mut ViewContext<ApiClientView>) {
        self.grant = config.grant;
        self.client_auth = config.client_auth;
        for (editor, text) in [
            (&self.authorize_url, &config.authorize_url),
            (&self.token_url, &config.token_url),
            (&self.client_id, &config.client_id),
            (&self.client_secret, &config.client_secret),
            (&self.scope, &config.scope),
            (&self.audience, &config.audience),
            (&self.redirect_url, &config.redirect_url),
        ] {
            set_line(editor, text, ctx);
        }
    }
}

/// `config` as [`OAuth2Form::config`] gives it back.
pub(super) fn trimmed(config: &OAuth2Config) -> OAuth2Config {
    let text = |text: &str| text.trim().to_owned();
    OAuth2Config {
        grant: config.grant,
        authorize_url: text(&config.authorize_url),
        token_url: text(&config.token_url),
        client_id: text(&config.client_id),
        client_secret: text(&config.client_secret),
        scope: text(&config.scope),
        audience: text(&config.audience),
        redirect_url: text(&config.redirect_url),
        client_auth: config.client_auth,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LoginStep {
    /// The user is in the browser.
    Waiting,
    /// A token was asked for without the browser.
    Asking,
    Failed(String),
}

/// Last attempt to get a token through the Auth tab.
pub(super) struct LoginAttempt {
    id: u64,
    place: String,
    key: String,
    pub(super) step: LoginStep,
    task: Option<SpawnedFutureHandle>,
}

impl LoginAttempt {
    pub(super) fn abort(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

/// What the strip of the Auth tab says.
struct LoginStatus {
    color: u32,
    title: String,
    detail: String,
    actions: Vec<(&'static str, ButtonKind, ApiClientAction)>,
}

pub(super) fn time_left(seconds: i64) -> String {
    match seconds {
        ..60 => "menos de 1 min".to_owned(),
        60..3600 => format!("{} min", seconds / 60),
        3600..86_400 => format!("{} h", seconds / 3600),
        86_400.. => format!("{} dias", seconds / 86_400),
    }
}

impl ApiClientView {
    pub(super) fn place(&self) -> Option<String> {
        let collection = self.collection.as_ref()?;
        Some(place(&collection.slug, &self.active_environment))
    }

    pub(super) fn session(&self) -> Option<Session> {
        let collection = self.collection.as_ref()?;
        Some(Session::new(
            self.project_path.clone(),
            &collection.slug,
            &self.active_environment,
        ))
    }

    /// Finds which stored token the open request uses. Reads the secure storage, so it does not
    /// belong in `render`.
    pub(super) fn refresh_login(&mut self, ctx: &mut ViewContext<Self>) {
        if self.auth_kind != AuthKind::OAuth2 {
            return;
        }
        self.login_key =
            Client::resolve(&self.oauth.config(ctx), &self.scope(ctx)).map(|client| client.key());
        ctx.notify();
    }

    fn current_token(&self) -> Option<&Token> {
        self.tokens
            .get(&self.place()?)?
            .get(self.login_key.as_ref().ok()?)
    }

    fn current_attempt(&self) -> Option<&LoginAttempt> {
        let (place, key) = (self.place()?, self.login_key.as_ref().ok()?);
        self.login
            .as_ref()
            .filter(|login| login.place == place && login.key == *key)
    }

    pub(super) fn set_oauth_grant(&mut self, grant: OAuth2Grant, ctx: &mut ViewContext<Self>) {
        self.oauth.grant = grant;
        self.refresh_login(ctx);
    }

    pub(super) fn set_oauth_client_auth(
        &mut self,
        client_auth: OAuth2ClientAuth,
        ctx: &mut ViewContext<Self>,
    ) {
        self.oauth.client_auth = client_auth;
        ctx.notify();
    }

    fn attempt(
        &mut self,
        client: &Client,
        step: LoginStep,
        work: BoxFuture<'static, Result<(), String>>,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(place) = self.place() else {
            return;
        };
        self.cancel_login(ctx);
        self.last_login += 1;
        let id = self.last_login;
        let project = self.project_path.clone();
        let task = ctx.spawn(
            async move {
                let result = work.await;
                (result, storage::load_tokens(&project))
            },
            move |view, (result, tokens), ctx| {
                view.tokens = tokens;
                if let Some(login) = view.login.as_mut().filter(|login| login.id == id) {
                    login.task = None;
                    match result {
                        Ok(()) => view.login = None,
                        Err(message) => login.step = LoginStep::Failed(message),
                    }
                }
                ctx.notify();
            },
        );
        self.login = Some(LoginAttempt {
            id,
            place,
            key: client.key(),
            step,
            task: Some(task),
        });
        ctx.notify();
    }

    fn login_failed(&mut self, message: String, ctx: &mut ViewContext<Self>) {
        self.show_toast(message, ctx);
        ctx.notify();
    }

    pub(super) fn log_in(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(session) = self.session() else {
            return;
        };
        self.cancel_login(ctx);
        let started = Client::resolve(&self.oauth.config(ctx), &self.scope(ctx))
            .and_then(|client| Ok((Login::start(client.clone())?, client)));
        let (login, client) = match started {
            Ok(started) => started,
            Err(message) => return self.login_failed(message, ctx),
        };
        if !ctx.try_open_url(login.url()) {
            return self.login_failed("Não foi possível abrir o navegador.".to_owned(), ctx);
        }
        let work = {
            let client = client.clone();
            async move { session.log_in(&client, login).await }.boxed()
        };
        self.attempt(&client, LoginStep::Waiting, work, ctx);
    }

    pub(super) fn cancel_login(&mut self, ctx: &mut ViewContext<Self>) {
        if let Some(mut login) = self.login.take() {
            login.abort();
            ctx.notify();
        }
    }

    pub(super) fn renew_login(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(session) = self.session() else {
            return;
        };
        let client = match Client::resolve(&self.oauth.config(ctx), &self.scope(ctx)) {
            Ok(client) => client,
            Err(message) => return self.login_failed(message, ctx),
        };
        let work = {
            let client = client.clone();
            async move { session.renew(&client).await.map(|_| ()) }.boxed()
        };
        self.attempt(&client, LoginStep::Asking, work, ctx);
    }

    pub(super) fn log_out(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(session) = self.session() else {
            return;
        };
        let client = match Client::resolve(&self.oauth.config(ctx), &self.scope(ctx)) {
            Ok(client) => client,
            Err(message) => return self.login_failed(message, ctx),
        };
        self.cancel_login(ctx);
        let project = self.project_path.clone();
        ctx.spawn(
            async move {
                let result = session.log_out(&client);
                (result, storage::load_tokens(&project))
            },
            |view, (result, tokens), ctx| {
                view.tokens = tokens;
                match result {
                    Ok(()) => view.show_toast("Token apagado deste computador", ctx),
                    Err(error) => view.show_toast(format!("O token não foi apagado: {error}"), ctx),
                }
                ctx.notify();
            },
        );
    }

    /// Moves a client secret typed in the form to the secure storage and leaves a variable in its
    /// place, because the request file goes to git. Returns whether the request can be saved.
    pub(super) fn protect_client_secret(&mut self, ctx: &mut ViewContext<Self>) -> bool {
        let secret = self.oauth.config(ctx).client_secret;
        if self.auth_kind != AuthKind::OAuth2
            || secret.is_empty()
            || !referenced_names(&secret).is_empty()
        {
            return true;
        }
        let Some(collection) = &self.collection else {
            return false;
        };
        let known = self
            .scope(ctx)
            .variables()
            .iter()
            .find(|variable| {
                variable.kind == VariableKind::Secret && variable.value.as_ref() == Some(&secret)
            })
            .map(|variable| variable.name.clone());
        let name = match known {
            Some(name) => name,
            None => {
                let Some(mut base) = collection.base_environment().cloned() else {
                    return false;
                };
                let is_free = |name: &String| {
                    collection
                        .environments
                        .iter()
                        .all(|environment| environment.variable(name).is_none())
                };
                let name = std::iter::once(CLIENT_SECRET.to_owned())
                    .chain((2..).map(|n| format!("{CLIENT_SECRET}{n}")))
                    .find(is_free)
                    .unwrap_or_default();
                let key = secret_key(&self.project_key(), &base.id, &name);
                if let Err(error) = ctx.secure_storage().write_value(&key, &secret) {
                    self.show_toast(
                        format!("Não salva: o client secret não coube no Cofre ({error})"),
                        ctx,
                    );
                    return false;
                }
                base.variables.push(Variable {
                    name: name.clone(),
                    secret: true,
                    ..Default::default()
                });
                self.persist_environment(base, None, ctx);
                name
            }
        };
        set_line(&self.oauth.client_secret, &format!("{{{{{name}}}}}"), ctx);
        true
    }

    fn login_status(&self) -> LoginStatus {
        let environment = self.active_environment_name();
        let with_browser = self.oauth.grant == OAuth2Grant::AuthorizationCode;
        let neutral = 0x8A8A94;
        let log_in = |text, kind| (text, kind, ApiClientAction::LogIn);
        let renew = |text, kind| (text, kind, ApiClientAction::RenewLogin);
        if let Err(message) = &self.login_key {
            return LoginStatus {
                color: neutral,
                title: "Falta preencher o login".to_owned(),
                detail: message.clone(),
                actions: Vec::new(),
            };
        }
        match self.current_attempt().map(|login| &login.step) {
            Some(LoginStep::Waiting) => {
                return LoginStatus {
                    color: WARNING_TEXT,
                    title: "Esperando o login no navegador…".to_owned(),
                    detail: "Termine de entrar na página que abriu. O Kikito percebe sozinho."
                        .to_owned(),
                    actions: vec![(
                        "Cancelar",
                        ButtonKind::Outline,
                        ApiClientAction::CancelLogIn,
                    )],
                };
            }
            Some(LoginStep::Asking) => {
                return LoginStatus {
                    color: WARNING_TEXT,
                    title: "Pedindo um token…".to_owned(),
                    detail: String::new(),
                    actions: vec![(
                        "Cancelar",
                        ButtonKind::Outline,
                        ApiClientAction::CancelLogIn,
                    )],
                };
            }
            Some(LoginStep::Failed(message)) => {
                return LoginStatus {
                    color: ERROR_TEXT,
                    title: "O login não terminou".to_owned(),
                    detail: message.clone(),
                    actions: vec![if with_browser {
                        log_in("Tentar de novo", ButtonKind::Primary)
                    } else {
                        renew("Tentar de novo", ButtonKind::Primary)
                    }],
                };
            }
            None => {}
        }
        let log_out = ("Sair", ButtonKind::Outline, ApiClientAction::LogOut);
        let Some(token) = self.current_token() else {
            return LoginStatus {
                color: neutral,
                title: format!("Sem token em {environment}"),
                detail: if with_browser {
                    "Entre uma vez; depois o Kikito renova o token sozinho."
                } else {
                    "O Kikito pede um ao enviar."
                }
                .to_owned(),
                actions: vec![if with_browser {
                    log_in("Entrar pelo navegador", ButtonKind::Primary)
                } else {
                    renew("Pedir agora", ButtonKind::Outline)
                }],
            };
        };
        let renews = !with_browser || token.refresh_token.is_some();
        let mut actions = Vec::new();
        if renews {
            actions.push(renew("Renovar agora", ButtonKind::Outline));
        }
        let now = oauth::now();
        if token.is_fresh(now) {
            if with_browser {
                actions.push(log_in("Entrar de novo", ButtonKind::Outline));
            }
            actions.push(log_out);
            let validity = match token.expires_at {
                Some(expires_at) => format!("Expira em {}", time_left(expires_at - now)),
                None => "O servidor não disse até quando vale".to_owned(),
            };
            return LoginStatus {
                color: PASS_TEXT,
                title: format!("Token de {environment} ativo"),
                detail: if renews {
                    format!("{validity} · renova sozinho antes de enviar")
                } else {
                    validity
                },
                actions,
            };
        }
        if with_browser {
            let kind = if renews {
                ButtonKind::Outline
            } else {
                ButtonKind::Primary
            };
            actions.push(log_in("Entrar de novo", kind));
        }
        actions.push(log_out);
        LoginStatus {
            color: WARNING_TEXT,
            title: format!("Token vencido em {environment}"),
            detail: if renews {
                "Renova sozinho ao enviar."
            } else {
                "O servidor não deu renovação: entre de novo."
            }
            .to_owned(),
            actions,
        }
    }

    fn login_strip(&self, appearance: &Appearance, stacked: bool) -> Box<dyn Element> {
        let theme = appearance.theme();
        let status = self.login_status();
        let mut texts = column().with_spacing(2.);
        texts.add_child(strong(
            appearance,
            status.title,
            12.,
            theme.main_text_color(theme.surface_1()),
        ));
        if !status.detail.is_empty() {
            texts.add_child(paragraph(
                appearance,
                status.detail,
                11.,
                theme.sub_text_color(theme.surface_1()),
            ));
        }
        let mut line = row().with_spacing(10.);
        line.add_child(dot(rgb(status.color), 8.));
        line.add_child(Expanded::new(1., texts.finish()).finish());
        let buttons: Vec<Box<dyn Element>> = status
            .actions
            .into_iter()
            .enumerate()
            .map(|(index, (text, kind, action))| {
                button(
                    appearance,
                    ("login-action", index as u64),
                    text,
                    None,
                    kind,
                    26.,
                    true,
                    action,
                )
            })
            .collect();
        let mut content = column().with_spacing(8.);
        if stacked && !buttons.is_empty() {
            content.add_child(line.finish());
            content.add_child(
                wrapping_row()
                    .with_spacing(8.)
                    .with_run_spacing(6.)
                    .with_children(buttons)
                    .finish(),
            );
        } else {
            line.extend(buttons);
            content.add_child(line.finish());
        }
        Container::new(content.finish())
            .with_uniform_padding(10.)
            .with_background(theme.surface_1())
            .with_border(Border::all(1.).with_border_fill(theme.outline()))
            .with_corner_radius(radius(5.))
            .finish()
    }

    fn labeled(
        &self,
        appearance: &Appearance,
        text: &str,
        editor: &ViewHandle<EditorView>,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let mut line = row().with_spacing(8.);
        line.add_child(fixed_width(
            label(
                appearance,
                text,
                12.,
                theme.sub_text_color(theme.background()),
            ),
            LABEL_WIDTH,
        ));
        line.add_child(
            Expanded::new(1., field(theme, ChildView::new(editor).finish(), 30.)).finish(),
        );
        line.finish()
    }

    /// Buttons of which one is on.
    fn choice(
        &self,
        appearance: &Appearance,
        key: &'static str,
        text: &str,
        options: Vec<(&'static str, bool, ApiClientAction)>,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let mut line = wrapping_row().with_spacing(8.).with_run_spacing(6.);
        line.add_child(fixed_width(
            label(
                appearance,
                text,
                12.,
                theme.sub_text_color(theme.background()),
            ),
            LABEL_WIDTH,
        ));
        for (index, (text, on, action)) in options.into_iter().enumerate() {
            let kind = if on {
                ButtonKind::OutlineOn
            } else {
                ButtonKind::Outline
            };
            line.add_child(button(
                appearance,
                (key, index as u64),
                text,
                None,
                kind,
                26.,
                true,
                action,
            ));
        }
        line.finish()
    }

    fn oauth_fields(&self, appearance: &Appearance, app: &AppContext) -> Vec<Box<dyn Element>> {
        let theme = appearance.theme();
        let hint = theme.hint_text_color(theme.background());
        let form = &self.oauth;
        let with_browser = form.grant == OAuth2Grant::AuthorizationCode;
        let mut fields = vec![
            self.choice(
                appearance,
                "oauth-grant",
                "Fluxo",
                OAuth2Grant::ALL
                    .into_iter()
                    .map(|grant| {
                        (
                            grant.label(),
                            grant == form.grant,
                            ApiClientAction::SetOAuthGrant(grant),
                        )
                    })
                    .collect(),
            ),
            by_width(
                STACKED_LOGIN,
                self.login_strip(appearance, true),
                self.login_strip(appearance, false),
            ),
        ];
        if with_browser {
            fields.push(self.labeled(appearance, "URL de login", &form.authorize_url));
        }
        fields.push(self.labeled(appearance, "URL do token", &form.token_url));
        fields.push(self.labeled(appearance, "Client ID", &form.client_id));
        fields.push(self.labeled(appearance, "Client secret", &form.client_secret));
        let secret = form.client_secret.as_ref(app).buffer_text(app);
        if !secret.trim().is_empty() {
            let names = referenced_names(&secret);
            // The field hides what is in it, and a name is not a secret.
            fields.push(paragraph(
                appearance,
                if names.is_empty() {
                    "Ao salvar, o secret vai para o Cofre e uma variável fica no lugar.".to_owned()
                } else {
                    format!("O secret vem da variável {}.", names.join(", "))
                },
                11.,
                hint,
            ));
            fields.push(
                self.choice(
                    appearance,
                    "oauth-client-auth",
                    "Enviar em",
                    OAuth2ClientAuth::ALL
                        .into_iter()
                        .map(|client_auth| {
                            (
                                client_auth.label(),
                                client_auth == form.client_auth,
                                ApiClientAction::SetOAuthClientAuth(client_auth),
                            )
                        })
                        .collect(),
                ),
            );
        }
        fields.push(self.labeled(appearance, "Escopos", &form.scope));
        fields.push(self.labeled(appearance, "Audience", &form.audience));
        if with_browser {
            fields.push(self.labeled(appearance, "Retorno", &form.redirect_url));
        }
        fields.push(paragraph(
            appearance,
            if with_browser {
                "O login abre no seu navegador. O token fica só neste computador, um por ambiente, e nunca aparece na tela."
            } else {
                "O token fica só neste computador, um por ambiente, e nunca aparece na tela."
            },
            11.,
            hint,
        ));
        fields
    }

    pub(super) fn auth_tab(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        let theme = appearance.theme();
        let sub = theme.sub_text_color(theme.background());
        let hint = theme.hint_text_color(theme.background());
        let kind = self.auth_kind;
        let open = self.open_menu == Some(MenuKind::AuthKind);
        let mut content = column().with_spacing(10.);
        let mut selector = row().with_spacing(8.);
        selector.add_child(fixed_width(
            label(appearance, "Tipo", 12., sub),
            LABEL_WIDTH,
        ));
        selector.add_child(with_menu(
            button(
                appearance,
                ("auth-kind", 0),
                kind.label(),
                Some(Icon::ChevronDown),
                if open {
                    ButtonKind::OutlineOn
                } else {
                    ButtonKind::Outline
                },
                26.,
                true,
                ApiClientAction::ToggleMenu(MenuKind::AuthKind),
            ),
            open,
            || {
                let entries = AuthKind::ALL
                    .iter()
                    .map(|candidate| {
                        MenuEntry::Item(
                            MenuItem::new(
                                candidate.label(),
                                Some(ApiClientAction::SetAuthKind(*candidate)),
                            )
                            .checked(*candidate == kind),
                        )
                    })
                    .collect();
                menu(
                    appearance,
                    "auth-kind-menu",
                    240.,
                    entries,
                    ApiClientAction::CloseMenus,
                )
            },
            below_left(),
        ));
        selector.add_child(spacer());
        content.add_child(selector.finish());
        match kind {
            AuthKind::None => content.add_child(paragraph(
                appearance,
                "Nenhum header de autenticação é adicionado.",
                12.,
                sub,
            )),
            AuthKind::Bearer => {
                content.add_child(self.labeled(appearance, "Token", &self.auth_primary));
                content.add_child(paragraph(
                    appearance,
                    "Enviado como Authorization: Bearer <token>. Guarde o token como segredo do Cofre nas variáveis e use {{token}} aqui.",
                    11.,
                    hint,
                ));
            }
            AuthKind::Basic => {
                content.add_child(self.labeled(appearance, "Usuário", &self.auth_primary));
                content.add_child(self.labeled(appearance, "Senha", &self.auth_secondary));
                content.add_child(paragraph(
                    appearance,
                    "Enviado como Authorization: Basic <base64>. Prefira {{password}} vindo de um segredo do Cofre.",
                    11.,
                    hint,
                ));
            }
            AuthKind::OAuth2 => content.extend(self.oauth_fields(appearance, app)),
        }
        let headers = code_text(&self.headers_editor, app);
        if kind != AuthKind::None
            && headers.lines().any(|line| {
                line.trim_start()
                    .to_lowercase()
                    .starts_with("authorization")
            })
        {
            content.add_child(paragraph(
                appearance,
                "Há um header Authorization na aba Headers: ele tem prioridade.",
                11.,
                rgb(WARNING_TEXT),
            ));
        }
        NewScrollable::vertical(
            SingleAxisConfig::Clipped {
                handle: self.auth_scroll.clone(),
                child: Container::new(content.finish())
                    .with_padding_left(16.)
                    .with_padding_right(12.)
                    .with_padding_top(10.)
                    .with_padding_bottom(10.)
                    .finish(),
            },
            sub.into(),
            theme.font_color(theme.background()).into(),
            ElementFill::None,
        )
        .with_vertical_scrollbar(ScrollableAppearance::new(ScrollbarWidth::Auto, true))
        .finish()
    }

    /// Whether the open request gets its token only when it is sent.
    pub(super) fn has_login(&self) -> bool {
        self.auth_kind == AuthKind::OAuth2
    }

    pub(super) fn oauth_auth(&self, app: &AppContext) -> RequestAuth {
        RequestAuth::OAuth2(self.oauth.config(app))
    }
}

#[cfg(test)]
#[path = "view_auth_tests.rs"]
mod tests;
