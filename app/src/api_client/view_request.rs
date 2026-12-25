//! Request half of the API client: breadcrumb, URL bar and the Params/Body/Auth/Headers/Testes
//! tabs.

use pathfinder_geometry::vector::vec2f;
use warp_core::ui::Icon;
use warpui::elements::{
    Border, ChildAnchor, ChildView, Container, Element, Expanded, OffsetPositioning, ParentAnchor,
    ParentElement, ParentOffsetBounds, Shrinkable, Stack,
};
use warpui::{AppContext, SingletonEntity};

use super::assertions::assertion_lines;
use super::format::ChatContent;
use super::model::{BodyKind, HttpMethod, RequestRef};
use super::variables::{REDACTED, Scope, ValueSource, referenced_names};
use super::view::{ApiClientAction, ApiClientView, AuthKind, MenuKind, RequestTab, code_text};
use super::view_sidebar::request_menu;
use super::view_style::{
    ButtonKind, ERROR_TEXT, MenuEntry, MenuItem, button, by_width, column, field, fixed_height,
    fixed_width, icon, icon_button, label, max_width, menu, method_color, mono, mono_strong,
    mouse_state, paragraph, rgb, row, spacer, tab, wrapping_row,
};
use super::{agent, storage};
use crate::appearance::Appearance;

/// Below these widths of the request half, its bars drop what is also said elsewhere.
const NARROW_BREADCRUMB: f32 = 760.;
const COMPACT_URL_BAR: f32 = 600.;
const STACKED_URL_BAR: f32 = 440.;

#[derive(Clone, Copy)]
enum UrlLayout {
    Full,
    /// Without the text of the chat button.
    Compact,
    /// With the URL on a line of its own.
    Stacked,
}

/// Values for previews drawn on every frame: secrets are masked instead of read from the vault.
struct PreviewValues<'a> {
    view: &'a ApiClientView,
    environment_id: &'a str,
}

impl ValueSource for PreviewValues<'_> {
    fn secret(&self, _: &str, _: &str) -> Option<String> {
        Some(REDACTED.to_owned())
    }

    fn chained(&self, name: &str) -> Option<String> {
        self.view.chained.get(self.environment_id, name).cloned()
    }
}

fn below_left() -> OffsetPositioning {
    OffsetPositioning::offset_from_parent(
        vec2f(0., 4.),
        ParentOffsetBounds::WindowByPosition,
        ParentAnchor::BottomLeft,
        ChildAnchor::TopLeft,
    )
}

fn below_right() -> OffsetPositioning {
    OffsetPositioning::offset_from_parent(
        vec2f(0., 4.),
        ParentOffsetBounds::WindowByPosition,
        ParentAnchor::BottomRight,
        ChildAnchor::TopRight,
    )
}

/// `anchor` with `overlay` floating under it while `open`.
fn with_menu(
    anchor: Box<dyn Element>,
    open: bool,
    overlay: impl FnOnce() -> Box<dyn Element>,
    positioning: OffsetPositioning,
) -> Box<dyn Element> {
    let mut stack = Stack::new().with_child(anchor);
    if open {
        stack.add_positioned_overlay_child(overlay(), positioning);
    }
    stack.finish()
}

impl ApiClientView {
    /// Variables of `environment_id` (over Base) without touching the secure storage.
    pub(super) fn preview_scope(&self, environment_id: &str) -> Scope {
        let Some(collection) = &self.collection else {
            return Scope::default();
        };
        Scope::build(
            collection.base_environment(),
            collection.environment(environment_id),
            &PreviewValues {
                view: self,
                environment_id,
            },
        )
    }

    pub(super) fn render_request(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let mut content = column();
        content.add_child(by_width(
            NARROW_BREADCRUMB,
            self.breadcrumb(appearance, app, true),
            self.breadcrumb(appearance, app, false),
        ));
        if self.pending_delete {
            content.add_child(self.delete_bar(appearance, app));
        }
        content.add_child(by_width(
            STACKED_URL_BAR,
            self.url_area(appearance, app, UrlLayout::Stacked),
            by_width(
                COMPACT_URL_BAR,
                self.url_area(appearance, app, UrlLayout::Compact),
                self.url_area(appearance, app, UrlLayout::Full),
            ),
        ));
        content.add_child(self.request_tabs(appearance, app));
        content.add_child(Expanded::new(1., self.request_tab_body(appearance, app)).finish());
        Container::new(content.finish())
            .with_background(theme.background())
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish()
    }

    fn breadcrumb(
        &self,
        appearance: &Appearance,
        app: &AppContext,
        narrow: bool,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let sub = theme.sub_text_color(theme.background());
        let hint = theme.hint_text_color(theme.background());
        let slash = || label(appearance, "/", 12., hint);
        let mut bar = row().with_spacing(8.);
        let folder = self
            .selected
            .as_ref()
            .and_then(|reference| self.folder_name(reference));
        if !narrow {
            let collection_name = self
                .collection
                .as_ref()
                .map(|collection| collection.name.clone())
                .unwrap_or_default();
            bar.add_child(max_width(
                label(appearance, collection_name, 12., sub),
                130.,
            ));
            bar.add_child(slash());
            if let Some(folder) = folder {
                bar.add_child(max_width(label(appearance, folder, 12., sub), 130.));
                bar.add_child(slash());
            }
        }
        if self.selected.is_none() {
            let folder = field(theme, ChildView::new(&self.folder_editor).finish(), 26.);
            bar.add_child(if narrow {
                Expanded::new(0.7, folder).finish()
            } else {
                fixed_width(folder, 150.)
            });
            bar.add_child(slash());
        }
        let name = field(theme, ChildView::new(&self.name_editor).finish(), 26.);
        bar.add_child(if narrow {
            Expanded::new(1., name).finish()
        } else {
            fixed_width(name, 220.)
        });
        let dirty = self.is_dirty(app);
        if dirty {
            bar.add_child(label(appearance, "●", 10., rgb(0xF0C062)));
        }
        if !narrow {
            let path = match &self.selected {
                Some(reference) => format!("{}/{}", storage::API_DIR, reference.relative_path()),
                None => "não salva".to_owned(),
            };
            bar.add_child(Expanded::new(1., mono(appearance, path, 11., hint)).finish());
        }
        let open = self.open_menu == Some(MenuKind::Request);
        bar.add_child(with_menu(
            icon_button(
                theme,
                ("request-more", 0),
                Icon::DotsHorizontal,
                open,
                ApiClientAction::ToggleMenu(MenuKind::Request),
            ),
            open,
            || {
                menu(
                    appearance,
                    "request-menu",
                    220.,
                    request_menu(self.selected.is_some(), |action| action),
                    ApiClientAction::CloseMenus,
                )
            },
            below_right(),
        ));
        bar.add_child(button(
            appearance,
            ("request-save", 0),
            if narrow { "" } else { "Salvar" },
            Some(Icon::Save),
            if dirty {
                ButtonKind::Primary
            } else {
                ButtonKind::Outline
            },
            26.,
            self.collection.is_some(),
            ApiClientAction::Save,
        ));
        Container::new(fixed_height(bar.finish(), 44.))
            .with_padding_left(16.)
            .with_padding_right(12.)
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish()
    }

    fn folder_name(&self, reference: &RequestRef) -> Option<String> {
        if reference.folder.is_empty() {
            return None;
        }
        let name = self
            .collection
            .as_ref()?
            .folders
            .iter()
            .find(|folder| folder.path == reference.folder)
            .map(|folder| folder.name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| reference.folder.clone());
        Some(name)
    }

    fn delete_bar(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        let theme = appearance.theme();
        let name = self.current_request(app).name;
        let mut bar = row().with_spacing(8.);
        bar.add_child(icon(Icon::Trash, rgb(ERROR_TEXT), 13.));
        bar.add_child(
            Expanded::new(
                1.,
                label(
                    appearance,
                    format!("Excluir «{name}»? O arquivo .yaml será apagado da pasta do projeto."),
                    12.,
                    theme.main_text_color(theme.background()),
                ),
            )
            .finish(),
        );
        bar.add_child(button(
            appearance,
            ("delete-cancel", 0),
            "Cancelar",
            None,
            ButtonKind::Outline,
            24.,
            true,
            ApiClientAction::CancelDelete,
        ));
        bar.add_child(button(
            appearance,
            ("delete-confirm", 0),
            "Excluir",
            None,
            ButtonKind::Primary,
            24.,
            true,
            ApiClientAction::ConfirmDelete,
        ));
        Container::new(fixed_height(bar.finish(), 36.))
            .with_padding_left(16.)
            .with_padding_right(12.)
            .with_background(super::view_style::rgba(0xBC362A, 40))
            .finish()
    }

    fn url_area(
        &self,
        appearance: &Appearance,
        app: &AppContext,
        layout: UrlLayout,
    ) -> Box<dyn Element> {
        let mut content = column();
        content.add_child(self.url_bar(appearance, app, layout));
        let indent = match layout {
            UrlLayout::Full | UrlLayout::Compact => 128.,
            UrlLayout::Stacked => 16.,
        };
        content.add_child(self.resolved_url(appearance, app, indent));
        content.finish()
    }

    fn url_bar(
        &self,
        appearance: &Appearance,
        app: &AppContext,
        layout: UrlLayout,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let method = self.draft.method;
        let mut bar = row().with_spacing(8.);
        let method_open = self.open_menu == Some(MenuKind::Method);
        let method_button =
            warpui::elements::Hoverable::new(mouse_state("method", 0), move |mouse| {
                let mut content = row().with_spacing(6.);
                content.add_child(mono_strong(
                    appearance,
                    method.as_str(),
                    12.,
                    method_color(method),
                ));
                content.add_child(spacer());
                content.add_child(icon(
                    Icon::ChevronDown,
                    theme.sub_text_color(theme.surface_1()),
                    12.,
                ));
                let mut body = Container::new(fixed_height(content.finish(), 30.))
                    .with_padding_left(10.)
                    .with_padding_right(8.)
                    .with_background(theme.surface_1())
                    .with_border(
                        Border::all(1.).with_border_fill(super::view_style::fg_overlay(theme, 20)),
                    )
                    .with_corner_radius(super::view_style::radius(4.));
                if method_open || mouse.is_mouse_over_element() {
                    body = body.with_background(super::view_style::fg_overlay(theme, 8));
                }
                body.finish()
            })
            .with_cursor(warpui::platform::Cursor::PointingHand)
            .on_click(|ctx, _, _| {
                super::view_style::dispatch(ctx, ApiClientAction::ToggleMenu(MenuKind::Method))
            })
            .finish();
        bar.add_child(with_menu(
            fixed_width(method_button, 104.),
            method_open,
            || {
                let entries = HttpMethod::ALL
                    .iter()
                    .map(|candidate| {
                        MenuEntry::Item(
                            MenuItem::new(
                                candidate.as_str(),
                                Some(ApiClientAction::SetMethod(*candidate)),
                            )
                            .color(method_color(*candidate))
                            .checked(*candidate == method),
                        )
                    })
                    .collect();
                menu(
                    appearance,
                    "method-menu",
                    150.,
                    entries,
                    ApiClientAction::CloseMenus,
                )
            },
            below_left(),
        ));
        let url = field(theme, ChildView::new(&self.url_editor).finish(), 32.);
        let below = match layout {
            UrlLayout::Full | UrlLayout::Compact => {
                bar.add_child(Expanded::new(1., url).finish());
                None
            }
            UrlLayout::Stacked => {
                bar.add_child(spacer());
                Some(url)
            }
        };
        if self.is_sending() {
            bar.add_child(button(
                appearance,
                ("url-cancel", 0),
                "Cancelar",
                Some(Icon::Stop),
                ButtonKind::Outline,
                32.,
                true,
                ApiClientAction::Cancel,
            ));
        } else {
            bar.add_child(button(
                appearance,
                ("url-send", 0),
                "Enviar",
                Some(Icon::Play),
                ButtonKind::Primary,
                32.,
                self.collection.is_some(),
                ApiClientAction::Send,
            ));
        }
        let chat_open = self.open_menu == Some(MenuKind::Chat);
        bar.add_child(with_menu(
            button(
                appearance,
                ("url-chat", 0),
                match layout {
                    UrlLayout::Full => "Enviar para o chat",
                    UrlLayout::Compact | UrlLayout::Stacked => "",
                },
                Some(Icon::AgentMode),
                if chat_open {
                    ButtonKind::OutlineOn
                } else {
                    ButtonKind::Outline
                },
                32.,
                true,
                ApiClientAction::ToggleMenu(MenuKind::Chat),
            ),
            chat_open,
            || self.chat_menu(appearance, app),
            below_right(),
        ));
        let mut content = column().with_spacing(8.);
        content.add_child(bar.finish());
        if let Some(url) = below {
            content.add_child(url);
        }
        Container::new(content.finish())
            .with_padding_left(16.)
            .with_padding_right(12.)
            .with_padding_top(10.)
            .finish()
    }

    pub(super) fn chat_menu(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        let targets = agent::agent_targets(self.window_id, app);
        let mut entries = vec![MenuEntry::Header("Enviar para".to_owned())];
        if targets.is_empty() {
            entries.push(MenuEntry::Note(
                "Nenhum agente aberto neste projeto. O conteúdo vai para a área de transferência."
                    .to_owned(),
            ));
        }
        let selected = if self.chat_target < targets.len() {
            self.chat_target
        } else {
            0
        };
        for (index, target) in targets.iter().enumerate() {
            entries.push(MenuEntry::Item(
                MenuItem::new(
                    format!("{} · {}", target.name, target.location),
                    Some(ApiClientAction::SelectChatTarget(index)),
                )
                .glyph(Icon::Terminal)
                .checked(index == selected),
            ));
        }
        entries.push(MenuEntry::Separator);
        entries.push(MenuEntry::Header("Conteúdo".to_owned()));
        for content in ChatContent::ALL {
            entries.push(MenuEntry::Item(
                MenuItem::new(
                    content.label(),
                    Some(ApiClientAction::SelectChatContent(content)),
                )
                .checked(content == self.chat_content),
            ));
        }
        entries.push(MenuEntry::Separator);
        entries.push(MenuEntry::Note(
            "Tokens, senhas e segredos do Cofre são sempre ocultados (••••••).".to_owned(),
        ));
        entries.push(MenuEntry::Item(
            MenuItem::new(
                if targets.is_empty() {
                    "Copiar para a área de transferência"
                } else {
                    "Enviar"
                },
                Some(ApiClientAction::DeliverToChat),
            )
            .glyph(Icon::ArrowRight),
        ));
        menu(
            appearance,
            "chat-menu",
            320.,
            entries,
            ApiClientAction::CloseMenus,
        )
    }

    fn resolved_url(
        &self,
        appearance: &Appearance,
        app: &AppContext,
        indent: f32,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let url = self.url_editor.as_ref(app).buffer_text(app);
        let mut line = row().with_spacing(6.);
        if referenced_names(&url).is_empty() {
            line.add_child(spacer());
        } else {
            let substituted = self
                .preview_scope(&self.active_environment)
                .substitute(&url);
            line.add_child(label(
                appearance,
                "→",
                11.,
                theme.hint_text_color(theme.background()),
            ));
            line.add_child(
                Expanded::new(
                    1.,
                    mono(
                        appearance,
                        substituted.text,
                        11.,
                        theme.sub_text_color(theme.background()),
                    ),
                )
                .finish(),
            );
            if !substituted.undefined.is_empty() {
                line.add_child(icon(Icon::Warning, rgb(0xF0C062), 12.));
                let undefined = format!(
                    "Não definida em {}: {}",
                    self.active_environment_name(),
                    substituted.undefined.join(", ")
                );
                let undefined = label(appearance, undefined, 11., rgb(0xF0C062));
                line.add_child(Shrinkable::new(1., undefined).finish());
            }
        }
        Container::new(fixed_height(line.finish(), 22.))
            .with_padding_left(indent)
            .with_padding_right(12.)
            .finish()
    }

    fn request_tabs(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        let theme = appearance.theme();
        let count = |text: String| {
            let lines = text
                .lines()
                .filter(|line| {
                    let line = line.trim();
                    !line.is_empty() && !line.starts_with('#') && !line.starts_with("//")
                })
                .count();
            (lines > 0).then(|| lines.to_string())
        };
        let tests = code_text(&self.tests_editor, app);
        let test_count = assertion_lines(&tests).len();
        let tabs: [(RequestTab, &str, Option<String>); 5] = [
            (
                RequestTab::Params,
                "Params",
                count(code_text(&self.params_editor, app)),
            ),
            (
                RequestTab::Body,
                "Body",
                match self.draft.body.kind {
                    BodyKind::None => None,
                    BodyKind::Json | BodyKind::Text | BodyKind::Form => {
                        Some(self.draft.body.kind.label().to_owned())
                    }
                },
            ),
            (
                RequestTab::Auth,
                "Auth",
                match self.auth_kind {
                    AuthKind::None => None,
                    AuthKind::Bearer => Some("Bearer".to_owned()),
                    AuthKind::Basic => Some("Básica".to_owned()),
                },
            ),
            (
                RequestTab::Headers,
                "Headers",
                count(code_text(&self.headers_editor, app)),
            ),
            (
                RequestTab::Tests,
                "Testes",
                (test_count > 0).then(|| test_count.to_string()),
            ),
        ];
        let mut bar = wrapping_row();
        for (index, (request_tab, text, badge)) in tabs.into_iter().enumerate() {
            bar.add_child(tab(
                appearance,
                ("request-tab", index as u64),
                text,
                self.request_tab == request_tab,
                badge,
                ApiClientAction::SelectRequestTab(request_tab),
            ));
        }
        Container::new(bar.finish())
            .with_padding_left(16.)
            .with_padding_right(12.)
            .with_padding_top(4.)
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish()
    }

    fn request_tab_body(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        match self.request_tab {
            RequestTab::Params => self.editor_with_hint(
                appearance,
                ChildView::new(&self.params_editor).finish(),
                "Um parâmetro por linha: nome=valor. Linhas com # ficam desativadas. Use {{variavel}} para usar as variáveis.",
                None,
            ),
            RequestTab::Headers => self.editor_with_hint(
                appearance,
                ChildView::new(&self.headers_editor).finish(),
                "Um header por linha: Nome: valor. Linhas com # ficam desativadas.",
                None,
            ),
            RequestTab::Tests => self.editor_with_hint(
                appearance,
                ChildView::new(&self.tests_editor).finish(),
                "Uma verificação por linha: status == 200 · time < 500 · body contains \"ok\" · header content-type contains \"json\" · json $.id exists",
                None,
            ),
            RequestTab::Body => self.body_tab(appearance),
            RequestTab::Auth => self.auth_tab(appearance, app),
        }
    }

    fn editor_with_hint(
        &self,
        appearance: &Appearance,
        editor: Box<dyn Element>,
        hint: &str,
        toolbar: Option<Box<dyn Element>>,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let mut content = column();
        if let Some(toolbar) = toolbar {
            content.add_child(toolbar);
        }
        content.add_child(Expanded::new(1., editor).finish());
        content.add_child(
            Container::new(paragraph(
                appearance,
                hint,
                11.,
                theme.hint_text_color(theme.background()),
            ))
            .with_padding_top(6.)
            .with_padding_bottom(8.)
            .finish(),
        );
        Container::new(content.finish())
            .with_padding_left(16.)
            .with_padding_right(12.)
            .with_padding_top(6.)
            .finish()
    }

    fn body_tab(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let kind = self.draft.body.kind;
        let mut toolbar = row().with_spacing(8.);
        let open = self.open_menu == Some(MenuKind::BodyKind);
        toolbar.add_child(with_menu(
            button(
                appearance,
                ("body-kind", 0),
                kind.label(),
                Some(Icon::ChevronDown),
                if open {
                    ButtonKind::OutlineOn
                } else {
                    ButtonKind::Outline
                },
                26.,
                true,
                ApiClientAction::ToggleMenu(MenuKind::BodyKind),
            ),
            open,
            || {
                let entries = BodyKind::ALL
                    .iter()
                    .map(|candidate| {
                        MenuEntry::Item(
                            MenuItem::new(
                                candidate.label(),
                                Some(ApiClientAction::SetBodyKind(*candidate)),
                            )
                            .detail(candidate.content_type().unwrap_or_default())
                            .checked(*candidate == kind),
                        )
                    })
                    .collect();
                menu(
                    appearance,
                    "body-kind-menu",
                    260.,
                    entries,
                    ApiClientAction::CloseMenus,
                )
            },
            below_left(),
        ));
        if let Some(content_type) = kind.content_type() {
            let content_type = mono(
                appearance,
                format!("Content-Type: {content_type}"),
                11.,
                theme.hint_text_color(theme.background()),
            );
            toolbar.add_child(Expanded::new(1., content_type).finish());
        } else {
            toolbar.add_child(spacer());
        }
        if kind == BodyKind::Json {
            toolbar.add_child(button(
                appearance,
                ("body-format", 0),
                "Formatar",
                None,
                ButtonKind::Outline,
                26.,
                true,
                ApiClientAction::FormatBody,
            ));
        }
        let toolbar = Container::new(toolbar.finish())
            .with_padding_bottom(6.)
            .finish();
        match kind {
            BodyKind::None => {
                let mut content = column();
                content.add_child(toolbar);
                content.add_child(paragraph(
                    appearance,
                    "Esta requisição não envia corpo. Escolha JSON, texto ou formulário para montar um.",
                    12.,
                    theme.sub_text_color(theme.background()),
                ));
                Container::new(content.finish())
                    .with_padding_left(16.)
                    .with_padding_right(12.)
                    .with_padding_top(8.)
                    .finish()
            }
            BodyKind::Json => self.editor_with_hint(
                appearance,
                ChildView::new(&self.body_editor).finish(),
                "Use {{variavel}} dentro do JSON para usar as variáveis.",
                Some(toolbar),
            ),
            BodyKind::Text => self.editor_with_hint(
                appearance,
                ChildView::new(&self.body_editor).finish(),
                "Texto enviado como está, após trocar as {{variaveis}}.",
                Some(toolbar),
            ),
            BodyKind::Form => self.editor_with_hint(
                appearance,
                ChildView::new(&self.body_editor).finish(),
                "Um campo por linha: nome=valor. Enviado como application/x-www-form-urlencoded.",
                Some(toolbar),
            ),
        }
    }

    fn auth_tab(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        let theme = appearance.theme();
        let sub = theme.sub_text_color(theme.background());
        let kind = self.auth_kind;
        let open = self.open_menu == Some(MenuKind::AuthKind);
        let mut content = column().with_spacing(10.);
        let mut selector = row().with_spacing(8.);
        selector.add_child(label(appearance, "Tipo", 12., sub));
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
        let labeled = |text: &str, editor: Box<dyn Element>| {
            let mut line = row().with_spacing(8.);
            line.add_child(fixed_width(
                label(appearance, text.to_owned(), 12., sub),
                80.,
            ));
            line.add_child(Expanded::new(1., field(theme, editor, 30.)).finish());
            line.finish()
        };
        match kind {
            AuthKind::None => content.add_child(paragraph(
                appearance,
                "Nenhum header de autenticação é adicionado.",
                12.,
                sub,
            )),
            AuthKind::Bearer => {
                content.add_child(labeled(
                    "Token",
                    ChildView::new(&self.auth_primary).finish(),
                ));
                content.add_child(paragraph(
                    appearance,
                    "Enviado como Authorization: Bearer <token>. Guarde o token como segredo do Cofre nas variáveis e use {{token}} aqui.",
                    11.,
                    theme.hint_text_color(theme.background()),
                ));
            }
            AuthKind::Basic => {
                content.add_child(labeled(
                    "Usuário",
                    ChildView::new(&self.auth_primary).finish(),
                ));
                content.add_child(labeled(
                    "Senha",
                    ChildView::new(&self.auth_secondary).finish(),
                ));
                content.add_child(paragraph(
                    appearance,
                    "Enviado como Authorization: Basic <base64>. Prefira {{password}} vindo de um segredo do Cofre.",
                    11.,
                    theme.hint_text_color(theme.background()),
                ));
            }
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
                rgb(0xF0C062),
            ));
        }
        Container::new(content.finish())
            .with_padding_left(16.)
            .with_padding_right(12.)
            .with_padding_top(10.)
            .finish()
    }
}
