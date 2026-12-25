//! WebSocket half of the API client: the connection of a request and its messages.

use std::collections::VecDeque;

use futures::channel::mpsc::{self, UnboundedSender};
use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::r#async::SpawnedFutureHandle;
use warpui::elements::new_scrollable::{ScrollableAppearance, SingleAxisConfig};
use warpui::elements::{
    Border, ChildView, ClippedScrollStateHandle, Container, Element, Expanded, Fill as ElementFill,
    Hoverable, NewScrollable, ParentElement, ScrollbarWidth, Shrinkable,
};
use warpui::platform::Cursor;
use warpui::units::IntoPixels;
use warpui::{AppContext, SingletonEntity, ViewContext};

use super::model::{HistoryEntry, HistorySource, HttpMethod, RequestRef};
use super::variables::Scope;
use super::view::{ApiClientAction, ApiClientView, now};
use super::view_response::centered_message;
use super::view_style::{
    ButtonKind, ERROR_TEXT, PASS_TEXT, button, by_width, column, dispatch, fg_overlay,
    fixed_height, fixed_width, label, method_color, mono, mouse_state, overline, paragraph, radius,
    rgb, rgba, row, spacer, strong,
};
use super::ws::{self, Event, Payload};
use super::{format, http, storage};
use crate::appearance::Appearance;

/// Older messages leave the list.
const MAX_ENTRIES: usize = 500;
/// The list shows the start of a message; the whole of it goes to the viewer.
const PREVIEW_CHARS: usize = 300;
const NARROW_MESSAGES: f32 = 640.;
const ROW_HEIGHT: f32 = 26.;
/// Events waiting for the screen before the connection stops reading.
const EVENTS_AHEAD: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SocketState {
    Connecting,
    Open,
    Closed,
    Failed,
}

impl SocketState {
    fn is_active(self) -> bool {
        match self {
            SocketState::Connecting | SocketState::Open => true,
            SocketState::Closed | SocketState::Failed => false,
        }
    }

    fn label(self) -> &'static str {
        match self {
            SocketState::Connecting => "Conectando…",
            SocketState::Open => "Conectado",
            SocketState::Closed => "Desconectado",
            SocketState::Failed => "Falhou",
        }
    }

    /// Text and background of the pill.
    fn colors(self) -> (ColorU, ColorU) {
        match self {
            SocketState::Connecting => (rgb(0x7FD3EE), rgba(0x19AAD8, 46)),
            SocketState::Open => (rgb(PASS_TEXT), rgba(0x1CA05A, 46)),
            SocketState::Closed => (rgb(0xA9A9B3), rgba(0xA9A9B3, 36)),
            SocketState::Failed => (rgb(ERROR_TEXT), rgba(0xBC362A, 60)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EntryKind {
    Note,
    Sent,
    Received,
    Problem,
}

struct Entry {
    id: u64,
    kind: EntryKind,
    /// Without the values that must not be shown.
    text: String,
    size: usize,
    /// Unix seconds.
    at: i64,
}

/// Connection of a request and what went through it, kept per request like an exchange.
pub(super) struct Socket {
    id: u64,
    state: SocketState,
    /// Dropping it closes the connection.
    outgoing: Option<UnboundedSender<String>>,
    task: Option<SpawnedFutureHandle>,
    address: String,
    environment: String,
    entries: VecDeque<Entry>,
    last_entry: u64,
    selected: Option<u64>,
    received: usize,
    sent: usize,
    opened_at: Option<i64>,
    /// Hides what came from the session.
    session: Scope,
    /// Hides that and the secrets of the environment.
    secrets: Scope,
    scroll: ClippedScrollStateHandle,
}

impl Socket {
    fn add(&mut self, kind: EntryKind, text: &str, size: usize) {
        let text = match kind {
            EntryKind::Received => self.session.redact(text),
            EntryKind::Note | EntryKind::Sent | EntryKind::Problem => self.secrets.redact(text),
        };
        self.last_entry += 1;
        self.entries.push_back(Entry {
            id: self.last_entry,
            kind,
            text,
            size,
            at: now(),
        });
        if self.entries.len() > MAX_ENTRIES {
            self.entries.pop_front();
        }
    }

    fn selected_entry(&self) -> Option<&Entry> {
        let id = self.selected?;
        self.entries.iter().find(|entry| entry.id == id)
    }

    fn end(&mut self, state: SocketState) {
        self.state = state;
        self.outgoing = None;
        self.task = None;
    }

    pub(super) fn is_active(&self) -> bool {
        self.state.is_active()
    }

    fn apply(&mut self, event: Event) {
        match event {
            Event::Opened { hidden } => {
                for value in &hidden {
                    self.session.hide(value);
                    self.secrets.hide(value);
                }
                self.state = SocketState::Open;
                self.opened_at = Some(now());
                let note = format!("Conectado a {}", self.address);
                self.add(EntryKind::Note, &note, 0);
            }
            Event::Sent(Payload { text, size }) => {
                self.sent += 1;
                self.add(EntryKind::Sent, &text, size);
            }
            Event::Received(Payload { text, size }) => {
                self.received += 1;
                self.add(EntryKind::Received, &text, size);
            }
            Event::Closed(reason) => {
                self.end(SocketState::Closed);
                self.add(EntryKind::Note, &reason, 0);
            }
            Event::Failed(reason) => {
                self.end(SocketState::Failed);
                self.add(EntryKind::Problem, &reason, 0);
            }
        }
    }

    fn summary(&self) -> String {
        let count = |amount: usize, one: &str, many: &str| {
            format!("{amount} {}", if amount == 1 { one } else { many })
        };
        let mut parts = Vec::new();
        if let Some(at) = self.opened_at {
            parts.push(format::relative_time(now(), at));
        }
        parts.push(count(self.received, "recebida", "recebidas"));
        parts.push(count(self.sent, "enviada", "enviadas"));
        parts.join(" · ")
    }

    /// The conversation as text, for an agent.
    pub(super) fn transcript(&self) -> String {
        let mut out = format!("{} · {}\n", self.state.label(), self.summary());
        for entry in &self.entries {
            let mark = entry.kind.mark();
            let text = format::redact_message(&entry.text);
            out.push_str(&format!("{mark} {}\n", self.secrets.redact(&text)));
        }
        out
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

impl EntryKind {
    fn mark(self) -> &'static str {
        match self {
            EntryKind::Note => "·",
            EntryKind::Sent => "↑",
            EntryKind::Received => "↓",
            EntryKind::Problem => "!",
        }
    }
}

/// Most messages are smaller than the first unit of [`format::size`].
fn message_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else {
        format::size(bytes)
    }
}

fn clock(at: i64) -> String {
    chrono::DateTime::from_timestamp(at, 0)
        .map(|at| {
            at.with_timezone(&chrono::Local)
                .format("%H:%M:%S")
                .to_string()
        })
        .unwrap_or_default()
}

impl ApiClientView {
    pub(super) fn is_socket(&self) -> bool {
        self.draft.method == HttpMethod::Ws
    }

    pub(super) fn current_socket(&self) -> Option<&Socket> {
        self.sockets.get(&self.exchange_key())
    }

    pub(super) fn is_connected(&self) -> bool {
        self.current_socket().is_some_and(Socket::is_active)
    }

    /// Connects or, with a connection open, sends the message.
    pub(super) fn use_socket(&mut self, ctx: &mut ViewContext<Self>) {
        if self.is_connected() {
            self.send_message(ctx);
        } else {
            self.connect(ctx);
        }
    }

    pub(super) fn connect(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(session) = self.session() else {
            return;
        };
        if self.is_connected() {
            return;
        }
        let request = self.current_request(ctx);
        let scope = self.scope(ctx);
        let prepared = match http::prepare(&request, &scope) {
            Ok(prepared) => prepared,
            Err(message) => return self.show_toast(message, ctx),
        };
        let key = self.exchange_key();
        self.last_socket += 1;
        let id = self.last_socket;
        let (outgoing, messages) = mpsc::unbounded();
        let (events, happened) = mpsc::channel(EVENTS_AHEAD);
        let address = prepared.url.clone();
        let conversation = ws::converse(
            session,
            request.auth.clone(),
            scope.clone(),
            prepared,
            messages,
            events,
        );
        let task = ctx.spawn(conversation, |_, _, _| {});
        let entry = HistoryEntry {
            method: request.method,
            url: request.url,
            status: None,
            error: None,
            elapsed_ms: 0,
            at: now(),
            environment: self.active_environment_name(),
            request: self.selected.as_ref().map(RequestRef::key),
            source: HistorySource::User,
        };
        // The messages of the last connection stay until the user clears them.
        let (entries, last_entry) = self
            .sockets
            .remove(&key)
            .map(|mut last| (std::mem::take(&mut last.entries), last.last_entry))
            .unwrap_or_default();
        self.sockets.insert(
            key,
            Socket {
                id,
                state: SocketState::Connecting,
                outgoing: Some(outgoing),
                task: Some(task),
                address,
                environment: self.active_environment_name(),
                entries,
                last_entry,
                selected: None,
                received: 0,
                sent: 0,
                opened_at: None,
                session: Scope::default(),
                secrets: scope,
                scroll: ClippedScrollStateHandle::default(),
            },
        );
        ctx.spawn_stream_local(
            happened,
            move |view, event, ctx| view.socket_event(id, entry.clone(), event, ctx),
            |_, _| {},
        );
        self.refresh_response_view(ctx);
        ctx.notify();
    }

    fn socket_event(
        &mut self,
        id: u64,
        mut entry: HistoryEntry,
        event: Event,
        ctx: &mut ViewContext<Self>,
    ) {
        // Saving the request changes its key while the connection goes on.
        let Some(socket) = self.sockets.values_mut().find(|socket| socket.id == id) else {
            return;
        };
        let started = match &event {
            Event::Opened { .. } => {
                entry.status = Some(101);
                true
            }
            Event::Failed(error) if socket.opened_at.is_none() => {
                entry.error = Some(socket.secrets.redact(error));
                true
            }
            Event::Failed(_) | Event::Sent(_) | Event::Received(_) | Event::Closed(_) => false,
        };
        socket.apply(event);
        // With a message open the user is reading, and the list stays where it is.
        if socket.selected.is_none() {
            socket.scroll.scroll_to(f32::MAX.into_pixels());
        }
        if started {
            let project = self.project_path.clone();
            ctx.spawn(
                async move { storage::append_history(&project, entry) },
                |view, result, ctx| {
                    match result {
                        Ok(history) => view.history = history,
                        Err(error) => log::warn!("Falha ao gravar o histórico da API: {error:#}"),
                    }
                    ctx.notify();
                },
            );
        }
        ctx.notify();
    }

    pub(super) fn disconnect(&mut self, ctx: &mut ViewContext<Self>) {
        let key = self.exchange_key();
        if let Some(socket) = self.sockets.get_mut(&key) {
            match socket.state {
                SocketState::Open => socket.outgoing = None,
                SocketState::Connecting => {
                    if let Some(task) = socket.task.take() {
                        task.abort();
                    }
                    socket.apply(Event::Closed("Conexão cancelada.".to_owned()));
                }
                SocketState::Closed | SocketState::Failed => {}
            }
            ctx.notify();
        }
    }

    pub(super) fn send_message(&mut self, ctx: &mut ViewContext<Self>) {
        let message = ws::message(&self.current_request(ctx), &self.scope(ctx));
        let message = match message {
            Ok(message) => message,
            Err(error) => return self.show_toast(error, ctx),
        };
        let is_sent = self
            .current_socket()
            .filter(|socket| socket.state == SocketState::Open)
            .and_then(|socket| socket.outgoing.as_ref())
            .is_some_and(|outgoing| outgoing.unbounded_send(message).is_ok());
        if !is_sent {
            self.show_toast("Conecte antes de enviar a mensagem.", ctx);
        }
    }

    pub(super) fn clear_messages(&mut self, ctx: &mut ViewContext<Self>) {
        let key = self.exchange_key();
        if let Some(socket) = self.sockets.get_mut(&key) {
            if socket.is_active() {
                socket.entries.clear();
                socket.selected = None;
                (socket.received, socket.sent) = (0, 0);
            } else {
                self.sockets.remove(&key);
            }
        }
        self.refresh_response_view(ctx);
        ctx.notify();
    }

    pub(super) fn select_message(&mut self, id: u64, ctx: &mut ViewContext<Self>) {
        let key = self.exchange_key();
        if let Some(socket) = self.sockets.get_mut(&key) {
            socket.selected = (socket.selected != Some(id)).then_some(id);
        }
        self.refresh_response_view(ctx);
        ctx.notify();
    }

    /// Text and language hint of the selected message.
    pub(super) fn selected_message(&self) -> (String, &'static str) {
        let text = self
            .current_socket()
            .and_then(Socket::selected_entry)
            .map(|entry| entry.text.clone())
            .unwrap_or_default();
        match format::pretty_json(&text) {
            Some(pretty) => (pretty, "mensagem.json"),
            None => (text, "mensagem.txt"),
        }
    }

    pub(super) fn render_messages(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let socket = self.current_socket();
        let mut content = column();
        content.add_child(by_width(
            NARROW_MESSAGES,
            self.messages_header(appearance, socket, true),
            self.messages_header(appearance, socket, false),
        ));
        match socket {
            Some(socket) if !socket.entries.is_empty() => {
                content
                    .add_child(Expanded::new(1., self.message_list(appearance, socket)).finish());
                if socket.selected_entry().is_some() {
                    let viewer = Container::new(ChildView::new(&self.response_editor).finish())
                        .with_padding_left(8.)
                        .with_padding_top(4.)
                        .with_border(Border::top(1.).with_border_fill(theme.outline()))
                        .finish();
                    content.add_child(Expanded::new(1., viewer).finish());
                }
            }
            Some(_) | None => {
                let message = centered_message(
                    appearance,
                    Icon::Play,
                    "Nenhuma mensagem ainda",
                    "Conecte com Ctrl+Enter e envie a primeira. As mensagens dos dois lados aparecem aqui.",
                );
                content.add_child(Expanded::new(1., message).finish());
            }
        }
        Container::new(content.finish())
            .with_background(theme.background())
            .finish()
    }

    fn messages_header(
        &self,
        appearance: &Appearance,
        socket: Option<&Socket>,
        narrow: bool,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let sub = theme.sub_text_color(theme.background());
        let mut bar = row().with_spacing(10.);
        bar.add_child(overline(appearance, "Mensagens"));
        if let Some(socket) = socket {
            let (text, background) = socket.state.colors();
            bar.add_child(
                Container::new(strong(appearance, socket.state.label(), 11., text))
                    .with_padding_left(8.)
                    .with_padding_right(8.)
                    .with_padding_top(2.)
                    .with_padding_bottom(2.)
                    .with_background(Fill::Solid(background))
                    .with_corner_radius(radius(10.))
                    .finish(),
            );
            if !narrow {
                bar.add_child(mono(appearance, socket.summary(), 11., sub));
                bar.add_child(
                    Shrinkable::new(
                        1.,
                        label(
                            appearance,
                            socket.environment.clone(),
                            11.,
                            theme.hint_text_color(theme.background()),
                        ),
                    )
                    .finish(),
                );
            }
        }
        match &self.toast {
            Some(toast) if !narrow => bar.add_child(
                Expanded::new(
                    1.,
                    label(
                        appearance,
                        toast.clone(),
                        11.,
                        theme.main_text_color(theme.background()),
                    ),
                )
                .finish(),
            ),
            Some(_) | None => bar.add_child(spacer()),
        }
        if socket.is_some_and(|socket| !socket.entries.is_empty()) {
            bar.add_child(button(
                appearance,
                ("messages-clear", 0),
                if narrow { "" } else { "Limpar mensagens" },
                Some(Icon::Trash),
                ButtonKind::Outline,
                24.,
                true,
                ApiClientAction::ClearMessages,
            ));
        }
        let mut content = column();
        content.add_child(fixed_height(bar.finish(), 38.));
        if let Some(toast) = self.toast.as_ref().filter(|_| narrow) {
            content.add_child(
                Container::new(paragraph(
                    appearance,
                    toast.clone(),
                    11.,
                    theme.main_text_color(theme.surface_2()),
                ))
                .with_uniform_padding(6.)
                .with_margin_bottom(8.)
                .with_background(theme.surface_2())
                .with_corner_radius(radius(4.))
                .finish(),
            );
        }
        Container::new(content.finish())
            .with_padding_left(16.)
            .with_padding_right(12.)
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish()
    }

    fn message_list(&self, appearance: &Appearance, socket: &Socket) -> Box<dyn Element> {
        let theme = appearance.theme();
        let mut list = column();
        for entry in &socket.entries {
            let is_selected = socket.selected == Some(entry.id);
            list.add_child(self.message_row(appearance, entry, is_selected));
        }
        NewScrollable::vertical(
            SingleAxisConfig::Clipped {
                handle: socket.scroll.clone(),
                child: Container::new(list.finish())
                    .with_padding_top(6.)
                    .with_padding_bottom(6.)
                    .finish(),
            },
            theme.sub_text_color(theme.background()).into(),
            theme.font_color(theme.background()).into(),
            ElementFill::None,
        )
        .with_vertical_scrollbar(ScrollableAppearance::new(ScrollbarWidth::Auto, true))
        .finish()
    }

    fn message_row(
        &self,
        appearance: &Appearance,
        entry: &Entry,
        is_selected: bool,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let hint = theme.hint_text_color(theme.background());
        let main = theme.main_text_color(theme.background());
        let (mark, text): (ColorU, ColorU) = match entry.kind {
            EntryKind::Note => (hint.into(), theme.sub_text_color(theme.background()).into()),
            EntryKind::Sent => (method_color(HttpMethod::Ws), main.into()),
            EntryKind::Received => (rgb(PASS_TEXT), main.into()),
            EntryKind::Problem => (rgb(ERROR_TEXT), rgb(ERROR_TEXT)),
        };
        let preview: String = entry
            .text
            .chars()
            .take(PREVIEW_CHARS)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let size = match entry.kind {
            EntryKind::Note | EntryKind::Problem => String::new(),
            EntryKind::Sent | EntryKind::Received => message_size(entry.size),
        };
        let id = entry.id;
        Hoverable::new(mouse_state("message", id), move |mouse| {
            let mut line = row().with_spacing(8.);
            line.add_child(fixed_width(
                mono(appearance, entry.kind.mark(), 12., mark),
                14.,
            ));
            line.add_child(Expanded::new(1., mono(appearance, preview, 12., text)).finish());
            line.add_child(mono(appearance, size, 11., hint));
            line.add_child(mono(appearance, clock(entry.at), 11., hint));
            let mut line = Container::new(fixed_height(line.finish(), ROW_HEIGHT))
                .with_padding_left(16.)
                .with_padding_right(12.);
            if is_selected || mouse.is_mouse_over_element() {
                line = line.with_background(fg_overlay(theme, if is_selected { 12 } else { 6 }));
            }
            line.finish()
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| dispatch(ctx, ApiClientAction::SelectMessage(id)))
        .finish()
    }
}

#[cfg(test)]
#[path = "view_socket_tests.rs"]
mod tests;
