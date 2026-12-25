//! GraphQL part of the Body tab: query, variables and the schema read from the server.

use warp_core::ui::Icon;
use warp_editor::content::buffer::InitialBufferState;
use warpui::r#async::SpawnedFutureHandle;
use warpui::elements::{ChildView, Container, Element, ParentElement};
use warpui::{AppContext, ViewContext};

use super::graphql::{self, Schema};
use super::view::{ApiClientAction, ApiClientView, code_text, now, set_code};
use super::view_style::{ButtonKind, button, by_width, label, row, spacer, wrapping_row};
use super::{format, http};
use crate::appearance::Appearance;

/// Below this width the buttons may take two lines.
const NARROW_TOOLBAR: f32 = 660.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum GraphqlPart {
    #[default]
    Query,
    Variables,
    Schema,
}

impl GraphqlPart {
    const ALL: [GraphqlPart; 3] = [
        GraphqlPart::Query,
        GraphqlPart::Variables,
        GraphqlPart::Schema,
    ];

    fn label(self) -> &'static str {
        match self {
            GraphqlPart::Query => "Consulta",
            GraphqlPart::Variables => "Variáveis",
            GraphqlPart::Schema => "Esquema",
        }
    }
}

/// What a server answered when asked for its schema.
pub(super) struct SchemaRead {
    result: Result<Schema, String>,
    /// Unix seconds.
    at: i64,
}

pub(super) struct SchemaReading {
    key: String,
    task: SpawnedFutureHandle,
}

impl SchemaReading {
    pub(super) fn abort(&self) {
        self.task.abort();
    }
}

impl ApiClientView {
    /// Key of [`Self::schemas`] for the open request: another address or environment may have
    /// another schema.
    fn schema_key(&self, app: &AppContext) -> String {
        let url = self.url_editor.as_ref(app).buffer_text(app);
        format!("{}\u{0}{}", self.active_environment, url.trim())
    }

    fn current_schema(&self, app: &AppContext) -> Option<&SchemaRead> {
        self.schemas.get(&self.schema_key(app))
    }

    fn is_reading_schema(&self, app: &AppContext) -> bool {
        self.schema_reading
            .as_ref()
            .is_some_and(|reading| reading.key == self.schema_key(app))
    }

    pub(super) fn select_graphql_part(&mut self, part: GraphqlPart, ctx: &mut ViewContext<Self>) {
        self.graphql_part = part;
        match part {
            GraphqlPart::Query | GraphqlPart::Variables => {}
            GraphqlPart::Schema => self.refresh_schema_view(ctx),
        }
        ctx.notify();
    }

    pub(super) fn refresh_schema_view(&mut self, ctx: &mut ViewContext<Self>) {
        let text = self
            .current_schema(ctx)
            .and_then(|read| read.result.as_ref().ok())
            .map(|schema| schema.text.clone())
            .unwrap_or_default();
        self.schema_editor.update(ctx, |editor, ctx| {
            editor.reset(InitialBufferState::plain_text(&text), ctx)
        });
    }

    /// Asks the server of the open request for its schema, with the login of the request.
    pub(super) fn read_schema(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(session) = self.session() else {
            return;
        };
        if let Some(reading) = self.schema_reading.take() {
            reading.abort();
        }
        let key = self.schema_key(ctx);
        let request = graphql::schema_request(&self.current_request(ctx));
        let scope = self.scope(ctx);
        self.graphql_part = GraphqlPart::Schema;
        let prepared = match http::prepare(&request, &scope) {
            Ok(prepared) => prepared,
            Err(message) => return self.keep_schema(key, Err(message), ctx),
        };
        let task = {
            let key = key.clone();
            ctx.spawn(
                async move {
                    let sent = session
                        .send(&request.auth, &scope, prepared, http::REQUEST_TIMEOUT)
                        .await;
                    let result = sent
                        .result
                        .and_then(|response| graphql::read_schema(&response));
                    let mut hidden = scope;
                    sent.hidden.iter().for_each(|value| hidden.hide(value));
                    result.map_err(|error| hidden.redact(&error))
                },
                move |view, result, ctx| {
                    view.schema_reading = None;
                    view.keep_schema(key, result, ctx);
                },
            )
        };
        self.schema_reading = Some(SchemaReading { key, task });
        self.refresh_schema_view(ctx);
        ctx.notify();
    }

    fn keep_schema(
        &mut self,
        key: String,
        result: Result<Schema, String>,
        ctx: &mut ViewContext<Self>,
    ) {
        self.schemas.insert(key, SchemaRead { result, at: now() });
        self.refresh_schema_view(ctx);
        ctx.notify();
    }

    pub(super) fn format_graphql_variables(&mut self, ctx: &mut ViewContext<Self>) {
        let text = code_text(&self.graphql_variables_editor, ctx);
        match format::pretty_json(&text) {
            Some(pretty) => set_code(&self.graphql_variables_editor, &pretty, ctx),
            None => self.show_toast("As variáveis não são um JSON válido.", ctx),
        }
    }

    pub(super) fn graphql_body(
        &self,
        appearance: &Appearance,
        app: &AppContext,
        kind_menu: impl Fn() -> Box<dyn Element>,
    ) -> Box<dyn Element> {
        let toolbar = by_width(
            NARROW_TOOLBAR,
            self.graphql_toolbar(appearance, app, kind_menu(), true),
            self.graphql_toolbar(appearance, app, kind_menu(), false),
        );
        let toolbar = Container::new(toolbar).with_padding_bottom(6.).finish();
        let failure = self
            .current_schema(app)
            .and_then(|read| read.result.as_ref().err());
        let (editor, hint) = match self.graphql_part {
            GraphqlPart::Query => (
                &self.body_editor,
                "Enviado como JSON com query e variables. Use {{variavel}} para as variáveis do ambiente.".to_owned(),
            ),
            GraphqlPart::Variables => (
                &self.graphql_variables_editor,
                "Um objeto JSON, como {\"cliente\": \"{{clienteId}}\"}. Vazio envia sem variáveis.".to_owned(),
            ),
            GraphqlPart::Schema => (
                &self.schema_editor,
                failure.cloned().unwrap_or_else(|| {
                    let environment = self.active_environment_name();
                    format!("Lido do servidor de {environment}, com o mesmo login, headers e cookies da requisição.")
                }),
            ),
        };
        self.editor_with_hint(
            appearance,
            ChildView::new(editor).finish(),
            &hint,
            Some(toolbar),
        )
    }

    fn graphql_toolbar(
        &self,
        appearance: &Appearance,
        app: &AppContext,
        kind_menu: Box<dyn Element>,
        narrow: bool,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let mut items = vec![kind_menu];
        for part in GraphqlPart::ALL {
            let is_selected = part == self.graphql_part;
            items.push(button(
                appearance,
                ("graphql-part", part as u64),
                part.label(),
                None,
                if is_selected {
                    ButtonKind::OutlineOn
                } else {
                    ButtonKind::Outline
                },
                26.,
                !is_selected,
                ApiClientAction::SelectGraphqlPart(part),
            ));
        }
        if !narrow {
            items.push(spacer());
        }
        let is_reading = self.is_reading_schema(app);
        let read = self.current_schema(app);
        match self.graphql_part {
            GraphqlPart::Query => {}
            GraphqlPart::Variables => items.push(button(
                appearance,
                ("body-format", 0),
                "Formatar",
                None,
                ButtonKind::Outline,
                26.,
                true,
                ApiClientAction::FormatBody,
            )),
            GraphqlPart::Schema => {
                let hint = theme.hint_text_color(theme.background());
                let status = match read {
                    _ if is_reading => Some(label(appearance, "Lendo…", 11., hint)),
                    None | Some(SchemaRead { result: Err(_), .. }) => None,
                    Some(SchemaRead {
                        result: Ok(schema),
                        at,
                    }) => {
                        let types = schema.types;
                        let unit = if types == 1 { "tipo" } else { "tipos" };
                        let at = format::relative_time(now(), *at);
                        Some(label(
                            appearance,
                            format!("{types} {unit} · lido {at}"),
                            11.,
                            hint,
                        ))
                    }
                };
                items.extend(status);
            }
        }
        items.push(button(
            appearance,
            ("graphql-schema", 0),
            if read.is_some_and(|read| read.result.is_ok()) {
                "Ler de novo"
            } else {
                "Ler esquema"
            },
            Some(Icon::Refresh),
            ButtonKind::Outline,
            26.,
            !is_reading,
            ApiClientAction::ReadSchema,
        ));
        if narrow {
            let items = items.into_iter().map(|item| {
                Container::new(item)
                    .with_margin_right(8.)
                    .with_margin_bottom(4.)
                    .finish()
            });
            wrapping_row().with_children(items).finish()
        } else {
            row().with_spacing(8.).with_children(items).finish()
        }
    }
}
