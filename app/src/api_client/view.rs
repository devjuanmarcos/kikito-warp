//! API client pane ("modo Postman"): collection tree, request builder and response viewer for the
//! project's `.kikito/api/` folder. Layout follows artboards A1–A4 of the Kikito canvas.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use pathfinder_geometry::vector::Vector2F;
use serde_json::Value;
use warp_editor::content::buffer::InitialBufferState;
use warp_editor::render::element::VerticalExpansionBehavior;
use warpui::r#async::{SpawnedFutureHandle, Timer};
use warpui::clipboard::ClipboardContent;
use warpui::elements::{
    Clipped, ClippedScrollStateHandle, CrossAxisAlignment, Element, Expanded, Flex, MainAxisSize,
    ParentElement,
};
use warpui::keymap::EditableBinding;
use warpui::platform::{FilePickerConfiguration, SaveFilePickerConfiguration};
use warpui::{
    AppContext, Entity, EntityId, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle, WindowId,
};
use warpui_extras::secure_storage::{self, AppContextExt};

use super::assertions::{self, AssertionResult};
use super::cookies::{CookieKey, CookieStore};
use super::format::{self, ChatContent};
use super::http::{self, ApiResponse, PreparedRequest, format_key_values, parse_key_values};
use super::import::Addition;
use super::model::{
    ApiRequest, BASE_ENVIRONMENT_ID, BodyKind, ChainedSource, Collection, ENVIRONMENT_COLORS,
    Environment, HistoryEntry, HistorySource, HttpMethod, OAuth2ClientAuth, OAuth2Config,
    OAuth2Grant, RequestAuth, RequestBody, RequestRef, Variable, VariableKind,
};
use super::oauth::TokenStore;
use super::postman::ImportedSecret;
use super::session;
use super::storage::{self, CollectionInfo};
use super::variables::{ChainedValues, REDACTED, Scope, ValueSource, capture_chained};
use super::view_auth::{LoginAttempt, OAuth2Form, trimmed};
use super::view_graphql::{GraphqlPart, SchemaRead, SchemaReading};
use super::view_socket::Socket;
use super::view_style::{self, set_rendering_view};
use super::{agent, import, postman};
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
/// Longer messages stay for the time it takes to read them.
const TOAST_DURATION_PER_CHAR: Duration = Duration::from_millis(60);
/// Largest response body loaded into the viewer; the rest is only counted.
const RESPONSE_VIEW_LIMIT: usize = 2 * 1024 * 1024;
const DRAFT_KEY: &str = "\u{0}rascunho";
/// How often the pane looks for changes that agents, git or an editor made to the files.
const DISK_POLL_INTERVAL: Duration = Duration::from_secs(2);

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
    Cookies,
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
    OAuth2,
}

impl AuthKind {
    pub(crate) const ALL: [AuthKind; 4] = [
        AuthKind::None,
        AuthKind::Bearer,
        AuthKind::Basic,
        AuthKind::OAuth2,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            AuthKind::None => "Sem autenticação",
            AuthKind::Bearer => "Bearer Token",
            AuthKind::Basic => "Básica (usuário e senha)",
            AuthKind::OAuth2 => "OAuth 2.0",
        }
    }

    fn of(auth: &RequestAuth) -> Self {
        match auth {
            RequestAuth::None => AuthKind::None,
            RequestAuth::Bearer { .. } => AuthKind::Bearer,
            RequestAuth::Basic { .. } => AuthKind::Basic,
            RequestAuth::OAuth2(_) => AuthKind::OAuth2,
        }
    }
}

/// Below this width the tree and the request take turns instead of sharing the pane.
const NARROW_PANE: f32 = 620.;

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

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ApiClientAction {
    Send,
    Cancel,
    Save,
    Reload,
    /// Shows the collection in the folder with this name.
    SelectCollection(String),
    FocusSearch,
    ToggleTree,
    SelectRequest(RequestRef),
    /// Key of an unsaved request, see [`Edits`].
    OpenDraft(String),
    /// New unsaved request in the folder with this path.
    NewRequest(String),
    ToggleFolder(String),
    OpenHistory(usize),
    ToggleMenu(MenuKind),
    /// Opens the menu of the tree row with this id, at this offset from its top-left corner.
    OpenRowMenu {
        row: String,
        offset: Vector2F,
    },
    /// Opens a request with `open` and, if it is the one with this key, runs `then` on it.
    OpenThen {
        key: String,
        open: Box<ApiClientAction>,
        then: Box<ApiClientAction>,
    },
    CloseMenus,
    SetMethod(HttpMethod),
    SelectRequestTab(RequestTab),
    SelectResponseTab(ResponseTab),
    ToggleRawBody,
    SetBodyKind(BodyKind),
    SetAuthKind(AuthKind),
    SetOAuthGrant(OAuth2Grant),
    SetOAuthClientAuth(OAuth2ClientAuth),
    /// Opens the login page of the open request in the browser.
    LogIn,
    CancelLogIn,
    RenewLogin,
    LogOut,
    /// Of the environment in use.
    ClearCookies,
    RemoveCookie(CookieKey),
    FormatBody,
    SelectGraphqlPart(GraphqlPart),
    ReadSchema,
    Connect,
    Disconnect,
    SendMessage,
    ClearMessages,
    SelectMessage(u64),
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
    ImportCollection,
    ImportCollectionFile(String),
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
    pub(super) is_json: bool,
    /// Values that must not be shown, see [`session::Sent`].
    pub(super) hidden: Vec<String>,
}

impl Exchange {
    fn hide_session(&self, scope: &mut Scope) {
        self.hidden.iter().for_each(|value| scope.hide(value));
    }
}

/// What a request was when it was sent; the open one may change before the response.
struct Sent {
    /// Key in [`ApiClientView::exchanges`].
    key: String,
    reference: Option<RequestRef>,
    request: ApiRequest,
    environment_id: String,
    environment: String,
}

/// Edits of a request that is not open now, kept until the user comes back to it.
pub(super) struct Edits {
    /// Same as [`ApiClientView::exchange_key`] while the request was open.
    pub(super) key: String,
    /// `None` for a request that was never saved.
    reference: Option<RequestRef>,
    pub(super) request: ApiRequest,
    /// The file's version the edits started from.
    saved: Option<ApiRequest>,
    folder: String,
    folder_name: String,
}

impl Edits {
    pub(super) fn is_draft(&self) -> bool {
        self.reference.is_none()
    }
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

#[derive(Clone)]
enum Field {
    Line(ViewHandle<EditorView>),
    Code(ViewHandle<CodeEditorView>),
}

pub(crate) struct ApiClientView {
    pub(super) view_id: EntityId,
    pub(super) window_id: WindowId,
    pub(super) project_path: PathBuf,
    pub(super) project_name: String,
    configuration: ModelHandle<PaneConfiguration>,
    attached: Option<PaneViewLocator>,

    pub(super) collection: Option<Collection>,
    /// Every collection of the project.
    pub(super) collections: Vec<CollectionInfo>,
    /// Folder of the collection to show; the first one when it is not there.
    wanted_collection: Option<String>,
    /// [`storage::fingerprint`] of what was last read.
    disk_version: Option<u64>,
    disk_poll: Option<SpawnedFutureHandle>,
    pub(super) load_error: Option<String>,
    pub(super) history: Vec<HistoryEntry>,
    pub(super) chained: ChainedValues,
    /// Secrets stored by agents, used when the secure storage has no value.
    local_secrets: ChainedValues,
    pub(super) tokens: TokenStore,
    pub(super) cookies: CookieStore,
    pub(super) active_environment: String,
    pub(super) collapsed: HashSet<String>,
    /// Where the tree and the request do not fit side by side, whether the tree is the one shown.
    pub(super) shows_tree: bool,
    pub(super) tree_scroll: ClippedScrollStateHandle,
    pub(super) tests_scroll: ClippedScrollStateHandle,
    pub(super) variables_scroll: ClippedScrollStateHandle,
    pub(super) auth_scroll: ClippedScrollStateHandle,
    pub(super) cookies_scroll: ClippedScrollStateHandle,

    /// `None` while editing an unsaved request.
    pub(super) selected: Option<RequestRef>,
    /// Folder an unsaved request goes to.
    pub(super) draft_folder: String,
    /// Fields of the open request that do not live in an editor (method, kinds, metadata).
    pub(super) draft: ApiRequest,
    pub(super) saved: Option<ApiRequest>,
    /// Key of the open request while it is not saved.
    draft_key: String,
    last_draft: u64,
    /// What an unsaved request looked like before the user changed it.
    pristine: ApiRequest,
    pub(super) edits: Vec<Edits>,
    pub(super) auth_kind: AuthKind,
    pub(super) oauth: OAuth2Form,
    /// Which token of [`Self::tokens`] the open request uses, or what is missing to know.
    pub(super) login_key: Result<String, String>,
    pub(super) login: Option<LoginAttempt>,
    pub(super) last_login: u64,

    pub(super) search: ViewHandle<EditorView>,
    pub(super) name_editor: ViewHandle<EditorView>,
    pub(super) folder_editor: ViewHandle<EditorView>,
    pub(super) url_editor: ViewHandle<EditorView>,
    pub(super) auth_primary: ViewHandle<EditorView>,
    pub(super) auth_secondary: ViewHandle<EditorView>,
    pub(super) params_editor: ViewHandle<CodeEditorView>,
    pub(super) headers_editor: ViewHandle<CodeEditorView>,
    pub(super) body_editor: ViewHandle<CodeEditorView>,
    pub(super) graphql_variables_editor: ViewHandle<CodeEditorView>,
    pub(super) schema_editor: ViewHandle<CodeEditorView>,
    pub(super) tests_editor: ViewHandle<CodeEditorView>,
    pub(super) response_editor: ViewHandle<CodeEditorView>,

    pub(super) request_tab: RequestTab,
    pub(super) response_tab: ResponseTab,
    pub(super) raw_body: bool,
    pub(super) graphql_part: GraphqlPart,
    pub(super) schemas: HashMap<String, SchemaRead>,
    pub(super) schema_reading: Option<SchemaReading>,
    pub(super) open_menu: Option<MenuKind>,
    /// Id of the tree row whose menu is open, and the menu's offset from it.
    pub(super) row_menu: Option<(String, Vector2F)>,
    /// Gets the focus back when the open menu closes.
    field_before_menu: Option<Field>,
    pub(super) pending_delete: bool,

    sending: Option<SpawnedFutureHandle>,
    generation: u64,
    pub(super) exchanges: HashMap<String, Exchange>,
    /// Same keys as [`Self::exchanges`].
    pub(super) sockets: HashMap<String, Socket>,
    pub(super) last_socket: u64,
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
    local_secrets: &'a ChainedValues,
    active_environment: &'a str,
}

impl ValueSource for StoredValues<'_> {
    fn secret(&self, environment_id: &str, name: &str) -> Option<String> {
        self.app
            .secure_storage()
            .read_value(&secret_key(self.project_key, environment_id, name))
            .ok()
            .or_else(|| self.local_secrets.get(environment_id, name).cloned())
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
        let oauth = OAuth2Form::new(ctx);
        let environment_name_editor = Self::single_line(ctx, "Nome do conjunto", false, true);
        let variable_name_editor = Self::single_line(ctx, "nomeDaVariavel", true, false);
        let variable_value_editor = Self::single_line(ctx, "valor", true, false);
        let variable_request_editor = Self::single_line(ctx, "auth/login", true, false);
        let variable_path_editor = Self::single_line(ctx, "$.token", true, false);
        ctx.subscribe_to_view(&url_editor, |me, _, event, ctx| match event {
            EditorEvent::Enter if me.is_socket() => me.connect(ctx),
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
        for editor in oauth.editors() {
            ctx.subscribe_to_view(editor, |me, _, event, ctx| {
                if matches!(event, EditorEvent::Edited(_)) {
                    me.refresh_login(ctx);
                }
            });
        }
        let params_editor = Self::code_editor(ctx, "parametros.txt", true);
        let headers_editor = Self::code_editor(ctx, "headers.txt", true);
        let body_editor = Self::code_editor(ctx, "corpo.json", true);
        let graphql_variables_editor = Self::code_editor(ctx, "variaveis.json", true);
        let schema_editor = Self::code_editor(ctx, "esquema.graphql", false);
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
            collections: Vec::new(),
            wanted_collection: None,
            disk_version: None,
            disk_poll: None,
            load_error: None,
            history: Vec::new(),
            chained: ChainedValues::default(),
            local_secrets: ChainedValues::default(),
            tokens: TokenStore::default(),
            cookies: CookieStore::default(),
            active_environment: String::new(),
            collapsed: HashSet::new(),
            shows_tree: false,
            tree_scroll: ClippedScrollStateHandle::default(),
            tests_scroll: ClippedScrollStateHandle::default(),
            variables_scroll: ClippedScrollStateHandle::default(),
            auth_scroll: ClippedScrollStateHandle::default(),
            cookies_scroll: ClippedScrollStateHandle::default(),
            selected: None,
            draft_folder: String::new(),
            draft: ApiRequest::new("Nova requisição"),
            saved: None,
            draft_key: DRAFT_KEY.to_owned(),
            last_draft: 0,
            pristine: ApiRequest::new("Nova requisição"),
            edits: Vec::new(),
            auth_kind: AuthKind::None,
            oauth,
            login_key: Err(String::new()),
            login: None,
            last_login: 0,
            search,
            name_editor,
            folder_editor,
            url_editor,
            auth_primary,
            auth_secondary,
            params_editor,
            headers_editor,
            body_editor,
            graphql_variables_editor,
            schema_editor,
            tests_editor,
            response_editor,
            request_tab: RequestTab::Params,
            response_tab: ResponseTab::Body,
            raw_body: false,
            graphql_part: GraphqlPart::default(),
            schemas: HashMap::new(),
            schema_reading: None,
            open_menu: None,
            row_menu: None,
            field_before_menu: None,
            pending_delete: false,
            sending: None,
            generation: 0,
            exchanges: HashMap::new(),
            sockets: HashMap::new(),
            last_socket: 0,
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
        view.schedule_disk_check(ctx);
        view
    }

    /// Hides what is typed.
    pub(super) fn password_line(
        ctx: &mut ViewContext<Self>,
        placeholder: &str,
    ) -> ViewHandle<EditorView> {
        let options = SingleLineEditorOptions {
            text: TextOptions {
                font_size_override: Some(12.),
                ..Default::default()
            },
            is_password: true,
            ..Default::default()
        };
        Self::line(ctx, placeholder, options)
    }

    pub(super) fn single_line(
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
        let options = SingleLineEditorOptions {
            text,
            select_all_on_focus,
            ..Default::default()
        };
        Self::line(ctx, placeholder, options)
    }

    fn line(
        ctx: &mut ViewContext<Self>,
        placeholder: &str,
        options: SingleLineEditorOptions,
    ) -> ViewHandle<EditorView> {
        let placeholder = placeholder.to_owned();
        ctx.add_typed_action_view(move |ctx| {
            let mut editor = EditorView::single_line(options, ctx);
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

    fn focused_field(&self, app: &AppContext) -> Option<Field> {
        let line = [
            &self.search,
            &self.name_editor,
            &self.folder_editor,
            &self.url_editor,
            &self.auth_primary,
            &self.auth_secondary,
            &self.environment_name_editor,
            &self.variable_name_editor,
            &self.variable_value_editor,
            &self.variable_request_editor,
            &self.variable_path_editor,
        ]
        .into_iter()
        .chain(self.oauth.editors())
        .find(|editor| editor.is_focused(app));
        if let Some(editor) = line {
            return Some(Field::Line(editor.clone()));
        }
        [
            &self.params_editor,
            &self.headers_editor,
            &self.body_editor,
            &self.graphql_variables_editor,
            &self.schema_editor,
            &self.tests_editor,
            &self.response_editor,
        ]
        .into_iter()
        .find(|editor| editor.is_focused(app))
        .map(|editor| Field::Code(editor.clone()))
    }

    /// Takes the focus from the field in use: its own Escape binding runs before the menu's.
    fn focus_menu(&mut self, ctx: &mut ViewContext<Self>) {
        if let Some(field) = self.focused_field(ctx) {
            self.field_before_menu = Some(field);
        }
        ctx.focus_self();
    }

    fn close_menus(&mut self, ctx: &mut ViewContext<Self>) {
        self.open_menu = None;
        self.row_menu = None;
        match self.field_before_menu.take() {
            Some(Field::Line(editor)) => ctx.focus(&editor),
            Some(Field::Code(editor)) => ctx.focus(&editor),
            None => {}
        }
        ctx.notify();
    }

    pub(super) fn project_key(&self) -> String {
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
            local_secrets: &self.local_secrets,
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
            .unwrap_or_else(|| self.draft_key.clone())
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
            BodyKind::Json | BodyKind::Text | BodyKind::Form | BodyKind::Graphql => {
                code_text(&self.body_editor, app).trim_end().to_owned()
            }
        };
        request.body.variables = match request.body.kind {
            BodyKind::None | BodyKind::Json | BodyKind::Text | BodyKind::Form => String::new(),
            BodyKind::Graphql => code_text(&self.graphql_variables_editor, app)
                .trim_end()
                .to_owned(),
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
            AuthKind::OAuth2 => self.oauth_auth(app),
        };
        request.tests = code_text(&self.tests_editor, app).trim_end().to_owned();
        request
    }

    pub(super) fn is_dirty(&self, app: &AppContext) -> bool {
        match &self.saved {
            Some(saved) => as_edited(saved) != self.current_request(app),
            None => true,
        }
    }

    /// Call before opening another request.
    fn keep_edits(&mut self, app: &AppContext) {
        let key = self.exchange_key();
        let request = self.current_request(app);
        if as_edited(self.saved.as_ref().unwrap_or(&self.pristine)) == request {
            if self.selected.is_none() {
                self.exchanges.remove(&key);
                self.sockets.remove(&key);
            }
            return;
        }
        self.edits.push(Edits {
            key,
            reference: self.selected.clone(),
            request,
            saved: self.saved.clone(),
            folder: self.draft_folder.clone(),
            folder_name: self.folder_editor.as_ref(app).buffer_text(app),
        });
    }

    fn take_edits(&mut self, key: &str) -> Option<Edits> {
        let index = self.edits.iter().position(|edits| edits.key == key)?;
        Some(self.edits.remove(index))
    }

    fn folder_name_of(&self, path: &str) -> String {
        self.collection
            .as_ref()
            .and_then(|collection| collection.folders.iter().find(|f| f.path == path))
            .map(|folder| folder.name.clone())
            .unwrap_or_default()
    }

    /// Turns the open request into an unsaved one, as it is in the editors.
    fn detach(&mut self, folder: String, ctx: &mut ViewContext<Self>) {
        self.selected = None;
        self.saved = None;
        self.draft_key = self.next_draft_key();
        let folder_name = self.folder_name_of(&folder);
        set_line(&self.folder_editor, &folder_name, ctx);
        self.draft_folder = folder;
    }

    fn next_draft_key(&mut self) -> String {
        self.last_draft += 1;
        format!("{DRAFT_KEY}{}", self.last_draft)
    }

    /// Edits of files that are gone go on as unsaved requests.
    fn detach_missing_edits(&mut self) {
        for index in 0..self.edits.len() {
            let Some(reference) = self.edits[index].reference.clone() else {
                continue;
            };
            let exists = self
                .collection
                .as_ref()
                .is_some_and(|collection| collection.request(&reference).is_some());
            if exists {
                continue;
            }
            let key = self.next_draft_key();
            let folder_name = self.folder_name_of(&reference.folder);
            let edits = &mut self.edits[index];
            edits.key = key;
            edits.reference = None;
            edits.saved = None;
            edits.folder = reference.folder;
            edits.folder_name = folder_name;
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
        set_code(&self.graphql_variables_editor, &request.body.variables, ctx);
        self.graphql_part = GraphqlPart::default();
        set_code(&self.tests_editor, &request.tests, ctx);
        let oauth = match &request.auth {
            RequestAuth::OAuth2(config) => config.clone(),
            RequestAuth::None | RequestAuth::Bearer { .. } | RequestAuth::Basic { .. } => {
                OAuth2Config::default()
            }
        };
        self.oauth.load(&oauth, ctx);
        let (primary, secondary) = match &request.auth {
            RequestAuth::None | RequestAuth::OAuth2(_) => (String::new(), String::new()),
            RequestAuth::Bearer { token } => (token.clone(), String::new()),
            RequestAuth::Basic { username, password } => (username.clone(), password.clone()),
        };
        set_line(&self.auth_primary, &primary, ctx);
        set_line(&self.auth_secondary, &secondary, ctx);
        self.auth_kind = AuthKind::of(&request.auth);
        self.refresh_login(ctx);
        self.update_auth_placeholders(ctx);
        let body_hint = body_language(request.body.kind);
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
            AuthKind::None | AuthKind::Bearer | AuthKind::OAuth2 => ("{{token}}", ""),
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
        let wanted = self.wanted_collection.clone();
        let slug = wanted.clone();
        ctx.spawn(
            async move {
                // Taken before reading, so a change made meanwhile is noticed later.
                let version = storage::fingerprint(&project);
                let sessions = (
                    storage::load_tokens(&project),
                    storage::load_cookies(&project),
                );
                let values = (
                    storage::load_history(&project),
                    storage::load_chained_values(&project),
                    storage::load_local_secrets(&project),
                );
                let collections = storage::list_collections(&project).unwrap_or_default();
                let collection =
                    storage::load_collection_or_first(&project, &name, slug.as_deref());
                (version, values, sessions, collections, collection)
            },
            move |view, (version, values, sessions, collections, collection), ctx| {
                if view.wanted_collection != wanted {
                    return;
                }
                view.disk_version = Some(version);
                (view.history, view.chained, view.local_secrets) = values;
                (view.tokens, view.cookies) = sessions;
                view.collections = collections;
                match collection {
                    Ok(collection) => {
                        view.load_error = None;
                        view.wanted_collection = Some(collection.slug.clone());
                        view.apply_collection(collection, select, ctx);
                        view.refresh_login(ctx);
                    }
                    Err(error) => view.load_error = Some(format!("{error:#}")),
                }
                ctx.notify();
            },
        );
    }

    fn schedule_disk_check(&mut self, ctx: &mut ViewContext<Self>) {
        self.disk_poll = Some(ctx.spawn(Timer::after(DISK_POLL_INTERVAL), |view, _, ctx| {
            if view.has_login() && view.request_tab == RequestTab::Auth {
                // The time left of the token.
                ctx.notify();
            }
            if view.attached.is_some() {
                view.check_disk(ctx);
            } else {
                view.schedule_disk_check(ctx);
            }
        }));
    }

    /// Reloads if the files are not the ones last read.
    fn check_disk(&mut self, ctx: &mut ViewContext<Self>) {
        let project = self.project_path.clone();
        self.disk_poll = Some(ctx.spawn(
            async move { storage::fingerprint(&project) },
            |view, version, ctx| {
                if view.disk_version != Some(version) {
                    view.reload(None, ctx);
                }
                view.schedule_disk_check(ctx);
            },
        ));
    }

    fn select_collection(&mut self, slug: String, ctx: &mut ViewContext<Self>) {
        self.close_menus(ctx);
        if self
            .collection
            .as_ref()
            .is_some_and(|collection| collection.slug == slug)
        {
            return;
        }
        // Another collection may have a file with the same name, and the edits would go to it.
        if self.edits.iter().any(|edits| !edits.is_draft())
            || self.selected.is_some() && self.is_dirty(ctx)
        {
            self.show_toast(
                "Salve ou descarte as mudanças das requisições antes de trocar de coleção.",
                ctx,
            );
            return;
        }
        self.abort_send();
        self.keep_edits(ctx);
        for draft in &mut self.edits {
            draft.folder.clear();
        }
        self.pristine = self.current_request(ctx);
        self.detach(String::new(), ctx);
        self.exchanges.clear();
        self.sockets.clear();
        self.collapsed.clear();
        self.environments = None;
        self.collection = None;
        self.wanted_collection = Some(slug);
        self.reload(None, ctx);
        ctx.notify();
    }

    /// Drops the agents' copy of a secret the user replaced or deleted.
    fn forget_local_secret(
        &mut self,
        environment_id: &str,
        name: &str,
        ctx: &mut ViewContext<Self>,
    ) {
        if self.local_secrets.get(environment_id, name).is_none() {
            return;
        }
        self.local_secrets.remove(environment_id, name);
        let project = self.project_path.clone();
        let (environment_id, name) = (environment_id.to_owned(), name.to_owned());
        ctx.spawn(
            async move {
                storage::update_local_secrets(&project, |secrets| {
                    secrets.remove(&environment_id, &name);
                })
            },
            |_, result, _| {
                if let Err(error) = result {
                    log::warn!("Falha ao remover segredo local da API: {error:#}");
                }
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
                .default_environment()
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
        let dirty = self.is_dirty(ctx);
        let target = select.or_else(|| self.selected.clone());
        let stored = target
            .as_ref()
            .and_then(|reference| collection.request(reference).cloned());
        self.collection = Some(collection);
        self.detach_missing_edits();
        match stored {
            Some(stored) if self.selected.as_ref() == Some(&stored.reference) => {
                // Unsaved edits keep the version they started from, so saving them notices that
                // the file has another one.
                if !dirty && self.saved.as_ref() != Some(&stored.request) {
                    self.open_stored(stored.reference, stored.request, ctx);
                }
            }
            Some(stored) => {
                self.keep_edits(ctx);
                self.open_stored(stored.reference, stored.request, ctx);
            }
            None if was_loaded && self.selected.is_none() => {}
            None if was_loaded && dirty => {
                let folder = self
                    .selected
                    .as_ref()
                    .map(|reference| reference.folder.clone())
                    .unwrap_or_default();
                self.detach(folder, ctx);
                self.pristine = ApiRequest::default();
                self.show_toast(
                    "O arquivo da requisição não existe mais: suas mudanças viraram um rascunho.",
                    ctx,
                );
            }
            None => match first {
                Some(reference) => {
                    if let Some(stored) = self
                        .collection
                        .as_ref()
                        .and_then(|collection| collection.request(&reference).cloned())
                    {
                        self.keep_edits(ctx);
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
        let edits = self.take_edits(&reference.key());
        self.selected = Some(reference);
        let (saved, request) = match edits {
            Some(Edits {
                saved: Some(saved),
                request,
                ..
            }) => (saved, request),
            Some(Edits { saved: None, .. }) | None => (request.clone(), request),
        };
        self.saved = Some(saved);
        self.load_request(request, ctx);
    }

    fn start_draft(&mut self, folder: String, ctx: &mut ViewContext<Self>) {
        self.keep_edits(ctx);
        self.open_blank(folder, ctx);
    }

    fn open_blank(&mut self, folder: String, ctx: &mut ViewContext<Self>) {
        self.detach(folder, ctx);
        self.pristine = ApiRequest::new("Nova requisição");
        self.load_request(self.pristine.clone(), ctx);
        ctx.focus(&self.url_editor);
    }

    fn open_draft(&mut self, key: &str, ctx: &mut ViewContext<Self>) {
        let Some(edits) = self.take_edits(key) else {
            return;
        };
        self.keep_edits(ctx);
        self.selected = None;
        self.saved = None;
        self.draft_key = edits.key;
        self.draft_folder = edits.folder;
        set_line(&self.folder_editor, &edits.folder_name, ctx);
        self.pristine = ApiRequest::default();
        self.load_request(edits.request, ctx);
        ctx.notify();
    }

    fn select_request(&mut self, reference: RequestRef, ctx: &mut ViewContext<Self>) {
        let Some(stored) = self
            .collection
            .as_ref()
            .and_then(|collection| collection.request(&reference).cloned())
        else {
            return;
        };
        if self.selected.as_ref() == Some(&reference) {
            return;
        }
        self.keep_edits(ctx);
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
        if self.is_socket() {
            self.close_menus(ctx);
            return self.use_socket(ctx);
        }
        let Some(session) = self.session() else {
            return;
        };
        self.close_menus(ctx);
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
                        is_json: false,
                        hidden: Vec::new(),
                    },
                );
                self.refresh_response_view(ctx);
                ctx.notify();
                return;
            }
        };
        self.abort_send();
        let generation = self.generation;
        let auth = request.auth.clone();
        let tests = request.tests.clone();
        let sent = Sent {
            key,
            reference: self.selected.clone(),
            request,
            environment_id: self.active_environment.clone(),
            environment,
        };
        self.sending = Some(ctx.spawn(
            async move {
                let exchange = session
                    .send(&auth, &scope, prepared, http::REQUEST_TIMEOUT)
                    .await;
                let json = exchange.result.as_ref().ok().and_then(ApiResponse::json);
                let mut assertions = match &exchange.result {
                    Ok(response) => assertions::evaluate(&tests, response),
                    Err(_) => Vec::new(),
                };
                let mut hidden = Scope::default();
                exchange.hidden.iter().for_each(|value| hidden.hide(value));
                for detail in assertions
                    .iter_mut()
                    .filter_map(|result| result.detail.as_mut())
                {
                    *detail = hidden.redact(detail);
                }
                (exchange, json, assertions)
            },
            move |view, (exchange, json, assertions), ctx| {
                if view.generation != generation {
                    return;
                }
                view.sending = None;
                view.finish_exchange(sent, exchange, json, assertions, ctx);
            },
        ));
        ctx.notify();
    }

    fn finish_exchange(
        &mut self,
        sent: Sent,
        exchange: session::Sent,
        json: Option<Value>,
        assertions: Vec<AssertionResult>,
        ctx: &mut ViewContext<Self>,
    ) {
        let Sent {
            key,
            reference,
            request,
            environment_id,
            environment,
        } = sent;
        let session::Sent {
            prepared,
            result,
            hidden,
        } = exchange;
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
        if let (Some(json), Some(reference), Some(collection)) =
            (&json, &reference, &self.collection)
        {
            let layers: Vec<&Environment> = [
                collection.base_environment(),
                collection.environment(&environment_id),
            ]
            .into_iter()
            .flatten()
            .collect();
            let captured = capture_chained(&layers, &reference.key(), json);
            if !captured.is_empty() {
                let names: Vec<String> = captured.iter().map(|(name, _)| name.clone()).collect();
                for (name, value) in &captured {
                    self.chained.set(&environment_id, name, value.clone());
                }
                let project = self.project_path.clone();
                ctx.spawn(
                    async move { storage::save_captured(&project, &environment_id, captured) },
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
                is_json: json.is_some(),
                hidden,
            },
        );
        let project = self.project_path.clone();
        ctx.spawn(
            async move {
                let sessions = (
                    storage::load_tokens(&project),
                    storage::load_cookies(&project),
                );
                (storage::append_history(&project, entry), sessions)
            },
            |view, (result, sessions), ctx| {
                (view.tokens, view.cookies) = sessions;
                match result {
                    Ok(history) => view.history = history,
                    Err(error) => log::warn!("Falha ao gravar o histórico da API: {error:#}"),
                }
                ctx.notify();
            },
        );
        self.refresh_response_view(ctx);
        ctx.notify();
    }

    /// Writes the content of the selected response tab into the read-only response editor.
    pub(super) fn refresh_response_view(&mut self, ctx: &mut ViewContext<Self>) {
        if self.is_socket() {
            let (text, hint) = self.selected_message();
            self.response_editor.update(ctx, |editor, ctx| {
                editor.set_language_with_local_path(Path::new(hint), ctx);
                editor.reset(InitialBufferState::plain_text(&text), ctx);
            });
            return;
        }
        let mut scope = self.scope(ctx);
        let Some(exchange) = self.exchanges.get(&self.exchange_key()) else {
            set_code(&self.response_editor, "", ctx);
            return;
        };
        exchange.hide_session(&mut scope);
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
                    let mut session = Scope::default();
                    exchange.hide_session(&mut session);
                    let mut text = session.redact(&response.text());
                    if text.len() > RESPONSE_VIEW_LIMIT {
                        let mut end = RESPONSE_VIEW_LIMIT;
                        while !text.is_char_boundary(end) {
                            end -= 1;
                        }
                        text.truncate(end);
                        text.push_str("\n… (resposta cortada na visualização)");
                        if response.truncated {
                            text.push_str(&format!(
                                "\n… (o download parou em {})",
                                format::size(http::BODY_LIMIT)
                            ));
                        }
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
                    .map(|(name, value)| {
                        format!("{name}: {}", format::response_header(name, value, &scope))
                    })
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
                                    format!("{}={REDACTED}", cookie.name)
                                } else {
                                    format!("{}={REDACTED}  ({})", cookie.name, cookie.attributes)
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
        if !self.protect_client_secret(ctx) {
            return;
        }
        let Some(collection) = &self.collection else {
            return;
        };
        let info = CollectionInfo::from(collection);
        let request = self.current_request(ctx);
        let project = self.project_path.clone();
        let key = self.exchange_key();
        let existing = self.selected.clone();
        let known = self.saved.clone();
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
                    Some(reference) => {
                        let changed = storage::update_request(
                            &project,
                            &info,
                            &reference,
                            known.as_ref(),
                            &request,
                        )?;
                        return Ok::<_, anyhow::Error>((reference, changed));
                    }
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
                Ok::<_, anyhow::Error>((reference, None))
            },
            move |view, result, ctx| match result {
                Ok((_, Some(changed))) => {
                    if view.exchange_key() == key {
                        view.saved = Some(changed);
                    } else if let Some(edits) = view.edits.iter_mut().find(|edits| edits.key == key)
                    {
                        edits.saved = Some(changed);
                    }
                    view.show_toast(
                        "O arquivo mudou enquanto você editava. Salve de novo para trocar pela \
                         sua versão.",
                        ctx,
                    );
                }
                Ok((reference, None)) => {
                    if let Some(socket) = view.sockets.remove(&key) {
                        view.sockets.insert(reference.key(), socket);
                    }
                    if let Some(exchange) = view.exchanges.remove(&key) {
                        view.exchanges.insert(reference.key(), exchange);
                    }
                    // The user may have opened another request meanwhile.
                    if view.exchange_key() == key {
                        view.selected = Some(reference.clone());
                        view.saved = Some(saved_request);
                    } else if let Some(mut edits) = view.take_edits(&key)
                        && edits.request != saved_request
                    {
                        edits.key = reference.key();
                        edits.reference = Some(reference.clone());
                        edits.saved = Some(saved_request);
                        view.edits.push(edits);
                    }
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
            let key = self.exchange_key();
            self.exchanges.remove(&key);
            self.sockets.remove(&key);
            self.open_blank(self.draft_folder.clone(), ctx);
            return;
        };
        let project = self.project_path.clone();
        let name = self.current_request(ctx).name;
        let deleted = reference.clone();
        ctx.spawn(
            async move { storage::delete_request(&project, &info, &reference) },
            move |view, result, ctx| match result {
                Ok(()) => {
                    view.exchanges.remove(&deleted.key());
                    view.sockets.remove(&deleted.key());
                    view.take_edits(&deleted.key());
                    // The user may have opened another request meanwhile.
                    if view.selected.as_ref() == Some(&deleted) {
                        view.pristine = view.current_request(ctx);
                        view.detach(deleted.folder, ctx);
                    }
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
        self.pristine = request.clone();
        self.load_request(request, ctx);
        ctx.notify();
    }

    pub(super) fn show_toast(&mut self, message: impl Into<String>, ctx: &mut ViewContext<Self>) {
        let message = message.into();
        let duration = TOAST_DURATION.max(TOAST_DURATION_PER_CHAR * message.chars().count() as u32);
        self.toast = Some(message);
        if let Some(task) = self.toast_task.take() {
            task.abort();
        }
        self.toast_task = Some(ctx.spawn(
            async move {
                Timer::after(duration).await;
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
        let mut scope = self.scope(ctx);
        let environment = self.active_environment_name();
        let exchange = self.current_exchange();
        if let Some(exchange) = exchange {
            exchange.hide_session(&mut scope);
        }
        let prepared = exchange
            .and_then(|exchange| exchange.prepared.clone())
            .or_else(|| http::prepare(&request, &scope).ok());
        let Some(prepared) = prepared else {
            self.show_toast("Corrija a URL antes de enviar para o chat.", ctx);
            return;
        };
        let response = exchange.and_then(|exchange| exchange.result.as_ref().ok().cloned());
        let mut text = format::agent_message(
            self.chat_content,
            &request.name,
            &environment,
            &prepared,
            response.as_ref(),
            &scope,
        );
        if self.is_socket()
            && self.chat_content == ChatContent::RequestAndResponse
            && let Some(socket) = self.current_socket()
        {
            text.push_str(&format!("\nMensagens: {}", socket.transcript()));
        }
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
        let toast = if response.truncated {
            format!(
                "Copiado só o começo da resposta: ela passa de {}",
                format::size(http::BODY_LIMIT)
            )
        } else {
            "Resposta copiada".to_owned()
        };
        ctx.clipboard().write(ClipboardContent::plain_text(text));
        self.show_toast(toast, ctx);
    }

    fn copy_curl(&mut self, ctx: &mut ViewContext<Self>) {
        if self.is_socket() {
            return self.show_toast("Um WebSocket não vira um comando cURL.", ctx);
        }
        let request = self.current_request(ctx);
        let scope = self.scope(ctx);
        match http::prepare(&request, &scope) {
            Ok(mut prepared) => {
                let lacks_token = self.has_login() && prepared.header("authorization").is_none();
                if lacks_token {
                    let header = ("Authorization".to_owned(), "Bearer TOKEN".to_owned());
                    prepared.headers.push(header);
                }
                ctx.clipboard()
                    .write(ClipboardContent::plain_text(format::curl(
                        &prepared, &scope, false,
                    )));
                self.show_toast(
                    if lacks_token {
                        "cURL copiado: troque TOKEN pelo seu token"
                    } else {
                        "cURL copiado (com os valores reais)"
                    },
                    ctx,
                );
            }
            Err(message) => self.show_toast(message, ctx),
        }
    }

    fn import_collection(&mut self, ctx: &mut ViewContext<Self>) {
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
                        &ApiClientAction::ImportCollectionFile(path),
                    );
                }
            },
            FilePickerConfiguration::new(),
        );
    }

    fn import_collection_file(&mut self, path: String, ctx: &mut ViewContext<Self>) {
        if self.collection.is_none() {
            return;
        }
        let project = self.project_path.clone();
        let name = self.project_name.clone();
        let slug = self.wanted_collection.clone();
        ctx.spawn(
            async move {
                let text = std::fs::read_to_string(&path)?;
                let document = import::read(&text)?;
                let is_new = storage::list_collections(&project)?.is_empty();
                let known = storage::load_collection_or_first(&project, &name, slug.as_deref())?;
                let addition = document.add_to(&known, is_new);
                Ok::<_, anyhow::Error>((known, addition))
            },
            |view, result, ctx| match result {
                Ok((known, addition)) => view.save_import(known, addition, ctx),
                Err(error) => view.show_toast(format!("Importação falhou: {error:#}"), ctx),
            },
        );
    }

    /// Stores the secrets first, so the files never refer to a value that was lost.
    fn save_import(&mut self, known: Collection, addition: Addition, ctx: &mut ViewContext<Self>) {
        let Addition {
            collection: merged,
            secrets,
            summary,
        } = addition;
        for ImportedSecret {
            environment,
            name,
            value,
        } in secrets
        {
            let key = secret_key(&self.project_key(), &environment, &name);
            if let Err(error) = ctx.secure_storage().write_value(&key, &value) {
                self.show_toast(
                    format!("Importação falhou: não foi possível guardar {name} ({error})"),
                    ctx,
                );
                return;
            }
        }
        let project = self.project_path.clone();
        ctx.spawn(
            async move { storage::save_additions(&project, &known, &merged) },
            move |view, result, ctx| {
                match result {
                    Ok(()) => view.show_toast(summary, ctx),
                    Err(error) => view.show_toast(format!("Importação falhou: {error:#}"), ctx),
                }
                view.reload(None, ctx);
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
        self.refresh_login(ctx);
        self.refresh_response_view(ctx);
        ctx.notify();
    }

    /// Saves `environment` and, once the file no longer names `replaced_secret`, forgets its value.
    pub(super) fn persist_environment(
        &mut self,
        environment: Environment,
        replaced_secret: Option<String>,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(collection) = &mut self.collection else {
            return;
        };
        let known = collection.environment(&environment.id).cloned();
        set_environment(collection, environment.clone());
        let info = CollectionInfo::from(&*collection);
        self.refresh_login(ctx);
        let project = self.project_path.clone();
        ctx.spawn(
            async move {
                storage::update_environment(&project, &info, known.as_ref(), &environment)
            },
            move |view, result, ctx| match result {
                Ok(merged) => {
                    if let Some(name) = replaced_secret {
                        let key = secret_key(&view.project_key(), &merged.id, &name);
                        if let Err(error) = ctx.secure_storage().remove_value(&key) {
                            log::warn!("Falha ao remover segredo da API: {error}");
                        }
                        view.forget_local_secret(&merged.id, &name, ctx);
                    }
                    if let Some(collection) = &mut view.collection
                        && collection.environment(&merged.id).is_some()
                    {
                        set_environment(collection, merged);
                    }
                    ctx.notify();
                }
                Err(error) => view.show_toast(
                    format!("Não foi possível salvar as variáveis: {error:#}"),
                    ctx,
                ),
            },
        );
        ctx.notify();
    }

    fn open_environments(&mut self, ctx: &mut ViewContext<Self>) {
        self.close_menus(ctx);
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
        self.persist_environment(environment, None, ctx);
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
        self.persist_environment(environment, None, ctx);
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
        let mut value = self.variable_value_editor.as_ref(ctx).buffer_text(ctx);
        let replaced_secret = original.clone().filter(|original| {
            *original != name
                && environment
                    .variable(original)
                    .is_some_and(|variable| variable.secret)
        });
        if let Some(replaced) = &replaced_secret
            && kind == VariableKind::Secret
            && value.is_empty()
        {
            let key = secret_key(&self.project_key(), &environment_id, replaced);
            match ctx.secure_storage().read_value(&key) {
                Ok(stored) => value = stored,
                Err(secure_storage::Error::NotFound) => {
                    if let Some(local) = self.local_secrets.get(&environment_id, replaced) {
                        value = local.clone();
                    }
                }
                Err(error) => {
                    self.show_toast(
                        format!("Não foi possível ler o segredo guardado: {error}"),
                        ctx,
                    );
                    return;
                }
            }
        }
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
                    self.forget_local_secret(&environment_id, &name, ctx);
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
        self.persist_environment(environment, replaced_secret, ctx);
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
            self.forget_local_secret(&environment_id, &original, ctx);
        }
        environment
            .variables
            .retain(|variable| variable.name != original);
        self.persist_environment(environment, None, ctx);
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
            ApiClientAction::SelectCollection(slug) => self.select_collection(slug.clone(), ctx),
            ApiClientAction::FocusSearch => {
                self.shows_tree = true;
                ctx.focus(&self.search);
                ctx.notify();
            }
            ApiClientAction::ToggleTree => {
                self.shows_tree = !self.shows_tree;
                ctx.notify();
            }
            ApiClientAction::SelectRequest(reference) => {
                self.shows_tree = false;
                self.select_request(reference.clone(), ctx)
            }
            ApiClientAction::OpenDraft(key) => {
                self.shows_tree = false;
                self.open_draft(key, ctx)
            }
            ApiClientAction::NewRequest(folder) => {
                self.shows_tree = false;
                self.start_draft(folder.clone(), ctx);
                ctx.notify();
            }
            ApiClientAction::ToggleFolder(path) => {
                if !self.collapsed.remove(path) {
                    self.collapsed.insert(path.clone());
                }
                ctx.notify();
            }
            ApiClientAction::OpenHistory(index) => {
                self.shows_tree = false;
                self.open_history(*index, ctx)
            }
            ApiClientAction::ToggleMenu(menu) => {
                if self.open_menu == Some(*menu) {
                    self.close_menus(ctx);
                    return;
                }
                self.open_menu = Some(*menu);
                self.focus_menu(ctx);
                if *menu == MenuKind::Chat {
                    let count = agent::agent_targets(ctx.window_id(), ctx).len();
                    if self.chat_target >= count {
                        self.chat_target = 0;
                    }
                }
                ctx.notify();
            }
            ApiClientAction::OpenRowMenu { row, offset } => {
                self.open_menu = None;
                self.row_menu = Some((row.clone(), *offset));
                self.focus_menu(ctx);
                ctx.notify();
            }
            ApiClientAction::OpenThen { key, open, then } => {
                self.handle_action(open, ctx);
                // The request may be gone from the disk; `then` can delete whatever is open.
                if self.exchange_key() == *key {
                    self.handle_action(then, ctx);
                }
            }
            ApiClientAction::CloseMenus => self.close_menus(ctx),
            ApiClientAction::SetMethod(method) => {
                if self.is_socket() && *method != HttpMethod::Ws {
                    self.disconnect(ctx);
                }
                self.draft.method = *method;
                if self.is_socket() {
                    let is_message = match self.draft.body.kind {
                        BodyKind::Json | BodyKind::Text => true,
                        BodyKind::None | BodyKind::Form | BodyKind::Graphql => false,
                    };
                    if !is_message {
                        self.handle(&ApiClientAction::SetBodyKind(BodyKind::Json), ctx);
                    }
                    self.request_tab = RequestTab::Body;
                }
                self.refresh_response_view(ctx);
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
                if *kind == BodyKind::Graphql && !self.draft.method.sends_body() {
                    self.draft.method = HttpMethod::Post;
                }
                let hint = body_language(*kind);
                self.body_editor.update(ctx, |editor, ctx| {
                    editor.set_language_with_local_path(Path::new(hint), ctx)
                });
                ctx.notify();
            }
            ApiClientAction::SetAuthKind(kind) => {
                self.auth_kind = *kind;
                self.refresh_login(ctx);
                self.update_auth_placeholders(ctx);
                ctx.notify();
            }
            ApiClientAction::SetOAuthGrant(grant) => self.set_oauth_grant(*grant, ctx),
            ApiClientAction::SetOAuthClientAuth(client_auth) => {
                self.set_oauth_client_auth(*client_auth, ctx)
            }
            ApiClientAction::LogIn => self.log_in(ctx),
            ApiClientAction::CancelLogIn => self.cancel_login(ctx),
            ApiClientAction::RenewLogin => self.renew_login(ctx),
            ApiClientAction::LogOut => self.log_out(ctx),
            ApiClientAction::ClearCookies => self.clear_cookies(ctx),
            ApiClientAction::RemoveCookie(key) => self.remove_cookie(key.clone(), ctx),
            ApiClientAction::SelectGraphqlPart(part) => self.select_graphql_part(*part, ctx),
            ApiClientAction::ReadSchema => self.read_schema(ctx),
            ApiClientAction::Connect => self.connect(ctx),
            ApiClientAction::Disconnect => self.disconnect(ctx),
            ApiClientAction::SendMessage => self.send_message(ctx),
            ApiClientAction::ClearMessages => self.clear_messages(ctx),
            ApiClientAction::SelectMessage(id) => self.select_message(*id, ctx),
            ApiClientAction::FormatBody if self.draft.body.kind == BodyKind::Graphql => {
                self.format_graphql_variables(ctx)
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
            ApiClientAction::ImportCollection => self.import_collection(ctx),
            ApiClientAction::ImportCollectionFile(path) => {
                self.import_collection_file(path.clone(), ctx)
            }
            ApiClientAction::ExportPostman => self.export_postman(ctx),
            ApiClientAction::OpenEnvironments => {
                self.shows_tree = false;
                self.open_environments(ctx)
            }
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

/// File name that tells the editor how to color a body.
fn body_language(kind: BodyKind) -> &'static str {
    match kind {
        BodyKind::Json => "corpo.json",
        BodyKind::Graphql => "corpo.graphql",
        BodyKind::None | BodyKind::Text | BodyKind::Form => "corpo.txt",
    }
}

/// `request` as the editors give it back, so the spacing of a hand-written file is not an edit.
fn as_edited(request: &ApiRequest) -> ApiRequest {
    let name = request.name.trim();
    ApiRequest {
        name: if name.is_empty() { "Sem nome" } else { name }.to_owned(),
        url: request.url.trim().to_owned(),
        params: parse_key_values(&format_key_values(&request.params, "="), '='),
        headers: parse_key_values(&format_key_values(&request.headers, ": "), ':'),
        auth: match &request.auth {
            RequestAuth::None => RequestAuth::None,
            RequestAuth::Bearer { token } => RequestAuth::Bearer {
                token: token.trim().to_owned(),
            },
            RequestAuth::Basic { username, password } => RequestAuth::Basic {
                username: username.trim().to_owned(),
                password: password.clone(),
            },
            RequestAuth::OAuth2(config) => RequestAuth::OAuth2(trimmed(config)),
        },
        body: RequestBody {
            kind: request.body.kind,
            content: match request.body.kind {
                BodyKind::None => String::new(),
                BodyKind::Json | BodyKind::Text | BodyKind::Form | BodyKind::Graphql => {
                    request.body.content.trim_end().to_owned()
                }
            },
            variables: match request.body.kind {
                BodyKind::None | BodyKind::Json | BodyKind::Text | BodyKind::Form => String::new(),
                BodyKind::Graphql => request.body.variables.trim_end().to_owned(),
            },
        },
        tests: request.tests.trim_end().to_owned(),
        ..request.clone()
    }
}

fn set_environment(collection: &mut Collection, environment: Environment) {
    match collection
        .environments
        .iter_mut()
        .find(|existing| existing.id == environment.id)
    {
        Some(existing) => *existing = environment,
        None => {
            collection.environments.push(environment);
            storage::sort_environments(&mut collection.environments);
        }
    }
}

pub(super) fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub(super) fn code_text(editor: &ViewHandle<CodeEditorView>, app: &AppContext) -> String {
    editor.as_ref(app).text(app).into_string()
}

pub(super) fn set_line(
    editor: &ViewHandle<EditorView>,
    text: &str,
    ctx: &mut ViewContext<ApiClientView>,
) {
    editor.update(ctx, |editor, ctx| {
        editor.set_buffer_text_ignoring_undo(text, ctx)
    });
}

pub(super) fn set_code(
    editor: &ViewHandle<CodeEditorView>,
    text: &str,
    ctx: &mut ViewContext<ApiClientView>,
) {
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
        if let Some(task) = self.disk_poll.take() {
            task.abort();
        }
        if let Some(login) = &mut self.login {
            login.abort();
        }
        if let Some(reading) = &self.schema_reading {
            reading.abort();
        }
    }
}

impl View for ApiClientView {
    fn ui_name() -> &'static str {
        "ApiClientView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        set_rendering_view(self.view_id);
        let wide = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_child(self.render_sidebar(app))
            .with_child(Expanded::new(1., self.render_main(app)).finish())
            .finish();
        let below = if self.shows_tree {
            self.render_tree(app)
        } else {
            self.render_main(app)
        };
        let narrow = Flex::column()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(self.render_narrow_bar(app))
            .with_child(Expanded::new(1., below).finish())
            .finish();
        Clipped::new(view_style::by_width(NARROW_PANE, narrow, wide)).finish()
    }
}

impl ApiClientView {
    fn render_main(&self, app: &AppContext) -> Box<dyn Element> {
        if self.environments.is_some() {
            return self.render_environments(app);
        }
        Flex::column()
            .with_main_axis_size(MainAxisSize::Max)
            .with_child(Expanded::new(0.85, self.render_request(app)).finish())
            .with_child(Expanded::new(1., self.render_response(app)).finish())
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
