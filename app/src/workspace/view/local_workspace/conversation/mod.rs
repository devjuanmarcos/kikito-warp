//! The Claude session of a terminal, read as a chat. Claude keeps running in the terminal: this
//! view follows what it writes to disk and asks the terminal to type.

mod reader;
mod render;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use kikito_conversation::{
    Dialog, PermissionMode, SessionStatus, claude_folder, dialog, disable_limits, enable_limits,
    fork, permission_mode,
};
use parking_lot::FairMutex;
use warpui::r#async::{SpawnedFutureHandle, Timer};
use warpui::clipboard::ClipboardContent;
use warpui::elements::{ClippedScrollStateHandle, Element, MouseStateHandle};
use warpui::platform::FilePickerConfiguration;
use warpui::{AppContext, Entity, TypedActionView, View, ViewContext, ViewHandle};

use self::reader::{Content, Reader};
use crate::editor::Event as EditorEvent;
use crate::terminal::TerminalModel;
use crate::terminal::input::Input;
use crate::workspace::WorkspaceAction;

const POLL_INTERVAL: Duration = Duration::from_millis(700);
const PAGE: usize = 60;
/// Distance from the end that still counts as reading the last message.
const END_MARGIN: f32 = 48.;
/// Reads without a session before saying that it was not found.
const SEARCH_ATTEMPTS: usize = 10;
/// Rows read from the end of the terminal to find the dialog of Claude Code.
const SCREEN_ROWS: usize = 120;
const ENTER: &[u8] = b"\r";
const SHIFT_TAB: &[u8] = b"\x1b[Z";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Menu {
    Model,
    Effort,
    Mode,
    Limits,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ConversationAction {
    ShowChat,
    ShowTerminal,
    ToggleSteps(usize),
    ShowOlder,
    Copy(String),
    /// Starts another conversation after the answer with this record.
    ContinueFrom(String),
    OpenLink(String),
    ToggleMenu(Menu),
    CloseMenu,
    /// A command of Claude Code, such as `/model opus`.
    Send(String),
    Interrupt,
    /// Picks an option of the open dialog by its digit.
    Answer(u8),
    SetMode(PermissionMode),
    /// Sends what is in the message box.
    SendMessage,
    ChooseFiles,
    Attach(Vec<String>),
    Notify(String),
    SetLimits(bool),
}

pub(crate) enum ConversationEvent {
    ChatShown(bool),
    SendMessage,
    Submit(String),
    Interrupt,
    /// Keys for a dialog of Claude Code.
    Press(Vec<u8>),
    Attach(Vec<String>),
}

/// Reads before giving up on a change of mode.
const MODE_READS: usize = 12;

#[derive(Debug, Eq, PartialEq)]
enum ModeStep {
    Wait,
    Press,
    Reached,
    Failed,
}

/// A change to a mode that may be some presses of Shift+Tab away.
struct ModeChange {
    target: PermissionMode,
    start: PermissionMode,
    /// The mode that was on the screen at the last press.
    pressed_in: PermissionMode,
    reads: usize,
}

impl ModeChange {
    fn new(target: PermissionMode, start: PermissionMode) -> Self {
        Self {
            target,
            start,
            pressed_in: start,
            reads: 0,
        }
    }

    fn step(&mut self, current: Option<PermissionMode>) -> ModeStep {
        self.reads += 1;
        match current {
            Some(mode) if mode == self.target => ModeStep::Reached,
            Some(mode) if mode != self.pressed_in && mode != self.start => {
                self.pressed_in = mode;
                ModeStep::Press
            }
            // Back where it started: this session does not offer the mode.
            Some(mode) if mode != self.pressed_in => ModeStep::Failed,
            Some(_) | None if self.reads >= MODE_READS => ModeStep::Failed,
            Some(_) | None => ModeStep::Wait,
        }
    }
}

pub(crate) struct ConversationView {
    terminal: Arc<FairMutex<TerminalModel>>,
    shell: Option<u32>,
    chat: bool,
    content: Content,
    /// Out while a read runs in the background.
    reader: Option<Reader>,
    task: Option<SpawnedFutureHandle>,
    searches: usize,
    shown: usize,
    open_steps: HashSet<usize>,
    menu: Option<Menu>,
    notice: Option<String>,
    copying: bool,
    dialog: Option<Dialog>,
    input: ViewHandle<Input>,
    has_text: bool,
    /// The dialog just answered and its digit, until it leaves the screen.
    answered: Option<(Dialog, u8)>,
    permission_mode: Option<PermissionMode>,
    /// Modes that this session has been in, which it may not offer to everyone.
    seen_modes: Vec<PermissionMode>,
    mode_change: Option<ModeChange>,
    scroll: ClippedScrollStateHandle,
    at_end: bool,
    end: f32,
    mouse_states: RefCell<HashMap<(&'static str, String), MouseStateHandle>>,
}

impl ConversationView {
    pub(crate) fn new(
        terminal: Arc<FairMutex<TerminalModel>>,
        input: ViewHandle<Input>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        let editor = input.as_ref(ctx).editor().clone();
        ctx.subscribe_to_view(&editor, |me, _, event, ctx| {
            if matches!(
                event,
                EditorEvent::Edited(_)
                    | EditorEvent::BufferReplaced
                    | EditorEvent::BufferReinitialized
            ) {
                me.read_input(ctx);
            }
        });
        Self::empty(terminal, input)
    }

    fn empty(terminal: Arc<FairMutex<TerminalModel>>, input: ViewHandle<Input>) -> Self {
        Self {
            terminal,
            input,
            has_text: false,
            shell: None,
            chat: false,
            content: Content::default(),
            reader: None,
            task: None,
            searches: 0,
            shown: PAGE,
            open_steps: HashSet::new(),
            menu: None,
            notice: None,
            copying: false,
            dialog: None,
            answered: None,
            permission_mode: None,
            seen_modes: Vec::new(),
            mode_change: None,
            scroll: ClippedScrollStateHandle::default(),
            at_end: true,
            end: 0.,
            mouse_states: RefCell::new(HashMap::new()),
        }
    }

    /// Whether this terminal has a Claude session to show.
    pub(crate) fn is_available(&self) -> bool {
        self.shell.is_some()
    }

    pub(crate) fn shell(&self) -> Option<u32> {
        self.shell
    }

    pub(crate) fn is_chat(&self) -> bool {
        self.chat && self.is_available()
    }

    pub(crate) fn set_shell(&mut self, shell: Option<u32>, ctx: &mut ViewContext<Self>) {
        self.stop();
        *self = Self {
            shell,
            ..Self::empty(self.terminal.clone(), self.input.clone())
        };
        self.place_input(ctx);
        ctx.notify();
    }

    pub(crate) fn show_terminal(&mut self, ctx: &mut ViewContext<Self>) {
        self.stop();
        self.chat = false;
        self.menu = None;
        self.mode_change = None;
        self.place_input(ctx);
        ctx.notify();
    }

    /// The input of the terminal is drawn inside the message box while the chat shows.
    fn place_input(&mut self, ctx: &mut ViewContext<Self>) {
        let in_chat = self.is_chat();
        self.input
            .update(ctx, |input, ctx| input.set_in_chat(in_chat, ctx));
        self.read_input(ctx);
    }

    fn read_input(&mut self, ctx: &mut ViewContext<Self>) {
        let has_text = !self.input.as_ref(ctx).buffer_text(ctx).trim().is_empty();
        if self.has_text != has_text {
            self.has_text = has_text;
            ctx.notify();
        }
    }

    pub(crate) fn show_chat(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(shell) = self.shell.filter(|_| !self.chat) else {
            return;
        };
        self.chat = true;
        self.place_input(ctx);
        self.searches = 0;
        self.notice = None;
        self.reader = Some(Reader::new(shell));
        self.scroll_to_end();
        self.read(ctx);
        ctx.emit(ConversationEvent::ChatShown(true));
        ctx.notify();
    }

    fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.reader = None;
    }

    fn read(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(mut reader) = self.reader.take() else {
            return;
        };
        self.task = Some(ctx.spawn(
            async move {
                let content = reader.read();
                (reader, content)
            },
            |me, (reader, content), ctx| {
                me.reader = Some(reader);
                me.follow_scroll();
                match content {
                    Ok(content) => {
                        me.apply(content, ctx);
                        me.read_screen(ctx);
                    }
                    Err(error) => {
                        me.notice = Some(format!("Não consegui ler a conversa: {error:#}"));
                        ctx.notify();
                    }
                }
                me.task = Some(ctx.spawn(Timer::after(POLL_INTERVAL), |me, _, ctx| me.read(ctx)));
            },
        ));
    }

    fn apply(&mut self, content: Content, ctx: &mut ViewContext<Self>) {
        if content.session.is_none() && self.searches <= SEARCH_ATTEMPTS {
            self.searches += 1;
            ctx.notify();
        }
        if self.content == content {
            return;
        }
        let same = |content: &Content| content.session.as_ref().map(|session| session.id.clone());
        if same(&self.content) != same(&content) {
            self.open_steps.clear();
            self.shown = PAGE;
            self.at_end = true;
        }
        self.content = content;
        if self.at_end {
            self.scroll_to_end();
        }
        ctx.notify();
    }

    fn screen(&self) -> String {
        let terminal = self.terminal.lock();
        if terminal.is_alt_screen_active() {
            return terminal.alt_screen().output_to_string();
        }
        terminal
            .block_list()
            .active_block()
            .output_grid()
            .contents_to_string_force_full_grid_contents(false, Some(SCREEN_ROWS))
    }

    fn open_dialog(&self, screen: &str) -> Option<Dialog> {
        dialog(screen)
            .filter(|dialog| self.content.status() == SessionStatus::Waiting || dialog.names_keys)
    }

    fn read_screen(&mut self, ctx: &mut ViewContext<Self>) {
        let screen = self.screen();
        let mut dialog = self.open_dialog(&screen);
        if let Some((answered, number)) = self.answered.take()
            && let Some(open) = dialog.take_if(|open| open.asks_the_same(&answered))
            && open.highlighted == number
            // A repeated request opens on its first option and must not be taken for this one.
            && number > 1
        {
            // Some versions only highlight the option on its digit and wait for Enter.
            ctx.emit(ConversationEvent::Press(ENTER.to_vec()));
        }
        let mode = permission_mode(&screen);
        // The footer disappears behind a dialog, where the last mode still holds.
        let mode = if dialog.is_some() {
            self.permission_mode
        } else {
            mode
        };
        if self.dialog != dialog || self.permission_mode != mode {
            // The dialog takes room from the messages and would cover the last one.
            if self.at_end {
                self.scroll_to_end();
            }
            self.dialog = dialog;
            self.permission_mode = mode;
            if let Some(mode) = mode.filter(|mode| !self.seen_modes.contains(mode)) {
                self.seen_modes.push(mode);
            }
            ctx.notify();
        }
        self.follow_mode_change(ctx);
    }

    fn answer(&mut self, number: u8, ctx: &mut ViewContext<Self>) {
        let Some(shown) = self.dialog.take() else {
            return;
        };
        // The person approved what the chat shows, so another request must not get the answer.
        let open = self.open_dialog(&self.screen());
        let Some(open) = open.filter(|open| open.asks_the_same(&shown)) else {
            self.notice = Some("O pedido mudou. Veja o novo antes de responder.".to_owned());
            return;
        };
        let Some(choice) = shown.choices.iter().find(|choice| choice.number == number) else {
            return;
        };
        self.notice = None;
        let highlighted = open.highlighted == number;
        if !highlighted {
            ctx.emit(ConversationEvent::Press(number.to_string().into_bytes()));
        } else if !choice.needs_text {
            ctx.emit(ConversationEvent::Press(ENTER.to_vec()));
        }
        if choice.needs_text {
            self.show_terminal(ctx);
            ctx.emit(ConversationEvent::ChatShown(false));
        } else {
            self.answered = Some((shown, number));
        }
    }

    /// A message typed over a dialog would answer it, so it stays in the input until then.
    pub(crate) fn holds_message(&mut self, ctx: &mut ViewContext<Self>) -> bool {
        // The modes on the way may allow more than the one that was asked for.
        if self.mode_change.is_some() {
            self.notice = Some("Trocando o modo. Envie em seguida.".to_owned());
            ctx.notify();
            return true;
        }
        let holds = self.content.status() == SessionStatus::Waiting
            || self.open_dialog(&self.screen()).is_some();
        if holds {
            self.notice = Some("Responda o pedido do Claude antes de enviar.".to_owned());
            ctx.notify();
        }
        holds
    }

    /// Claude Code only goes to the next mode, by Shift+Tab, which in a dialog approves the request.
    fn set_mode(&mut self, target: PermissionMode, ctx: &mut ViewContext<Self>) {
        if self.mode_change.is_some() {
            return;
        }
        let screen = self.screen();
        let current = permission_mode(&screen).filter(|_| dialog(&screen).is_none());
        let status = self.content.status();
        let (Some(current), SessionStatus::Idle) = (current, status) else {
            self.notice = Some(
                if status == SessionStatus::Working {
                    "Espere o Claude terminar para mudar isso."
                } else {
                    "Não dá para trocar o modo agora. Responda o pedido ou use o Terminal."
                }
                .to_owned(),
            );
            return;
        };
        self.notice = None;
        if current != target {
            self.mode_change = Some(ModeChange::new(target, current));
            ctx.emit(ConversationEvent::Press(SHIFT_TAB.to_vec()));
        }
    }

    fn follow_mode_change(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(change) = &mut self.mode_change else {
            return;
        };
        let step = if self.dialog.is_some() {
            ModeStep::Failed
        } else {
            change.step(self.permission_mode)
        };
        match step {
            ModeStep::Wait => {}
            ModeStep::Press => ctx.emit(ConversationEvent::Press(SHIFT_TAB.to_vec())),
            ModeStep::Reached => {
                self.mode_change = None;
                self.notice = None;
                ctx.notify();
            }
            ModeStep::Failed => {
                self.mode_change = None;
                self.notice = Some(
                    "Este Claude não aceitou o modo escolhido. Confira o modo atual antes de \
                     enviar."
                        .to_owned(),
                );
                ctx.notify();
            }
        }
    }

    fn choose_files(&mut self, ctx: &mut ViewContext<Self>) {
        let window = ctx.window_id();
        let view = ctx.view_id();
        ctx.open_file_picker(
            move |result, ctx| {
                let action = match result {
                    Ok(paths) => ConversationAction::Attach(paths),
                    Err(error) => ConversationAction::Notify(format!(
                        "Não consegui abrir a escolha de arquivos: {error}"
                    )),
                };
                ctx.dispatch_typed_action_for_view(window, view, &action);
            },
            FilePickerConfiguration::new().allow_multi_select(),
        );
    }

    /// Notices whether the person scrolled away from the last message.
    fn follow_scroll(&mut self) {
        let position = self.scroll.scroll_start().as_f32();
        // Before the next layout the position is still the requested one, not the real one.
        if position.is_infinite() {
            return;
        }
        self.at_end = shows_end(position, self.end, self.scroll.max_scroll().as_f32());
        if self.at_end {
            self.end = position;
        }
    }

    pub(crate) fn scroll_to_end(&mut self) {
        self.at_end = true;
        self.end = f32::INFINITY;
        self.scroll.scroll_to_end();
    }

    fn can_send(&self) -> bool {
        self.content.session.is_some()
            && self.content.status() == SessionStatus::Idle
            && self.mode_change.is_none()
            && self.open_dialog(&self.screen()).is_none()
    }

    fn mouse(&self, kind: &'static str, key: impl Into<String>) -> MouseStateHandle {
        self.mouse_states
            .borrow_mut()
            .entry((kind, key.into()))
            .or_default()
            .clone()
    }

    fn continue_from(&mut self, answer: String, ctx: &mut ViewContext<Self>) {
        let Some(session) = &self.content.session else {
            return;
        };
        if self.copying {
            return;
        }
        self.copying = true;
        self.notice = Some("Copiando a conversa…".to_owned());
        let claude = session.claude.clone();
        let session = session.id.clone();
        let source = claude.clone();
        ctx.spawn(
            async move { fork(&source, &session, &answer) },
            move |me, result, ctx| {
                me.copying = false;
                me.notice = Some(match result {
                    Ok(copy) => {
                        ctx.dispatch_typed_action_deferred(
                            WorkspaceAction::ReopenClaudeConversation {
                                claude,
                                session: copy.session,
                                folder: copy.folder,
                            },
                        );
                        "A conversa nova abriu em outra aba. Esta continua igual, e os arquivos do \
                         projeto ficam como estão agora."
                            .to_owned()
                    }
                    Err(error) => format!("Não consegui copiar a conversa: {error:#}."),
                });
                ctx.notify();
            },
        );
    }

    fn set_limits(&mut self, on: bool, ctx: &mut ViewContext<Self>) {
        let claude = self
            .content
            .session
            .as_ref()
            .map(|session| session.claude.clone())
            .or_else(claude_folder);
        ctx.spawn(
            async move { change_limits(claude, on) },
            move |me, result, ctx| {
                me.notice = match result {
                    Ok(()) if on => {
                        Some("Pronto. Os limites aparecem depois da próxima resposta.".to_owned())
                    }
                    Ok(()) => None,
                    Err(error) => Some(format!("Não mudei nada: {error:#}.")),
                };
                ctx.notify();
            },
        );
    }
}

/// Content that grew since `end` was the last position does not count as scrolling away.
fn shows_end(position: f32, end: f32, max_scroll: f32) -> bool {
    position >= end.min(max_scroll) - END_MARGIN
}

fn change_limits(claude: Option<PathBuf>, on: bool) -> Result<()> {
    let claude = claude.context("pasta do Claude Code não encontrada")?;
    if on {
        enable_limits(&claude, &companion()?)
    } else {
        disable_limits(&claude)
    }
}

/// `kikito-browser`, installed in `bin` (in the resources of the macOS app) and built beside the app
/// during development.
fn companion() -> Result<PathBuf> {
    let app = std::env::current_exe()?;
    let folder = app.parent().context("pasta do Kikito não encontrada")?;
    let name = format!("kikito-browser{}", std::env::consts::EXE_SUFFIX);
    let resources = cfg!(target_os = "macos").then(|| folder.join("../Resources/bin").join(&name));
    [folder.join("bin").join(&name), folder.join(&name)]
        .into_iter()
        .chain(resources)
        .find(|path| path.is_file())
        .context("kikito-browser não encontrado")
}

impl Entity for ConversationView {
    type Event = ConversationEvent;
}

impl View for ConversationView {
    fn ui_name() -> &'static str {
        "ConversationView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        render::render(self, app)
    }
}

impl TypedActionView for ConversationView {
    type Action = ConversationAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            ConversationAction::ShowChat => self.show_chat(ctx),
            ConversationAction::ShowTerminal => {
                if self.chat {
                    self.show_terminal(ctx);
                    ctx.emit(ConversationEvent::ChatShown(false));
                }
            }
            ConversationAction::ToggleSteps(position) => {
                if !self.open_steps.remove(position) {
                    self.open_steps.insert(*position);
                }
            }
            ConversationAction::ShowOlder => {
                self.shown += PAGE;
                self.at_end = false;
            }
            ConversationAction::Copy(text) => ctx
                .clipboard()
                .write(ClipboardContent::plain_text(text.clone())),
            ConversationAction::ContinueFrom(answer) => self.continue_from(answer.clone(), ctx),
            ConversationAction::OpenLink(url) => ctx.open_url(url),
            ConversationAction::ToggleMenu(menu) => {
                self.menu = Some(*menu).filter(|menu| self.menu != Some(*menu));
            }
            ConversationAction::CloseMenu => self.menu = None,
            ConversationAction::Send(command) => {
                self.menu = None;
                if self.can_send() {
                    self.notice = None;
                    ctx.emit(ConversationEvent::Submit(command.clone()));
                } else {
                    self.notice = Some("Espere o Claude terminar para mudar isso.".to_owned());
                }
            }
            ConversationAction::Interrupt => ctx.emit(ConversationEvent::Interrupt),
            ConversationAction::Answer(number) => self.answer(*number, ctx),
            ConversationAction::SetMode(mode) => {
                self.menu = None;
                self.set_mode(*mode, ctx);
            }
            ConversationAction::SendMessage => ctx.emit(ConversationEvent::SendMessage),
            ConversationAction::ChooseFiles => self.choose_files(ctx),
            ConversationAction::Attach(paths) => {
                if !paths.is_empty() {
                    ctx.emit(ConversationEvent::Attach(paths.clone()));
                }
            }
            ConversationAction::Notify(notice) => self.notice = Some(notice.clone()),
            ConversationAction::SetLimits(on) => {
                self.menu = None;
                self.set_limits(*on, ctx);
            }
        }
        ctx.notify();
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
