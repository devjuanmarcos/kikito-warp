//! Collection column of the API client: environment picker, search, request tree and history.

use pathfinder_geometry::vector::vec2f;
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::elements::new_scrollable::{ScrollableAppearance, SingleAxisConfig};
use warpui::elements::{
    Border, ChildAnchor, ChildView, ConstrainedBox, Container, Element, Expanded,
    Fill as ElementFill, Hoverable, NewScrollable, OffsetPositioning, ParentAnchor, ParentElement,
    ParentOffsetBounds, ScrollbarWidth, Stack,
};
use warpui::platform::Cursor;
use warpui::{AppContext, SingletonEntity};

use super::format;
use super::model::{ApiRequest, HistorySource, StoredRequest};
use super::storage::{self, slugify};
use super::view::{ApiClientAction, ApiClientView, Edits, MenuKind, now};
use super::view_style::{
    ButtonKind, MenuEntry, MenuItem, button, column, dispatch, dot, fg_overlay, field,
    fixed_height, fixed_width, icon, icon_button, label, max_width, menu, method_color, mono,
    mono_strong, mouse_state, overline, parse_color, radius, rgb, row, spacer, status_colors,
    strong, text_id,
};
use crate::appearance::Appearance;
use crate::ui_components::click_menu::with_click_menu;

const SIDEBAR_WIDTH: f32 = 252.;
const HISTORY_ROWS: usize = 5;

impl ApiClientView {
    /// What stands above the tree or the request when they take turns in a narrow pane.
    pub(super) fn render_narrow_bar(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let mut bar = row().with_spacing(8.);
        bar.add_child(button(
            appearance,
            ("narrow-tree", 0),
            "Requisições",
            Some(if self.shows_tree {
                Icon::ListOpen
            } else {
                Icon::ListCollapsed
            }),
            if self.shows_tree {
                ButtonKind::OutlineOn
            } else {
                ButtonKind::Outline
            },
            28.,
            true,
            ApiClientAction::ToggleTree,
        ));
        bar.add_child(Expanded::new(1., self.environment_picker(appearance)).finish());
        Container::new(bar.finish())
            .with_uniform_padding(8.)
            .with_background(theme.surface_1())
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish()
    }

    pub(super) fn render_sidebar(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let mut sidebar = column();
        sidebar.add_child(
            Container::new(self.environment_picker(appearance))
                .with_uniform_padding(8.)
                .with_background(theme.surface_1())
                .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
                .finish(),
        );
        sidebar.add_child(Expanded::new(1., self.render_tree(app)).finish());
        ConstrainedBox::new(
            Container::new(sidebar.finish())
                .with_border(Border::right(1.).with_border_fill(theme.outline()))
                .finish(),
        )
        .with_width(SIDEBAR_WIDTH)
        .finish()
    }

    pub(super) fn render_tree(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let mut sidebar = column();
        sidebar.add_child(
            Container::new(field(theme, ChildView::new(&self.search).finish(), 28.))
                .with_padding_left(8.)
                .with_padding_right(8.)
                .with_padding_top(8.)
                .with_padding_bottom(4.)
                .finish(),
        );
        sidebar.add_child(self.collection_header(appearance));
        let tree = NewScrollable::vertical(
            SingleAxisConfig::Clipped {
                handle: self.tree_scroll.clone(),
                child: Container::new(self.request_tree(appearance, app))
                    .with_padding_left(6.)
                    .with_padding_right(6.)
                    .finish(),
            },
            theme.sub_text_color(theme.surface_1()).into(),
            theme.font_color(theme.surface_1()).into(),
            ElementFill::None,
        )
        .with_vertical_scrollbar(ScrollableAppearance::new(ScrollbarWidth::Auto, true))
        .finish();
        sidebar.add_child(Expanded::new(1., tree).finish());
        sidebar.add_child(self.history_section(appearance));
        let mut footer = row().with_spacing(6.);
        footer.add_child(icon(
            Icon::GitBranch,
            theme.sub_text_color(theme.surface_1()),
            12.,
        ));
        footer.add_child(
            Expanded::new(
                1.,
                label(
                    appearance,
                    format!("Salvo em {} · git", storage::API_DIR),
                    11.,
                    theme.sub_text_color(theme.surface_1()),
                ),
            )
            .finish(),
        );
        sidebar.add_child(
            Container::new(fixed_height(footer.finish(), 32.))
                .with_padding_left(12.)
                .with_padding_right(12.)
                .with_border(Border::top(1.).with_border_fill(theme.outline()))
                .finish(),
        );
        Container::new(sidebar.finish())
            .with_background(theme.surface_1())
            .finish()
    }

    fn environment_picker(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let active = self.active_environment();
        let color = parse_color(active.and_then(|environment| environment.color.as_deref()));
        let name = self.active_environment_name();
        let inherits = active.is_some_and(|environment| !environment.is_base());
        let open = self.open_menu == Some(MenuKind::Environment);
        let picker = Hoverable::new(mouse_state("env-picker", 0), move |mouse| {
            let mut content = row().with_spacing(8.);
            content.add_child(dot(color, 8.));
            content.add_child(max_width(
                label(
                    appearance,
                    name.clone(),
                    12.,
                    theme.main_text_color(theme.surface_1()),
                ),
                110.,
            ));
            if inherits {
                content.add_child(label(
                    appearance,
                    "· herda Base",
                    11.,
                    theme.sub_text_color(theme.surface_1()),
                ));
            }
            content.add_child(spacer());
            content.add_child(icon(
                Icon::ChevronDown,
                theme.sub_text_color(theme.surface_1()),
                12.,
            ));
            let mut body = Container::new(fixed_height(content.finish(), 28.))
                .with_padding_left(10.)
                .with_padding_right(8.)
                .with_border(Border::all(1.).with_border_fill(fg_overlay(theme, 20)))
                .with_corner_radius(radius(4.));
            if open || mouse.is_mouse_over_element() {
                body = body.with_background(fg_overlay(theme, 5));
            }
            body.finish()
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(|ctx, _, _| dispatch(ctx, ApiClientAction::ToggleMenu(MenuKind::Environment)))
        .finish();
        let mut stack = Stack::new().with_child(picker);
        if open {
            stack.add_positioned_overlay_child(
                self.environment_menu(appearance),
                OffsetPositioning::offset_from_parent(
                    vec2f(0., 4.),
                    ParentOffsetBounds::WindowByPosition,
                    ParentAnchor::BottomLeft,
                    ChildAnchor::TopLeft,
                ),
            );
        }
        stack.finish()
    }

    fn environment_menu(&self, appearance: &Appearance) -> Box<dyn Element> {
        let mut entries = vec![MenuEntry::Header("Variáveis em uso".to_owned())];
        if let Some(collection) = &self.collection {
            let scope_base_url = |environment_id: &str| {
                collection
                    .environment(environment_id)
                    .and_then(|environment| environment.variable("baseUrl"))
                    .or_else(|| {
                        collection
                            .base_environment()
                            .and_then(|base| base.variable("baseUrl"))
                    })
                    .map(|variable| format::host(&variable.value))
                    .unwrap_or_default()
            };
            for environment in collection.environments.iter().filter(|env| !env.is_base()) {
                entries.push(MenuEntry::Item(
                    MenuItem::new(
                        environment.name.clone(),
                        Some(ApiClientAction::SelectEnvironment(environment.id.clone())),
                    )
                    .color(parse_color(environment.color.as_deref()))
                    .detail(scope_base_url(&environment.id))
                    .checked(environment.id == self.active_environment),
                ));
            }
            if let Some(base) = collection.base_environment() {
                entries.push(MenuEntry::Separator);
                entries.push(MenuEntry::Item(
                    MenuItem::new(
                        "Base · compartilhado por todos",
                        Some(ApiClientAction::SelectEnvironment(base.id.clone())),
                    )
                    .color(rgb(0x6B6B75))
                    .checked(base.id == self.active_environment),
                ));
            }
        }
        entries.push(MenuEntry::Separator);
        entries.push(MenuEntry::Item(
            MenuItem::new(
                "Gerenciar variáveis…",
                Some(ApiClientAction::OpenEnvironments),
            )
            .glyph(Icon::Sliders),
        ));
        menu(
            appearance,
            "env-menu",
            236.,
            entries,
            ApiClientAction::CloseMenus,
        )
    }

    fn collection_header(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let name = self
            .collection
            .as_ref()
            .map(|collection| collection.name.clone())
            .unwrap_or_else(|| "Carregando…".to_owned());
        let mut header = row().with_spacing(6.);
        header.add_child(icon(
            Icon::ChevronDown,
            theme.sub_text_color(theme.surface_1()),
            12.,
        ));
        header.add_child(
            Expanded::new(
                1.,
                strong(
                    appearance,
                    name,
                    12.,
                    theme.main_text_color(theme.surface_1()),
                ),
            )
            .finish(),
        );
        header.add_child(icon_button(
            theme,
            ("collection-new", 0),
            Icon::Plus,
            false,
            ApiClientAction::NewRequest(String::new()),
        ));
        let open = self.open_menu == Some(MenuKind::Collection);
        let mut more = Stack::new().with_child(icon_button(
            theme,
            ("collection-more", 0),
            Icon::DotsHorizontal,
            open,
            ApiClientAction::ToggleMenu(MenuKind::Collection),
        ));
        if open {
            let mut entries = Vec::new();
            if self.collections.len() > 1 {
                entries.push(MenuEntry::Header("Coleções do projeto".to_owned()));
                let current = self.collection.as_ref().map(|collection| &collection.slug);
                entries.extend(self.collections.iter().map(|info| {
                    MenuEntry::Item(
                        MenuItem::new(
                            info.name.clone(),
                            Some(ApiClientAction::SelectCollection(info.slug.clone())),
                        )
                        .checked(current == Some(&info.slug)),
                    )
                }));
                entries.push(MenuEntry::Separator);
            }
            entries.extend([
                MenuEntry::Item(
                    MenuItem::new(
                        "Nova requisição",
                        Some(ApiClientAction::NewRequest(String::new())),
                    )
                    .glyph(Icon::Plus),
                ),
                MenuEntry::Separator,
                MenuEntry::Item(
                    MenuItem::new(
                        "Importar do Postman, Insomnia ou OpenAPI…",
                        Some(ApiClientAction::ImportCollection),
                    )
                    .glyph(Icon::Import),
                ),
                MenuEntry::Item(
                    MenuItem::new(
                        "Exportar para o Postman…",
                        Some(ApiClientAction::ExportPostman),
                    )
                    .glyph(Icon::Download),
                ),
                MenuEntry::Separator,
                MenuEntry::Item(
                    MenuItem::new(
                        "Gerenciar variáveis…",
                        Some(ApiClientAction::OpenEnvironments),
                    )
                    .glyph(Icon::Sliders),
                ),
                MenuEntry::Item(
                    MenuItem::new("Recarregar do disco", Some(ApiClientAction::Reload))
                        .glyph(Icon::Refresh),
                ),
            ]);
            more.add_positioned_overlay_child(
                menu(
                    appearance,
                    "collection-menu",
                    240.,
                    entries,
                    ApiClientAction::CloseMenus,
                ),
                OffsetPositioning::offset_from_parent(
                    vec2f(0., 4.),
                    ParentOffsetBounds::WindowByPosition,
                    ParentAnchor::BottomLeft,
                    ChildAnchor::TopLeft,
                ),
            );
        }
        header.add_child(more.finish());
        Container::new(fixed_height(header.finish(), 30.))
            .with_padding_left(12.)
            .with_padding_right(6.)
            .finish()
    }

    fn request_tree(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        let theme = appearance.theme();
        let mut tree = column();
        let Some(collection) = &self.collection else {
            let message = self
                .load_error
                .clone()
                .unwrap_or_else(|| "Lendo .kikito/api…".to_owned());
            tree.add_child(
                Container::new(label(
                    appearance,
                    message,
                    12.,
                    theme.sub_text_color(theme.surface_1()),
                ))
                .with_uniform_padding(8.)
                .finish(),
            );
            return tree.finish();
        };
        let query = self.search.as_ref(app).buffer_text(app);
        let query = query.trim();
        let filter = (!query.is_empty()).then(|| slugify(query));
        let matches = |stored: &StoredRequest| match &filter {
            None => true,
            Some(filter) => {
                slugify(&stored.request.name).contains(filter.as_str())
                    || slugify(&stored.request.url).contains(filter.as_str())
            }
        };
        let drafts: Vec<&Edits> = self.edits.iter().filter(|edits| edits.is_draft()).collect();
        if !drafts.is_empty() {
            tree.add_child(
                Container::new(overline(appearance, "Rascunhos não salvos"))
                    .with_uniform_padding(8.)
                    .finish(),
            );
            for draft in drafts {
                let open = ApiClientAction::OpenDraft(draft.key.clone());
                let row = tree_row(
                    appearance,
                    &draft.key,
                    &draft.request,
                    8.,
                    false,
                    true,
                    open.clone(),
                );
                tree.add_child(self.with_row_menu(
                    appearance,
                    row,
                    format!("draft:{}", draft.key),
                    request_menu(false, in_request(&draft.key, open)),
                ));
            }
        }
        let mut shown = 0;
        for folder in &collection.folders {
            let requests: Vec<&StoredRequest> =
                folder.requests.iter().filter(|r| matches(r)).collect();
            if folder.path.is_empty() {
                for stored in &requests {
                    tree.add_child(self.request_row(appearance, stored, 8.));
                }
                shown += requests.len();
                continue;
            }
            if filter.is_some() && requests.is_empty() {
                continue;
            }
            let collapsed = filter.is_none() && self.collapsed.contains(&folder.path);
            let row = folder_row(
                appearance,
                &folder.path,
                &folder.name,
                folder.requests.len(),
                collapsed,
            );
            tree.add_child(self.with_row_menu(
                appearance,
                row,
                format!("folder:{}", folder.path),
                folder_menu(&folder.path, collapsed),
            ));
            if !collapsed {
                for stored in &requests {
                    tree.add_child(self.request_row(appearance, stored, 26.));
                }
            }
            shown += requests.len();
        }
        if shown == 0 {
            let message = if filter.is_some() {
                "Nenhuma requisição encontrada."
            } else {
                "Nenhuma requisição salva ainda. Monte uma ao lado e salve com Ctrl+S, ou peça a um \
                 agente: «coloque as rotas deste projeto na aba API»."
            };
            tree.add_child(
                Container::new(super::view_style::paragraph(
                    appearance,
                    message,
                    12.,
                    theme.sub_text_color(theme.surface_1()),
                ))
                .with_uniform_padding(8.)
                .finish(),
            );
        }
        tree.finish()
    }

    fn request_row(
        &self,
        appearance: &Appearance,
        stored: &StoredRequest,
        indent: f32,
    ) -> Box<dyn Element> {
        let key = stored.reference.key();
        let open = ApiClientAction::SelectRequest(stored.reference.clone());
        let row = tree_row(
            appearance,
            &key,
            &stored.request,
            indent,
            self.selected.as_ref() == Some(&stored.reference),
            self.edits.iter().any(|edits| edits.key == key),
            open.clone(),
        );
        self.with_row_menu(
            appearance,
            row,
            format!("request:{key}"),
            request_menu(true, in_request(&key, open)),
        )
    }

    fn with_row_menu(
        &self,
        appearance: &Appearance,
        element: Box<dyn Element>,
        id: String,
        entries: Vec<MenuEntry>,
    ) -> Box<dyn Element> {
        let open = self
            .row_menu
            .as_ref()
            .filter(|(row, _)| *row == id)
            .map(|(_, offset)| {
                let menu = menu(
                    appearance,
                    "row-menu",
                    220.,
                    entries,
                    ApiClientAction::CloseMenus,
                );
                (*offset, menu)
            });
        with_click_menu(
            element,
            format!("api-client-row:{}:{id}", self.search.id()),
            move |ctx, offset| {
                dispatch(
                    ctx,
                    ApiClientAction::OpenRowMenu {
                        row: id.clone(),
                        offset,
                    },
                )
            },
            open,
        )
    }

    fn history_section(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let mut section = column();
        let mut header = row().with_spacing(6.);
        header.add_child(icon(
            Icon::Clock,
            theme.sub_text_color(theme.surface_1()),
            12.,
        ));
        header.add_child(Expanded::new(1., overline(appearance, "Histórico")).finish());
        header.add_child(label(
            appearance,
            self.active_environment_name(),
            10.,
            theme.sub_text_color(theme.surface_1()),
        ));
        section.add_child(
            Container::new(fixed_height(header.finish(), 24.))
                .with_padding_left(8.)
                .with_padding_right(8.)
                .finish(),
        );
        if self.history.is_empty() {
            section.add_child(
                Container::new(label(
                    appearance,
                    "As requisições enviadas aparecem aqui.",
                    11.,
                    theme.hint_text_color(theme.surface_1()),
                ))
                .with_padding_left(8.)
                .with_padding_bottom(4.)
                .finish(),
            );
        }
        let current = now();
        for (index, entry) in self.history.iter().take(HISTORY_ROWS).enumerate() {
            let method = entry.method;
            let path = format::url_path(&entry.url);
            let status = entry.status;
            let failed = entry.error.is_some();
            let by_agent = entry.source == HistorySource::Agent;
            let ago = format::relative_time(current, entry.at);
            section.add_child(
                Hoverable::new(mouse_state("history", index as u64), move |mouse| {
                    let mut content = row().with_spacing(8.);
                    content.add_child(fixed_width(
                        mono_strong(appearance, method.as_str(), 10., method_color(method)),
                        40.,
                    ));
                    content.add_child(
                        Expanded::new(
                            1.,
                            mono(
                                appearance,
                                path.clone(),
                                11.,
                                theme.main_text_color(theme.surface_1()),
                            ),
                        )
                        .finish(),
                    );
                    match status {
                        Some(status) => content.add_child(label(
                            appearance,
                            status.to_string(),
                            10.,
                            status_colors(status).0,
                        )),
                        None if failed => content.add_child(label(
                            appearance,
                            "erro",
                            10.,
                            rgb(super::view_style::ERROR_TEXT),
                        )),
                        None => {}
                    }
                    if by_agent {
                        content.add_child(label(
                            appearance,
                            "agente",
                            10.,
                            theme.sub_text_color(theme.surface_1()),
                        ));
                    }
                    content.add_child(label(
                        appearance,
                        ago.clone(),
                        10.,
                        theme.sub_text_color(theme.surface_1()),
                    ));
                    let mut body = Container::new(fixed_height(content.finish(), 24.))
                        .with_padding_left(8.)
                        .with_padding_right(8.)
                        .with_corner_radius(radius(4.));
                    if mouse.is_mouse_over_element() {
                        body = body.with_background(fg_overlay(theme, 5));
                    }
                    body.finish()
                })
                .with_cursor(Cursor::PointingHand)
                .on_click(move |ctx, _, _| dispatch(ctx, ApiClientAction::OpenHistory(index)))
                .finish(),
            );
        }
        Container::new(section.finish())
            .with_padding_left(6.)
            .with_padding_right(6.)
            .with_padding_top(6.)
            .with_padding_bottom(8.)
            .with_border(Border::top(1.).with_border_fill(theme.outline()))
            .finish()
    }
}

/// Makes a menu action of the open request act on the one with this key, which `open` opens.
fn in_request(key: &str, open: ApiClientAction) -> impl Fn(ApiClientAction) -> ApiClientAction {
    let key = key.to_owned();
    move |then| ApiClientAction::OpenThen {
        key: key.clone(),
        open: Box::new(open.clone()),
        then: Box::new(then),
    }
}

/// Menu of a request; `on` turns an action of the open request into one of the menu's request.
pub(super) fn request_menu(
    saved: bool,
    on: impl Fn(ApiClientAction) -> ApiClientAction,
) -> Vec<MenuEntry> {
    let (delete_label, delete) = if saved {
        ("Excluir…", ApiClientAction::RequestDelete)
    } else {
        ("Descartar rascunho", ApiClientAction::ConfirmDelete)
    };
    vec![
        MenuEntry::Item(
            MenuItem::new("Copiar como cURL", Some(on(ApiClientAction::CopyCurl)))
                .glyph(Icon::Copy),
        ),
        MenuEntry::Item(
            MenuItem::new("Duplicar", Some(on(ApiClientAction::DuplicateRequest)))
                .glyph(Icon::Duplicate),
        ),
        MenuEntry::Separator,
        MenuEntry::Item(
            MenuItem::new(delete_label, Some(on(delete)))
                .glyph(Icon::Trash)
                .danger(),
        ),
    ]
}

fn folder_menu(path: &str, collapsed: bool) -> Vec<MenuEntry> {
    let (toggle_label, toggle_glyph) = if collapsed {
        ("Expandir", Icon::ChevronDown)
    } else {
        ("Recolher", Icon::ChevronRight)
    };
    vec![
        MenuEntry::Item(
            MenuItem::new(
                "Nova requisição nesta pasta",
                Some(ApiClientAction::NewRequest(path.to_owned())),
            )
            .glyph(Icon::Plus),
        ),
        MenuEntry::Item(
            MenuItem::new(
                toggle_label,
                Some(ApiClientAction::ToggleFolder(path.to_owned())),
            )
            .glyph(toggle_glyph),
        ),
    ]
}

fn tree_row(
    appearance: &Appearance,
    key: &str,
    request: &ApiRequest,
    indent: f32,
    selected: bool,
    has_edits: bool,
    action: ApiClientAction,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let method = request.method;
    let name = request.name.clone();
    let agent = request.created_by.clone();
    Hoverable::new(mouse_state("tree-request", text_id(key)), move |mouse| {
        let mut content = row().with_spacing(8.);
        content.add_child(fixed_width(
            mono_strong(appearance, method.as_str(), 10., method_color(method)),
            40.,
        ));
        content.add_child(
            Expanded::new(
                1.,
                label(
                    appearance,
                    name.clone(),
                    12.,
                    theme.main_text_color(theme.surface_1()),
                ),
            )
            .finish(),
        );
        if has_edits {
            content.add_child(label(appearance, "●", 10., rgb(0xF0C062)));
        }
        if let Some(agent) = &agent {
            content.add_child(
                Container::new(label(appearance, agent.clone(), 10., rgb(0x7FD3EE)))
                    .with_padding_left(5.)
                    .with_padding_right(5.)
                    .with_border(Border::all(1.).with_border_fill(Fill::Solid(rgb(0x19AAD8))))
                    .with_corner_radius(radius(8.))
                    .finish(),
            );
        }
        let mut body = Container::new(fixed_height(content.finish(), 26.))
            .with_padding_left(indent)
            .with_padding_right(8.)
            .with_corner_radius(radius(4.));
        if selected {
            body = body
                .with_background(fg_overlay(theme, 10))
                .with_border(Border::all(1.).with_border_fill(fg_overlay(theme, 15)));
        } else if mouse.is_mouse_over_element() {
            body = body.with_background(fg_overlay(theme, 5));
        }
        body.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| dispatch(ctx, action.clone()))
    .finish()
}

fn folder_row(
    appearance: &Appearance,
    path: &str,
    name: &str,
    count: usize,
    collapsed: bool,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let path = path.to_owned();
    let name = if name.is_empty() {
        path.clone()
    } else {
        name.to_owned()
    };
    Hoverable::new(mouse_state("tree-folder", text_id(&path)), move |mouse| {
        let sub = theme.sub_text_color(theme.surface_1());
        let mut content = row().with_spacing(6.);
        content.add_child(icon(
            if collapsed {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            },
            sub,
            12.,
        ));
        content.add_child(icon(Icon::Folder, sub, 13.));
        content.add_child(Expanded::new(1., strong(appearance, name.clone(), 12., sub)).finish());
        content.add_child(label(appearance, count.to_string(), 10., sub));
        let mut body = Container::new(fixed_height(content.finish(), 26.))
            .with_padding_left(8.)
            .with_padding_right(8.)
            .with_corner_radius(radius(4.));
        if mouse.is_mouse_over_element() {
            body = body.with_background(fg_overlay(theme, 5));
        }
        body.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click({
        let path = path.clone();
        move |ctx, _, _| dispatch(ctx, ApiClientAction::ToggleFolder(path.clone()))
    })
    .finish()
}

#[cfg(test)]
#[path = "view_sidebar_tests.rs"]
mod tests;
