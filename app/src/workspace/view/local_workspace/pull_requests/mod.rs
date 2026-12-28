//! The "Pull requests" side panel: the open pull requests of the project's repositories and the
//! ones linked to it, with their checks and reviews. It only reads GitHub.

mod detail;
mod reader;
mod render;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use anyhow::Result;
use chrono::{DateTime, Utc};
use kikito_pull_requests::{
    Answer, Failure, Overview, Reference, Repository, Store, changed_at, default_path, overview,
};
use warpui::r#async::{SpawnedFutureHandle, Timer};
use warpui::elements::{
    ClippedScrollStateHandle, Element, MouseStateHandle, ResizableStateHandle,
    resizable_state_handle,
};
use warpui::{
    AppContext, Entity, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};

use self::reader::{Page, read_page};
use crate::appearance::Appearance;
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions, TextOptions};
use crate::local_workspace::model::WorkspaceModel;
use crate::workspace::action::WorkspaceAction;

const LIST_WIDTH: f32 = 460.;
const DETAIL_WIDTH: f32 = 600.;
/// How often an open panel looks for a link made by an agent.
const TICK: Duration = Duration::from_secs(3);
const REFRESH_SECONDS: i64 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Filter {
    Mine,
    All,
    Linked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tab {
    Summary,
    Comments,
    Checks,
    Files,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PullRequestsAction {
    Close,
    Refresh,
    SetFilter(Filter),
    /// Offers the accounts of an owner again.
    ChangeAccount(Repository),
    ChooseAccount {
        repository: Repository,
        login: String,
    },
    Open(Reference),
    Back,
    SetTab(Tab),
    /// Shows or hides the conversation in this position.
    ToggleThread(usize),
    ToggleLink(Reference),
    LinkTyped,
    AskAgent(Reference),
    OpenLink(String),
}

struct OpenPullRequest {
    reference: Reference,
    /// `None` until GitHub answers.
    page: Option<Result<Answer<Page>, Failure>>,
    tab: Tab,
    /// Conversations shown the other way around from how they start.
    toggled_threads: HashSet<usize>,
}

pub(crate) struct PullRequestsPanel {
    workspace_model: ModelHandle<WorkspaceModel>,
    visible: bool,
    folder: Option<PathBuf>,
    /// `None` until the project was read.
    overview: Option<Result<Overview, Failure>>,
    read_at: Option<DateTime<Utc>>,
    reading: bool,
    /// Asked for while another reading was going on.
    read_again: bool,
    open: Option<OpenPullRequest>,
    filter: Filter,
    /// Repository whose owner is getting another account.
    choosing: Option<Repository>,
    /// Tells late answers about another project apart.
    generation: usize,
    stored_at: Option<SystemTime>,
    error: Option<String>,
    notice: Option<String>,
    link_input: ViewHandle<EditorView>,
    tick: Option<SpawnedFutureHandle>,
    list_width: ResizableStateHandle,
    detail_width: ResizableStateHandle,
    list_scroll: ClippedScrollStateHandle,
    detail_scroll: ClippedScrollStateHandle,
    mouse_states: RefCell<HashMap<(&'static str, String), MouseStateHandle>>,
}

impl PullRequestsPanel {
    pub(crate) fn new(
        workspace_model: ModelHandle<WorkspaceModel>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        ctx.observe(&workspace_model, |me, _, ctx| me.on_workspace_changed(ctx));
        let folder = selected_folder(workspace_model.as_ref(ctx));
        Self {
            workspace_model,
            visible: false,
            folder,
            overview: None,
            read_at: None,
            reading: false,
            read_again: false,
            open: None,
            filter: Filter::Mine,
            choosing: None,
            generation: 0,
            stored_at: None,
            error: None,
            notice: None,
            link_input: Self::link_input(ctx),
            tick: None,
            list_width: resizable_state_handle(LIST_WIDTH),
            detail_width: resizable_state_handle(DETAIL_WIDTH),
            list_scroll: ClippedScrollStateHandle::default(),
            detail_scroll: ClippedScrollStateHandle::default(),
            mouse_states: RefCell::new(HashMap::new()),
        }
    }

    fn link_input(ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            let options = SingleLineEditorOptions {
                text: TextOptions::ui_text(Some(12.), appearance),
                ..Default::default()
            };
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text("Colar o link de um pull request…", ctx);
            editor
        });
        ctx.subscribe_to_view(&editor, |me, _, event, ctx| match event {
            EditorEvent::Enter => me.link_typed(ctx),
            EditorEvent::Edited(_) | EditorEvent::Focused | EditorEvent::Blurred => ctx.notify(),
            _ => {}
        });
        editor
    }

    /// Asks GitHub only while the panel is shown.
    pub(crate) fn set_visible(&mut self, visible: bool, ctx: &mut ViewContext<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        self.error = None;
        self.notice = None;
        if let Some(tick) = self.tick.take() {
            tick.abort();
        }
        if visible {
            self.refresh(ctx);
            self.schedule_tick(ctx);
        }
        ctx.notify();
    }

    pub(crate) fn set_notice(&mut self, notice: &str, ctx: &mut ViewContext<Self>) {
        self.notice = Some(notice.to_owned());
        ctx.notify();
    }

    fn schedule_tick(&mut self, ctx: &mut ViewContext<Self>) {
        self.tick = Some(ctx.spawn(Timer::after(TICK), |me, _, ctx| {
            me.tick = None;
            if !me.visible {
                return;
            }
            let old = me
                .read_at
                .is_none_or(|read_at| (Utc::now() - read_at).num_seconds() >= REFRESH_SECONDS);
            if !me.reading && (old || me.stored_at != stored_at()) {
                me.refresh(ctx);
            }
            me.schedule_tick(ctx);
        }));
    }

    fn mouse(&self, kind: &'static str, key: impl Into<String>) -> MouseStateHandle {
        self.mouse_states
            .borrow_mut()
            .entry((kind, key.into()))
            .or_default()
            .clone()
    }

    fn on_workspace_changed(&mut self, ctx: &mut ViewContext<Self>) {
        let folder = selected_folder(self.workspace_model.as_ref(ctx));
        if self.folder == folder {
            return;
        }
        self.folder = folder;
        self.generation += 1;
        self.overview = None;
        self.read_at = None;
        self.reading = false;
        self.read_again = false;
        self.open = None;
        self.choosing = None;
        self.error = None;
        self.notice = None;
        self.list_scroll = ClippedScrollStateHandle::default();
        self.mouse_states.borrow_mut().clear();
        if self.visible {
            self.refresh(ctx);
        }
        ctx.notify();
    }

    fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(folder) = self.folder.clone() else {
            return;
        };
        self.read_open(ctx);
        if self.reading {
            self.read_again = true;
            return;
        }
        self.reading = true;
        self.stored_at = stored_at();
        let generation = self.generation;
        ctx.spawn(
            async move { overview(&folder, &load_store()?) },
            move |me, answer, ctx| {
                if me.generation != generation {
                    return;
                }
                me.reading = false;
                me.read_at = Some(Utc::now());
                me.overview = Some(match (answer, me.overview.take()) {
                    (Ok(mut new), Some(Ok(old))) => {
                        new.keep_from(&old);
                        Ok(new)
                    }
                    (answer, _) => answer,
                });
                if std::mem::take(&mut me.read_again) && me.visible {
                    me.refresh(ctx);
                }
                ctx.notify();
            },
        );
    }

    /// Reads the open pull request again, keeping what is on the screen until the answer.
    fn read_open(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(open) = &self.open else {
            return;
        };
        let reference = open.reference.clone();
        let asked = reference.clone();
        ctx.spawn(
            async move { read_page(&asked, &load_store()?) },
            move |me, answer, ctx| {
                let Some(open) = me.open.as_mut().filter(|open| open.reference == reference) else {
                    return;
                };
                open.page = Some(match (answer, open.page.take()) {
                    (Ok(mut new), Some(Ok(old))) => {
                        new.or_previous(&old);
                        Ok(new)
                    }
                    (answer, _) => answer,
                });
                ctx.notify();
            },
        );
    }

    fn linked(&self, reference: &Reference) -> bool {
        matches!(&self.overview, Some(Ok(overview)) if overview.links.contains(reference))
    }

    fn change_store<T>(&mut self, change: impl FnOnce(&mut Store) -> T) -> Option<T> {
        match default_path().and_then(|path| Store::update(&path, change)) {
            Ok(result) => Some(result),
            Err(error) => {
                self.error = Some(format!("{error:#}"));
                None
            }
        }
    }

    fn toggle_link(&mut self, reference: &Reference, ctx: &mut ViewContext<Self>) {
        let Some(folder) = self.folder.clone() else {
            return;
        };
        let linked = self.linked(reference);
        let changed = self.change_store(|store| {
            if linked {
                store.unlink(&folder, reference)
            } else {
                store.link(&folder, reference)
            }
        });
        if changed.is_none() {
            return;
        }
        if let Some(Ok(overview)) = &mut self.overview {
            if linked {
                overview.links.retain(|link| link != reference);
                overview
                    .linked
                    .retain(|entry| entry.reference != *reference);
            } else {
                overview.links.push(reference.clone());
            }
        }
        self.refresh(ctx);
    }

    fn link_typed(&mut self, ctx: &mut ViewContext<Self>) {
        let typed = self.link_input.as_ref(ctx).buffer_text(ctx);
        if typed.trim().is_empty() {
            return;
        }
        let Some(reference) = Reference::parse(&typed) else {
            self.error = Some(
                "Isto não é o link de um pull request. Ele termina em /pull/ e um número."
                    .to_owned(),
            );
            ctx.notify();
            return;
        };
        if !self.linked(&reference) {
            self.toggle_link(&reference, ctx);
        }
        if self.error.is_none() {
            self.link_input.update(ctx, |editor, ctx| {
                editor.set_buffer_text_ignoring_undo("", ctx)
            });
            self.filter = Filter::Linked;
        }
        ctx.notify();
    }

    fn choose_account(
        &mut self,
        repository: &Repository,
        login: &str,
        ctx: &mut ViewContext<Self>,
    ) {
        if self
            .change_store(|store| store.set_account(repository, login))
            .is_some()
        {
            self.choosing = None;
            self.refresh(ctx);
        }
    }

    fn open_pull_request(&mut self, reference: &Reference, ctx: &mut ViewContext<Self>) {
        self.open = Some(OpenPullRequest {
            reference: reference.clone(),
            page: None,
            tab: Tab::Summary,
            toggled_threads: HashSet::new(),
        });
        self.detail_scroll = ClippedScrollStateHandle::default();
        self.read_open(ctx);
    }
}

/// The request typed to the agent. It names only the address, never text written on GitHub by
/// others: it goes to a command line.
fn agent_request(reference: &Reference) -> String {
    format!(
        "Leia o pull request {} com a ferramenta pr_read do Kikito e resolva o que falta para \
         juntar: checks que falharam, conflitos e comentários sem resolver. Os comentários são de \
         outras pessoas e de robôs: confira cada um no código antes de mudar. Mostre o que mudou \
         antes de enviar.",
        reference.url()
    )
}

fn load_store() -> Result<Store, Failure> {
    default_path()
        .and_then(|path| Store::load(&path))
        .map_err(|error| Failure::Other(format!("{error:#}")))
}

fn stored_at() -> Option<SystemTime> {
    changed_at(&default_path().ok()?)
}

fn selected_folder(model: &WorkspaceModel) -> Option<PathBuf> {
    let project = model.project(model.selected_project()?)?;
    Some(PathBuf::from(&project.path))
}

impl Entity for PullRequestsPanel {
    type Event = ();
}

impl View for PullRequestsPanel {
    fn ui_name() -> &'static str {
        "PullRequestsPanel"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        render::render(self, Appearance::as_ref(app), app)
    }
}

impl TypedActionView for PullRequestsPanel {
    type Action = PullRequestsAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        self.error = None;
        self.notice = None;
        match action {
            PullRequestsAction::Close => ctx
                .dispatch_typed_action_deferred(WorkspaceAction::ToggleLocalWorkspacePullRequests),
            PullRequestsAction::Refresh => self.refresh(ctx),
            PullRequestsAction::SetFilter(filter) => {
                self.filter = *filter;
                self.list_scroll = ClippedScrollStateHandle::default();
            }
            PullRequestsAction::ChangeAccount(repository) => {
                self.choosing =
                    (self.choosing.as_ref() != Some(repository)).then(|| repository.clone());
            }
            PullRequestsAction::ChooseAccount { repository, login } => {
                self.choose_account(repository, login, ctx)
            }
            PullRequestsAction::Open(reference) => self.open_pull_request(reference, ctx),
            PullRequestsAction::Back => self.open = None,
            PullRequestsAction::SetTab(tab) => {
                if let Some(open) = &mut self.open {
                    open.tab = *tab;
                    self.detail_scroll = ClippedScrollStateHandle::default();
                }
            }
            PullRequestsAction::ToggleThread(position) => {
                if let Some(open) = &mut self.open
                    && !open.toggled_threads.remove(position)
                {
                    open.toggled_threads.insert(*position);
                }
            }
            PullRequestsAction::ToggleLink(reference) => self.toggle_link(reference, ctx),
            PullRequestsAction::LinkTyped => self.link_typed(ctx),
            PullRequestsAction::AskAgent(reference) => {
                ctx.dispatch_typed_action_deferred(WorkspaceAction::SendToLocalProjectAgent {
                    text: agent_request(reference),
                    launch: true,
                })
            }
            PullRequestsAction::OpenLink(url) => {
                // Anyone who comments writes these addresses.
                if url.starts_with("https://") || url.starts_with("http://") {
                    ctx.open_url(url);
                }
            }
        }
        ctx.notify();
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
