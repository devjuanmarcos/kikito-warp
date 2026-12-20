use std::cmp::Reverse;

use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warp_editor::editor::NavigationKey;
use warpui::elements::{
    Align, Border, ConstrainedBox, Container, CrossAxisAlignment, Element, Expanded, Flex,
    Hoverable, MainAxisSize, ParentElement, Text,
};
use warpui::fonts::{FamilyId, Properties, Weight};
use warpui::platform::Cursor;
use warpui::text_layout::ClipConfig;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::ui_components::text_input::TextInput;
use warpui::{
    AppContext, Entity, FocusContext, ModelHandle, SingletonEntity, TypedActionView, View,
    ViewContext, ViewHandle,
};

use super::home::display_path;
use super::ws_style::{fg_overlay, mouse_state, radius, sized_icon};
use crate::appearance::Appearance;
use crate::editor::{
    EditorView, Event as EditorEvent, PropagateAndNoOpNavigationKeys, SingleLineEditorOptions,
    TextOptions,
};
use crate::local_workspace::model::{ProjectId, WorkspaceModel};

pub(crate) const WIDTH: f32 = 560.;
const FIELD_HEIGHT: f32 = 52.;
const ROW_HEIGHT: f32 = 44.;
const FOOTER_HEIGHT: f32 = 30.;
const LIST_PADDING: f32 = 6.;
/// Rows shown at once; typing narrows the list instead of scrolling it.
const MAX_RESULTS: usize = 8;
pub(crate) const HEIGHT: f32 =
    FIELD_HEIGHT + ROW_HEIGHT * MAX_RESULTS as f32 + 2. * LIST_PADDING + FOOTER_HEIGHT;

/// A local project listed by the "Ir para projeto" modal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProjectMatch {
    pub project_id: ProjectId,
    pub name: String,
    pub organization: String,
    pub path: String,
    /// Whether this is the project currently selected in the workspace.
    pub current: bool,
}

/// How well a project matches the query; lower variants rank first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum MatchRank {
    NamePrefix,
    NameSubstring,
    AllWords,
    Fuzzy(Reverse<i64>),
}

/// Projects matching `query` by name or organization, ignoring case and accents. Name prefixes
/// rank first, then name substrings, then queries whose every word appears in the name or the
/// organization, then fuzzy matches; ties go to the most recently opened project. An empty query
/// lists every project, most recent first.
pub(crate) fn project_matches(model: &WorkspaceModel, query: &str) -> Vec<ProjectMatch> {
    let needle = fold(query.trim());
    let current = model.selected_project();
    let mut ranked = model
        .recent_projects()
        .enumerate()
        .filter_map(|(recency, project)| {
            let organization = model
                .organization(project.organization_id)
                .map(|organization| organization.name.clone())
                .unwrap_or_default();
            let rank = match_rank(&project.name, &organization, &needle)?;
            Some((
                rank,
                recency,
                ProjectMatch {
                    project_id: project.id,
                    name: project.name.clone(),
                    organization,
                    path: project.path.clone(),
                    current: current == Some(project.id),
                },
            ))
        })
        .collect::<Vec<_>>();
    ranked.sort_by_key(|(rank, recency, _)| (*rank, *recency));
    ranked.into_iter().map(|(_, _, found)| found).collect()
}

/// Row selected when the list is (re)built: with an empty query the current project, listed
/// first as the most recent, is skipped so Enter switches to the previous project.
pub(crate) fn initial_selection(matches: &[ProjectMatch], query: &str) -> usize {
    usize::from(query.trim().is_empty() && matches.len() > 1 && matches[0].current)
}

fn match_rank(name: &str, organization: &str, needle: &str) -> Option<MatchRank> {
    if needle.is_empty() {
        return Some(MatchRank::NamePrefix);
    }
    let name = fold(name);
    if name.starts_with(needle) {
        return Some(MatchRank::NamePrefix);
    }
    if name.contains(needle) {
        return Some(MatchRank::NameSubstring);
    }
    let haystack = format!("{name} {}", fold(organization));
    if needle
        .split_whitespace()
        .all(|word| haystack.contains(word))
    {
        return Some(MatchRank::AllWords);
    }
    let compact_needle = needle
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect::<String>();
    fuzzy_match::match_indices_case_insensitive(&haystack, &compact_needle)
        .map(|result| MatchRank::Fuzzy(Reverse(result.score)))
}

/// Lowercases `text` and strips the diacritics used in Portuguese and other Latin languages.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter(|character| !('\u{300}'..='\u{36f}').contains(character))
        .map(|character| match character {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'ý' | 'ÿ' => 'y',
            other => other,
        })
        .collect()
}

pub(crate) enum ProjectSwitcherEvent {
    Open(ProjectId),
    Close,
}

#[derive(Clone, Debug)]
pub(crate) enum ProjectSwitcherAction {
    Open(ProjectId),
}

/// Body of the "Ir para projeto" modal: a query field over the matching local projects.
pub(crate) struct ProjectSwitcher {
    model: ModelHandle<WorkspaceModel>,
    input: ViewHandle<EditorView>,
    query: String,
    matches: Vec<ProjectMatch>,
    selection: usize,
}

impl ProjectSwitcher {
    pub(crate) fn new(model: ModelHandle<WorkspaceModel>, ctx: &mut ViewContext<Self>) -> Self {
        let input = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            EditorView::single_line(
                SingleLineEditorOptions {
                    text: TextOptions::ui_text(Some(14.), appearance),
                    propagate_and_no_op_vertical_navigation_keys:
                        PropagateAndNoOpNavigationKeys::Always,
                    ..Default::default()
                },
                ctx,
            )
        });
        input.update(ctx, |editor, ctx| {
            editor.set_placeholder_text("Digite o nome de um projeto ou organização", ctx)
        });
        ctx.subscribe_to_view(&input, |me, _, event, ctx| match event {
            EditorEvent::Edited(_) => me.refresh(true, ctx),
            EditorEvent::Navigate(NavigationKey::Up) => me.move_selection(-1, ctx),
            EditorEvent::Navigate(NavigationKey::Down) => me.move_selection(1, ctx),
            EditorEvent::Enter => me.open_selected(ctx),
            EditorEvent::Escape => ctx.emit(ProjectSwitcherEvent::Close),
            _ => {}
        });
        ctx.observe(&model, |me, _, ctx| me.refresh(false, ctx));

        let mut switcher = Self {
            model,
            input,
            query: String::new(),
            matches: Vec::new(),
            selection: 0,
        };
        switcher.refresh(true, ctx);
        switcher
    }

    fn refresh(&mut self, reset_selection: bool, ctx: &mut ViewContext<Self>) {
        self.query = self.input.as_ref(ctx).buffer_text(ctx);
        self.matches = project_matches(self.model.as_ref(ctx), &self.query);
        self.matches.truncate(MAX_RESULTS);
        self.selection = if reset_selection {
            initial_selection(&self.matches, &self.query)
        } else {
            self.selection.min(self.matches.len().saturating_sub(1))
        };
        ctx.notify();
    }

    fn move_selection(&mut self, delta: isize, ctx: &mut ViewContext<Self>) {
        let count = self.matches.len() as isize;
        if count == 0 {
            return;
        }
        self.selection = (self.selection as isize + delta).rem_euclid(count) as usize;
        ctx.notify();
    }

    fn open_selected(&mut self, ctx: &mut ViewContext<Self>) {
        if let Some(found) = self.matches.get(self.selection) {
            ctx.emit(ProjectSwitcherEvent::Open(found.project_id));
        }
    }

    fn render_field(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let surface = theme.surface_2();
        let mut field = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(10.);
        field.add_child(sized_icon(Icon::Search, theme.sub_text_color(surface), 16.));
        field.add_child(
            Expanded::new(
                1.,
                TextInput::new(
                    self.input.clone(),
                    UiComponentStyles::default()
                        .set_padding(Coords::uniform(0.))
                        .set_height(17.),
                )
                .build()
                .finish(),
            )
            .finish(),
        );
        ConstrainedBox::new(
            Container::new(field.finish())
                .with_padding_left(16.)
                .with_padding_right(16.)
                .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
                .finish(),
        )
        .with_height(FIELD_HEIGHT)
        .finish()
    }

    fn render_row(
        &self,
        index: usize,
        found: &ProjectMatch,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let surface = theme.surface_2();
        let font = appearance.ui_font_family();
        let mut details = Flex::column().with_spacing(2.);
        details.add_child(
            ellipsized(
                found.name.clone(),
                font,
                13.,
                theme.main_text_color(surface),
            )
            .with_style(Properties::default().weight(Weight::Semibold))
            .finish(),
        );
        let location = if found.organization.is_empty() {
            display_path(&found.path)
        } else {
            format!("{} · {}", found.organization, display_path(&found.path))
        };
        details.add_child(ellipsized(location, font, 11., theme.hint_text_color(surface)).finish());

        let mut row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(10.);
        row.add_child(sized_icon(Icon::Folder, theme.sub_text_color(surface), 16.));
        row.add_child(Expanded::new(1., details.finish()).finish());
        if found.current {
            row.add_child(
                Container::new(
                    Text::new_inline("atual", font, 10.)
                        .with_color(theme.sub_text_color(surface).into())
                        .finish(),
                )
                .with_padding_left(6.)
                .with_padding_right(6.)
                .with_padding_top(2.)
                .with_padding_bottom(2.)
                .with_background(fg_overlay(theme, 10))
                .with_corner_radius(radius(4.))
                .finish(),
            );
        }

        let selected = index == self.selection;
        let project_id = found.project_id;
        let row = Align::new(row.finish()).left().finish();
        Hoverable::new(
            mouse_state("project-switcher-row", index as i64),
            move |mouse| {
                let mut container = Container::new(row)
                    .with_padding_left(12.)
                    .with_padding_right(12.)
                    .with_corner_radius(radius(6.));
                if selected {
                    container = container.with_background(theme.accent().with_opacity(20));
                } else if mouse.is_mouse_over_element() {
                    container = container.with_background(fg_overlay(theme, 5));
                }
                ConstrainedBox::new(container.finish())
                    .with_height(ROW_HEIGHT)
                    .finish()
            },
        )
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action(ProjectSwitcherAction::Open(project_id))
        })
        .finish()
    }

    fn render_empty_state(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        let theme = appearance.theme();
        let message = if self.model.as_ref(app).projects().next().is_none() {
            "Nenhum projeto cadastrado ainda.".to_owned()
        } else {
            format!("Nenhum projeto encontrado para “{}”.", self.query.trim())
        };
        Align::new(
            Text::new_inline(message, appearance.ui_font_family(), 13.)
                .with_color(theme.sub_text_color(theme.surface_2()).into())
                .finish(),
        )
        .finish()
    }

    fn render_footer(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        ConstrainedBox::new(
            Container::new(
                Align::new(
                    Text::new_inline(
                        "↑↓ navegar   Enter abrir   Esc fechar",
                        appearance.ui_font_family(),
                        11.,
                    )
                    .with_color(theme.hint_text_color(theme.surface_2()).into())
                    .finish(),
                )
                .left()
                .finish(),
            )
            .with_padding_left(16.)
            .with_border(Border::top(1.).with_border_fill(theme.outline()))
            .finish(),
        )
        .with_height(FOOTER_HEIGHT)
        .finish()
    }
}

fn ellipsized(text: String, font: FamilyId, size: f32, color: Fill) -> Text {
    Text::new_inline(text, font, size)
        .with_color(color.into())
        .soft_wrap(false)
        .with_clip(ClipConfig::ellipsis())
}

impl Entity for ProjectSwitcher {
    type Event = ProjectSwitcherEvent;
}

impl View for ProjectSwitcher {
    fn ui_name() -> &'static str {
        "LocalWorkspaceProjectSwitcher"
    }

    fn on_focus(&mut self, focus_ctx: &FocusContext, ctx: &mut ViewContext<Self>) {
        if focus_ctx.is_self_focused() {
            ctx.focus(&self.input);
        }
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let list = if self.matches.is_empty() {
            self.render_empty_state(appearance, app)
        } else {
            let mut rows = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
            for (index, found) in self.matches.iter().enumerate() {
                rows.add_child(self.render_row(index, found, appearance));
            }
            rows.finish()
        };
        ConstrainedBox::new(
            Container::new(
                Flex::column()
                    .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .with_child(self.render_field(appearance))
                    .with_child(
                        Expanded::new(
                            1.,
                            Container::new(list)
                                .with_uniform_padding(LIST_PADDING)
                                .finish(),
                        )
                        .finish(),
                    )
                    .with_child(self.render_footer(appearance))
                    .finish(),
            )
            .with_background(theme.surface_2())
            .with_corner_radius(radius(8.))
            .finish(),
        )
        .with_width(WIDTH)
        .with_height(HEIGHT)
        .finish()
    }
}

impl TypedActionView for ProjectSwitcher {
    type Action = ProjectSwitcherAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            ProjectSwitcherAction::Open(project_id) => {
                ctx.emit(ProjectSwitcherEvent::Open(*project_id))
            }
        }
    }
}

#[cfg(test)]
#[path = "project_switcher_tests.rs"]
mod tests;
