use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ai::index::build_outline;
use anyhow::Context as _;
use async_channel::Sender;
use futures::stream::AbortHandle;
use instant::Instant;
use repo_metadata::entry::{BudgetExceededBehavior, Entry, IgnoredPathStrategy};
use repo_metadata::repositories::{DetectedRepositories, DetectedRepositoriesEvent};
use repo_metadata::repository::{
    BufferingRepositorySubscriber, RepositorySubscriber, SubscriberId,
};
use repo_metadata::{
    CanonicalizedPath, DirectoryWatcher, RepoMetadataModel, Repository, RepositoryUpdate,
    RepositoryWatchMode, gitignores_for_directory, is_non_code_folder,
};
use settings::Setting as _;
use warp_errors::report_error;
use warp_util::standardized_path::StandardizedPath;
use warpui::{AppContext, Entity, ModelContext, ModelHandle, SingletonEntity};

use super::OutlineStatus;
use crate::ai::persisted_workspace::all_working_directories;
use crate::settings::{
    AISettings, AISettingsChangedEvent, CodeSettings, CodeSettingsChangedEvent, InputSettings,
    InputSettingsChangedEvent,
};
use crate::workspace::ActiveSession;
use crate::workspaces::user_workspaces::UserWorkspaces;
use crate::{TelemetryEvent, safe_info, safe_warn, send_telemetry_from_ctx};

/// State for a repository outline, containing both the repository handle and the outline status.
#[derive(Debug)]
struct OutlineState {
    /// Handle to the repository model.
    repository: ModelHandle<Repository>,
    /// Current status of the outline.
    status: OutlineStatus,
    /// Subscriber ID for repository updates (if watching).
    subscriber_id: Option<SubscriberId>,
}

pub enum RepoOutlinesEvent {
    OutlinesUpdated(PathBuf),
}

const MAX_REPO_FILE_SIZE_LIMIT: usize = 5000;

/// Repositories with more non-ignored files than this are not outlined: a partial outline of a
/// huge tree costs minutes of parsing while adding little to symbol lookup.
const MAX_OUTLINE_REPO_FILE_COUNT: usize = 10_000;

/// Completed outlines of repositories that no focused session has used for this long are dropped
/// (along with their watchers) and rebuilt on next focus.
const OUTLINE_IDLE_EVICTION: Duration = Duration::from_secs(30 * 60);

pub struct RepoOutlines {
    outlines: HashMap<PathBuf, OutlineState>,

    /// Queue of paths to be scanned for git repo outlines.
    outline_queue: VecDeque<PathBuf>,

    /// An `AbortHandle` for the active outline computation task.
    active_outline_task: Option<AbortHandle>,

    indexing_enabled: bool,

    /// Whether outlines are only built for repositories used by a focused session.
    defer_unfocused: bool,

    /// Canonicalized working directories of the focused sessions across windows.
    active_paths: Vec<PathBuf>,

    /// Detected repositories waiting for focus or an explicit request before being outlined.
    deferred: HashMap<PathBuf, ModelHandle<Repository>>,

    /// When each outlined repository was last used by a focused session.
    last_active: HashMap<PathBuf, Instant>,
}

const REPO_WATCHER_DEBOUNCE_DURATION: Duration = Duration::from_secs(10);

impl RepoOutlines {
    pub fn new(ctx: &mut ModelContext<Self>) -> Self {
        Self::new_with_indexing_enabled(true, ctx)
    }

    pub fn new_with_indexing_enabled(indexing_enabled: bool, ctx: &mut ModelContext<Self>) -> Self {
        ctx.subscribe_to_model(&AISettings::handle(ctx), |me, _, event, ctx| {
            if let AISettingsChangedEvent::IsAnyAIEnabled { .. } = event {
                Self::handle_setting_change_event(me, ctx);
            }
        });

        ctx.subscribe_to_model(&CodeSettings::handle(ctx), |me, _, event, ctx| {
            if let CodeSettingsChangedEvent::CodebaseContextEnabled { .. } = event {
                Self::handle_setting_change_event(me, ctx);
            }
        });

        if indexing_enabled
            && !cfg!(any(
                test,
                feature = "fast_dev",
                feature = "integration_tests"
            ))
        {
            ctx.subscribe_to_model(&DetectedRepositories::handle(ctx), |me, _, event, ctx| {
                let DetectedRepositoriesEvent::DetectedGitRepo {
                    repository,
                    source: _,
                } = event;
                me.handle_detected_repo(repository.clone(), ctx);
            });
        }

        ctx.subscribe_to_model(&InputSettings::handle(ctx), |me, _, event, ctx| {
            if let InputSettingsChangedEvent::OutlineCodebaseSymbolsForAtContextMenu { .. } = event
            {
                Self::handle_setting_change_event(me, ctx);
            }
        });

        Self {
            outlines: Default::default(),
            outline_queue: Default::default(),
            active_outline_task: Default::default(),
            indexing_enabled,
            defer_unfocused: false,
            active_paths: Default::default(),
            deferred: Default::default(),
            last_active: Default::default(),
        }
    }

    #[allow(dead_code)]
    #[cfg(any(test, feature = "integration_tests"))]
    pub fn new_for_test(_ctx: &mut ModelContext<Self>) -> Self {
        Self {
            outlines: Default::default(),
            outline_queue: Default::default(),
            active_outline_task: Default::default(),
            indexing_enabled: true,
            defer_unfocused: false,
            active_paths: Default::default(),
            deferred: Default::default(),
            last_active: Default::default(),
        }
    }

    /// Restricts eager outline building and repository metadata indexing to repositories used by
    /// the focused session of each window, deferring the rest until they gain focus or are
    /// explicitly requested via [`Self::ensure_indexed_for_path`].
    pub fn observe_active_sessions(&mut self, ctx: &mut ModelContext<Self>) {
        self.defer_unfocused = true;
        RepoMetadataModel::handle(ctx).update(ctx, |model, ctx| {
            model.defer_unfocused_auto_indexing(ctx);
        });
        ctx.observe(&ActiveSession::handle(ctx), |me, _, ctx| {
            me.handle_active_sessions_changed(ctx);
        });
        self.handle_active_sessions_changed(ctx);
    }

    fn handle_active_sessions_changed(&mut self, ctx: &mut ModelContext<Self>) {
        let active_paths = ActiveSession::as_ref(ctx)
            .local_working_directories()
            .filter_map(|path| dunce::canonicalize(path).ok())
            .collect::<Vec<_>>();
        if active_paths == self.active_paths {
            return;
        }

        // Repositories that were focused until now count as used up to this moment.
        let now = Instant::now();
        for root in self.outlines.keys() {
            if Self::contains_any(root, &self.active_paths)
                || Self::contains_any(root, &active_paths)
            {
                self.last_active.insert(root.clone(), now);
            }
        }
        self.active_paths = active_paths;

        let active_std_paths = self
            .active_paths
            .iter()
            .filter_map(|path| StandardizedPath::try_from_local(path).ok())
            .collect();
        RepoMetadataModel::handle(ctx).update(ctx, |model, ctx| {
            model.set_active_local_paths(active_std_paths, ctx);
        });

        let promoted = self
            .deferred
            .keys()
            .filter(|root| Self::contains_any(root, &self.active_paths))
            .cloned()
            .collect::<Vec<_>>();
        for root in promoted {
            if let Some(repository) = self.deferred.remove(&root) {
                self.index_repo(repository, ctx);
            }
        }

        self.evict_idle_outlines(now, ctx);
    }

    fn contains_any(root: &Path, paths: &[PathBuf]) -> bool {
        paths.iter().any(|path| path.starts_with(root))
    }

    fn handle_detected_repo(
        &mut self,
        repository: ModelHandle<Repository>,
        ctx: &mut ModelContext<Self>,
    ) {
        let repo_path = repository.as_ref(ctx).root_dir().to_local_path_lossy();
        if !self.defer_unfocused || Self::contains_any(&repo_path, &self.active_paths) {
            self.deferred.remove(&repo_path);
            self.index_repo(repository, ctx);
        } else if self.get_outline_internal(&repo_path).is_none() {
            self.deferred.insert(repo_path, repository);
        }
    }

    /// Starts any deferred repository metadata indexing and outline build for the repository
    /// containing `path`, for features that need them regardless of focus.
    pub fn ensure_indexed_for_path(&mut self, path: &Path, ctx: &mut ModelContext<Self>) {
        let Ok(path) = dunce::canonicalize(path) else {
            return;
        };
        if let Ok(std_path) = StandardizedPath::try_from_local(&path) {
            RepoMetadataModel::handle(ctx).update(ctx, |model, ctx| {
                model.ensure_local_path_indexed(&std_path, ctx);
            });
        }
        let deferred_root = self
            .deferred
            .keys()
            .find(|root| path.starts_with(root))
            .cloned();
        if let Some(repository) = deferred_root.and_then(|root| self.deferred.remove(&root)) {
            self.index_repo(repository, ctx);
        }
    }

    /// Drops completed outlines of repositories unused by any focused session for
    /// [`OUTLINE_IDLE_EVICTION`], returning them to the deferred set.
    fn evict_idle_outlines(&mut self, now: Instant, ctx: &mut ModelContext<Self>) {
        let idle_roots = self
            .outlines
            .iter()
            .filter(|(root, state)| {
                matches!(state.status, OutlineStatus::Complete(_))
                    && !Self::contains_any(root, &self.active_paths)
                    && self
                        .last_active
                        .get(*root)
                        .is_none_or(|last| now.duration_since(*last) >= OUTLINE_IDLE_EVICTION)
            })
            .map(|(root, _)| root.clone())
            .collect::<Vec<_>>();
        for root in idle_roots {
            let Some(mut state) = self.outlines.remove(&root) else {
                continue;
            };
            if let Some(subscriber_id) = state.subscriber_id.take() {
                state.repository.update(ctx, |repo, ctx| {
                    repo.stop_watching(subscriber_id, ctx);
                });
            }
            self.last_active.remove(&root);
            safe_info!(
                safe: ("Evicting idle repo outline."),
                full: ("Evicting idle repo outline for {}", root.display())
            );
            self.deferred.insert(root.clone(), state.repository);
            ctx.emit(RepoOutlinesEvent::OutlinesUpdated(root));
        }
    }

    fn index_repo(&mut self, repository: ModelHandle<Repository>, ctx: &mut ModelContext<Self>) {
        let repo_path = repository.as_ref(ctx).root_dir().to_local_path_lossy();
        if self.get_outline_internal(&repo_path).is_none()
            && self.should_build_outlines(ctx)
            && !self.outline_queue.contains(&repo_path)
        {
            let outline_state = OutlineState {
                repository,
                status: OutlineStatus::Pending,
                subscriber_id: None,
            };
            self.outlines.insert(repo_path.clone(), outline_state);
            self.outline_queue.push_back(repo_path);
            self.compute_next_outline(ctx);
        }
    }

    /// Check if outlines should be built based on if codebase context enabled OR
    /// outline codebase symbols for @ context menu settings.
    fn should_build_outlines(&self, ctx: &ModelContext<Self>) -> bool {
        self.indexing_enabled
            && (UserWorkspaces::as_ref(ctx).is_codebase_context_enabled(ctx)
                || *InputSettings::as_ref(ctx)
                    .outline_codebase_symbols_for_at_context_menu
                    .value())
    }

    fn handle_setting_change_event(me: &mut RepoOutlines, ctx: &mut ModelContext<Self>) {
        if me.should_build_outlines(ctx) {
            // Add all working directories to the queue and start processing.
            for dir in all_working_directories(ctx).into_iter() {
                if let Some(repository) =
                    DetectedRepositories::as_ref(ctx).get_local_watched_repo_for_path(&dir, ctx)
                {
                    me.handle_detected_repo(repository, ctx);
                }
            }
        } else {
            // Unsubscribe from repository updates and clear all outlines.
            for state in me.outlines.values_mut() {
                if let Some(subscriber_id) = state.subscriber_id.take() {
                    state.repository.update(ctx, |repo, ctx| {
                        repo.stop_watching(subscriber_id, ctx);
                    });
                }
            }

            me.outlines = HashMap::default();
            me.outline_queue = VecDeque::default();
            me.last_active = HashMap::default();
        }
    }

    /// Returns the `OutlineStatus` for the given path, if any.
    pub fn get_outline(&self, path: &Path) -> Option<(&OutlineStatus, PathBuf)> {
        let Ok(canonicalized_path) = dunce::canonicalize(path) else {
            return None;
        };
        self.get_outline_internal(&canonicalized_path)
    }

    /// Returns the `OutlineStatus` for the given path, if any. The input path has to be canonicalized.
    fn get_outline_internal(&self, path: &Path) -> Option<(&OutlineStatus, PathBuf)> {
        let mut path = path.to_owned();

        loop {
            if let Some(outline_state) = self.outlines.get(&path) {
                return Some((&outline_state.status, path));
            }

            if !path.pop() {
                break;
            }
        }
        None
    }

    pub fn is_directory_indexed(&self, directory: &Path) -> bool {
        self.get_outline(directory)
            .is_some_and(|(status, _)| matches!(status, OutlineStatus::Complete(_)))
    }

    /// Computes the outline for the repo containing the next path in the queue, if any.
    fn compute_next_outline(&mut self, ctx: &mut ModelContext<Self>) {
        if self.should_build_outlines(ctx)
            && self.active_outline_task.is_none()
            && let Some(repo_root) = self.outline_queue.pop_front()
        {
            self.compute_outline_for_repo(repo_root, ctx);
        }
    }

    /// Computes the outline for the repo with the given root path.
    ///
    /// `repo_root` is assumed to be the root of a code repository.
    fn compute_outline_for_repo(&mut self, repo_root: PathBuf, ctx: &mut ModelContext<Self>) {
        let root_path_clone = repo_root.clone();

        let scan_start = Instant::now();
        let scan_abort_handle = ctx
            .spawn(
                async move {
                    safe_info!(
                        safe: ("Parsing symbols for repo outline."),
                        full: ("Parsing symbols for repo at {}", repo_root.display())
                    );
                    let canonicalized_path = CanonicalizedPath::try_from(&repo_root)?;
                    if let Some(reason) = outline_skip_reason(canonicalized_path.as_path()).await {
                        return Err(anyhow::Error::new(OutlineSkipped(reason)));
                    }
                    build_outline(canonicalized_path.as_path(), Some(MAX_REPO_FILE_SIZE_LIMIT))
                        .await
                        .map(|outline| (canonicalized_path, outline, scan_start.elapsed()))
                },
                move |me, res, ctx| {
                    // Don't process this result if the setting has been disabled.
                    // The abort handle doesn't always abort.
                    if me.should_build_outlines(ctx) {
                        match res {
                            Ok((canonicalized_path, outline, parse_duration)) => {
                                send_telemetry_from_ctx!(
                                    TelemetryEvent::RepoOutlineConstructionSuccess {
                                        total_parse_seconds: parse_duration.as_secs() as usize,
                                        file_count: outline.file_count(),
                                    },
                                    ctx
                                );

                                safe_info!(
                                    safe: ("Successfully constructed symbols outline for repo."),
                                    full: (
                                        "Successfully constructed symbols outline for repo: {}",
                                        canonicalized_path
                                    )
                                );
                                // Ensure the repository is registered with DirectoryWatcher.
                                let repository_handle = match DirectoryWatcher::handle(ctx)
                                    .update(ctx, |repo_watcher, ctx| {
                                        repo_watcher
                                            .add_directory(canonicalized_path.clone().into(), ctx)
                                    })
                                    .context("Failed to start tracking repository")
                                {
                                    Ok(handle) => handle,
                                    Err(e) => {
                                        report_error!(e);
                                        return;
                                    }
                                };

                                // Start watching repository changes and route updates to this model
                                me.start_repository_subscription(
                                    &repository_handle,
                                    canonicalized_path.as_path_buf().clone(),
                                    ctx,
                                );

                                if let Some(outline_state) =
                                    me.outlines.get_mut(canonicalized_path.as_path_buf())
                                {
                                    outline_state.status = OutlineStatus::Complete(outline);
                                }
                                ctx.emit(RepoOutlinesEvent::OutlinesUpdated(
                                    canonicalized_path.into(),
                                ));
                            }
                            Err(e) if e.downcast_ref::<OutlineSkipped>().is_some() => {
                                safe_info!(
                                    safe: ("Skipping symbols outline for repo: {e}"),
                                    full: (
                                        "Skipping symbols outline for repo at {}: {e}",
                                        root_path_clone.display()
                                    )
                                );
                                if let Some(outline_state) = me.outlines.get_mut(&root_path_clone) {
                                    outline_state.status = OutlineStatus::Failed;
                                }
                            }
                            Err(e) => {
                                safe_warn!(
                                    safe: ("Failed to construct symbols outline for repo: {:?}", e),
                                    full: (
                                        "Failed to construct symbols outline for repo at {}: {:?}",
                                        root_path_clone.display(),
                                        e
                                    )
                                );

                                send_telemetry_from_ctx!(
                                    TelemetryEvent::RepoOutlineConstructionFailed {
                                        error: e.to_string()
                                    },
                                    ctx
                                );
                                if let Some(outline_state) = me.outlines.get_mut(&root_path_clone) {
                                    outline_state.status = OutlineStatus::Failed;
                                }
                            }
                        };
                    }

                    me.active_outline_task = None;
                    me.compute_next_outline(ctx);
                },
            )
            .abort_handle();
        self.active_outline_task = Some(scan_abort_handle);
    }

    fn start_repository_subscription(
        &mut self,
        repository_handle: &ModelHandle<Repository>,
        repo_path: PathBuf,
        ctx: &mut ModelContext<Self>,
    ) {
        let (repository_update_tx, repository_update_rx) = async_channel::unbounded();
        let start = repository_handle.update(ctx, |repo, ctx| {
            let inner = OutlineRepositorySubscriber {
                repository_update_tx,
            };
            let debounced =
                BufferingRepositorySubscriber::new(inner, REPO_WATCHER_DEBOUNCE_DURATION);
            repo.start_watching(
                RepositoryWatchMode::FilesystemOnly,
                Box::new(debounced),
                ctx,
            )
        });
        let subscriber_id = start.subscriber_id;

        // Store subscriber id so callers can always unsubscribe.
        if let Some(state) = self.outlines.get_mut(&repo_path) {
            state.subscriber_id = Some(subscriber_id);
        }

        let repo_path_for_cleanup = repo_path.clone();
        let repository_handle_for_cleanup = repository_handle.downgrade();
        ctx.spawn(start.registration_future, move |me, res, ctx| {
            if let Err(err) = res {
                log::warn!(
                    "Failed to start watching repository for outline updates at {}: {err}",
                    repo_path_for_cleanup.display()
                );

                if let Some(repository_handle) = repository_handle_for_cleanup.upgrade(ctx) {
                    repository_handle.update(ctx, |repo, ctx| {
                        repo.stop_watching(subscriber_id, ctx);
                    });
                }

                if let Some(state) = me.outlines.get_mut(&repo_path_for_cleanup) {
                    state.subscriber_id = None;
                }
            }
        });

        // Process repository updates
        let repo_path_for_updates = repo_path.clone();
        ctx.spawn_stream_local(
            repository_update_rx.clone(),
            move |me, update: RepositoryUpdate, ctx| {
                me.handle_repository_update(&repo_path_for_updates, update, ctx);
            },
            |_, _| {},
        );
    }

    fn handle_repository_update(
        &mut self,
        repo_path: &Path,
        update: RepositoryUpdate,
        ctx: &mut ModelContext<Self>,
    ) {
        if update.is_empty() {
            return;
        }

        match self.outlines.get_mut(repo_path) {
            Some(OutlineState {
                status: outline_status @ OutlineStatus::Complete(_),
                ..
            }) => {
                let mut outline = OutlineStatus::Pending;
                std::mem::swap(outline_status, &mut outline);
                let repo_path_clone_inner = repo_path.to_path_buf();

                ctx.spawn(
                    async move {
                        if let OutlineStatus::Complete(mut outline) = outline {
                            outline.update(update).await;
                            (outline, repo_path_clone_inner)
                        } else {
                            unreachable!("Expected status to be Complete(outline)")
                        }
                    },
                    move |me, (outline, repo_path), ctx| {
                        if let Some(state) = me.outlines.get_mut(&repo_path) {
                            state.status = OutlineStatus::Complete(outline);
                            ctx.emit(RepoOutlinesEvent::OutlinesUpdated(repo_path));
                        }
                    },
                );
            }
            Some(_) => {
                log::warn!("Failed to update repo outline: repo outline failed or is pending")
            }
            None => log::warn!("Failed to update repo outline: repo outline not found"),
        }
    }
}

impl Entity for RepoOutlines {
    type Event = RepoOutlinesEvent;
}

/// Starts deferred indexing and outlining for the repository containing `path`.
pub fn ensure_indexed_for_path(path: &Path, ctx: &mut AppContext) {
    RepoOutlines::handle(ctx).update(ctx, |outlines, ctx| {
        outlines.ensure_indexed_for_path(path, ctx);
    });
}

/// Marks an outline build that was intentionally not attempted.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct OutlineSkipped(&'static str);

/// Returns why the repository at `repo_root` should not be outlined, if it shouldn't.
async fn outline_skip_reason(repo_root: &Path) -> Option<&'static str> {
    if is_non_code_folder(repo_root) {
        return Some("non-code folder");
    }
    let mut files = Vec::new();
    let mut gitignores = gitignores_for_directory(repo_root);
    let mut remaining_files = MAX_OUTLINE_REPO_FILE_COUNT;
    let counted = Entry::build_tree(
        repo_root,
        &mut files,
        &mut gitignores,
        Some(&mut remaining_files),
        200,
        0,
        &IgnoredPathStrategy::Exclude,
        BudgetExceededBehavior::StopAndLazyLoad,
    )
    .await;
    (counted.is_ok() && remaining_files == 0).then_some("too many files")
}

impl SingletonEntity for RepoOutlines {}

struct OutlineRepositorySubscriber {
    repository_update_tx: Sender<RepositoryUpdate>,
}

impl RepositorySubscriber for OutlineRepositorySubscriber {
    fn on_scan(
        &mut self,
        _repository: &Repository,
        _ctx: &mut ModelContext<Repository>,
    ) -> std::pin::Pin<Box<dyn std::prelude::rust_2024::Future<Output = ()> + Send + 'static>> {
        // The model can safely ignore the initial scan because we trigger our own initial outline build.
        Box::pin(async {})
    }

    fn on_files_updated(
        &mut self,
        _repository: &Repository,
        update: &repo_metadata::RepositoryUpdate,
        _ctx: &mut ModelContext<Repository>,
    ) -> std::pin::Pin<Box<dyn std::prelude::rust_2024::Future<Output = ()> + Send + 'static>> {
        let tx = self.repository_update_tx.clone();
        let update = update.clone();
        Box::pin(async move {
            let _ = tx.send(update).await;
        })
    }
}
