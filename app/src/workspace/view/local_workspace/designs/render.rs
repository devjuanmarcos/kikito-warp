use chrono::{Local, NaiveDate, Utc};
use kikito_designs::{Design, DesignKind};
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::AppContext;
use warpui::elements::{
    Align, Border, ChildAnchor, ConstrainedBox, Container, CrossAxisAlignment, DragBarSide,
    Element, Expanded, Flex, Hoverable, MainAxisAlignment, MainAxisSize, OffsetPositioning,
    ParentAnchor, ParentElement, ParentOffsetBounds, Resizable, SavePosition, Stack,
};
use warpui::platform::Cursor;

use super::super::context_menu::{MenuItem, menu_for};
use super::super::panel_widgets::{
    self as widgets, AMBER_TEXT, ButtonVariant, GREEN_TEXT, RED_TEXT, Tone,
};
use super::super::ws_style::{fg_overlay, radius, sized_icon};
use super::listing::{self, Group, KindFilter, ProjectLinks};
use super::{CardMenu, DesignsAction, DesignsPanel};
use crate::appearance::Appearance;
use crate::containers::Scope;

const HEADER_HEIGHT: f32 = 40.;
const MINIMUM_WIDTH: f32 = 340.;
const CARD_MENU_WIDTH: f32 = 236.;

pub(super) fn render(
    panel: &DesignsPanel,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let today = Local::now().date_naive();
    let body = match (&panel.linking, panel.current()) {
        _ if !panel.loaded => centered(widgets::label(
            appearance,
            "Lendo os designs do projeto…",
            12.,
            theme.sub_text_color(theme.surface_1()),
        )),
        (Some(checked), Some(project)) => linking(panel, project, checked, appearance, today, app),
        (Some(_), None) | (None, _) => browsing(panel, appearance, today, app),
    };
    let content = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(header(panel, appearance))
        .with_child(Expanded::new(1., body).finish())
        .finish();
    Resizable::new(
        panel.width.clone(),
        Container::new(content)
            .with_background(theme.surface_1())
            .with_border(Border::left(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_dragbar_side(DragBarSide::Left)
    .on_resize(|ctx, _| ctx.notify())
    .with_bounds_callback(Box::new(|window| {
        let maximum = (window.x() - 300.).max(MINIMUM_WIDTH);
        (MINIMUM_WIDTH, maximum)
    }))
    .finish()
}

fn spacer() -> Box<dyn Element> {
    Expanded::new(1., Flex::row().finish()).finish()
}

fn padded(content: Box<dyn Element>, horizontal: f32, top: f32, bottom: f32) -> Box<dyn Element> {
    Container::new(content)
        .with_padding_left(horizontal)
        .with_padding_right(horizontal)
        .with_padding_top(top)
        .with_padding_bottom(bottom)
        .finish()
}

fn centered(content: Box<dyn Element>) -> Box<dyn Element> {
    Align::new(padded(content, 20., 0., 0.)).finish()
}

fn header(panel: &DesignsPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let (label, stale) = listing::sync_label(panel.data.catalog.synced_at, Utc::now());
    let tone = if stale { Tone::Warn } else { Tone::Neutral };
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(sized_icon(
            Icon::PaintBrush,
            theme.sub_text_color(background),
            14.,
        ))
        .with_child(widgets::strong(
            appearance,
            "Designs",
            13.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::tag(appearance, &label, tone, false))
        .with_child(spacer())
        .with_child(widgets::icon_button(
            appearance,
            Icon::Refresh,
            panel.mouse("header", "sync"),
            DesignsAction::SyncWithClaude,
            Some("Atualizar com o Claude"),
            false,
        ))
        .with_child(widgets::icon_button(
            appearance,
            Icon::X,
            panel.mouse("header", "close"),
            DesignsAction::Close,
            Some("Fechar painel"),
            false,
        ))
        .finish();
    ConstrainedBox::new(
        Container::new(row)
            .with_padding_left(14.)
            .with_padding_right(8.)
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_height(HEADER_HEIGHT)
    .finish()
}

fn browsing(
    panel: &DesignsPanel,
    appearance: &Appearance,
    today: NaiveDate,
    app: &AppContext,
) -> Box<dyn Element> {
    let groups = match panel.scope {
        Scope::Project => panel
            .current()
            .map(|project| listing::project_groups(&project.links, panel.filter))
            .unwrap_or_default(),
        Scope::All => listing::all_groups(
            &panel.data.projects,
            panel.project,
            &panel.data.catalog,
            panel.filter,
        ),
    };
    let list = if groups.is_empty() {
        empty_state(panel, appearance)
    } else {
        let rows = groups
            .iter()
            .map(|group| group_rows(panel, group, None, appearance, today))
            .collect();
        widgets::scrollable(appearance, panel.list_scroll.clone(), list_column(rows))
    };
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(scope_bar(panel, appearance))
        .with_child(filter_bar(panel, appearance));
    if let Some(problem) = &panel.data.error {
        column.add_child(message(appearance, problem, Fill::Solid(RED_TEXT)));
    }
    column.add_child(Expanded::new(1., list).finish());
    if let Some(notice) = &panel.notice {
        let color = appearance
            .theme()
            .sub_text_color(appearance.theme().surface_1());
        column.add_child(message(appearance, notice, color));
    }
    if let Some(design) = panel.selected_design() {
        column.add_child(selection(panel, design, appearance, app));
    }
    column.finish()
}

fn message(appearance: &Appearance, text: &str, color: Fill) -> Box<dyn Element> {
    padded(
        widgets::paragraph(appearance, text, 11., color),
        14.,
        6.,
        6.,
    )
}

fn list_column(rows: Vec<Box<dyn Element>>) -> Box<dyn Element> {
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch);
    for row in rows {
        column.add_child(row);
    }
    padded(column.finish(), 10., 0., 10.)
}

fn scope_bar(panel: &DesignsPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let total = listing::total(&panel.data.projects, &panel.data.catalog);
    let segments = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(2.)
        .with_child(widgets::segment(
            appearance,
            "Este projeto",
            panel.scope == Scope::Project,
            panel.mouse("scope", "project"),
            DesignsAction::SetScope(Scope::Project),
        ))
        .with_child(widgets::segment(
            appearance,
            &format!("Todos  {total}"),
            panel.scope == Scope::All,
            panel.mouse("scope", "all"),
            DesignsAction::SetScope(Scope::All),
        ))
        .finish();
    let segments = Container::new(segments)
        .with_uniform_padding(2.)
        .with_background(theme.background())
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_corner_radius(radius(6.))
        .finish();
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_child(segments)
        .with_child(spacer())
        .with_child(widgets::button(
            appearance,
            Some(Icon::Plus),
            "Vincular",
            ButtonVariant::Primary,
            panel.mouse("scope", "link"),
            DesignsAction::StartLinking,
        ))
        .finish();
    padded(row, 14., 10., 0.)
}

fn filter_bar(panel: &DesignsPanel, appearance: &Appearance) -> Box<dyn Element> {
    let mut row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_spacing(6.);
    for filter in KindFilter::ALL {
        row.add_child(widgets::toggle_pill(
            appearance,
            filter.label(),
            panel.filter == filter,
            panel.mouse("filter", filter.label()),
            DesignsAction::SetFilter(filter),
        ));
    }
    padded(row.finish(), 14., 10., 4.)
}

/// `checked` turns the rows into a multiple-choice list.
fn group_rows(
    panel: &DesignsPanel,
    group: &Group,
    checked: Option<&[Design]>,
    appearance: &Appearance,
    today: NaiveDate,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let title = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_child(Expanded::new(1., widgets::overline(appearance, &group.title)).finish())
        .with_child(widgets::label(
            appearance,
            group.designs.len().to_string(),
            10.,
            theme.hint_text_color(theme.surface_1()),
        ))
        .finish();
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(2.)
        .with_child(padded(title, 4., 10., 2.));
    for design in &group.designs {
        column.add_child(row(panel, group, design, checked, appearance, today));
    }
    column.finish()
}

fn kind_icon(kind: DesignKind) -> (Icon, Fill) {
    match kind {
        DesignKind::DesignSystem => (Icon::PaintBrush, Fill::Solid(GREEN_TEXT)),
        DesignKind::Design => (Icon::LayoutAlt01, Fill::Solid(CYAN_TEXT)),
        DesignKind::Slides => (Icon::LayersThree01, Fill::Solid(AMBER_TEXT)),
        DesignKind::Document => (Icon::File, Fill::Solid(GRAY_TEXT)),
        DesignKind::Page => (Icon::Grid, Fill::Solid(GRAY_TEXT)),
    }
}

const CYAN_TEXT: pathfinder_color::ColorU = pathfinder_color::ColorU {
    r: 0x6C,
    g: 0xC9,
    b: 0xEA,
    a: 0xFF,
};
const GRAY_TEXT: pathfinder_color::ColorU = pathfinder_color::ColorU {
    r: 255,
    g: 255,
    b: 255,
    a: 191,
};

fn boxed_icon(content: Box<dyn Element>, size: f32, fill: Fill, corner: f32) -> Box<dyn Element> {
    let glyph = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_main_axis_alignment(MainAxisAlignment::Center)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_child(content)
        .finish();
    Container::new(
        ConstrainedBox::new(glyph)
            .with_width(size)
            .with_height(size)
            .finish(),
    )
    .with_background(fill)
    .with_corner_radius(radius(corner))
    .finish()
}

fn checkbox(on: bool, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    if on {
        let check = sized_icon(Icon::Check, theme.background(), 10.);
        boxed_icon(check, 16., theme.accent(), 3.)
    } else {
        boxed_icon(Flex::row().finish(), 16., fg_overlay(theme, 20), 3.)
    }
}

fn row(
    panel: &DesignsPanel,
    group: &Group,
    design: &Design,
    checked: Option<&[Design]>,
    appearance: &Appearance,
    today: NaiveDate,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let (icon, tint) = kind_icon(design.kind);
    let on = match checked {
        Some(checked) => checked.iter().any(|item| item.url == design.url),
        None => panel.selected.as_deref() == Some(design.url.as_str()),
    };
    let text = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(2.)
        .with_child(widgets::strong(
            appearance,
            design.title.clone(),
            12.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::label(
            appearance,
            listing::subtitle(design, today),
            11.,
            theme.sub_text_color(background),
        ))
        .finish();
    let mut content = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(10.);
    if checked.is_some() {
        content.add_child(checkbox(on, appearance));
    }
    content.add_child(boxed_icon(
        sized_icon(icon, tint, 14.),
        28.,
        fg_overlay(theme, 10),
        6.,
    ));
    content.add_child(Expanded::new(1., text).finish());
    if design.main {
        content.add_child(widgets::tag(appearance, "Principal", Tone::Ok, false));
    }

    let key = format!("{}\n{}", group.title, design.url);
    let kind = if checked.is_some() { "choice" } else { "row" };
    let click = if checked.is_some() {
        DesignsAction::ToggleCandidate(design.clone())
    } else {
        DesignsAction::Select(design.url.clone())
    };
    let is_choice = checked.is_some();
    let open = DesignsAction::Open(design.url.clone());
    let row = Hoverable::new(panel.mouse(kind, &key), move |mouse| {
        let border = if on {
            fg_overlay(theme, 15)
        } else {
            Fill::Solid(pathfinder_color::ColorU::transparent_black())
        };
        let mut row = Container::new(content.finish())
            .with_padding_left(10.)
            .with_padding_right(10.)
            .with_padding_top(7.)
            .with_padding_bottom(7.)
            .with_border(Border::all(1.).with_border_fill(border))
            .with_corner_radius(radius(6.));
        if on {
            row = row.with_background(fg_overlay(theme, 10));
        } else if mouse.is_mouse_over_element() {
            row = row.with_background(fg_overlay(theme, 5));
        }
        row.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(click.clone()));
    if is_choice {
        return row.finish();
    }
    let position_id = format!("designs-card-{key}");
    let card = row
        .on_double_click(move |ctx, _, _| ctx.dispatch_typed_action(open.clone()))
        .on_right_click({
            let position_id = position_id.clone();
            let (card, url) = (key.clone(), design.url.clone());
            move |ctx, _, position| {
                let Some(bounds) = ctx.element_position_by_id(&position_id) else {
                    return;
                };
                ctx.dispatch_typed_action(DesignsAction::OpenMenu(CardMenu {
                    card: card.clone(),
                    url: url.clone(),
                    offset: position - bounds.origin(),
                }));
            }
        })
        .finish();
    let card = SavePosition::new(card, &position_id).finish();
    let Some(menu) = panel.menu.as_ref().filter(|menu| menu.card == key) else {
        return card;
    };
    let mut anchor = Stack::new().with_child(card);
    anchor.add_positioned_overlay_child(
        card_menu(panel, design, appearance),
        OffsetPositioning::offset_from_parent(
            menu.offset,
            ParentOffsetBounds::WindowByPosition,
            ParentAnchor::TopLeft,
            ChildAnchor::TopLeft,
        ),
    );
    anchor.finish()
}

fn is_linked_here(panel: &DesignsPanel, design: &Design) -> bool {
    panel
        .current()
        .is_some_and(|project| project.links.contains(&design.url))
}

fn card_menu(panel: &DesignsPanel, design: &Design, appearance: &Appearance) -> Box<dyn Element> {
    menu_for(
        card_menu_items(
            design,
            is_linked_here(panel, design),
            panel.current().is_some(),
        ),
        None,
        CARD_MENU_WIDTH,
        DesignsAction::CloseMenu,
        |action, _| action,
        appearance,
    )
}

pub(super) fn card_menu_items(
    design: &Design,
    linked_here: bool,
    has_project: bool,
) -> Vec<MenuItem<DesignsAction>> {
    let item = |label: &'static str, icon, action| MenuItem {
        label: label.into(),
        icon,
        action,
        danger: false,
        separator_before: false,
        checked: false,
    };
    let url = || design.url.clone();
    let mut items = vec![
        item("Abrir", Icon::Globe, DesignsAction::Open(url())),
        item(
            "Abrir no navegador externo",
            Icon::LinkExternal,
            DesignsAction::OpenExternal(url()),
        ),
        item(
            "Usar no terminal",
            Icon::Terminal,
            DesignsAction::UseInTerminal(design.clone()),
        ),
        item("Copiar link", Icon::Link, DesignsAction::CopyLink(url())),
    ];
    if linked_here {
        items.push(MenuItem {
            separator_before: true,
            ..item(
                "Renomear",
                Icon::Pencil,
                DesignsAction::StartRenaming(design.clone()),
            )
        });
        if design.kind == DesignKind::DesignSystem && !design.main {
            items.push(item(
                "Tornar principal",
                Icon::Check,
                DesignsAction::SetMain(url()),
            ));
        }
        items.push(MenuItem {
            danger: true,
            separator_before: true,
            ..item(
                "Tirar do projeto",
                Icon::Trash,
                DesignsAction::Unlink(url()),
            )
        });
    } else if has_project {
        items.push(MenuItem {
            separator_before: true,
            ..item(
                "Trazer para este projeto",
                Icon::Plus,
                DesignsAction::Link(design.clone()),
            )
        });
    }
    items
}

/// Actions for the selected artifact, at the bottom of the panel.
fn selection(
    panel: &DesignsPanel,
    design: &Design,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let owners: Vec<&str> = panel
        .data
        .projects
        .iter()
        .filter(|project| project.links.contains(&design.url))
        .map(|project| project.name.as_str())
        .collect();
    let owner = if owners.is_empty() {
        "Sem projeto".to_owned()
    } else {
        format!("Vinculado a {}", owners.join(", "))
    };
    let linked_here = is_linked_here(panel, design);
    let mut primary = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(widgets::button(
            appearance,
            Some(Icon::Globe),
            "Abrir",
            ButtonVariant::Primary,
            panel.mouse("selection", "open"),
            DesignsAction::Open(design.url.clone()),
        ))
        .with_child(widgets::button(
            appearance,
            Some(Icon::Terminal),
            "Usar no terminal",
            ButtonVariant::Outline,
            panel.mouse("selection", "use"),
            DesignsAction::UseInTerminal(design.clone()),
        ))
        .with_child(widgets::button(
            appearance,
            Some(Icon::Link),
            "Copiar link",
            ButtonVariant::Outline,
            panel.mouse("selection", "copy"),
            DesignsAction::CopyLink(design.url.clone()),
        ));
    primary.add_child(spacer());
    let mut secondary = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.);
    if linked_here && design.kind == DesignKind::DesignSystem && !design.main {
        secondary.add_child(widgets::button(
            appearance,
            None,
            "Tornar principal",
            ButtonVariant::Naked,
            panel.mouse("selection", "main"),
            DesignsAction::SetMain(design.url.clone()),
        ));
    }
    if linked_here {
        secondary.add_child(widgets::button(
            appearance,
            None,
            "Renomear",
            ButtonVariant::Naked,
            panel.mouse("selection", "rename"),
            DesignsAction::StartRenaming(design.clone()),
        ));
    }
    secondary.add_child(if linked_here {
        widgets::button(
            appearance,
            None,
            "Tirar do projeto",
            ButtonVariant::Naked,
            panel.mouse("selection", "unlink"),
            DesignsAction::Unlink(design.url.clone()),
        )
    } else {
        widgets::button(
            appearance,
            Some(Icon::Plus),
            "Trazer para este projeto",
            ButtonVariant::Naked,
            panel.mouse("selection", "link"),
            DesignsAction::Link(design.clone()),
        )
    });
    let title = if linked_here && panel.renaming.as_ref() == Some(&design.url) {
        name_editor(panel, appearance, app)
    } else {
        widgets::strong(
            appearance,
            design.title.clone(),
            13.,
            theme.main_text_color(background),
        )
    };
    let column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(6.)
        .with_child(title)
        .with_child(widgets::label(
            appearance,
            owner,
            11.,
            theme.sub_text_color(background),
        ))
        .with_child(primary.finish())
        .with_child(secondary.finish())
        .finish();
    Container::new(padded(column, 14., 12., 10.))
        .with_border(Border::top(1.).with_border_fill(theme.outline()))
        .finish()
}

fn name_editor(
    panel: &DesignsPanel,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let input = widgets::field(
        appearance,
        &panel.name_input,
        panel.name_input.is_focused(app),
    );
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(Expanded::new(1., input).finish())
        .with_child(widgets::button(
            appearance,
            None,
            "Salvar",
            ButtonVariant::Primary,
            panel.mouse("rename", "save"),
            DesignsAction::SaveName,
        ))
        .with_child(widgets::button(
            appearance,
            None,
            "Cancelar",
            ButtonVariant::Naked,
            panel.mouse("rename", "cancel"),
            DesignsAction::CancelRenaming,
        ))
        .finish()
}

fn empty_state(panel: &DesignsPanel, appearance: &Appearance) -> Box<dyn Element> {
    let listed = !panel.data.catalog.designs.is_empty();
    let filtered = panel.filter != KindFilter::All;
    let project = panel.current();
    let suggested = project.map_or(0, |project| {
        listing::suggestions(&panel.data.projects, &project.name, &panel.data.catalog).len()
    });
    let mut buttons = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(8.);
    let (title, body) = if filtered {
        buttons.add_child(widgets::button(
            appearance,
            None,
            "Ver tudo",
            ButtonVariant::Outline,
            panel.mouse("empty", "clear"),
            DesignsAction::SetFilter(KindFilter::All),
        ));
        (
            "Nada deste tipo aqui".to_owned(),
            "Mostre todos os tipos ou vincule um artefato.".to_owned(),
        )
    } else if !listed {
        buttons.add_child(widgets::button(
            appearance,
            Some(Icon::Terminal),
            "Buscar com o Claude",
            ButtonVariant::Primary,
            panel.mouse("empty", "sync"),
            DesignsAction::SyncWithClaude,
        ));
        buttons.add_child(widgets::button(
            appearance,
            None,
            "Colar link",
            ButtonVariant::Outline,
            panel.mouse("empty", "paste"),
            DesignsAction::StartLinking,
        ));
        (
            "Traga seus designs do Claude".to_owned(),
            "O Claude lista os artefatos da sua conta e o Kikito guarda nome, tipo, data e link. \
             Você também pode colar um link."
                .to_owned(),
        )
    } else {
        let name = project.map_or("este projeto", |project| project.name.as_str());
        buttons.add_child(widgets::button(
            appearance,
            None,
            if suggested > 0 {
                "Ver sugestões"
            } else {
                "Escolher"
            },
            ButtonVariant::Primary,
            panel.mouse("empty", "choose"),
            DesignsAction::StartLinking,
        ));
        let body = match suggested {
            0 => "Escolha na lista da sua conta ou cole um link.".to_owned(),
            1 => "Há 1 artefato com nome parecido com o deste projeto.".to_owned(),
            count => format!("Há {count} artefatos com nome parecido com o deste projeto."),
        };
        (format!("Nenhum design em {name}"), body)
    };
    let theme = appearance.theme();
    let background = theme.surface_1();
    let column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(10.)
        .with_child(sized_icon(
            Icon::PaintBrush,
            theme.hint_text_color(background),
            28.,
        ))
        .with_child(widgets::strong(
            appearance,
            title,
            13.,
            theme.main_text_color(background),
        ))
        .with_child(
            ConstrainedBox::new(widgets::paragraph(
                appearance,
                body,
                12.,
                theme.sub_text_color(background),
            ))
            .with_max_width(320.)
            .finish(),
        )
        .with_child(buttons.finish())
        .finish();
    centered(column)
}

fn linking(
    panel: &DesignsPanel,
    project: &ProjectLinks,
    checked: &[Design],
    appearance: &Appearance,
    today: NaiveDate,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let groups = listing::candidates(
        &panel.data.projects,
        project,
        &panel.data.catalog,
        &panel.search,
    );
    let list = if groups.is_empty() {
        let text = if panel.data.catalog.designs.is_empty() {
            "Cole acima o link de um artefato do claude.ai."
        } else {
            "Nenhum artefato com esse nome."
        };
        centered(widgets::label(
            appearance,
            text,
            12.,
            theme.sub_text_color(background),
        ))
    } else {
        let rows = groups
            .iter()
            .map(|group| group_rows(panel, group, Some(checked), appearance, today))
            .collect();
        widgets::scrollable(appearance, panel.link_scroll.clone(), list_column(rows))
    };
    let confirm = match checked.len() {
        0 => "Vincular".to_owned(),
        count => format!("Vincular {count}"),
    };
    let footer = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(
            Expanded::new(
                1.,
                widgets::label(
                    appearance,
                    "Só o vínculo é salvo no projeto.",
                    11.,
                    theme.sub_text_color(background),
                ),
            )
            .finish(),
        )
        .with_child(widgets::button(
            appearance,
            None,
            "Cancelar",
            ButtonVariant::Outline,
            panel.mouse("linking", "cancel"),
            DesignsAction::CancelLinking,
        ))
        .with_child(widgets::button(
            appearance,
            None,
            &confirm,
            if checked.is_empty() {
                ButtonVariant::Outline
            } else {
                ButtonVariant::Primary
            },
            panel.mouse("linking", "confirm"),
            DesignsAction::ConfirmLinking,
        ))
        .finish();
    Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(padded(
            widgets::strong(
                appearance,
                format!("Vincular a {}", project.name),
                13.,
                theme.main_text_color(background),
            ),
            14.,
            12.,
            8.,
        ))
        .with_child(padded(
            widgets::text_input(
                appearance,
                &panel.search_input,
                panel.search_input.is_focused(app),
            ),
            14.,
            0.,
            2.,
        ))
        .with_child(Expanded::new(1., list).finish())
        .with_child(
            Container::new(padded(footer, 14., 10., 10.))
                .with_border(Border::top(1.).with_border_fill(theme.outline()))
                .finish(),
        )
        .finish()
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
