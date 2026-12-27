//! The project's "Designs" side panel: Claude artifacts and design systems by project.

mod listing;
mod render;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use kikito_designs::{
    Catalog, Design, ProjectDesigns, catalog_path, load_catalog, load_project, update_project,
};
use pathfinder_geometry::vector::Vector2F;
use warpui::r#async::{SpawnedFutureHandle, Timer};
use warpui::clipboard::ClipboardContent;
use warpui::elements::{
    ClippedScrollStateHandle, Element, MouseStateHandle, ResizableStateHandle,
    resizable_state_handle,
};
use warpui::{
    AppContext, Entity, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};

use self::listing::{KindFilter, ProjectLinks};
use crate::appearance::Appearance;
use crate::containers::Scope;
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions, TextOptions};
use crate::local_workspace::model::{ProjectId, WorkspaceModel};
use crate::workspace::action::WorkspaceAction;

/// How often the open panel rereads the files, which agents change through the MCP server.
const POLL_INTERVAL: Duration = Duration::from_secs(3);
/// Goes inside double quotes on a shell command line: no quotes, `$`, backticks or line breaks.
const SYNC_PROMPT: &str = "Liste os artefatos da minha conta do claude.ai com a sua ferramenta de \
artefatos (título, tipo, link e data) e envie a lista completa para a ferramenta designs_sync do \
MCP kikito. Não vincule nada sem me perguntar.";

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum DesignsAction {
    Close,
    SyncWithClaude,
    SetScope(Scope),
    SetFilter(KindFilter),
    Select(String),
    OpenMenu(CardMenu),
    CloseMenu,
    Open(String),
    OpenExternal(String),
    CopyLink(String),
    UseInTerminal(Design),
    Link(Design),
    Unlink(String),
    SetMain(String),
    StartLinking,
    CancelLinking,
    ToggleCandidate(Design),
    ConfirmLinking,
    StartRenaming(Design),
    SaveName,
    CancelRenaming,
}

/// The context menu of one card of the list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CardMenu {
    /// The card, as an artifact can be listed in more than one group.
    card: String,
    url: String,
    /// Where it was clicked, from the card's top left corner.
    offset: Vector2F,
}

/// Everything read from disk, replaced as a whole on each refresh.
#[derive(Clone, Debug, Default, PartialEq)]
struct Snapshot {
    catalog: Catalog,
    projects: Vec<ProjectLinks>,
    error: Option<String>,
}

pub(crate) struct DesignsPanel {
    workspace_model: ModelHandle<WorkspaceModel>,
    visible: bool,
    loaded: bool,
    saving: bool,
    data: Snapshot,
    project: Option<ProjectId>,
    scope: Scope,
    filter: KindFilter,
    selected: Option<String>,
    menu: Option<CardMenu>,
    /// Artifacts checked in the "Vincular" list, while it is open.
    linking: Option<Vec<Design>>,
    search_input: ViewHandle<EditorView>,
    search: String,
    /// Link of the artifact whose name is being edited.
    renaming: Option<String>,
    name_input: ViewHandle<EditorView>,
    /// Names the open pages showed in the last refresh.
    page_titles: Vec<(String, String)>,
    notice: Option<String>,
    refresh_task: Option<SpawnedFutureHandle>,
    poll_task: Option<SpawnedFutureHandle>,
    width: ResizableStateHandle,
    list_scroll: ClippedScrollStateHandle,
    link_scroll: ClippedScrollStateHandle,
    mouse_states: RefCell<HashMap<(&'static str, String), MouseStateHandle>>,
}

impl DesignsPanel {
    pub(crate) fn new(
        workspace_model: ModelHandle<WorkspaceModel>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        ctx.observe(&workspace_model, |me, _, ctx| me.on_workspace_changed(ctx));
        let project = workspace_model.as_ref(ctx).selected_project();
        Self {
            workspace_model,
            visible: false,
            loaded: false,
            saving: false,
            data: Snapshot::default(),
            project,
            scope: Scope::Project,
            filter: KindFilter::All,
            selected: None,
            menu: None,
            linking: None,
            search_input: Self::search_input(ctx),
            search: String::new(),
            renaming: None,
            name_input: Self::name_input(ctx),
            page_titles: Vec::new(),
            notice: None,
            refresh_task: None,
            poll_task: None,
            width: resizable_state_handle(400.),
            list_scroll: ClippedScrollStateHandle::default(),
            link_scroll: ClippedScrollStateHandle::default(),
            mouse_states: RefCell::new(HashMap::new()),
        }
    }

    fn search_input(ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            EditorView::single_line(
                SingleLineEditorOptions {
                    text: TextOptions::ui_text(Some(11.), appearance),
                    ..Default::default()
                },
                ctx,
            )
        });
        editor.update(ctx, |editor, ctx| {
            editor.set_placeholder_text("Buscar pelo nome ou colar um link do claude.ai", ctx)
        });
        ctx.subscribe_to_view(&editor, |me, editor_view, event, ctx| match event {
            EditorEvent::Edited(_) => {
                me.search = editor_view.as_ref(ctx).buffer_text(ctx);
                ctx.notify();
            }
            EditorEvent::Escape => {
                me.linking = None;
                ctx.notify();
            }
            _ => {}
        });
        editor
    }

    fn name_input(ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            EditorView::single_line(
                SingleLineEditorOptions {
                    text: TextOptions::ui_text(Some(12.), appearance),
                    select_all_on_focus: true,
                    ..Default::default()
                },
                ctx,
            )
        });
        editor.update(ctx, |editor, ctx| {
            editor.set_placeholder_text("Vazio volta ao nome original", ctx)
        });
        ctx.subscribe_to_view(&editor, |me, _, event, ctx| match event {
            EditorEvent::Enter => me.save_name(ctx),
            EditorEvent::Escape => {
                me.renaming = None;
                ctx.notify();
            }
            _ => {}
        });
        editor
    }

    /// Follows the files on disk only while the panel is shown.
    pub(crate) fn set_visible(&mut self, visible: bool, ctx: &mut ViewContext<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        self.menu = None;
        if visible {
            self.notice = None;
            self.refresh(ctx);
        } else {
            for task in [self.poll_task.take(), self.refresh_task.take()]
                .into_iter()
                .flatten()
            {
                task.abort();
            }
        }
        ctx.notify();
    }

    pub(crate) fn set_notice(&mut self, notice: &str, ctx: &mut ViewContext<Self>) {
        self.notice = Some(notice.to_owned());
        ctx.notify();
    }

    fn mouse(&self, kind: &'static str, key: &str) -> MouseStateHandle {
        self.mouse_states
            .borrow_mut()
            .entry((kind, key.to_owned()))
            .or_default()
            .clone()
    }

    fn on_workspace_changed(&mut self, ctx: &mut ViewContext<Self>) {
        let project = self.workspace_model.as_ref(ctx).selected_project();
        if self.project != project {
            self.project = project;
            self.scope = Scope::Project;
            self.selected = None;
            self.menu = None;
            self.linking = None;
            self.renaming = None;
            self.notice = None;
            if self.visible {
                self.refresh(ctx);
            }
            ctx.notify();
        }
    }

    fn current(&self) -> Option<&ProjectLinks> {
        self.data
            .projects
            .iter()
            .find(|project| Some(project.id) == self.project)
    }

    fn selected_design(&self) -> Option<&Design> {
        let url = self.selected.as_deref()?;
        self.current()
            .into_iter()
            .chain(&self.data.projects)
            .flat_map(|project| &project.links.designs)
            .chain(&self.data.catalog.designs)
            .find(|design| design.url == url)
    }

    fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        let folders: Vec<(ProjectId, String, PathBuf)> = self
            .workspace_model
            .as_ref(ctx)
            .projects()
            .map(|project| {
                (
                    project.id,
                    project.name.clone(),
                    PathBuf::from(&project.path),
                )
            })
            .collect();
        for task in [self.poll_task.take(), self.refresh_task.take()]
            .into_iter()
            .flatten()
        {
            task.abort();
        }
        self.refresh_task = Some(
            ctx.spawn(async move { read_all(folders) }, |me, data, ctx| {
                me.refresh_task = None;
                if !me.loaded || me.data != data {
                    me.loaded = true;
                    me.data = data;
                    ctx.notify();
                }
                me.name_from_open_pages(ctx);
                if me.visible {
                    me.poll_task = Some(ctx.spawn(Timer::after(POLL_INTERVAL), |me, _, ctx| {
                        me.poll_task = None;
                        if me.visible {
                            // The listing's age advances even when the files don't change.
                            ctx.notify();
                            me.refresh(ctx);
                        }
                    }));
                }
            }),
        );
    }

    /// Changes the links of the selected project on disk, one change at a time.
    fn change_links(
        &mut self,
        change: impl FnOnce(&mut ProjectDesigns) + Send + 'static,
        ctx: &mut ViewContext<Self>,
    ) {
        let model = self.workspace_model.as_ref(ctx);
        let Some(folder) = self
            .project
            .and_then(|id| model.project(id))
            .map(|project| PathBuf::from(&project.path))
        else {
            return;
        };
        if self.saving {
            return;
        }
        self.saving = true;
        ctx.spawn(
            async move { update_project(&folder, change) },
            |me, result, ctx| {
                me.saving = false;
                if let Err(error) = result {
                    me.notice = Some(format!("Não salvou: {error:#}"));
                }
                me.refresh(ctx);
                ctx.notify();
            },
        );
    }

    /// Names artifacts linked by a pasted link after the page the browser shows for them. A title
    /// must hold for two refreshes: while a page loads, the browser still has the previous one.
    fn name_from_open_pages(&mut self, ctx: &mut ViewContext<Self>) {
        let unnamed: Vec<&str> = self
            .current()
            .into_iter()
            .flat_map(|project| &project.links.designs)
            .filter(|design| design.has_placeholder_title())
            .map(|design| design.url.as_str())
            .collect();
        if unnamed.is_empty() {
            self.page_titles.clear();
            return;
        }
        let titles: Vec<(String, String)> = open_artifact_pages(ctx)
            .into_iter()
            .filter(|(url, _)| unnamed.contains(&url.as_str()))
            .collect();
        let settled = titles
            .iter()
            .find(|page| self.page_titles.contains(page))
            .cloned();
        self.page_titles = titles;
        if let Some((url, title)) = settled {
            self.change_links(move |links| links.set_page_title(&url, &title), ctx);
        }
    }

    fn save_name(&mut self, ctx: &mut ViewContext<Self>) {
        if self.saving {
            return;
        }
        if let Some(url) = self.renaming.take() {
            let title = self.name_input.as_ref(ctx).buffer_text(ctx);
            self.change_links(move |links| links.rename(&url, &title), ctx);
        }
        ctx.notify();
    }

    fn start_linking(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(project) = self.current() else {
            return;
        };
        self.linking = Some(listing::suggestions(
            &self.data.projects,
            &project.name,
            &self.data.catalog,
        ));
        self.search.clear();
        self.notice = None;
        self.link_scroll = ClippedScrollStateHandle::default();
        self.search_input.update(ctx, |editor, ctx| {
            editor.set_buffer_text_ignoring_undo("", ctx)
        });
        ctx.focus(&self.search_input);
    }

    fn handle(&mut self, action: &DesignsAction, ctx: &mut ViewContext<Self>) {
        match action {
            DesignsAction::Close => {
                ctx.dispatch_typed_action_deferred(WorkspaceAction::ToggleLocalWorkspaceDesigns)
            }
            DesignsAction::SyncWithClaude => {
                ctx.dispatch_typed_action_deferred(WorkspaceAction::SendToLocalProjectAgent {
                    text: SYNC_PROMPT.to_owned(),
                    launch: true,
                })
            }
            DesignsAction::SetScope(scope) => {
                self.scope = *scope;
                self.list_scroll = ClippedScrollStateHandle::default();
            }
            DesignsAction::SetFilter(filter) => {
                self.filter = *filter;
                self.list_scroll = ClippedScrollStateHandle::default();
            }
            DesignsAction::Select(url) => {
                if self.renaming.as_ref() != Some(url) {
                    self.renaming = None;
                }
                self.selected = Some(url.clone());
                self.notice = None;
            }
            DesignsAction::OpenMenu(menu) => {
                self.handle(&DesignsAction::Select(menu.url.clone()), ctx);
                self.menu = Some(menu.clone());
            }
            DesignsAction::CloseMenu => self.menu = None,
            DesignsAction::OpenExternal(url) => ctx.open_url(url),
            DesignsAction::Open(url) => {
                self.selected = Some(url.clone());
                if cfg!(all(
                    any(windows, target_os = "macos"),
                    feature = "local_fs",
                    feature = "project-browser"
                )) {
                    ctx.dispatch_typed_action_deferred(WorkspaceAction::OpenLocalBrowserAt {
                        address: Some(url.clone()),
                        terminal_session: None,
                    });
                } else {
                    ctx.open_url(url);
                }
            }
            DesignsAction::CopyLink(url) => {
                ctx.clipboard()
                    .write(ClipboardContent::plain_text(url.clone()));
                self.notice = Some("Link copiado.".to_owned());
            }
            DesignsAction::UseInTerminal(design) => {
                ctx.dispatch_typed_action_deferred(WorkspaceAction::SendToLocalProjectAgent {
                    text: format!(
                        "Use como referência: {} ({}) {} ",
                        design.title,
                        design.kind.label(),
                        design.url
                    ),
                    launch: false,
                })
            }
            DesignsAction::Link(design) => {
                let design = design.clone();
                self.change_links(move |links| links.link(design), ctx);
            }
            DesignsAction::Unlink(url) => {
                let url = url.clone();
                self.change_links(
                    move |links| {
                        links.unlink(&url);
                    },
                    ctx,
                );
            }
            DesignsAction::SetMain(url) => {
                let url = url.clone();
                self.change_links(
                    move |links| {
                        links.set_main(&url);
                    },
                    ctx,
                );
            }
            DesignsAction::StartRenaming(design) => {
                self.renaming = Some(design.url.clone());
                self.selected = Some(design.url.clone());
                self.name_input.update(ctx, |editor, ctx| {
                    editor.set_buffer_text_ignoring_undo(&design.title, ctx)
                });
                ctx.focus(&self.name_input);
            }
            DesignsAction::SaveName => self.save_name(ctx),
            DesignsAction::CancelRenaming => self.renaming = None,
            DesignsAction::StartLinking => self.start_linking(ctx),
            DesignsAction::CancelLinking => self.linking = None,
            DesignsAction::ToggleCandidate(design) => {
                if let Some(checked) = self.linking.as_mut() {
                    match checked.iter().position(|item| item.url == design.url) {
                        Some(index) => {
                            checked.remove(index);
                        }
                        None => checked.push(design.clone()),
                    }
                }
            }
            DesignsAction::ConfirmLinking => {
                if let Some(checked) = self.linking.take().filter(|checked| !checked.is_empty()) {
                    self.scope = Scope::Project;
                    self.change_links(
                        move |links| {
                            for design in checked {
                                links.link(design);
                            }
                        },
                        ctx,
                    );
                }
            }
        }
        ctx.notify();
    }
}

#[cfg(all(
    any(windows, target_os = "macos"),
    feature = "local_fs",
    feature = "project-browser"
))]
fn open_artifact_pages(ctx: &AppContext) -> Vec<(String, String)> {
    use crate::browser::view::BrowserView;

    ctx.window_ids()
        .filter_map(|window| ctx.views_of_type::<BrowserView>(window))
        .flatten()
        .flat_map(|view| view.as_ref(ctx).artifact_pages(ctx))
        .collect()
}

#[cfg(not(all(
    any(windows, target_os = "macos"),
    feature = "local_fs",
    feature = "project-browser"
)))]
fn open_artifact_pages(_: &AppContext) -> Vec<(String, String)> {
    Vec::new()
}

fn read_all(folders: Vec<(ProjectId, String, PathBuf)>) -> Snapshot {
    let mut error = None;
    let mut note = |result: Result<_>| {
        result.unwrap_or_else(|problem: anyhow::Error| {
            error.get_or_insert_with(|| format!("{problem:#}"));
            Default::default()
        })
    };
    let mut projects = Vec::with_capacity(folders.len());
    let mut seen = HashSet::new();
    for (id, name, folder) in folders {
        if seen.insert(id) {
            projects.push(ProjectLinks {
                id,
                name,
                links: note(load_project(&folder)),
            });
        }
    }
    let catalog = match catalog_path().and_then(|path| load_catalog(&path)) {
        Ok(catalog) => catalog,
        Err(problem) => {
            error.get_or_insert_with(|| format!("{problem:#}"));
            Catalog::default()
        }
    };
    for project in &mut projects {
        project.links.refresh_from(&catalog);
    }
    Snapshot {
        catalog,
        projects,
        error,
    }
}

impl Entity for DesignsPanel {
    type Event = ();
}

impl View for DesignsPanel {
    fn ui_name() -> &'static str {
        "DesignsPanel"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        render::render(self, Appearance::as_ref(app), app)
    }
}

impl TypedActionView for DesignsPanel {
    type Action = DesignsAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        self.handle(action, ctx);
    }
}
