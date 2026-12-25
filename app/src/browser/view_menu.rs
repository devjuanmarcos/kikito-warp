//! Overflow ("⋯") menu of the browser address bar and context menu of its tabs. Measurements follow artboard 04 of the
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

use super::split::CloseScope;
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
    Value(Cow<'static, str>),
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
    pub(super) can_restore: bool,
    /// Whether responsive mode is on; `None` without a selected tab.
    pub(super) responsive: Option<bool>,
    pub(super) split: SplitMenu,
    /// Tab groups to switch between; empty when the project only has the one shown.
    pub(super) groups: Vec<TabGroup>,
}

/// The user's tabs, or the ones an agent opened from its terminal.
pub(super) struct TabGroup {
    pub(super) label: String,
    pub(super) tabs: usize,
    pub(super) owner: SessionOwner,
    pub(super) active: bool,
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
        can_restore,
        responsive,
        split,
        groups,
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
            can_restore.then_some(BrowserAction::RestoreTab),
        ),
        Entry::Separator,
        item(Icon::History, "Histórico", Trailing::Nothing, None),
        item(Icon::Download, "Downloads", Trailing::Nothing, None),
        item(Icon::Search, "Buscar na página", Trailing::Nothing, None),
        item(Icon::Maximize, "Zoom", Trailing::Value("100%".into()), None),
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
            Trailing::Value("Ctrl+Shift+M".into()),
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
    if !groups.is_empty() {
        entries.push(Entry::Separator);
        entries.extend(groups.into_iter().map(|group| {
            let icon = if group.active {
                Icon::Check
            } else if group.owner.terminal_session_id.is_some() {
                Icon::Terminal
            } else {
                Icon::User
            };
            let count = match group.tabs {
                1 => "1 aba".to_owned(),
                tabs => format!("{tabs} abas"),
            };
            item(
                icon,
                group.label,
                Trailing::Value(count.into()),
                Some(BrowserAction::SelectGroup(group.owner)),
            )
        }));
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

/// What the context menu can offer for the clicked tab.
pub(super) struct TabMenuState {
    pub(super) tab: BrowserTabId,
    /// False for blank tabs and extension panels, whose address means nothing outside the tab.
    pub(super) has_address: bool,
    pub(super) is_panel: bool,
    pub(super) pinned: bool,
    pub(super) muted: bool,
    pub(super) split: TabSplit,
    pub(super) has_others: bool,
    pub(super) has_right: bool,
    pub(super) can_restore: bool,
}

pub(super) enum TabSplit {
    Unavailable,
    Paired,
    /// Can go side by side with the selected tab.
    WithSelected,
}

fn tab_entries(state: TabMenuState) -> Vec<Entry> {
    let TabMenuState {
        tab,
        has_address,
        is_panel,
        pinned,
        muted,
        split,
        has_others,
        has_right,
        can_restore,
    } = state;
    let entry = |icon, label: &'static str, enabled: bool, action| {
        item(icon, label, Trailing::Nothing, enabled.then_some(action))
    };
    let (pin_icon, pin_label) = if pinned {
        (Icon::PinFilled, "Desafixar aba")
    } else {
        (Icon::Pin, "Fixar aba")
    };
    let (sound_icon, sound_label) = if muted {
        (Icon::VolumeMax, "Ativar som da aba")
    } else {
        (Icon::VolumeX, "Silenciar aba")
    };
    let (split_label, can_split, split_action) = match split {
        TabSplit::Paired => ("Desfazer divisão", true, BrowserAction::Unsplit(tab)),
        TabSplit::WithSelected => (
            "Dividir com a aba atual",
            true,
            BrowserAction::SplitWith(tab),
        ),
        TabSplit::Unavailable => (
            "Dividir com a aba atual",
            false,
            BrowserAction::SplitWith(tab),
        ),
    };
    vec![
        entry(Icon::Plus, "Nova aba", true, BrowserAction::NewTab),
        entry(
            Icon::Refresh,
            "Recarregar",
            !is_panel,
            BrowserAction::ReloadTab(tab),
        ),
        entry(
            Icon::Duplicate,
            "Duplicar",
            has_address,
            BrowserAction::DuplicateTab(tab),
        ),
        entry(
            pin_icon,
            pin_label,
            !is_panel,
            BrowserAction::PinTab(tab, !pinned),
        ),
        entry(
            sound_icon,
            sound_label,
            true,
            BrowserAction::MuteTab(tab, !muted),
        ),
        entry(Icon::LayoutAlt01, split_label, can_split, split_action),
        Entry::Separator,
        entry(
            Icon::CursorSelect,
            "Mostrar ao Claude",
            has_address,
            BrowserAction::ShowTabToAgent(tab),
        ),
        entry(
            Icon::Copy,
            "Copiar endereço",
            has_address,
            BrowserAction::CopyAddress(tab),
        ),
        entry(
            Icon::LinkExternal,
            "Abrir no navegador externo",
            has_address,
            BrowserAction::OpenTabExternal(tab),
        ),
        Entry::Separator,
        entry(Icon::X, "Fechar aba", true, BrowserAction::CloseTab(tab)),
        entry(
            Icon::X,
            "Fechar outras abas",
            has_others,
            BrowserAction::CloseTabs(tab, CloseScope::Others),
        ),
        entry(
            Icon::X,
            "Fechar abas à direita",
            has_right,
            BrowserAction::CloseTabs(tab, CloseScope::ToRight),
        ),
        entry(
            Icon::XCircle,
            "Fechar todas as abas",
            true,
            BrowserAction::CloseTabs(tab, CloseScope::All),
        ),
        Entry::Separator,
        entry(
            Icon::ReverseLeft,
            "Reabrir aba fechada",
            can_restore,
            BrowserAction::RestoreTab,
        ),
    ]
}

pub(super) fn browser_menu(
    appearance: &Appearance,
    theme: &WarpTheme,
    state: MenuState,
) -> Box<dyn Element> {
    panel(appearance, theme, "browser-menu-item", entries(state))
}

pub(super) fn tab_menu(
    appearance: &Appearance,
    theme: &WarpTheme,
    state: TabMenuState,
) -> Box<dyn Element> {
    panel(appearance, theme, "tab-menu-item", tab_entries(state))
}

fn panel(
    appearance: &Appearance,
    theme: &WarpTheme,
    kind: &'static str,
    entries: Vec<Entry>,
) -> Box<dyn Element> {
    let mut column = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
    for (index, entry) in entries.into_iter().enumerate() {
        column.add_child(match entry {
            Entry::Item(item) => row(appearance, theme, (kind, index as u64), item),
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

fn row(
    appearance: &Appearance,
    theme: &WarpTheme,
    key: (&'static str, u64),
    item: Item,
) -> Box<dyn Element> {
    let Item {
        icon,
        label,
        trailing,
        action,
    } = item;
    let enabled = action.is_some();
    let family = appearance.ui_font_family();
    let menu_background = theme.surface_2();
    let mut hoverable = Hoverable::new(mouse_state(key.0, key.1), |mouse| {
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
        match &trailing {
            Trailing::Nothing => {}
            Trailing::Value(value) => {
                let value_color = if enabled {
                    theme.hint_text_color(menu_background)
                } else {
                    color
                };
                content.add_child(
                    Text::new_inline(value.clone(), family, ITEM_FONT_SIZE)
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
