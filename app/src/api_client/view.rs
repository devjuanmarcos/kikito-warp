//! API client pane ("modo Postman"): collection tree, request builder and response viewer for the
//! project's `.kikito/api/` folder. Layout follows artboards A1–A4 of the Kikito canvas.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use warp_editor::content::buffer::InitialBufferState;
use warp_editor::render::element::VerticalExpansionBehavior;
use warpui::r#async::{SpawnedFutureHandle, Timer};
use warpui::clipboard::ClipboardContent;
use warpui::elements::{
    ClippedScrollStateHandle, Element, Expanded, Flex, MainAxisSize, ParentElement,
};
use warpui::keymap::EditableBinding;
use warpui::platform::{FilePickerConfiguration, SaveFilePickerConfiguration};
use warpui::{
    AppContext, Entity, EntityId, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle, WindowId,
};
use warpui_extras::secure_storage::AppContextExt;

use super::agent;
use super::assertions::{self, AssertionResult};
use super::format::{self, ChatContent};
use super::http::{self, ApiResponse, PreparedRequest, format_key_values, parse_key_values};
use super::model::{
    ApiRequest, BASE_ENVIRONMENT_ID, BodyKind, ChainedSource, Collection, Environment,
    HistoryEntry, HistorySource, HttpMethod, RequestAuth, RequestRef, Variable, VariableKind,
};
use super::postman;
use super::storage::{self, CollectionInfo};
use super::variables::{ChainedValues, Scope, ValueSource, capture_chained};
use super::view_style::{self, set_rendering_view};
use crate::appearance::Appearance;
use crate::code::editor::NavBarBehavior;
use crate::code::editor::view::{CodeEditorEvent, CodeEditorRenderOptions, CodeEditorView};
use crate::editor::{
    EditorView, Event as EditorEvent, InteractionState, SingleLineEditorOptions, TextOptions,
};
use crate::pane_group::focus_state::PaneFocusHandle;
use crate::pane_group::pane::view::{HeaderContent, HeaderRenderContext};
use crate::pane_group::{BackingView, PaneConfiguration, PaneEvent};
use crate::workspace::PaneViewLocator;

const TOAST_DURATION: Duration = Duration::from_millis(2600);
/// Largest response body loaded into the viewer; the rest is only counted.
const RESPONSE_VIEW_LIMIT: usize = 2 * 1024 * 1024;
const DRAFT_KEY: &str = "\u{0}rascunho";
const ENVIRONMENT_COLORS: [&str; 5] = ["#5FCB8E", "#F0C062", "#19AAD8", "#C9A2F2", "#F0705F"];

pub(crate) fn init(app: &mut AppContext) {
    use warpui::keymap::macros::*;

    app.register_editable_bindings([
        EditableBinding::new(
            "api_client:send",
            "Enviar requisição",
            ApiClientAction::Send,
        )
        .with_context_predicate(id!("ApiClientView"))
        .with_mac_key_binding("cmd-enter")
        .with_linux_or_windows_key_binding("ctrl-enter"),
        EditableBinding::new(
            "api_client:save",
            "Salvar requisição",
            ApiClientAction::Save,
        )
        .with_context_predicate(id!("ApiClientView"))
        .with_mac_key_binding("cmd-s")
        .with_linux_or_windows_key_binding("ctrl-s"),
        EditableBinding::new(
            "api_client:search",
            "Buscar requisições",
            ApiClientAction::FocusSearch,
        )
        .with_context_predicate(id!("ApiClientView"))
        .with_mac_key_binding("cmd-shift-F")
        .with_linux_or_windows_key_binding("ctrl-shift-F"),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RequestTab {
    Params,
    Body,
    Auth,
    Headers,
    Tests,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResponseTab {
    Body,
    Headers,
    Cookies,
    Tests,
    Timeline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AuthKind {
    #[default]
    None,
    Bearer,
    Basic,
}

impl AuthKind {
    pub(crate) const ALL: [AuthKind; 3] = [AuthKind::None, AuthKind::Bearer, AuthKind::Basic];

    pub(crate) fn label(self) -> &'static str {
        match self {
            AuthKind::None => "Sem autenticação",
            AuthKind::Bearer => "Bearer Token",
            AuthKind::Basic => "Básica (usuário e senha)",
        }
    }

    fn of(auth: &RequestAuth) -> Self {
        match auth {
            RequestAuth::None => AuthKind::None,
            RequestAuth::Bearer { .. } => AuthKind::Bearer,
            RequestAuth::Basic { .. } => AuthKind::Basic,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuKind {
    Method,
    Environment,
    Chat,
    Request,
    Collection,
    BodyKind,
    AuthKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ApiClientAction {
    Send,
    Cancel,
    Save,
    Reload,
    FocusSearch,
    SelectRequest(RequestRef),
    /// New unsaved request in the folder with this path.
    NewRequest(String),
    ToggleFolder(String),
    OpenHistory(usize),
    ToggleMenu(MenuKind),
    CloseMenus,
    SetMethod(HttpMethod),
    SelectRequestTab(RequestTab),
    SelectResponseTab(ResponseTab),
    ToggleRawBody,
    SetBodyKind(BodyKind),
    SetAuthKind(AuthKind),
    FormatBody,
    SelectEnvironment(String),
    SelectChatTarget(usize),
    SelectChatContent(ChatContent),
    DeliverToChat,
    CopyResponse,
    CopyCurl,
    DuplicateRequest,
    RequestDelete,
    ConfirmDelete,
    CancelDelete,
    ImportPostman,
    ImportPostmanFile(String),
    ExportPostman,
    OpenEnvironments,
    CloseEnvironments,
    EditEnvironment(String),
    NewEnvironment,
    DeleteEnvironment,
    SaveEnvironmentName,
    EditVariable(String),
    NewVariable,
    SetVariableKind(VariableKind),
    SaveVariable,
    DeleteVariable,
    CancelVariable,
}

/// Last exchange of a request, kept per request so switching back shows its response.
pub(super) struct Exchange {
    pub(super) prepared: Option<PreparedRequest>,
    pub(super) result: Result<ApiResponse, String>,
    /// Unix seconds.
    pub(super) at: i64,
    pub(super) environment: String,
    pub(super) assertions: Vec<AssertionResult>,
}

pub(super) struct VariableForm {
    /// Name of the variable being edited in the selected environment; `None` for a new one.
    pub(super) original: Option<String>,
    pub(super) kind: VariableKind,
}

pub(super) struct EnvironmentEditor {
    pub(super) environment: String,
    pub(super) form: Option<VariableForm>,
}

pub(crate) struct ApiClientView {
    pub(super) view_id: EntityId,
    pub(super) window_id: WindowId,
    pub(super) project_path: PathBuf,
    pub(super) project_name: String,
    configuration: ModelHandle<PaneConfiguration>,
    attached: Option<PaneViewLocator>,

    pub(super) collection: Option<Collection>,
    pub(super) load_error: Option<String>,
    pub(super) history: Vec<HistoryEntry>,
    pub(super) chained: ChainedValues,
    pub(super) active_environment: String,
    pub(super) collapsed: HashSet<String>,
    pub(super) tree_scroll: ClippedScrollStateHandle,
    pub(super) tests_scroll: ClippedScrollStateHandle,
    pub(super) variables_scroll: ClippedScrollStateHandle,

    /// `None` while editing an unsaved request.
    pub(super) selected: Option<RequestRef>,
    /// Folder an unsaved request goes to.
    pub(super) draft_folder: String,
    /// Fields of the open request that do not live in an editor (method, kinds, metadata).
    pub(super) draft: ApiRequest,
    pub(super) saved: Option<ApiRequest>,
    pub(super) auth_kind: AuthKind,

    pub(super) search: ViewHandle<EditorView>,
    pub(super) name_editor: ViewHandle<EditorView>,
    pub(super) folder_editor: ViewHandle<EditorView>,
    pub(super) url_editor: ViewHandle<EditorView>,
    pub(super) auth_primary: ViewHandle<EditorView>,
    pub(super) auth_secondary: ViewHandle<EditorView>,
    pub(super) params_editor: ViewHandle<CodeEditorView>,
    pub(super) headers_editor: ViewHandle<CodeEditorView>,
    pub(super) body_editor: ViewHandle<CodeEditorView>,
    pub(super) tests_editor: ViewHandle<CodeEditorView>,
    pub(super) response_editor: ViewHandle<CodeEditorView>,

    pub(super) request_tab: RequestTab,
    pub(super) response_tab: ResponseTab,
    pub(super) raw_body: bool,
    pub(super) open_menu: Option<MenuKind>,
    pub(super) pending_delete: bool,

    sending: Option<SpawnedFutureHandle>,
    generation: u64,
    pub(super) exchanges: HashMap<String, Exchange>,
    pub(super) toast: Option<String>,
    toast_task: Option<SpawnedFutureHandle>,
    pub(super) chat_target: usize,
    pub(super) chat_content: ChatContent,

    pub(super) environments: Option<EnvironmentEditor>,
    pub(super) environment_name_editor: ViewHandle<EditorView>,
    pub(super) variable_name_editor: ViewHandle<EditorView>,
    pub(super) variable_value_editor: ViewHandle<EditorView>,
    pub(super) variable_request_editor: ViewHandle<EditorView>,
    pub(super) variable_path_editor: ViewHandle<EditorView>,
}

/// Secrets from the app's secure storage and values captured from responses.
struct StoredValues<'a> {
    app: &'a AppContext,
    project_key: &'a str,
    chained: &'a ChainedValues,
    active_environment: &'a str,
}

impl ValueSource for StoredValues<'_> {
    fn secret(&self, environment_id: &str, name: &str) -> Option<String> {
        self.app
            .secure_storage()
            .read_value(&secret_key(self.project_key, environment_id, name))
            .ok()
    }

    fn chained(&self, name: &str) -> Option<String> {
        self.chained.get(self.active_environment, name).cloned()
    }
}

/// Secure-storage key of a secret. The Windows store uses keys as file names, so the key is a
/// hash rather than the raw path and names.
pub(super) fn secret_key(project_key: &str, environment_id: &str, name: &str) -> String {
    let identity = format!("{project_key}\u{0}{environment_id}\u{0}{name}");
    format!("KikitoApi-{:016x}", view_style::text_id(&identity))
}

impl ApiClientView {
    pub(crate) fn new(
        project_path: PathBuf,
        project_name: &str,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        let configuration = ctx.add_model(|ctx| {
            let mut configuration = PaneConfiguration::new("");
            configuration.set_title(format!("API · {project_name}"), ctx);
            configuration
        });
        let search = Self::single_line(ctx, "Buscar requisições", false, true);
        let name_editor = Self::single_line(ctx, "Nome da requisição", false, true);
        let folder_editor = Self::single_line(ctx, "Pasta (opcional)", false, true);
        let url_editor = Self::single_line(ctx, "{{baseUrl}}/caminho", true, false);
        let auth_primary = Self::single_line(ctx, "{{token}}", true, false);
        let auth_secondary = Self::single_line(ctx, "{{password}}", true, false);
        let environment_name_editor = Self::single_line(ctx, "Nome do conjunto", false, true);
        let variable_name_editor = Self::single_line(ctx, "nomeDaVariavel", true, false);
        let variable_value_editor = Self::single_line(ctx, "valor", true, false);
        let variable_request_editor = Self::single_line(ctx, "auth/login", true, false);
        let variable_path_editor = Self::single_line(ctx, "$.token", true, false);
        ctx.subscribe_to_view(&url_editor, |me, _, event, ctx| match event {
            EditorEvent::Enter | EditorEvent::CtrlEnter | EditorEvent::CmdEnter => me.send(ctx),
            EditorEvent::Edited(_) => ctx.notify(),
            _ => {}
        });
        for editor in [
            &search,
            &name_editor,
            &folder_editor,
            &auth_primary,
            &auth_secondary,
        ] {
            ctx.subscribe_to_view(editor, |_, _, event, ctx| {
                if matches!(event, EditorEvent::Edited(_)) {
                    ctx.notify();
                }
            });
        }
        let params_editor = Self::code_editor(ctx, "parametros.txt", true);
        let headers_editor = Self::code_editor(ctx, "headers.txt", true);
        let body_editor = Self::code_editor(ctx, "corpo.json", true);
        let tests_editor = Self::code_editor(ctx, "testes.txt", true);
        let response_editor = Self::code_editor(ctx, "resposta.json", false);
        ctx.subscribe_to_model(&Appearance::handle(ctx), |_, _, _, ctx| ctx.notify());

        let mut view = Self {
            view_id: ctx.view_id(),
            window_id: ctx.window_id(),
            project_path,
            project_name: project_name.to_owned(),
            configuration,
            attached: None,
            collection: None,
            load_error: None,
            history: Vec::new(),
            chained: ChainedValues::default(),
            active_environment: String::new(),
            collapsed: HashSet::new(),
            tree_scroll: ClippedScrollStateHandle::default(),
            tests_scroll: ClippedScrollStateHandle::default(),
            variables_scroll: ClippedScrollStateHandle::default(),
            selected: None,
            draft_folder: String::new(),
            draft: ApiRequest::new("Nova requisição"),
            saved: None,
            auth_kind: AuthKind::None,
            search,
            name_editor,
            folder_editor,
            url_editor,
            auth_primary,
            auth_secondary,
            params_editor,
            headers_editor,
            body_editor,
            tests_editor,
            response_editor,
            request_tab: RequestTab::Params,
            response_tab: ResponseTab::Body,
            raw_body: false,
            open_menu: None,
            pending_delete: false,
            sending: None,
            generation: 0,
            exchanges: HashMap::new(),
            toast: None,
            toast_task: None,
            chat_target: 0,
            chat_content: ChatContent::default(),
            environments: None,
            environment_name_editor,
            variable_name_editor,
            variable_value_editor,
            variable_request_editor,
            variable_path_editor,
        };
        view.load_request(ApiRequest::new("Nova requisição"), ctx);
        view.reload(None, ctx);
        view
    }

    fn single_line(
        ctx: &mut ViewContext<Self>,
        placeholder: &str,
        monospace: bool,
        select_all_on_focus: bool,
    ) -> ViewHandle<EditorView> {
        let text = if monospace {
            TextOptions {
                font_size_override: Some(12.),
                ..Default::default()
            }
        } else {
            TextOptions::ui_text(Some(12.), Appearance::as_ref(ctx))
        };
        let placeholder = placeholder.to_owned();
        ctx.add_typed_action_view(move |ctx| {
            let mut editor = EditorView::single_line(
                SingleLineEditorOptions {
                    text,
                    select_all_on_focus,
                    ..Default::default()
                },
                ctx,
            );
            editor.set_placeholder_text(placeholder, ctx);
            editor
        })
    }

    fn code_editor(
        ctx: &mut ViewContext<Self>,
        language_hint: &str,
        editable: bool,
    ) -> ViewHandle<CodeEditorView> {
        let hint = PathBuf::from(language_hint);
        let editor = ctx.add_typed_action_view(move |ctx| {
            let mut editor = CodeEditorView::new(
                None,
                None,
                CodeEditorRenderOptions::new(VerticalExpansionBehavior::FillMaxHeight),
                ctx,
            );
            editor.set_interaction_state(
                if editable {
                    InteractionState::Editable
                } else {
                    InteractionState::Selectable
                },
                ctx,
            );
            editor.set_show_nav_bar(false);
            editor.set_nav_bar_behavior(NavBarBehavior::NotClosable, ctx);
            editor.set_language_with_local_path(&hint, ctx);
            editor
        });
        ctx.subscribe_to_view(&editor, |_, _, event, ctx| match event {
            CodeEditorEvent::Focused => ctx.emit(PaneEvent::FocusSelf),
            CodeEditorEvent::ContentChanged { .. } => ctx.notify(),
            _ => {}
        });
        editor
    }

    pub(crate) fn project_path(&self) -> &Path {
        &self.project_path
    }

    pub(crate) fn configuration(&self) -> ModelHandle<PaneConfiguration> {
        self.configuration.clone()
    }

    pub(crate) fn locator(&self) -> Option<PaneViewLocator> {
        self.attached
    }

    pub(crate) fn set_attached(&mut self, locator: Option<PaneViewLocator>) {
        self.attached = locator;
    }

    pub(crate) fn focus(&self, ctx: &mut ViewContext<Self>) {
        ctx.focus(&self.url_editor);
    }

    fn project_key(&self) -> String {
        self.project_path.to_string_lossy().to_lowercase()
    }

    pub(super) fn collection_info(&self) -> Option<CollectionInfo> {
        self.collection.as_ref().map(CollectionInfo::from)
    }

    pub(super) fn active_environment(&self) -> Option<&Environment> {
        self.collection
            .as_ref()?
            .environment(&self.active_environment)
    }

    pub(super) fn active_environment_name(&self) -> String {
        self.active_environment()
            .map(|environment| environment.name.clone())
            .unwrap_or_else(|| "Base".to_owned())
    }

    pub(super) fn scope(&self, app: &AppContext) -> Scope {
        let Some(collection) = &self.collection else {
            return Scope::default();
        };
        let project_key = self.project_key();
        let values = StoredValues {
            app,
            project_key: &project_key,
            chained: &self.chained,
            active_environment: &self.active_environment,
        };
        Scope::build(
            collection.base_environment(),
            collection.environment(&self.active_environment),
            &values,
        )
    }

    pub(super) fn exchange_key(&self) -> String {
        self.selected
            .as_ref()
            .map(RequestRef::key)
            .unwrap_or_else(|| DRAFT_KEY.to_owned())
    }

    pub(super) fn current_exchange(&self) -> Option<&Exchange> {
        self.exchanges.get(&self.exchange_key())
    }

    pub(super) fn is_sending(&self) -> bool {
        self.sending.is_some()
    }

    /// The open request as edited, combining the editors with [`Self::draft`].
    pub(super) fn current_request(&self, app: &AppContext) -> ApiRequest {
        let mut request = self.draft.clone();
        let name = self.name_editor.as_ref(app).buffer_text(app);
        request.name = if name.trim().is_empty() {
            "Sem nome".to_owned()
        } else {
            name.trim().to_owned()
        };
        request.url = self
            .url_editor
            .as_ref(app)
            .buffer_text(app)
            .trim()
            .to_owned();
        request.params = parse_key_values(&code_text(&self.params_editor, app), '=');
        request.headers = parse_key_values(&code_text(&self.headers_editor, app), ':');
        request.body.content = match request.body.kind {
            BodyKind::None => String::new(),
            BodyKind::Json | BodyKind::Text | BodyKind::Form => {
                code_text(&self.body_editor, app).trim_end().to_owned()
            }
        };
        let primary = self.auth_primary.as_ref(app).buffer_text(app);
        request.auth = match self.auth_kind {
            AuthKind::None => RequestAuth::None,
            AuthKind::Bearer => RequestAuth::Bearer {
                token: primary.trim().to_owned(),
            },
            AuthKind::Basic => RequestAuth::Basic {
                username: primary.trim().to_owned(),
                password: self.auth_secondary.as_ref(app).buffer_text(app),
            },
        };
        request.tests = code_text(&self.tests_editor, app).trim_end().to_owned();
        request
    }

    pub(super) fn is_dirty(&self, app: &AppContext) -> bool {
        match &self.saved {
            Some(saved) => *saved != self.current_request(app),
            None => true,
        }
    }

    fn load_request(&mut self, request: ApiRequest, ctx: &mut ViewContext<Self>) {
        set_line(&self.name_editor, &request.name, ctx);
        set_line(&self.url_editor, &request.url, ctx);
        set_code(
            &self.params_editor,
            &format_key_values(&request.params, "="),
            ctx,
        );
        set_code(
            &self.headers_editor,
            &format_key_values(&request.headers, ": "),
            ctx,
        );
        set_code(&self.body_editor, &request.body.content, ctx);
        set_code(&self.tests_editor, &request.tests, ctx);
        let (primary, secondary) = match &request.auth {
            RequestAuth::None => (String::new(), String::new()),
            RequestAuth::Bearer { token } => (token.clone(), String::new()),
            RequestAuth::Basic { username, password } => (username.clone(), password.clone()),
        };
        set_line(&self.auth_primary, &primary, ctx);
        set_line(&self.auth_secondary, &secondary, ctx);
        self.auth_kind = AuthKind::of(&request.auth);
        self.update_auth_placeholders(ctx);
        let body_hint = match request.body.kind {
            BodyKind::Json => "corpo.json",
            BodyKind::None | BodyKind::Text | BodyKind::Form => "corpo.txt",
        };
        self.body_editor.update(ctx, |editor, ctx| {
            editor.set_language_with_local_path(Path::new(body_hint), ctx)
        });
        self.request_tab = if request.method.sends_body() || request.body.kind != BodyKind::None {
            RequestTab::Body
        } else {
            RequestTab::Params
        };
        self.draft = request;
        self.pending_delete = false;
        self.refresh_response_view(ctx);
    }

    fn update_auth_placeholders(&self, ctx: &mut ViewContext<Self>) {
        let (primary, secondary) = match self.auth_kind {
            AuthKind::Basic => ("usuário", "{{password}}"),
            AuthKind::None | AuthKind::Bearer => ("{{token}}", ""),
        };
        self.auth_primary
            .update(ctx, |editor, ctx| editor.set_placeholder_text(primary, ctx));
        self.auth_secondary.update(ctx, |editor, ctx| {
            editor.set_placeholder_text(secondary, ctx)
        });
    }

    /// Reads the collection, history and captured values from disk, then selects `select` (or
    /// keeps the current request).
    fn reload(&mut self, select: Option<RequestRef>, ctx: &mut ViewContext<Self>) {
        let project = self.project_path.clone();
        let name = self.project_name.clone();
        ctx.spawn(
            async move {
                (
                    storage::load_collection(&project, &name),
                    storage::load_history(&project),
                    storage::load_chained_values(&project),
                )
            },
            move |view, (collection, history, chained), ctx| {
                view.history = history;
                view.chained = chained;
                match collection {
                    Ok(collection) => {
                        view.load_error = None;
                        view.apply_collection(collection, select, ctx);
                    }
                    Err(error) => view.load_error = Some(format!("{error:#}")),
                }
                ctx.notify();
            },
        );
    }

    fn apply_collection(
        &mut self,
        collection: Collection,
        select: Option<RequestRef>,
        ctx: &mut ViewContext<Self>,
    ) {
        if collection.environment(&self.active_environment).is_none() {
            self.active_environment = collection
                .environment("local")
                .or_else(|| collection.environments.iter().find(|env| !env.is_base()))
                .or_else(|| collection.environments.first())
                .map(|env| env.id.clone())
                .unwrap_or_else(|| BASE_ENVIRONMENT_ID.to_owned());
        }
        let first = collection
            .folders
            .iter()
            .flat_map(|folder| folder.requests.first())
            .next()
            .map(|stored| stored.reference.clone());
        let was_loaded = self.collection.is_some();
        let target = select.or_else(|| self.selected.clone());
        let stored = target
            .as_ref()
            .and_then(|reference| collection.request(reference).cloned());
        self.collection = Some(collection);
        match stored {
            Some(stored) if self.selected.as_ref() == Some(&stored.reference) => {
                // Same request still open: keep the editors (and any unsaved edits).
                self.saved = Some(stored.request);
            }
            Some(stored) => self.open_stored(stored.reference, stored.request, ctx),
            None if was_loaded && self.selected.is_none() => {}
            None => match first {
                Some(reference) => {
                    if let Some(stored) = self
                        .collection
                        .as_ref()
                        .and_then(|collection| collection.request(&reference).cloned())
                    {
                        self.open_stored(stored.reference, stored.request, ctx);
                    }
                }
                None => self.start_draft(String::new(), ctx),
            },
        }
    }

    fn open_stored(
        &mut self,
        reference: RequestRef,
        request: ApiRequest,
        ctx: &mut ViewContext<Self>,
    ) {
        self.selected = Some(reference);
        self.saved = Some(request.clone());
        self.load_request(request, ctx);
    }

    fn start_draft(&mut self, folder: String, ctx: &mut ViewContext<Self>) {
        self.exchanges.remove(DRAFT_KEY);
        self.selected = None;
        self.saved = None;
        let folder_name = self
            .collection
            .as_ref()
            .and_then(|collection| collection.folders.iter().find(|f| f.path == folder))
            .map(|folder| folder.name.clone())
            .unwrap_or_default();
        set_line(&self.folder_editor, &folder_name, ctx);
        self.draft_folder = folder;
        self.load_request(ApiRequest::new("Nova requisição"), ctx);
        ctx.focus(&self.url_editor);
    }

    fn select_request(&mut self, reference: RequestRef, ctx: &mut ViewContext<Self>) {
        let Some(stored) = self
            .collection
            .as_ref()
            .and_then(|collection| collection.request(&reference).cloned())
        else {
            return;
        };
        self.open_stored(stored.reference, stored.request, ctx);
        ctx.notify();
    }

    fn abort_send(&mut self) {
        if let Some(task) = self.sending.take() {
            task.abort();
        }
        self.generation = self.generation.wrapping_add(1);
    }

    pub(super) fn send(&mut self, ctx: &mut ViewContext<Self>) {
        if self.collection.is_none() {
            return;
        }
        self.open_menu = None;
        let request = self.current_request(ctx);
        let scope = self.scope(ctx);
        let key = self.exchange_key();
        let environment = self.active_environment_name();
        let prepared = match http::prepare(&request, &scope) {
            Ok(prepared) => prepared,
            Err(message) => {
                self.exchanges.insert(
                    key,
                    Exchange {
                        prepared: None,
                        result: Err(message),
                        at: now(),
                        environment,
                        assertions: Vec::new(),
                    },
                );
                self.refresh_response_view(ctx);
                ctx.notify();
                return;
            }
        };
        self.abort_send();
        let generation = self.generation;
        let reference = self.selected.clone();
        let task_prepared = prepared.clone();
        self.sending = Some(
            ctx.spawn(http::execute(task_prepared), move |view, result, ctx| {
                if view.generation != generation {
                    return;
                }
                view.sending = None;
                view.finish_exchange(key, reference, request, prepared, environment, result, ctx);
            }),
        );
        ctx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_exchange(
        &mut self,
        key: String,
        reference: Option<RequestRef>,
        request: ApiRequest,
        prepared: PreparedRequest,
        environment: String,
        result: Result<ApiResponse, String>,
        ctx: &mut ViewContext<Self>,
    ) {
        let assertions = match &result {
            Ok(response) => assertions::evaluate(&request.tests, response),
            Err(_) => Vec::new(),
        };
        let entry = HistoryEntry {
            method: request.method,
            url: request.url.clone(),
            status: result.as_ref().ok().map(|response| response.status),
            error: result.as_ref().err().cloned(),
            elapsed_ms: result.as_ref().map_or(0, |response| response.elapsed_ms),
            at: now(),
            environment: environment.clone(),
            request: reference.as_ref().map(RequestRef::key),
            source: HistorySource::User,
        };
        if let (Ok(response), Some(reference), Some(collection)) =
            (&result, &reference, &self.collection)
            && let Some(json) = response.json()
        {
            let layers: Vec<&Environment> = [
                collection.base_environment(),
                collection.environment(&self.active_environment),
            ]
            .into_iter()
            .flatten()
            .collect();
            let captured = capture_chained(&layers, &reference.key(), &json);
            if !captured.is_empty() {
                let names: Vec<String> = captured.iter().map(|(name, _)| name.clone()).collect();
                for (name, value) in captured {
                    self.chained.set(&self.active_environment, &name, value);
                }
                let project = self.project_path.clone();
                let values = self.chained.clone();
                ctx.spawn(
                    async move { storage::save_chained_values(&project, &values) },
                    |_, result, _| {
                        if let Err(error) = result {
                            log::warn!("Falha ao salvar variáveis encadeadas: {error:#}");
                        }
                    },
                );
                self.show_toast(format!("Atualizado: {}", names.join(", ")), ctx);
            }
        }
        self.exchanges.insert(
            key,
            Exchange {
                prepared: Some(prepared),
                result,
                at: now(),
                environment,
                assertions,
            },
        );
        let project = self.project_path.clone();
        ctx.spawn(
            async move { storage::append_history(&project, entry) },
            |view, result, ctx| match result {
                Ok(history) => {
                    view.history = history;
                    ctx.notify();
                }
                Err(error) => log::warn!("Falha ao gravar o histórico da API: {error:#}"),
            },
        );
        self.refresh_response_view(ctx);
        ctx.notify();
    }

    /// Writes the content of the selected response tab into the read-only response editor.
    pub(super) fn refresh_response_view(&mut self, ctx: &mut ViewContext<Self>) {
        let scope = self.scope(ctx);
        let Some(exchange) = self.exchanges.get(&self.exchange_key()) else {
            set_code(&self.response_editor, "", ctx);
            return;
        };
        let Ok(response) = &exchange.result else {
            set_code(&self.response_editor, "", ctx);
            return;
        };
        let (text, hint) = match self.response_tab {
            ResponseTab::Body => {
                if response.is_binary() {
                    (
                        format!(
                            "Corpo binário ({}, {}).",
                            format::size(response.body.len()),
                            if response.content_type().is_empty() {
                                "sem content-type"
                            } else {
                                response.content_type()
                            }
                        ),
                        "resposta.txt",
                    )
                } else {
                    let mut text = response.text();
                    if text.len() > RESPONSE_VIEW_LIMIT {
                        let mut end = RESPONSE_VIEW_LIMIT;
                        while !text.is_char_boundary(end) {
                            end -= 1;
                        }
                        text.truncate(end);
                        text.push_str("\n… (resposta cortada na visualização)");
                    }
                    match (self.raw_body, format::pretty_json(&text)) {
                        (false, Some(pretty)) => (pretty, "resposta.json"),
                        (true, Some(_)) => (text, "resposta.json"),
                        (_, None) => {
                            let hint = if response.content_type().contains("html") {
                                "resposta.html"
                            } else if response.content_type().contains("xml") {
                                "resposta.xml"
                            } else {
                                "resposta.txt"
                            };
                            (text, hint)
                        }
                    }
                }
            }
            ResponseTab::Headers => (
                response
                    .headers
                    .iter()
                    .map(|(name, value)| format!("{name}: {value}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
                "headers.txt",
            ),
            ResponseTab::Cookies => {
                let cookies = response.cookies();
                if cookies.is_empty() {
                    (
                        "Nenhum cookie recebido nesta resposta.".to_owned(),
                        "cookies.txt",
                    )
                } else {
                    (
                        cookies
                            .iter()
                            .map(|cookie| {
                                if cookie.attributes.is_empty() {
                                    format!("{}={}", cookie.name, cookie.value)
                                } else {
                                    format!(
                                        "{}={}  ({})",
                                        cookie.name, cookie.value, cookie.attributes
                                    )
                                }
                            })
                            .collect::<Vec<_>>()
                            .join("\n"),
                        "cookies.txt",
                    )
                }
            }
            ResponseTab::Timeline => match &exchange.prepared {
                Some(prepared) => (
                    format::timeline(prepared, response, &exchange.environment, &scope),
                    "linha-do-tempo.txt",
                ),
                None => (String::new(), "linha-do-tempo.txt"),
            },
            ResponseTab::Tests => (String::new(), "testes.txt"),
        };
        self.response_editor.update(ctx, |editor, ctx| {
            editor.set_language_with_local_path(Path::new(hint), ctx);
            editor.reset(InitialBufferState::plain_text(&text), ctx);
        });
    }

    fn save(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(collection) = &self.collection else {
            return;
        };
        let info = CollectionInfo::from(collection);
        let request = self.current_request(ctx);
        let project = self.project_path.clone();
        let existing = self.selected.clone();
        let folder_name = self
            .folder_editor
            .as_ref(ctx)
            .buffer_text(ctx)
            .trim()
            .to_owned();
        let draft_folder = self.draft_folder.clone();
        let folders: Vec<(String, String)> = collection
            .folders
            .iter()
            .map(|folder| (folder.path.clone(), folder.name.clone()))
            .collect();
        let saved_request = request.clone();
        ctx.spawn(
            async move {
                let reference = match existing {
                    Some(reference) => reference,
                    None => {
                        let folder = if folder_name.is_empty() {
                            draft_folder
                        } else if let Some((path, _)) = folders
                            .iter()
                            .find(|(_, name)| name.eq_ignore_ascii_case(&folder_name))
                        {
                            path.clone()
                        } else {
                            storage::create_folder(&project, &info, "", &folder_name)?
                        };
                        let file =
                            storage::new_request_file(&project, &info, &folder, &request.name);
                        RequestRef::new(folder, file)
                    }
                };
                storage::save_request(&project, &info, &reference, &request)?;
                Ok::<_, anyhow::Error>(reference)
            },
            move |view, result, ctx| match result {
                Ok(reference) => {
                    if view.selected.is_none()
                        && let Some(exchange) = view.exchanges.remove(DRAFT_KEY)
                    {
                        view.exchanges.insert(reference.key(), exchange);
                    }
                    view.selected = Some(reference.clone());
                    view.saved = Some(saved_request);
                    view.show_toast(
                        format!(
                            "Salvo em {}/{}",
                            storage::API_DIR,
                            reference.relative_path()
                        ),
                        ctx,
                    );
                    view.reload(None, ctx);
                }
                Err(error) => view.show_toast(format!("Não foi possível salvar: {error:#}"), ctx),
            },
        );
    }

    fn duplicate(&mut self, ctx: &mut ViewContext<Self>) {
        let mut request = self.current_request(ctx);
        request.name = format!("{} (cópia)", request.name);
        request.created_by = None;
        let folder = self
            .selected
            .as_ref()
            .map(|reference| reference.folder.clone())
            .unwrap_or_else(|| self.draft_folder.clone());
        self.start_draft(folder, ctx);
        self.load_request(request, ctx);
        ctx.notify();
    }

    fn delete_selected(&mut self, ctx: &mut ViewContext<Self>) {
        self.pending_delete = false;
        let (Some(reference), Some(info)) = (self.selected.clone(), self.collection_info()) else {
            self.start_draft(self.draft_folder.clone(), ctx);
            return;
        };
        let project = self.project_path.clone();
        let name = self.current_request(ctx).name;
        ctx.spawn(
            async move { storage::delete_request(&project, &info, &reference) },
            move |view, result, ctx| match result {
                Ok(()) => {
                    if let Some(selected) = view.selected.take() {
                        view.exchanges.remove(&selected.key());
                    }
                    view.saved = None;
                    view.show_toast(format!("«{name}» excluída"), ctx);
                    view.reload(None, ctx);
                }
                Err(error) => view.show_toast(format!("Não foi possível excluir: {error:#}"), ctx),
            },
        );
        ctx.notify();
    }

    fn open_history(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let Some(entry) = self.history.get(index).cloned() else {
            return;
        };
        if let Some(reference) = entry.request.as_deref().map(RequestRef::from_key)
            && self
                .collection
                .as_ref()
                .is_some_and(|collection| collection.request(&reference).is_some())
        {
            self.select_request(reference, ctx);
            return;
        }
        self.start_draft(String::new(), ctx);
        let mut request = ApiRequest::new(format!(
            "{} {}",
            entry.method.as_str(),
            format::url_path(&entry.url)
        ));
        request.method = entry.method;
        request.url = entry.url;
        self.load_request(request, ctx);
        ctx.notify();
    }

    pub(super) fn show_toast(&mut self, message: impl Into<String>, ctx: &mut ViewContext<Self>) {
        self.toast = Some(message.into());
        if let Some(task) = self.toast_task.take() {
            task.abort();
        }
        self.toast_task = Some(ctx.spawn(
            async {
                Timer::after(TOAST_DURATION).await;
            },
            |view, _, ctx| {
                view.toast = None;
                view.toast_task = None;
                ctx.notify();
            },
        ));
        ctx.notify();
    }

    fn deliver_to_chat(&mut self, ctx: &mut ViewContext<Self>) {
        let request = self.current_request(ctx);
        let scope = self.scope(ctx);
        let environment = self.active_environment_name();
        let exchange = self.current_exchange();
        let prepared = exchange
            .and_then(|exchange| exchange.prepared.clone())
            .or_else(|| http::prepare(&request, &scope).ok());
        let Some(prepared) = prepared else {
            self.show_toast("Corrija a URL antes de enviar para o chat.", ctx);
            return;
        };
        let response = exchange.and_then(|exchange| exchange.result.as_ref().ok().cloned());
        let text = format::agent_message(
            self.chat_content,
            &request.name,
            &environment,
            &prepared,
            response.as_ref(),
            &scope,
        );
        let targets = agent::agent_targets(ctx.window_id(), ctx);
        let content = self.chat_content.label().to_lowercase();
        match targets.get(self.chat_target).or_else(|| targets.first()) {
            Some(target) => {
                let name = target.name.clone();
                agent::deliver(target, &text, ctx);
                self.show_toast(format!("Enviado para {name} · {content}"), ctx);
            }
            None => {
                ctx.clipboard().write(ClipboardContent::plain_text(text));
                self.show_toast(
                    "Nenhum agente aberto: conteúdo copiado para a área de transferência.",
                    ctx,
                );
            }
        }
    }

    fn copy_response(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(Ok(response)) = self.current_exchange().map(|exchange| &exchange.result) else {
            self.show_toast("Envie a requisição primeiro.", ctx);
            return;
        };
        let text = response.text();
        let text = format::pretty_json(&text).unwrap_or(text);
        ctx.clipboard().write(ClipboardContent::plain_text(text));
        self.show_toast("Resposta copiada", ctx);
    }

    fn copy_curl(&mut self, ctx: &mut ViewContext<Self>) {
        let request = self.current_request(ctx);
        let scope = self.scope(ctx);
        match http::prepare(&request, &scope) {
            Ok(prepared) => {
                ctx.clipboard()
                    .write(ClipboardContent::plain_text(format::curl(
                        &prepared, &scope, false,
                    )));
                self.show_toast("cURL copiado (com os valores reais)", ctx);
            }
            Err(message) => self.show_toast(message, ctx),
        }
    }

    fn import_postman(&mut self, ctx: &mut ViewContext<Self>) {
        let window_id = ctx.window_id();
        let view_id = ctx.view_id();
        ctx.open_file_picker(
            move |result, ctx| {
                if let Ok(paths) = result
                    && let Some(path) = paths.into_iter().next()
                {
                    ctx.dispatch_typed_action_for_view(
                        window_id,
                        view_id,
                        &ApiClientAction::ImportPostmanFile(path),
                    );
                }
            },
            FilePickerConfiguration::new(),
        );
    }

    fn import_postman_file(&mut self, path: String, ctx: &mut ViewContext<Self>) {
        let Some(collection) = self.collection.clone() else {
            return;
        };
        let project = self.project_path.clone();
        ctx.spawn(
            async move {
                let text = std::fs::read_to_string(&path)?;
                let imported = postman::import(&text)?;
                let count = imported.requests.len();
                let merged = postman::merge(&collection, imported);
                storage::save_collection(&project, &merged)?;
                Ok::<_, anyhow::Error>(count)
            },
            |view, result, ctx| match result {
                Ok(count) => {
                    view.show_toast(format!("{count} requisições importadas do Postman"), ctx);
                    view.reload(None, ctx);
                }
                Err(error) => view.show_toast(format!("Importação falhou: {error:#}"), ctx),
            },
        );
    }

    fn export_postman(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(collection) = &self.collection else {
            return;
        };
        let document = postman::export(collection);
        let filename = format!("{}.postman_collection.json", collection.slug);
        let config = SaveFilePickerConfiguration::new()
            .with_default_filename(filename)
            .with_default_directory(self.project_path.clone());
        ctx.open_save_file_picker(
            move |path, view: &mut Self, ctx| {
                let Some(path) = path else {
                    return;
                };
                match std::fs::write(&path, &document) {
                    Ok(()) => view.show_toast(format!("Exportado para {path}"), ctx),
                    Err(error) => view.show_toast(format!("Exportação falhou: {error}"), ctx),
                }
            },
            config,
        );
    }

    fn select_environment(&mut self, id: String, ctx: &mut ViewContext<Self>) {
        self.active_environment = id;
        self.refresh_response_view(ctx);
        ctx.notify();
    }

    fn persist_environment(&mut self, environment: Environment, ctx: &mut ViewContext<Self>) {
        let Some(collection) = &mut self.collection else {
            return;
        };
        match collection
            .environments
            .iter_mut()
            .find(|existing| existing.id == environment.id)
        {
            Some(existing) => *existing = environment.clone(),
            None => {
                collection.environments.push(environment.clone());
                storage::sort_environments(&mut collection.environments);
            }
        }
        let info = CollectionInfo::from(&*collection);
        let project = self.project_path.clone();
        ctx.spawn(
            async move { storage::save_environment(&project, &info, &environment) },
            |view, result, ctx| {
                if let Err(error) = result {
                    view.show_toast(
                        format!("Não foi possível salvar as variáveis: {error:#}"),
                        ctx,
                    );
                }
            },
        );
        ctx.notify();
    }

    fn open_environments(&mut self, ctx: &mut ViewContext<Self>) {
        self.open_menu = None;
        let environment = self.active_environment.clone();
        self.edit_environment(environment, ctx);
    }

    fn edit_environment(&mut self, id: String, ctx: &mut ViewContext<Self>) {
        let name = self
            .collection
            .as_ref()
            .and_then(|collection| collection.environment(&id))
            .map(|environment| environment.name.clone())
            .unwrap_or_default();
        set_line(&self.environment_name_editor, &name, ctx);
        self.environments = Some(EnvironmentEditor {
            environment: id,
            form: None,
        });
        ctx.notify();
    }

    fn new_environment(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(collection) = &self.collection else {
            return;
        };
        let taken: Vec<&str> = collection
            .environments
            .iter()
            .map(|env| env.id.as_str())
            .collect();
        let id = std::iter::once("novo-conjunto".to_owned())
            .chain((2..).map(|n| format!("novo-conjunto-{n}")))
            .find(|candidate| !taken.contains(&candidate.as_str()))
            .unwrap_or_else(|| "novo-conjunto".to_owned());
        let mut environment = Environment::new(id.clone(), "Novo conjunto");
        environment.color = Some(
            ENVIRONMENT_COLORS[collection.environments.len() % ENVIRONMENT_COLORS.len()].to_owned(),
        );
        self.persist_environment(environment, ctx);
        self.edit_environment(id, ctx);
        ctx.focus(&self.environment_name_editor);
    }

    fn save_environment_name(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(id) = self
            .environments
            .as_ref()
            .map(|editor| editor.environment.clone())
        else {
            return;
        };
        let name = self
            .environment_name_editor
            .as_ref(ctx)
            .buffer_text(ctx)
            .trim()
            .to_owned();
        if name.is_empty() {
            return;
        }
        let Some(mut environment) = self
            .collection
            .as_ref()
            .and_then(|collection| collection.environment(&id).cloned())
        else {
            return;
        };
        if environment.name == name {
            return;
        }
        environment.name = name;
        self.persist_environment(environment, ctx);
        self.show_toast("Conjunto renomeado", ctx);
    }

    fn delete_environment(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(id) = self
            .environments
            .as_ref()
            .map(|editor| editor.environment.clone())
        else {
            return;
        };
        let Some(info) = self.collection_info() else {
            return;
        };
        if id == BASE_ENVIRONMENT_ID {
            return;
        }
        if let Some(collection) = &mut self.collection {
            collection
                .environments
                .retain(|environment| environment.id != id);
        }
        if self.active_environment == id {
            self.active_environment.clear();
            if let Some(collection) = self.collection.clone() {
                self.apply_collection(collection, None, ctx);
            }
        }
        let project = self.project_path.clone();
        let removed = id.clone();
        ctx.spawn(
            async move { storage::delete_environment(&project, &info, &removed) },
            |view, result, ctx| {
                if let Err(error) = result {
                    view.show_toast(
                        format!("Não foi possível excluir o conjunto: {error:#}"),
                        ctx,
                    );
                }
            },
        );
        self.edit_environment(BASE_ENVIRONMENT_ID.to_owned(), ctx);
    }

    fn edit_variable(&mut self, name: Option<String>, ctx: &mut ViewContext<Self>) {
        let Some(editor) = &self.environments else {
            return;
        };
        let environment_id = editor.environment.clone();
        let collection = self.collection.as_ref();
        let own = name.as_deref().and_then(|name| {
            collection
                .and_then(|collection| collection.environment(&environment_id))
                .and_then(|environment| environment.variable(name).cloned())
        });
        // An inherited variable opens prefilled so saving creates an override here.
        let inherited = name.as_deref().and_then(|name| {
            collection
                .and_then(Collection::base_environment)
                .and_then(|base| base.variable(name).cloned())
        });
        let variable = own.clone().or(inherited).unwrap_or_default();
        set_line(&self.variable_name_editor, &variable.name, ctx);
        let value = if variable.secret {
            String::new()
        } else {
            variable.value.clone()
        };
        set_line(&self.variable_value_editor, &value, ctx);
        let (request, path) = variable
            .from
            .as_ref()
            .map(|from| (from.request.clone(), from.path.clone()))
            .unwrap_or_default();
        set_line(&self.variable_request_editor, &request, ctx);
        set_line(&self.variable_path_editor, &path, ctx);
        let placeholder = if variable.secret {
            "deixe vazio para manter o valor guardado"
        } else {
            "valor"
        };
        self.variable_value_editor.update(ctx, |editor, ctx| {
            editor.set_placeholder_text(placeholder, ctx)
        });
        let kind = if name.is_some() {
            variable.kind()
        } else {
            VariableKind::Manual
        };
        if let Some(editor) = &mut self.environments {
            editor.form = Some(VariableForm {
                original: own.map(|variable| variable.name),
                kind,
            });
        }
        ctx.focus(if name.is_some() {
            &self.variable_value_editor
        } else {
            &self.variable_name_editor
        });
        ctx.notify();
    }

    fn save_variable(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(editor) = &self.environments else {
            return;
        };
        let Some(form) = &editor.form else {
            return;
        };
        let environment_id = editor.environment.clone();
        let original = form.original.clone();
        let kind = form.kind;
        let name = self
            .variable_name_editor
            .as_ref(ctx)
            .buffer_text(ctx)
            .trim()
            .to_owned();
        if name.is_empty() || name.contains(char::is_whitespace) {
            self.show_toast("Dê um nome sem espaços para a variável.", ctx);
            return;
        }
        let Some(mut environment) = self
            .collection
            .as_ref()
            .and_then(|collection| collection.environment(&environment_id).cloned())
        else {
            return;
        };
        let value = self.variable_value_editor.as_ref(ctx).buffer_text(ctx);
        let variable = match kind {
            VariableKind::Manual => Variable {
                name: name.clone(),
                value,
                ..Default::default()
            },
            VariableKind::Secret => {
                if !value.is_empty() {
                    let key = secret_key(&self.project_key(), &environment_id, &name);
                    if let Err(error) = ctx.secure_storage().write_value(&key, &value) {
                        self.show_toast(
                            format!("Não foi possível guardar o segredo: {error}"),
                            ctx,
                        );
                        return;
                    }
                }
                Variable {
                    name: name.clone(),
                    secret: true,
                    ..Default::default()
                }
            }
            VariableKind::Chained => Variable {
                name: name.clone(),
                from: Some(ChainedSource {
                    request: self
                        .variable_request_editor
                        .as_ref(ctx)
                        .buffer_text(ctx)
                        .trim()
                        .trim_end_matches(".yaml")
                        .to_owned(),
                    path: self
                        .variable_path_editor
                        .as_ref(ctx)
                        .buffer_text(ctx)
                        .trim()
                        .to_owned(),
                }),
                ..Default::default()
            },
        };
        if let Some(original) = original.filter(|original| *original != name) {
            environment
                .variables
                .retain(|existing| existing.name != original);
        }
        match environment
            .variables
            .iter_mut()
            .find(|existing| existing.name == name)
        {
            Some(existing) => *existing = variable,
            None => environment.variables.push(variable),
        }
        self.persist_environment(environment, ctx);
        if let Some(editor) = &mut self.environments {
            editor.form = None;
        }
        self.show_toast(format!("{name} salva"), ctx);
    }

    fn delete_variable(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(editor) = &self.environments else {
            return;
        };
        let Some(original) = editor.form.as_ref().and_then(|form| form.original.clone()) else {
            if let Some(editor) = &mut self.environments {
                editor.form = None;
            }
            ctx.notify();
            return;
        };
        let environment_id = editor.environment.clone();
        let Some(mut environment) = self
            .collection
            .as_ref()
            .and_then(|collection| collection.environment(&environment_id).cloned())
        else {
            return;
        };
        if environment
            .variable(&original)
            .is_some_and(|variable| variable.secret)
        {
            let key = secret_key(&self.project_key(), &environment_id, &original);
            if let Err(error) = ctx.secure_storage().remove_value(&key) {
                log::warn!("Falha ao remover segredo da API: {error}");
            }
        }
        environment
            .variables
            .retain(|variable| variable.name != original);
        self.persist_environment(environment, ctx);
        if let Some(editor) = &mut self.environments {
            editor.form = None;
        }
        self.show_toast(format!("{original} excluída"), ctx);
    }

    fn handle(&mut self, action: &ApiClientAction, ctx: &mut ViewContext<Self>) {
        match action {
            ApiClientAction::Send => self.send(ctx),
            ApiClientAction::Cancel => {
                self.abort_send();
                ctx.notify();
            }
            ApiClientAction::Save => self.save(ctx),
            ApiClientAction::Reload => self.reload(None, ctx),
            ApiClientAction::FocusSearch => ctx.focus(&self.search),
            ApiClientAction::SelectRequest(reference) => {
                self.select_request(reference.clone(), ctx)
            }
            ApiClientAction::NewRequest(folder) => {
                self.start_draft(folder.clone(), ctx);
                ctx.notify();
            }
            ApiClientAction::ToggleFolder(path) => {
                if !self.collapsed.remove(path) {
                    self.collapsed.insert(path.clone());
                }
                ctx.notify();
            }
            ApiClientAction::OpenHistory(index) => self.open_history(*index, ctx),
            ApiClientAction::ToggleMenu(menu) => {
                self.open_menu = if self.open_menu == Some(*menu) {
                    None
                } else {
                    Some(*menu)
                };
                if self.open_menu == Some(MenuKind::Chat) {
                    let count = agent::agent_targets(ctx.window_id(), ctx).len();
                    if self.chat_target >= count {
                        self.chat_target = 0;
                    }
                }
                ctx.notify();
            }
            ApiClientAction::CloseMenus => {
                self.open_menu = None;
                ctx.notify();
            }
            ApiClientAction::SetMethod(method) => {
                self.draft.method = *method;
                if method.sends_body() && self.draft.body.kind == BodyKind::None {
                    self.draft.body.kind = BodyKind::Json;
                    self.request_tab = RequestTab::Body;
                }
                ctx.notify();
            }
            ApiClientAction::SelectRequestTab(tab) => {
                self.request_tab = *tab;
                ctx.notify();
            }
            ApiClientAction::SelectResponseTab(tab) => {
                self.response_tab = *tab;
                self.refresh_response_view(ctx);
                ctx.notify();
            }
            ApiClientAction::ToggleRawBody => {
                self.raw_body = !self.raw_body;
                self.refresh_response_view(ctx);
                ctx.notify();
            }
            ApiClientAction::SetBodyKind(kind) => {
                self.draft.body.kind = *kind;
                let hint = match kind {
                    BodyKind::Json => "corpo.json",
                    BodyKind::None | BodyKind::Text | BodyKind::Form => "corpo.txt",
                };
                self.body_editor.update(ctx, |editor, ctx| {
                    editor.set_language_with_local_path(Path::new(hint), ctx)
                });
                ctx.notify();
            }
            ApiClientAction::SetAuthKind(kind) => {
                self.auth_kind = *kind;
                self.update_auth_placeholders(ctx);
                ctx.notify();
            }
            ApiClientAction::FormatBody => {
                let text = code_text(&self.body_editor, ctx);
                match format::pretty_json(&text) {
                    Some(pretty) => set_code(&self.body_editor, &pretty, ctx),
                    None => self.show_toast("O corpo não é um JSON válido.", ctx),
                }
            }
            ApiClientAction::SelectEnvironment(id) => self.select_environment(id.clone(), ctx),
            ApiClientAction::SelectChatTarget(index) => {
                self.chat_target = *index;
                ctx.notify();
            }
            ApiClientAction::SelectChatContent(content) => {
                self.chat_content = *content;
                ctx.notify();
            }
            ApiClientAction::DeliverToChat => self.deliver_to_chat(ctx),
            ApiClientAction::CopyResponse => self.copy_response(ctx),
            ApiClientAction::CopyCurl => self.copy_curl(ctx),
            ApiClientAction::DuplicateRequest => self.duplicate(ctx),
            ApiClientAction::RequestDelete => {
                self.pending_delete = true;
                ctx.notify();
            }
            ApiClientAction::ConfirmDelete => self.delete_selected(ctx),
            ApiClientAction::CancelDelete => {
                self.pending_delete = false;
                ctx.notify();
            }
            ApiClientAction::ImportPostman => self.import_postman(ctx),
            ApiClientAction::ImportPostmanFile(path) => self.import_postman_file(path.clone(), ctx),
            ApiClientAction::ExportPostman => self.export_postman(ctx),
            ApiClientAction::OpenEnvironments => self.open_environments(ctx),
            ApiClientAction::CloseEnvironments => {
                self.environments = None;
                ctx.notify();
            }
            ApiClientAction::EditEnvironment(id) => self.edit_environment(id.clone(), ctx),
            ApiClientAction::NewEnvironment => self.new_environment(ctx),
            ApiClientAction::DeleteEnvironment => self.delete_environment(ctx),
            ApiClientAction::SaveEnvironmentName => self.save_environment_name(ctx),
            ApiClientAction::EditVariable(name) => self.edit_variable(Some(name.clone()), ctx),
            ApiClientAction::NewVariable => self.edit_variable(None, ctx),
            ApiClientAction::SetVariableKind(kind) => {
                if let Some(form) = self
                    .environments
                    .as_mut()
                    .and_then(|editor| editor.form.as_mut())
                {
                    form.kind = *kind;
                }
                ctx.notify();
            }
            ApiClientAction::SaveVariable => self.save_variable(ctx),
            ApiClientAction::DeleteVariable => self.delete_variable(ctx),
            ApiClientAction::CancelVariable => {
                if let Some(editor) = &mut self.environments {
                    editor.form = None;
                }
                ctx.notify();
            }
        }
    }
}

pub(super) fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub(super) fn code_text(editor: &ViewHandle<CodeEditorView>, app: &AppContext) -> String {
    editor.as_ref(app).text(app).into_string()
}

fn set_line(editor: &ViewHandle<EditorView>, text: &str, ctx: &mut ViewContext<ApiClientView>) {
    editor.update(ctx, |editor, ctx| {
        editor.set_buffer_text_ignoring_undo(text, ctx)
    });
}

fn set_code(editor: &ViewHandle<CodeEditorView>, text: &str, ctx: &mut ViewContext<ApiClientView>) {
    editor.update(ctx, |editor, ctx| {
        editor.reset(InitialBufferState::plain_text(text), ctx)
    });
}

impl Entity for ApiClientView {
    type Event = PaneEvent;
}

impl Drop for ApiClientView {
    fn drop(&mut self) {
        if let Some(task) = self.sending.take() {
            task.abort();
        }
        if let Some(task) = self.toast_task.take() {
            task.abort();
        }
    }
}

impl View for ApiClientView {
    fn ui_name() -> &'static str {
        "ApiClientView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        set_rendering_view(self.view_id);
        let main: Box<dyn Element> = if self.environments.is_some() {
            self.render_environments(app)
        } else {
            Flex::column()
                .with_main_axis_size(MainAxisSize::Max)
                .with_child(Expanded::new(0.85, self.render_request(app)).finish())
                .with_child(Expanded::new(1., self.render_response(app)).finish())
                .finish()
        };
        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_child(self.render_sidebar(app))
            .with_child(Expanded::new(1., main).finish())
            .finish()
    }
}

impl TypedActionView for ApiClientView {
    type Action = ApiClientAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        self.handle(action, ctx);
    }
}

impl BackingView for ApiClientView {
    type PaneHeaderOverflowMenuAction = ApiClientAction;
    type CustomAction = ApiClientAction;
    type AssociatedData = ();

    fn handle_pane_header_overflow_menu_action(
        &mut self,
        action: &ApiClientAction,
        ctx: &mut ViewContext<Self>,
    ) {
        self.handle(action, ctx);
    }

    fn handle_custom_action(&mut self, action: &ApiClientAction, ctx: &mut ViewContext<Self>) {
        self.handle(action, ctx);
    }

    fn close(&mut self, ctx: &mut ViewContext<Self>) {
        ctx.emit(PaneEvent::Close);
    }

    fn focus_contents(&mut self, ctx: &mut ViewContext<Self>) {
        self.focus(ctx);
    }

    fn set_focus_handle(&mut self, _: PaneFocusHandle, _: &mut ViewContext<Self>) {}

    fn should_render_header(&self, _: &AppContext) -> bool {
        false
    }

    fn render_header_content(&self, _: &HeaderRenderContext<'_>, _: &AppContext) -> HeaderContent {
        HeaderContent::simple("Cliente de API")
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
