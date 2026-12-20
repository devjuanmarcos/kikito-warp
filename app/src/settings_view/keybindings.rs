use std::collections::HashMap;

use itertools::Itertools;
use warp_core::ui::theme::Fill as ThemeFill;
use warp_errors::report_error;
use warpui::elements::{
    Border, ClippedScrollStateHandle, ClippedScrollable, ConstrainedBox, Container, CornerRadius,
    CrossAxisAlignment, DispatchEventResult, Empty, EventHandler, Expanded, Fill, Flex, Hoverable,
    MainAxisSize, MouseStateHandle, ParentElement, Radius, SavePosition, ScrollbarWidth,
    Shrinkable, Text, Wrap,
};
use warpui::fonts::{Properties, Weight};
use warpui::keymap::{ContextPredicate, DescriptionContext, Keystroke, Trigger};
use warpui::platform::Cursor;
use warpui::presenter::ChildView;
use warpui::text_layout::ClipConfig;
use warpui::units::Pixels;
use warpui::{
    AppContext, Element, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle,
};

use super::SettingsSection;
use super::keybinding_scope::contexts_overlap;
use super::kt_style::{
    ButtonKind, KbdSize, TagTone, filter_chip, ghost_background, group_title, kbd_keys,
    keystroke_labels, mouse_state, search_field_frame, section_description, section_title,
    settings_box, settings_row_compact, small_button, t_hint, t_main, t_sub,
};
use super::settings_page::{
    MatchData, PageType, SettingsPageMeta, SettingsPageViewHandle, SettingsWidget,
};
use crate::appearance::Appearance;
use crate::editor::{
    EditorView, Event as EditorEvent, PropagateAndNoOpNavigationKeys, SingleLineEditorOptions,
    TextOptions,
};
use crate::keyboard::{UserDefinedKeybinding, write_custom_keybinding};
use crate::settings::CloudPreferencesSettings;
use crate::ui_components::icons::Icon;
use crate::util::bindings::{
    BindingGroup, CommandBinding, filter_bindings_including_keystroke, reset_keybinding_to_default,
    set_custom_keybinding, trigger_to_keystroke,
};
use crate::{TelemetryEvent, send_telemetry_from_ctx};

const PAGE_GAP: f32 = 14.;
const GROUP_GAP: f32 = 8.;
const SEARCH_HEIGHT: f32 = 30.;
const RECORDING_FIELD_HEIGHT: f32 = 24.;

pub const SEARCH_PLACEHOLDER: &str = "Buscar por ação ou tecla";
const PAGE_TITLE: &str = "Atalhos de teclado";
const PAGE_DESCRIPTION: &str = "Clique na tecla para gravar outra; Esc cancela.";
const NOT_SYNCED_DESCRIPTION: &str = "Os atalhos de teclado não são sincronizados.";
const RESET_ALL_BUTTON_TEXT: &str = "Restaurar todos";
const RECORDING_PLACEHOLDER: &str = "Pressione as teclas…";
const DEFINE_BUTTON_TEXT: &str = "Definir";
const MODIFIED_NOTE: &str = "Alterado por você";
const NO_DEFAULT_KEYS_COUNT: &str = "ações novas, ainda sem tecla padrão";
const NO_RESULTS_TEXT: &str = "Nenhum atalho encontrado.";
const ALL_CHIP_TEXT: &str = "Todos";
const MODIFIED_CHIP_TEXT: &str = "Modificados";
const CONFLICTS_CHIP_TEXT: &str = "Conflitos";
const CANCEL_BUTTON_TEXT: &str = "Cancelar";
const CLEAR_BUTTON_TEXT: &str = "Limpar";
const SAVE_BUTTON_TEXT: &str = "Salvar";

/// Notifier for custom keybinding changed. Views could subscribe to this for
/// KeybindingChangedEvent.
#[derive(Default)]
pub struct KeybindingChangedNotifier {}

impl KeybindingChangedNotifier {
    pub fn new() -> Self {
        Default::default()
    }

    #[cfg(test)]
    pub fn mock() -> Self {
        Self::new()
    }
}

pub enum KeybindingChangedEvent {
    BindingChanged {
        /// Name of the keybinding that is being changed.
        binding_name: String,
        new_trigger: Option<Keystroke>,
    },
}

impl Entity for KeybindingChangedNotifier {
    type Event = KeybindingChangedEvent;
}

impl SingletonEntity for KeybindingChangedNotifier {}

#[derive(Clone, Debug)]
pub struct KeyBindingModifyingState {
    pub current_binding: Option<Keystroke>,
    pub unsaved_binding: Option<Keystroke>,
}

impl KeyBindingModifyingState {
    pub fn new(state: Option<Keystroke>) -> KeyBindingModifyingState {
        Self {
            current_binding: state.clone(),
            unsaved_binding: state,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.current_binding != self.unsaved_binding
    }
}

/// Group a shortcut is listed under, matching the design's chips and group headings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeybindingCategory {
    Kikito,
    Browser,
    TabsAndPanes,
    Terminal,
    VersionControl,
    Editor,
    General,
}

impl KeybindingCategory {
    /// Order of the group headings in the list.
    pub(super) const GROUP_ORDER: [KeybindingCategory; 7] = [
        KeybindingCategory::Kikito,
        KeybindingCategory::Browser,
        KeybindingCategory::TabsAndPanes,
        KeybindingCategory::Terminal,
        KeybindingCategory::VersionControl,
        KeybindingCategory::Editor,
        KeybindingCategory::General,
    ];

    /// Order of the filter chips.
    pub(super) const CHIP_ORDER: [KeybindingCategory; 7] = [
        KeybindingCategory::Kikito,
        KeybindingCategory::TabsAndPanes,
        KeybindingCategory::Terminal,
        KeybindingCategory::Browser,
        KeybindingCategory::VersionControl,
        KeybindingCategory::Editor,
        KeybindingCategory::General,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            KeybindingCategory::Kikito => "Kikito",
            KeybindingCategory::Browser => "Navegador",
            KeybindingCategory::TabsAndPanes => "Abas e painéis",
            KeybindingCategory::Terminal => "Terminal",
            KeybindingCategory::VersionControl => "Controle de versão",
            KeybindingCategory::Editor => "Editor",
            KeybindingCategory::General => "Geral",
        }
    }

    fn group_position(self) -> usize {
        Self::GROUP_ORDER
            .iter()
            .position(|category| *category == self)
            .unwrap_or(Self::GROUP_ORDER.len())
    }

    fn chip_id(self) -> i64 {
        Self::CHIP_ORDER
            .iter()
            .position(|category| *category == self)
            .unwrap_or_default() as i64
    }
}

/// Category of a binding from its `scope:action` name, with its binding group as a fallback.
pub(super) fn keybinding_category(name: &str, group: Option<BindingGroup>) -> KeybindingCategory {
    let (scope, action) = name.split_once(':').unwrap_or(("", name));
    let words = action.split('_').collect::<Vec<_>>();
    let has_word = |candidates: &[&str]| words.iter().any(|word| candidates.contains(word));

    if matches!(scope, "browser" | "browser_view" | "project_browser") {
        return KeybindingCategory::Browser;
    }
    if scope == "project_buttons"
        || action.contains("local_workspace")
        || action.contains("local_browser")
        || action.contains("organization")
        || action.ends_with("_project")
        || action == "open_repository"
    {
        return KeybindingCategory::Kikito;
    }
    if matches!(scope, "git" | "source_control" | "code_review")
        || action.contains("code_review")
        || action.contains("source_control")
        || has_word(&["git", "commit", "branch", "stash", "diff"])
    {
        return KeybindingCategory::VersionControl;
    }
    if matches!(scope, "pane_group" | "pane" | "tab")
        || name == "app:reopen_closed_session"
        || (matches!(scope, "workspace" | "root_view")
            && has_word(&["tab", "tabs", "pane", "panes", "panel", "window", "focus"]))
    {
        return KeybindingCategory::TabsAndPanes;
    }
    if matches!(scope, "terminal" | "input" | "find" | "block")
        || matches!(group, Some(BindingGroup::Terminal))
    {
        return KeybindingCategory::Terminal;
    }
    if matches!(
        scope,
        "editor_view" | "editor" | "code_view" | "code_editor" | "file_tree"
    ) {
        return KeybindingCategory::Editor;
    }
    KeybindingCategory::General
}

/// Esc alone cancels recording instead of becoming the new shortcut.
pub(super) fn is_cancel_keystroke(keystroke: &Keystroke) -> bool {
    keystroke.key == "escape"
        && !(keystroke.ctrl || keystroke.alt || keystroke.shift || keystroke.cmd || keystroke.meta)
}

/// Whether `binding` differs from the trigger it had before any user override.
pub(super) fn is_modified(
    binding: &CommandBinding,
    default_triggers: &HashMap<String, Option<Keystroke>>,
) -> bool {
    default_triggers
        .get(&binding.name)
        .is_some_and(|default| *default != binding.trigger)
}

/// Saved triggers indexed by keystroke, to find which other actions share a shortcut.
pub(super) struct ConflictIndex<'a> {
    by_keystroke: HashMap<&'a Keystroke, Vec<&'a CommandBinding>>,
    contexts: &'a HashMap<String, Vec<ContextPredicate>>,
}

impl<'a> ConflictIndex<'a> {
    pub(super) fn new(
        bindings: &'a [CommandBinding],
        contexts: &'a HashMap<String, Vec<ContextPredicate>>,
    ) -> Self {
        let mut by_keystroke: HashMap<&Keystroke, Vec<&CommandBinding>> = HashMap::new();
        for binding in bindings {
            if let Some(trigger) = &binding.trigger {
                by_keystroke.entry(trigger).or_default().push(binding);
            }
        }
        Self {
            by_keystroke,
            contexts,
        }
    }

    /// Description of another action that uses `binding`'s trigger in a context that can be
    /// active at the same time. Bindings sharing a name are one action persisted under the same
    /// key, and bindings sharing a description are the same action declared for different views,
    /// so neither counts as a conflict.
    pub(super) fn partner(&self, binding: &CommandBinding) -> Option<&'a str> {
        let description = binding.description.in_context(DescriptionContext::Default);
        self.by_keystroke
            .get(binding.trigger.as_ref()?)?
            .iter()
            .map(|other| {
                (
                    other,
                    other.description.in_context(DescriptionContext::Default),
                )
            })
            .find(|(other, other_description)| {
                other.name != binding.name
                    && *other_description != description
                    && self.can_collide(&binding.name, &other.name)
            })
            .map(|(_, other_description)| other_description)
    }

    /// Bindings without known contexts are assumed to collide.
    fn can_collide(&self, name: &str, other: &str) -> bool {
        let (Some(contexts), Some(others)) = (self.contexts.get(name), self.contexts.get(other))
        else {
            return true;
        };
        contexts
            .iter()
            .any(|context| others.iter().any(|o| contexts_overlap(context, o)))
    }

    /// Number of distinct actions whose shortcut is also used by another action.
    pub(super) fn conflict_count(&self) -> usize {
        self.by_keystroke
            .values()
            .flatten()
            .filter(|binding| self.partner(binding).is_some())
            .map(|binding| binding.description.in_context(DescriptionContext::Default))
            .unique()
            .count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum KeybindingFilter {
    #[default]
    All,
    Category(KeybindingCategory),
    Modified,
    Conflicts,
}

pub struct KeybindingsView {
    page: PageType<Self>,
    search_editor: ViewHandle<EditorView>,
    clipped_scroll_state: ClippedScrollStateHandle,
    bindings: Option<Vec<CommandBinding>>,
    /// Trigger of each binding before user overrides, keyed by binding name.
    default_triggers: HashMap<String, Option<Keystroke>>,
    /// Context predicates of every registration of a binding, keyed by binding name.
    binding_contexts: HashMap<String, Vec<ContextPredicate>>,
    modifying_row: Option<KeyBindingModifyingState>,
    filter: KeybindingFilter,
    pub rows: Option<Vec<KeybindingRow>>,
}

#[derive(Debug)]
pub enum KeybindingsViewAction {
    KeybindingRowClicked(usize),
    KeystrokeDefined(usize, Keystroke),
    ResetToDefaultKeyStroke(usize),
    ResetAllToDefault,
    CancelKeyStrokeEditing(usize),
    ConfirmKeyStroke(usize),
    RemoveKeyStroke(usize),
    SetFilter(KeybindingFilter),
}

#[derive(Default, Clone)]
struct RowMouseStates {
    keystroke_row_mouse_state: MouseStateHandle,
    reset_to_default_mouse_state: MouseStateHandle,
    define_mouse_state: MouseStateHandle,
    remove_mouse_state: MouseStateHandle,
    cancel_mouse_state: MouseStateHandle,
    save_mouse_state: MouseStateHandle,
}

/// Wrapper around the CommandBinding structure that includes the styling/render-specific
/// attributes (such as MouseStateHandles)
#[derive(Clone)]
pub struct KeybindingRow {
    pub binding: CommandBinding,
    mouse_state_handles: RowMouseStates,
    editor_open: bool,
}

impl From<(Option<Vec<usize>>, &CommandBinding)> for KeybindingRow {
    fn from(orig: (Option<Vec<usize>>, &CommandBinding)) -> Self {
        Self {
            binding: orig.1.clone(),
            mouse_state_handles: Default::default(),
            editor_open: false,
        }
    }
}

impl KeybindingRow {
    fn category(&self) -> KeybindingCategory {
        keybinding_category(&self.binding.name, self.binding.group)
    }
}

/// Per-row facts derived from the whole binding list at render time.
struct RowStatus<'a> {
    index: usize,
    is_disabled: bool,
    is_modified: bool,
    conflict_with: Option<&'a str>,
}

fn row_note_text(text: &str, color: ThemeFill, appearance: &Appearance) -> Box<dyn Element> {
    Text::new(text.to_owned(), appearance.ui_font_family(), 11.)
        .with_color(color.into_solid())
        .with_line_height_ratio(16. / 11.)
        .finish()
}

fn hint_text(text: &str, size: f32, appearance: &Appearance) -> Box<dyn Element> {
    Text::new_inline(text.to_owned(), appearance.ui_font_family(), size)
        .with_color(t_hint(appearance.theme()).into_solid())
        .with_clip(ClipConfig::ellipsis())
        .finish()
}

impl KeybindingRow {
    fn render(&self, status: &RowStatus, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let index = status.index;
        let note = match status.conflict_with {
            Some(other) => Some((format!("Conflito com “{other}”"), TagTone::Warn.text(theme))),
            None if status.is_modified => Some((MODIFIED_NOTE.to_owned(), t_sub(theme))),
            None => None,
        };
        let warn_background = status
            .conflict_with
            .and_then(|_| TagTone::Warn.row_background(theme));

        let mut trailing = Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.);
        if self.editor_open {
            trailing.add_child(self.render_recording_controls(index, appearance));
        } else {
            match &self.binding.trigger {
                Some(keystroke) => trailing.add_child(kbd_keys(
                    &keystroke_labels(keystroke),
                    KbdSize::Row,
                    appearance,
                )),
                None if status.is_disabled => {}
                None => trailing.add_child(small_button(
                    DEFINE_BUTTON_TEXT,
                    None,
                    ButtonKind::Naked,
                    self.mouse_state_handles.define_mouse_state.clone(),
                    move |ctx| {
                        ctx.dispatch_typed_action(KeybindingsViewAction::KeybindingRowClicked(
                            index,
                        ))
                    },
                    appearance,
                )),
            }
        }
        if status.is_modified && !status.is_disabled {
            trailing.add_child(small_button(
                "",
                Some(Icon::RefreshCcw),
                ButtonKind::NakedIcon,
                self.mouse_state_handles
                    .reset_to_default_mouse_state
                    .clone(),
                move |ctx| {
                    ctx.dispatch_typed_action(KeybindingsViewAction::ResetToDefaultKeyStroke(index))
                },
                appearance,
            ));
        }

        let label = self
            .binding
            .description
            .in_context(DescriptionContext::Default);
        let content = match note {
            None => settings_row_compact(label, Some(trailing.finish()), appearance),
            Some((note, color)) => {
                compact_row_with_note(label, &note, color, trailing.finish(), appearance)
            }
        };

        let inner = if status.is_disabled {
            Container::new(content)
                .with_foreground_overlay(theme.keybinding_row_overlay())
                .finish()
        } else {
            let editor_open = self.editor_open;
            let mut row = Hoverable::new(
                self.mouse_state_handles.keystroke_row_mouse_state.clone(),
                move |mouse| {
                    let hover = if editor_open {
                        None
                    } else {
                        ghost_background(theme, mouse, None)
                    };
                    let mut container = Container::new(content);
                    if let Some(background) = hover.or(warn_background) {
                        container = container.with_background(background);
                    }
                    container.finish()
                },
            )
            .with_defer_events_to_children();
            if !self.editor_open {
                row = row
                    .with_cursor(Cursor::PointingHand)
                    .on_click(move |ctx, _, _| {
                        ctx.dispatch_typed_action(KeybindingsViewAction::KeybindingRowClicked(
                            index,
                        ));
                    });
            }
            let row = row.finish();
            if self.editor_open {
                EventHandler::new(row)
                    .on_keydown(move |ctx, _, keystroke| {
                        ctx.dispatch_typed_action(KeybindingsViewAction::KeystrokeDefined(
                            index,
                            keystroke.clone(),
                        ));
                        DispatchEventResult::StopPropagation
                    })
                    .finish()
            } else {
                row
            }
        };

        if index == 0 {
            SavePosition::new(inner, "first_keybinding_setting").finish()
        } else {
            inner
        }
    }

    /// `.input.sm.focus` field showing the captured keys (or the prompt) plus the edit buttons.
    fn render_recording_controls(&self, index: usize, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let field_content = match &self.binding.trigger {
            Some(keystroke) => kbd_keys(&keystroke_labels(keystroke), KbdSize::Small, appearance),
            None => Text::new_inline(
                RECORDING_PLACEHOLDER.to_owned(),
                appearance.ui_font_family(),
                12.,
            )
            .with_color(t_sub(theme).into_solid())
            .finish(),
        };
        let field = Container::new(
            ConstrainedBox::new(
                Container::new(
                    Flex::row()
                        .with_main_axis_size(MainAxisSize::Min)
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_child(field_content)
                        .finish(),
                )
                .with_horizontal_padding(7.)
                .finish(),
            )
            .with_height(RECORDING_FIELD_HEIGHT - 2.)
            .finish(),
        )
        .with_border(Border::all(1.).with_border_fill(theme.accent()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
        .with_background(theme.background())
        .finish();

        let mut controls = Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.)
            .with_child(field);
        if self.binding.trigger.is_some() {
            controls.add_child(small_button(
                CLEAR_BUTTON_TEXT,
                None,
                ButtonKind::Naked,
                self.mouse_state_handles.remove_mouse_state.clone(),
                move |ctx| ctx.dispatch_typed_action(KeybindingsViewAction::RemoveKeyStroke(index)),
                appearance,
            ));
        }
        controls.add_child(
            SavePosition::new(
                small_button(
                    CANCEL_BUTTON_TEXT,
                    None,
                    ButtonKind::Naked,
                    self.mouse_state_handles.cancel_mouse_state.clone(),
                    move |ctx| {
                        ctx.dispatch_typed_action(KeybindingsViewAction::CancelKeyStrokeEditing(
                            index,
                        ))
                    },
                    appearance,
                ),
                "first_keybinding_cancel",
            )
            .finish(),
        );
        controls.add_child(small_button(
            SAVE_BUTTON_TEXT,
            None,
            ButtonKind::Primary,
            self.mouse_state_handles.save_mouse_state.clone(),
            move |ctx| ctx.dispatch_typed_action(KeybindingsViewAction::ConfirmKeyStroke(index)),
            appearance,
        ));
        controls.finish()
    }
}

/// `settings_row_compact` with an 11px note under the label (`.srow .help`).
fn compact_row_with_note(
    label: &str,
    note: &str,
    note_color: ThemeFill,
    trailing: Box<dyn Element>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let text = Flex::column()
        .with_child(
            Text::new_inline(label.to_owned(), appearance.ui_font_family(), 12.)
                .with_color(t_main(theme).into_solid())
                .with_style(Properties::default().weight(Weight::Normal))
                .with_clip(ClipConfig::ellipsis())
                .finish(),
        )
        .with_child(
            Container::new(row_note_text(note, note_color, appearance))
                .with_padding_top(2.)
                .finish(),
        )
        .finish();
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(16.)
        .with_child(Expanded::new(1., text).finish())
        .with_child(trailing)
        .finish();
    ConstrainedBox::new(
        Container::new(row)
            .with_vertical_padding(6.)
            .with_horizontal_padding(14.)
            .finish(),
    )
    .with_min_height(super::kt_style::COMPACT_ROW_MIN_HEIGHT)
    .finish()
}

/// Stable-sorts rows into group order so the first row is the first one drawn.
fn sort_rows_by_group(rows: &mut [KeybindingRow]) {
    rows.sort_by_key(|row| row.category().group_position());
}

impl KeybindingsView {
    pub fn new(ctx: &mut ViewContext<KeybindingsView>) -> Self {
        let search_editor = {
            let options = SingleLineEditorOptions {
                text: TextOptions {
                    font_size_override: Some(12.),
                    ..Default::default()
                },
                propagate_and_no_op_vertical_navigation_keys:
                    PropagateAndNoOpNavigationKeys::Always,
                ..Default::default()
            };
            ctx.add_typed_action_view(|ctx| EditorView::single_line(options, ctx))
        };
        ctx.subscribe_to_view(&search_editor, move |me, _, event, ctx| {
            me.handle_search_editor_event(event, ctx);
        });

        search_editor.update(ctx, |editor, ctx| {
            editor.clear_buffer_and_reset_undo_stack(ctx);
            editor.set_placeholder_text(SEARCH_PLACEHOLDER, ctx);
        });

        let page = PageType::new_monolith(KeybindingsWidget::default(), None, false);
        Self {
            page,
            clipped_scroll_state: Default::default(),
            bindings: None,
            default_triggers: HashMap::new(),
            binding_contexts: HashMap::new(),
            rows: Default::default(),
            modifying_row: None,
            filter: KeybindingFilter::All,
            search_editor,
        }
    }

    /// Searches for a keybinding as if the user had typed the query into the search
    /// box. Will filter the keybinding list by the query.
    pub fn search_for_binding(&mut self, query: &str, ctx: &mut ViewContext<Self>) {
        self.search_editor.update(ctx, |editor, ctx| {
            editor.set_buffer_text(query, ctx);
        });
        self.filter = KeybindingFilter::All;
        self.filter_bindings(query, ctx);
    }

    /// Filter the list of visible bindings by the given query.
    fn filter_bindings(&mut self, query: &str, ctx: &mut ViewContext<Self>) {
        let mut rows = filter_bindings_including_keystroke(
            self.bindings.iter().flatten(),
            query,
            DescriptionContext::Default,
        )
        .map(KeybindingRow::from)
        .collect::<Vec<_>>();
        sort_rows_by_group(&mut rows);
        self.rows = Some(rows);

        self.clipped_scroll_state.scroll_to(Pixels::zero());
        ctx.notify();
    }

    fn handle_search_editor_event(&mut self, event: &EditorEvent, ctx: &mut ViewContext<Self>) {
        match event {
            EditorEvent::Edited(_) => {
                let search_term = self.search_editor.as_ref(ctx).buffer_text(ctx);
                self.filter_bindings(&search_term, ctx);
            }
            EditorEvent::Enter => ctx.notify(),
            EditorEvent::Escape => ctx.focus_self(),
            _ => {}
        }
    }

    fn set_filter(&mut self, filter: KeybindingFilter, ctx: &mut ViewContext<Self>) {
        if self.modifying_row.is_some() {
            return;
        }
        self.filter = filter;
        self.clipped_scroll_state.scroll_to(Pixels::zero());
        ctx.notify();
    }

    /// Writes `trigger` into the cached binding list and every visible row named `name`.
    fn apply_trigger(&mut self, name: &str, trigger: Option<Keystroke>) {
        update_binding_list(name, trigger.clone(), &mut self.bindings);
        for row in self.rows.iter_mut().flatten() {
            if row.binding.name == name {
                row.binding.trigger = trigger.clone();
            }
        }
    }

    fn row_name(&self, index: usize) -> Option<String> {
        self.rows
            .as_ref()
            .and_then(|rows| rows.get(index))
            .map(|row| row.binding.name.clone())
    }

    fn close_editor(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        if let Some(row) = self.rows.as_mut().and_then(|rows| rows.get_mut(index)) {
            row.editor_open = false;
        }
        if self.modifying_row.take().is_some() {
            ctx.enable_key_bindings_dispatching();
        }
        ctx.notify();
    }

    fn binding_row_clicked(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        // Unfocus the search bar.
        ctx.focus_self();

        // Only enable editing when none of the other keystrokes are being edited.
        if self.modifying_row.is_none()
            && let Some(row) = self.rows.as_mut().and_then(|rows| rows.get_mut(index))
        {
            // Entering edit mode captures keydown events, so all actions are suppressed for the
            // window until editing ends.
            ctx.disable_key_bindings_dispatching();
            self.modifying_row = Some(KeyBindingModifyingState::new(row.binding.trigger.clone()));
            row.editor_open = true;
            ctx.notify();
        }
    }

    fn remove_keystroke(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let Some(name) = self.row_name(index) else {
            return;
        };
        ctx.set_custom_trigger(name.clone(), Trigger::Empty);
        trigger_keybinding_notifier(name.clone(), None, ctx);

        // Persist the keybinding into the `.warp` directory so that it will last beyond
        // this session
        write_custom_keybinding(name.clone(), UserDefinedKeybinding::Removed);
        self.apply_trigger(&name, None);

        send_telemetry_from_ctx!(TelemetryEvent::KeybindingRemoved { action: name }, ctx);
        self.close_editor(index, ctx);
    }

    fn reset_to_default_keystroke(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let Some(name) = self.row_name(index) else {
            return;
        };
        let default_trigger = reset_keybinding_to_default(&name, ctx);
        self.apply_trigger(&name, default_trigger);

        send_telemetry_from_ctx!(
            TelemetryEvent::KeybindingResetToDefault { action: name },
            ctx
        );
        self.close_editor(index, ctx);
    }

    fn reset_all_to_default(&mut self, ctx: &mut ViewContext<Self>) {
        if self.modifying_row.is_some() {
            return;
        }
        let modified = self
            .bindings
            .iter()
            .flatten()
            .filter(|binding| is_modified(binding, &self.default_triggers))
            .map(|binding| binding.name.clone())
            .unique()
            .collect::<Vec<_>>();
        for name in modified {
            let default_trigger = reset_keybinding_to_default(&name, ctx);
            self.apply_trigger(&name, default_trigger);
            send_telemetry_from_ctx!(
                TelemetryEvent::KeybindingResetToDefault { action: name },
                ctx
            );
        }
        ctx.notify();
    }

    fn cancel_keystroke_editing(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let Some(name) = self.row_name(index) else {
            return;
        };
        match &self.modifying_row {
            Some(keybinding_state) => {
                let saved = keybinding_state.current_binding.clone();
                self.apply_trigger(&name, saved);
                self.close_editor(index, ctx);
            }
            None => {
                report_error!("Modifying row should exist");
            }
        }
    }

    fn confirm_keystroke_editing(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let Some(name) = self.row_name(index) else {
            return;
        };
        match &self.modifying_row {
            Some(keybinding_state) => {
                if let Some(key) = keybinding_state.unsaved_binding.clone() {
                    set_custom_keybinding(&name, &key, ctx);
                    self.apply_trigger(&name, Some(key.clone()));
                    send_telemetry_from_ctx!(
                        TelemetryEvent::KeybindingChanged {
                            action: name,
                            keystroke: key,
                        },
                        ctx
                    );
                }
                self.close_editor(index, ctx);
            }
            None => {
                report_error!("Modifying row should exist");
            }
        }
    }

    fn set_temporary_keystroke_state(
        &mut self,
        index: usize,
        key: Keystroke,
        ctx: &mut ViewContext<Self>,
    ) {
        if is_cancel_keystroke(&key) {
            self.cancel_keystroke_editing(index, ctx);
            return;
        }
        if let Some(row) = self.rows.as_mut().and_then(|rows| rows.get_mut(index)) {
            match &mut self.modifying_row {
                Some(keybinding_state) => {
                    keybinding_state.unsaved_binding = Some(key.clone());
                }
                None => {
                    report_error!("Modifying row does not exist when it should");
                }
            }
            row.binding.trigger = Some(key);
            ctx.notify();
        }
    }
}

impl Entity for KeybindingsView {
    type Event = ();
}

impl View for KeybindingsView {
    fn ui_name() -> &'static str {
        "KeybindingsView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        self.page.render(self, app)
    }
}

impl SettingsPageMeta for KeybindingsView {
    fn section() -> SettingsSection {
        SettingsSection::Keybindings
    }

    fn should_render(&self, _ctx: &AppContext) -> bool {
        true
    }

    fn on_page_selected(&mut self, allow_steal_focus: bool, ctx: &mut ViewContext<Self>) {
        // Reset previous modifying_row state.
        self.modifying_row = None;
        self.filter = KeybindingFilter::All;
        // `from_editable_lens` materializes any dynamic description resolver
        // before caching, so the dedup below (which compares descriptions)
        // sees concrete strings.
        let lenses: Vec<_> = ctx.editable_bindings().collect();
        self.default_triggers = lenses
            .iter()
            .map(|lens| {
                let default = lens.original_trigger.unwrap_or(lens.trigger);
                (lens.name.to_owned(), trigger_to_keystroke(default))
            })
            .collect();
        self.binding_contexts = lenses
            .iter()
            .map(|lens| (lens.name.to_owned(), lens.context().clone()))
            .into_group_map();
        self.bindings = Some(
            lenses
                .into_iter()
                .map(|lens| CommandBinding::from_editable_lens(lens, ctx))
                // Developer-only actions are not something a user can meaningfully rebind.
                .filter(|binding| {
                    !binding
                        .description
                        .in_context(DescriptionContext::Default)
                        .starts_with("[Debug]")
                })
                .sorted_by(|a, b| {
                    // Sort by description then name so that we can deduplicate bindings by name.
                    a.description
                        .in_context(DescriptionContext::Default)
                        .cmp(b.description.in_context(DescriptionContext::Default))
                        .then(a.name.cmp(&b.name))
                })
                // Effectively, editable bindings can only be used by one view, because the
                // corresponding context predicate and typed action are view-specific.
                //
                // If multiple views need equivalent bindings, we handle this by declaring
                // duplicates with the same name and description, but different actions and
                // predicates. Because bindings are saved/loaded by name, changes to one binding
                // will affect the others. To reduce clutter, only show one binding for a given name
                // and description.
                //
                // There are some bindings with the same name, but different descriptions. Because
                // we sort by description first, those bindings won't be deduplicated. This is
                // alright for now, since those bindings have slightly different semantics despite
                // being linked (e.g. find in block vs. find in terminal).
                //
                // TODO: Long-term, we should instead refactor TypedActionView so that common
                // bindings can be declared once and handled by multiple views.
                .dedup_by(|a, b| a.name == b.name && a.description == b.description)
                .collect(),
        );
        let mut rows = self
            .bindings
            .iter()
            .flatten()
            .map(|b| (None, b))
            .map(KeybindingRow::from)
            .collect::<Vec<_>>();
        sort_rows_by_group(&mut rows);
        self.rows = Some(rows);

        self.search_editor.update(ctx, |editor, ctx| {
            editor.clear_buffer_and_reset_undo_stack(ctx);
            editor.set_placeholder_text(SEARCH_PLACEHOLDER, ctx);
        });

        if allow_steal_focus {
            ctx.focus(&self.search_editor);
        }
        ctx.notify();
    }

    fn on_tab_pressed(&mut self, ctx: &mut ViewContext<Self>) {
        ctx.focus(&self.search_editor);
    }

    fn update_filter(&mut self, query: &str, ctx: &mut ViewContext<Self>) -> MatchData {
        self.page.update_filter(query, ctx)
    }

    fn scroll_to_widget(&mut self, widget_id: &'static str) {
        self.page.scroll_to_widget(widget_id)
    }

    fn clear_highlighted_widget(&mut self) {
        self.page.clear_highlighted_widget();
    }
}

impl From<ViewHandle<KeybindingsView>> for SettingsPageViewHandle {
    fn from(view_handle: ViewHandle<KeybindingsView>) -> Self {
        SettingsPageViewHandle::Keybindings(view_handle)
    }
}

impl TypedActionView for KeybindingsView {
    type Action = KeybindingsViewAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        use KeybindingsViewAction::*;

        match action {
            RemoveKeyStroke(index) => self.remove_keystroke(*index, ctx),
            ResetToDefaultKeyStroke(index) => self.reset_to_default_keystroke(*index, ctx),
            ResetAllToDefault => self.reset_all_to_default(ctx),
            CancelKeyStrokeEditing(index) => self.cancel_keystroke_editing(*index, ctx),
            ConfirmKeyStroke(index) => self.confirm_keystroke_editing(*index, ctx),
            KeybindingRowClicked(index) => self.binding_row_clicked(*index, ctx),
            KeystrokeDefined(index, key) => {
                self.set_temporary_keystroke_state(*index, key.clone(), ctx)
            }
            SetFilter(filter) => self.set_filter(*filter, ctx),
        }
    }
}

/// Update the provided binding list by changing every binding with the given name to use a new
/// trigger. Bindings sharing a name are persisted under the same key.
pub(super) fn update_binding_list(
    name: &str,
    trigger: Option<Keystroke>,
    list: &mut Option<Vec<CommandBinding>>,
) {
    if name.is_empty() {
        return;
    }
    for binding in list.iter_mut().flatten() {
        if binding.name == name {
            binding.trigger = trigger.clone();
        }
    }
}

fn trigger_keybinding_notifier(
    name: String,
    trigger: Option<Keystroke>,
    ctx: &mut ViewContext<KeybindingsView>,
) {
    KeybindingChangedNotifier::handle(ctx).update(ctx, move |_me, ctx| {
        ctx.emit(KeybindingChangedEvent::BindingChanged {
            binding_name: name,
            new_trigger: trigger,
        });
    })
}

/// Text next to a group heading: the group size, or a note when none of its actions has a
/// default key.
pub(super) fn group_count_text(
    category: KeybindingCategory,
    rows: &[&KeybindingRow],
    default_triggers: &HashMap<String, Option<Keystroke>>,
) -> String {
    let none_has_default = rows.iter().all(|row| {
        default_triggers
            .get(&row.binding.name)
            .is_none_or(|default| default.is_none())
    });
    if category == KeybindingCategory::Kikito && none_has_default {
        NO_DEFAULT_KEYS_COUNT.to_owned()
    } else {
        rows.len().to_string()
    }
}

#[derive(Default)]
struct KeybindingsWidget {
    reset_all_mouse_state: MouseStateHandle,
}

impl KeybindingsWidget {
    fn render_header(&self, app: &AppContext, appearance: &Appearance) -> Box<dyn Element> {
        let description = if *CloudPreferencesSettings::as_ref(app).settings_sync_enabled {
            format!("{PAGE_DESCRIPTION} {NOT_SYNCED_DESCRIPTION}")
        } else {
            PAGE_DESCRIPTION.to_owned()
        };
        let heading = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(6.)
            .with_child(section_title(PAGE_TITLE, appearance))
            .with_child(section_description(&description, appearance))
            .finish();
        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::End)
            .with_spacing(16.)
            .with_child(Expanded::new(1., heading).finish())
            .with_child(small_button(
                RESET_ALL_BUTTON_TEXT,
                None,
                ButtonKind::Outline,
                self.reset_all_mouse_state.clone(),
                |ctx| ctx.dispatch_typed_action(KeybindingsViewAction::ResetAllToDefault),
                appearance,
            ))
            .finish()
    }

    fn render_chips(
        &self,
        view: &KeybindingsView,
        modified_count: usize,
        conflict_count: usize,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let bindings = view.bindings.as_deref().unwrap_or_default();
        let chip = |label: &str,
                    count: Option<usize>,
                    filter: KeybindingFilter,
                    tone: TagTone,
                    id: i64| {
            filter_chip(
                label,
                count,
                view.filter == filter,
                tone,
                mouse_state("keybindings_filter_chip", id),
                move |ctx| ctx.dispatch_typed_action(KeybindingsViewAction::SetFilter(filter)),
                appearance,
            )
        };

        let mut chips = vec![chip(
            ALL_CHIP_TEXT,
            None,
            KeybindingFilter::All,
            TagTone::Neutral,
            -1,
        )];
        for category in KeybindingCategory::CHIP_ORDER {
            let filter = KeybindingFilter::Category(category);
            let has_bindings = bindings
                .iter()
                .any(|binding| keybinding_category(&binding.name, binding.group) == category);
            if has_bindings || view.filter == filter {
                chips.push(chip(
                    category.label(),
                    None,
                    filter,
                    TagTone::Neutral,
                    category.chip_id(),
                ));
            }
        }
        chips.push(chip(
            MODIFIED_CHIP_TEXT,
            Some(modified_count),
            KeybindingFilter::Modified,
            TagTone::Neutral,
            100,
        ));
        if conflict_count > 0 || view.filter == KeybindingFilter::Conflicts {
            chips.push(chip(
                CONFLICTS_CHIP_TEXT,
                Some(conflict_count),
                KeybindingFilter::Conflicts,
                TagTone::Warn,
                101,
            ));
        }

        Wrap::row()
            .with_spacing(6.)
            .with_run_spacing(6.)
            .with_children(chips)
            .finish()
    }

    fn render_groups(
        &self,
        view: &KeybindingsView,
        conflicts: &ConflictIndex,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let rows = view.rows.as_deref().unwrap_or_default();
        let is_editing = view.modifying_row.is_some();
        let statuses = rows
            .iter()
            .enumerate()
            .map(|(index, row)| RowStatus {
                index,
                is_disabled: is_editing && !row.editor_open,
                is_modified: is_modified(&row.binding, &view.default_triggers),
                conflict_with: conflicts.partner(&row.binding),
            })
            .collect::<Vec<_>>();
        let visible = |status: &RowStatus, row: &KeybindingRow| match view.filter {
            KeybindingFilter::All => true,
            KeybindingFilter::Category(category) => row.category() == category,
            KeybindingFilter::Modified => status.is_modified,
            KeybindingFilter::Conflicts => status.conflict_with.is_some(),
        };

        let mut groups = Vec::new();
        for category in KeybindingCategory::GROUP_ORDER {
            let members = rows
                .iter()
                .zip(&statuses)
                .filter(|(row, status)| row.category() == category && visible(status, row))
                .collect::<Vec<_>>();
            if members.is_empty() {
                continue;
            }
            let member_rows = members.iter().map(|(row, _)| *row).collect::<Vec<_>>();
            let count = group_count_text(category, &member_rows, &view.default_triggers);
            let heading = Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.)
                .with_child(group_title(category.label(), appearance))
                .with_child(hint_text(&count, 11., appearance))
                .finish();
            let box_rows = members
                .iter()
                .map(|(row, status)| row.render(status, appearance))
                .collect();
            groups.push(
                Flex::column()
                    .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .with_spacing(GROUP_GAP)
                    .with_child(heading)
                    .with_child(settings_box(box_rows, appearance))
                    .finish(),
            );
        }

        let content = if groups.is_empty() {
            hint_text(NO_RESULTS_TEXT, 12., appearance)
        } else {
            Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_spacing(PAGE_GAP)
                .with_children(groups)
                .finish()
        };

        ClippedScrollable::vertical(
            view.clipped_scroll_state.clone(),
            content,
            ScrollbarWidth::Auto,
            appearance
                .theme()
                .disabled_text_color(appearance.theme().background())
                .into(),
            appearance
                .theme()
                .main_text_color(appearance.theme().background())
                .into(),
            Fill::None,
        )
        .finish()
    }
}

impl SettingsWidget for KeybindingsWidget {
    type View = KeybindingsView;

    fn search_terms(&self) -> &str {
        "atalhos de teclado combinações teclas comandos"
    }

    fn render(
        &self,
        view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        if view.rows.is_none() {
            return Empty::new().finish();
        }
        let bindings = view.bindings.as_deref().unwrap_or_default();
        let conflicts = ConflictIndex::new(bindings, &view.binding_contexts);
        let modified_count = bindings
            .iter()
            .filter(|binding| is_modified(binding, &view.default_triggers))
            .map(|binding| &binding.name)
            .unique()
            .count();

        Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(PAGE_GAP)
            .with_child(self.render_header(app, appearance))
            .with_child(search_field_frame(
                ChildView::new(&view.search_editor).finish(),
                SEARCH_HEIGHT,
                appearance,
            ))
            .with_child(self.render_chips(
                view,
                modified_count,
                conflicts.conflict_count(),
                appearance,
            ))
            .with_child(
                Shrinkable::new(1., self.render_groups(view, &conflicts, appearance)).finish(),
            )
            .finish()
    }
}

#[cfg(test)]
#[path = "keybindings_tests.rs"]
mod tests;
