//! Overflow ("⋯") menu of the browser address bar. Measurements follow artboard 04 of the
//! "Kikito Terminal — Design System + Navegador" canvas.

use std::borrow::Cow;

use pathfinder_color::ColorU;
use pathfinder_geometry::vector::vec2f;
use project_browser::{BrowserTabId, SessionOwner};
use warp_core::ui::Icon;
use warp_core::ui::color::blend::Blend;
use warp_core::ui::theme::WarpTheme;
use warpui::elements::{
    Border, ConstrainedBox, Container, CrossAxisAlignment, Dismiss, DispatchEventResult,
    DropShadow, Element, EventHandler, Expanded, Flex, Hoverable, MainAxisSize, ParentElement,
    Rect, Text,
};
use warpui::platform::Cursor;
use warpui::text_layout::ClipConfig;

use super::view::{BrowserAction, dispatch, fg_overlay, mouse_state, radius, sized_icon};
use crate::appearance::Appearance;

const MENU_WIDTH: f32 = 232.;
const MENU_VERTICAL_PADDING: f32 = 9.;
const ITEM_VERTICAL_PADDING: f32 = 5.;
const ITEM_HORIZONTAL_PADDING: f32 = 14.;
const ITEM_GAP: f32 = 8.;
const ITEM_ICON_SIZE: f32 = 14.;
const ITEM_FONT_SIZE: f32 = 12.;
const SEPARATOR_VERTICAL_MARGIN: f32 = 4.;
const SUBMENU_CHEVRON_SIZE: f32 = 12.;
const DISABLED_OPACITY: u8 = 40;

enum Trailing {
    Nothing,
    Value(&'static str),
    Submenu,
}

struct Item {
    icon: Icon,
    label: Cow<'static, str>,
    trailing: Trailing,
    /// `None` renders the item disabled.
    action: Option<BrowserAction>,
}

enum Entry {
    Item(Item),
    Separator,
}

fn item(
    icon: Icon,
    label: impl Into<Cow<'static, str>>,
    trailing: Trailing,
    action: Option<BrowserAction>,
) -> Entry {
    Entry::Item(Item {
        icon,
        label: label.into(),
        trailing,
        action,
    })
}

/// What the overflow menu can offer for the selected tab.
pub(super) struct MenuState {
    pub(super) can_inspect: bool,
    pub(super) can_open_external: bool,
    /// Whether responsive mode is on; `None` without a selected tab.
    pub(super) responsive: Option<bool>,
    pub(super) split: SplitMenu,
}

/// Split view entries of the overflow menu.
pub(super) enum SplitMenu {
    Unavailable,
    /// The selected tab is shown side by side with another one.
    Paired(BrowserTabId),
    /// Tabs of the group the selected one can be split with, and their titles.
    Candidates(Vec<(BrowserTabId, String)>),
}

fn entries(state: MenuState) -> Vec<Entry> {
    let MenuState {
        can_inspect,
        can_open_external,
        responsive,
        split,
    } = state;
    let mut entries = vec![
        item(
            Icon::Plus,
            "Nova aba",
            Trailing::Nothing,
            Some(BrowserAction::NewTab),
        ),
        item(
            Icon::ReverseLeft,
            "Restaurar aba fechada",
            Trailing::Nothing,
            None,
        ),
        Entry::Separator,
        item(Icon::History, "Histórico", Trailing::Nothing, None),
        item(Icon::Download, "Downloads", Trailing::Nothing, None),
        item(Icon::Search, "Buscar na página", Trailing::Nothing, None),
        item(Icon::Maximize, "Zoom", Trailing::Value("100%"), None),
        Entry::Separator,
        item(
            Icon::Code2,
            "Ferramentas do desenvolvedor",
            Trailing::Nothing,
            can_inspect.then_some(BrowserAction::OpenDevTools),
        ),
        item(
            Icon::Phone01,
            if responsive == Some(true) {
                "Sair do modo responsivo"
            } else {
                "Modo responsivo"
            },
            Trailing::Value("Ctrl+Shift+M"),
            responsive.map(|_| BrowserAction::ToggleResponsive),
        ),
        item(
            Icon::LinkExternal,
            "Abrir no navegador externo",
            Trailing::Nothing,
            can_open_external.then_some(BrowserAction::OpenExternal),
        ),
        item(Icon::Folder, "Mover para grupo", Trailing::Submenu, None),
        Entry::Separator,
    ];
    match split {
        SplitMenu::Paired(tab) => entries.push(item(
            Icon::LayoutAlt01,
            "Desfazer divisão",
            Trailing::Nothing,
            Some(BrowserAction::Unsplit(tab)),
        )),
        SplitMenu::Candidates(tabs) if !tabs.is_empty() => {
            entries.extend(tabs.into_iter().map(|(tab, title)| {
                item(
                    Icon::LayoutAlt01,
                    format!("Dividir com «{title}»"),
                    Trailing::Nothing,
                    Some(BrowserAction::SplitWith(tab)),
                )
            }));
        }
        SplitMenu::Candidates(_) | SplitMenu::Unavailable => entries.push(item(
            Icon::LayoutAlt01,
            "Dividir com a aba…",
            Trailing::Nothing,
            None,
        )),
    }
    entries.extend([
        Entry::Separator,
        item(
            Icon::Settings,
            "Configurações do navegador",
            Trailing::Nothing,
            None,
        ),
    ]);
    entries
}

pub(super) fn browser_menu(
    appearance: &Appearance,
    theme: &WarpTheme,
    state: MenuState,
) -> Box<dyn Element> {
    let mut column = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
    for (index, entry) in entries(state).into_iter().enumerate() {
        column.add_child(match entry {
            Entry::Item(item) => row(appearance, theme, index as u64, item),
            Entry::Separator => separator(theme),
        });
    }
    let panel = ConstrainedBox::new(
        Container::new(column.finish())
            .with_background(theme.surface_2())
            .with_border(Border::all(1.).with_border_fill(theme.outline()))
            .with_corner_radius(radius(5.))
            .with_padding_top(MENU_VERTICAL_PADDING)
            .with_padding_bottom(MENU_VERTICAL_PADDING)
            .with_drop_shadow(
                DropShadow::new_with_standard_offset_and_spread(ColorU::new(0, 0, 0, 102))
                    .with_offset(vec2f(0., 8.)),
            )
            .finish(),
    )
    .with_width(MENU_WIDTH)
    .finish();
    // Disabled rows, separators and the panel padding have no handler of their own; without this
    // a press on them would fall through to `Dismiss` and close the menu.
    let panel = EventHandler::new(panel)
        .on_left_mouse_down(|_, _, _| DispatchEventResult::StopPropagation)
        .on_keydown(|ctx, _, keystroke| {
            if keystroke.key.eq_ignore_ascii_case("escape") {
                dispatch(ctx, BrowserAction::CloseMenu);
                DispatchEventResult::StopPropagation
            } else {
                DispatchEventResult::PropagateToParent
            }
        })
        .with_always_handle()
        .finish();
    Dismiss::new(panel)
        .on_dismiss(|ctx, _| dispatch(ctx, BrowserAction::CloseMenu))
        .prevent_interaction_with_other_elements()
        .dismiss_on_right_click()
        .finish()
}

fn row(appearance: &Appearance, theme: &WarpTheme, index: u64, item: Item) -> Box<dyn Element> {
    let Item {
        icon,
        label,
        trailing,
        action,
    } = item;
    let enabled = action.is_some();
    let family = appearance.ui_font_family();
    let menu_background = theme.surface_2();
    let mut hoverable = Hoverable::new(mouse_state("browser-menu-item", index), |mouse| {
        let highlight =
            (enabled && mouse.is_mouse_over_element()).then(|| theme.accent_button_color());
        let color = if enabled {
            theme.main_text_color(match highlight {
                Some(highlight) => menu_background.blend(&highlight),
                None => menu_background,
            })
        } else {
            fg_overlay(theme, DISABLED_OPACITY)
        };
        let mut content = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(ITEM_GAP)
            .with_child(sized_icon(icon, color, ITEM_ICON_SIZE))
            .with_child(
                Expanded::new(
                    1.,
                    Text::new_inline(label.clone(), family, ITEM_FONT_SIZE)
                        .with_color(color.into())
                        .soft_wrap(false)
                        .with_clip(ClipConfig::ellipsis())
                        .finish(),
                )
                .finish(),
            );
        match trailing {
            Trailing::Nothing => {}
            Trailing::Value(value) => {
                let value_color = if enabled {
                    theme.hint_text_color(menu_background)
                } else {
                    color
                };
                content.add_child(
                    Text::new_inline(value, family, ITEM_FONT_SIZE)
                        .with_color(value_color.into())
                        .soft_wrap(false)
                        .finish(),
                );
            }
            Trailing::Submenu => {
                content.add_child(sized_icon(Icon::ChevronRight, color, SUBMENU_CHEVRON_SIZE));
            }
        }
        let mut body = Container::new(content.finish())
            .with_padding_left(ITEM_HORIZONTAL_PADDING)
            .with_padding_right(ITEM_HORIZONTAL_PADDING)
            .with_padding_top(ITEM_VERTICAL_PADDING)
            .with_padding_bottom(ITEM_VERTICAL_PADDING);
        if let Some(highlight) = highlight {
            body = body.with_background(highlight);
        }
        body.finish()
    });
    if let Some(action) = action {
        hoverable = hoverable
            .with_cursor(Cursor::PointingHand)
            .on_click(move |ctx, _, _| {
                dispatch(ctx, BrowserAction::CloseMenu);
                dispatch(ctx, action.clone());
            });
    }
    hoverable.finish()
}

fn separator(theme: &WarpTheme) -> Box<dyn Element> {
    Container::new(
        ConstrainedBox::new(Rect::new().with_background(theme.outline()).finish())
            .with_height(1.)
            .finish(),
    )
    .with_margin_top(SEPARATOR_VERTICAL_MARGIN)
    .with_margin_bottom(SEPARATOR_VERTICAL_MARGIN)
    .finish()
}

const OVERVIEW_WIDTH: f32 = 320.;

pub(super) struct OverviewGroup {
    pub(super) label: String,
    pub(super) tabs: usize,
    pub(super) owner: SessionOwner,
    pub(super) active: bool,
}

/// "Visão do projeto" popover (artboard 05): every tab group of the project with its tab count.
pub(super) fn group_overview(
    appearance: &Appearance,
    theme: &WarpTheme,
    groups: Vec<OverviewGroup>,
) -> Box<dyn Element> {
    let family = appearance.ui_font_family();
    let menu_background = theme.surface_2();
    let mut column = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
    column.add_child(
        Container::new(
            Text::new_inline("VISÃO DO PROJETO", family, 10.)
                .with_color(theme.hint_text_color(menu_background).into())
                .soft_wrap(false)
                .finish(),
        )
        .with_padding_left(ITEM_HORIZONTAL_PADDING)
        .with_padding_right(ITEM_HORIZONTAL_PADDING)
        .with_padding_top(ITEM_VERTICAL_PADDING)
        .with_padding_bottom(ITEM_VERTICAL_PADDING)
        .finish(),
    );
    for (index, group) in groups.into_iter().enumerate() {
        let OverviewGroup {
            label,
            tabs,
            owner,
            active,
        } = group;
        let icon = if owner.terminal_session_id.is_some() {
            Icon::Terminal
        } else {
            Icon::User
        };
        let count = if tabs == 1 {
            "1 aba".to_owned()
        } else {
            format!("{tabs} abas")
        };
        let highlight_fill = theme.accent_button_color();
        let highlighted_text = theme.main_text_color(menu_background.blend(&highlight_fill));
        let plain_text = theme.main_text_color(menu_background);
        column.add_child(
            Hoverable::new(mouse_state("overview-group", index as u64), move |mouse| {
                let highlight = (active || mouse.is_mouse_over_element()).then_some(highlight_fill);
                let color = if highlight.is_some() {
                    highlighted_text
                } else {
                    plain_text
                };
                let mut body = Container::new(
                    Flex::row()
                        .with_main_axis_size(MainAxisSize::Max)
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_spacing(ITEM_GAP)
                        .with_child(sized_icon(icon, color, ITEM_ICON_SIZE))
                        .with_child(
                            Expanded::new(
                                1.,
                                Text::new_inline(label.clone(), family, ITEM_FONT_SIZE)
                                    .with_color(color.into())
                                    .soft_wrap(false)
                                    .with_clip(ClipConfig::ellipsis())
                                    .finish(),
                            )
                            .finish(),
                        )
                        .with_child(
                            Text::new_inline(count.clone(), family, ITEM_FONT_SIZE)
                                .with_color(color.into())
                                .soft_wrap(false)
                                .finish(),
                        )
                        .finish(),
                )
                .with_padding_left(ITEM_HORIZONTAL_PADDING)
                .with_padding_right(ITEM_HORIZONTAL_PADDING)
                .with_padding_top(ITEM_VERTICAL_PADDING)
                .with_padding_bottom(ITEM_VERTICAL_PADDING);
                if let Some(highlight) = highlight {
                    body = body.with_background(highlight);
                }
                body.finish()
            })
            .with_cursor(Cursor::PointingHand)
            .on_click(move |ctx, _, _| {
                dispatch(ctx, BrowserAction::CloseOverview);
                dispatch(ctx, BrowserAction::SelectGroup(owner));
            })
            .finish(),
        );
    }
    let panel = ConstrainedBox::new(
        Container::new(column.finish())
            .with_background(menu_background)
            .with_border(Border::all(1.).with_border_fill(theme.outline()))
            .with_corner_radius(radius(5.))
            .with_padding_top(6.)
            .with_padding_bottom(6.)
            .with_drop_shadow(
                DropShadow::new_with_standard_offset_and_spread(ColorU::new(0, 0, 0, 102))
                    .with_offset(vec2f(0., 8.)),
            )
            .finish(),
    )
    .with_width(OVERVIEW_WIDTH)
    .finish();
    let panel = EventHandler::new(panel)
        .on_left_mouse_down(|_, _, _| DispatchEventResult::StopPropagation)
        .on_keydown(|ctx, _, keystroke| {
            if keystroke.key.eq_ignore_ascii_case("escape") {
                dispatch(ctx, BrowserAction::CloseOverview);
                DispatchEventResult::StopPropagation
            } else {
                DispatchEventResult::PropagateToParent
            }
        })
        .with_always_handle()
        .finish();
    Dismiss::new(panel)
        .on_dismiss(|ctx, _| dispatch(ctx, BrowserAction::CloseOverview))
        .prevent_interaction_with_other_elements()
        .dismiss_on_right_click()
        .finish()
}
