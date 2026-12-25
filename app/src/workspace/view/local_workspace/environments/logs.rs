//! What the services of started environments wrote, joined by the time it arrived, and the part of
//! an environment's screen that shows it.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::LazyLock;

use chrono::{DateTime, Local};
use kikito_environments::Service;
use regex::Regex;
use warpui::clipboard::ClipboardContent;
use warpui::elements::{ClippedScrollStateHandle, Element, MouseStateHandle};
use warpui::units::Pixels;
use warpui::{AppContext, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle};

use super::{EnvironmentKey, logs_render};
use crate::appearance::Appearance;
use crate::containers::log_matcher;
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions, TextOptions};
use crate::local_workspace::model::ProjectId;

/// Lines kept for each service, so one that writes a lot doesn't push the others out.
pub(super) const KEPT_LINES: usize = 2000;
/// Lines on screen at once, of all services together.
pub(super) const SHOWN_LINES: usize = 1000;
const LONGEST_LINE: usize = 2000;
/// Lines that "Enviar para o chat" sends.
const CHAT_LINES: usize = 80;

static TERMINAL_CODES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-Z\\-_]")
        .expect("valid pattern")
});

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Author {
    Service,
    /// What Kikito did with the service, such as running it again.
    Kikito,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct LogLine {
    pub at: DateTime<Local>,
    pub text: String,
    pub author: Author,
    /// Set for what came from Docker instead of the service's terminal.
    container: Option<String>,
}

/// It outlives the terminal, which closes when the service is run again.
pub(super) struct ServiceLog {
    pub project: ProjectId,
    pub service: Service,
    lines: VecDeque<LogLine>,
}

impl ServiceLog {
    pub(super) fn new(project: ProjectId, service: Service) -> Self {
        Self {
            project,
            service,
            lines: VecDeque::new(),
        }
    }

    pub(super) fn write(&mut self, at: DateTime<Local>, text: &str) {
        self.insert(at, text, Author::Service, None);
    }

    pub(super) fn note(&mut self, at: DateTime<Local>, text: &str) {
        self.insert(at, text, Author::Kikito, None);
    }

    /// Adds a `docker logs --timestamps` line, naming its writer when the service has several.
    pub(super) fn write_from_container(
        &mut self,
        container: &str,
        prefix: Option<&str>,
        raw: &str,
        now: DateTime<Local>,
    ) {
        let (at, text) = raw
            .split_once(' ')
            .and_then(|(time, text)| Some((DateTime::parse_from_rfc3339(time).ok()?, text)))
            .map_or((now, raw), |(at, text)| (at.with_timezone(&Local), text));
        match prefix {
            Some(prefix) if !text.trim().is_empty() => {
                let text = format!("{prefix}: {text}");
                self.insert(at, &text, Author::Service, Some(container));
            }
            Some(_) | None => self.insert(at, text, Author::Service, Some(container)),
        }
    }

    pub(super) fn forget_container(&mut self, container: &str) {
        self.lines
            .retain(|line| line.container.as_deref() != Some(container));
    }

    pub(super) fn has_container_lines(&self) -> bool {
        self.lines.iter().any(|line| line.container.is_some())
    }

    fn insert(&mut self, at: DateTime<Local>, text: &str, author: Author, container: Option<&str>) {
        let text = TERMINAL_CODES.replace_all(text, "");
        // A line that rewrites itself, like a progress bar, ends as its last version.
        let text = text.trim_end();
        let text = text.rsplit('\r').next().unwrap_or(text);
        if text.trim().is_empty() {
            return;
        }
        // Docker replays old lines after newer ones were read from the terminals.
        let index = self.lines.partition_point(|line| line.at <= at);
        self.lines.insert(
            index,
            LogLine {
                at,
                text: text.chars().take(LONGEST_LINE).collect(),
                author,
                container: container.map(str::to_owned),
            },
        );
        while self.lines.len() > KEPT_LINES {
            self.lines.pop_front();
        }
    }
}

/// Lines of `logs` by time, each with the index of its log.
pub(super) fn joined<'a>(logs: &[&'a ServiceLog]) -> Vec<(usize, &'a LogLine)> {
    let mut lines: Vec<(usize, &LogLine)> = logs
        .iter()
        .enumerate()
        .flat_map(|(index, log)| log.lines.iter().map(move |line| (index, line)))
        .collect();
    lines.sort_by_key(|(_, line)| line.at);
    lines
}

/// The last `count` lines of `logs`, one per row, as `14:02:11 API | listening`.
pub(super) fn joined_text(logs: &[&ServiceLog], count: usize) -> String {
    let lines = joined(logs);
    lines[lines.len().saturating_sub(count)..]
        .iter()
        .map(|(index, line)| {
            plain_line(
                &line.at.format("%H:%M:%S").to_string(),
                &logs[*index].service.name,
                &line.text,
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn plain_line(time: &str, service: &str, text: &str) -> String {
    format!("{time} {service} | {text}")
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LogsAction {
    ShowAll,
    ToggleService(String),
    ToggleErrorsOnly,
    ToggleFollow,
    Copy,
    SendToChat,
}

pub(crate) enum LogsEvent {
    SendToChat(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ShownLine {
    /// Position in [`EnvironmentLogs::services`].
    pub service: usize,
    pub time: String,
    pub text: String,
    pub author: Author,
}

pub(crate) struct EnvironmentLogs {
    pub(super) key: EnvironmentKey,
    pub(super) services: Vec<String>,
    lines: Vec<ShownLine>,
    /// Services to show; all of them when empty.
    only: BTreeSet<String>,
    pub(super) filter_input: ViewHandle<EditorView>,
    filter: String,
    pub(super) errors_only: bool,
    pub(super) follow: bool,
    pub(super) copied: bool,
    pub(super) scroll: ClippedScrollStateHandle,
    mouse_states: RefCell<HashMap<(&'static str, String), MouseStateHandle>>,
}

impl EnvironmentLogs {
    pub(super) fn new(key: EnvironmentKey, ctx: &mut ViewContext<Self>) -> Self {
        Self {
            key,
            services: Vec::new(),
            lines: Vec::new(),
            only: BTreeSet::new(),
            filter_input: Self::filter_input(ctx),
            filter: String::new(),
            errors_only: false,
            follow: true,
            copied: false,
            scroll: ClippedScrollStateHandle::default(),
            mouse_states: RefCell::new(HashMap::new()),
        }
    }

    fn filter_input(ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            EditorView::single_line(
                SingleLineEditorOptions {
                    text: TextOptions::ui_text(Some(12.), appearance),
                    ..Default::default()
                },
                ctx,
            )
        });
        editor.update(ctx, |editor, ctx| {
            editor.set_placeholder_text("Filtrar (texto ou regex)…", ctx)
        });
        ctx.subscribe_to_view(&editor, |me, editor, event, ctx| match event {
            EditorEvent::Edited(_) => {
                me.filter = editor.as_ref(ctx).buffer_text(ctx);
                me.follow_end();
                ctx.notify();
            }
            EditorEvent::Escape => {
                editor.update(ctx, |editor, ctx| {
                    editor.set_buffer_text_ignoring_undo("", ctx)
                });
                me.filter.clear();
                me.follow_end();
                ctx.notify();
            }
            _ => {}
        });
        editor
    }

    pub(super) fn set_logs(
        &mut self,
        services: Vec<String>,
        logs: &[&ServiceLog],
        ctx: &mut ViewContext<Self>,
    ) {
        self.only.retain(|name| services.contains(name));
        self.lines = joined(logs)
            .into_iter()
            .filter_map(|(index, line)| {
                let name = &logs[index].service.name;
                Some(ShownLine {
                    service: services.iter().position(|service| service == name)?,
                    time: line.at.format("%H:%M:%S").to_string(),
                    text: line.text.clone(),
                    author: line.author,
                })
            })
            .collect();
        self.services = services;
        self.copied = false;
        self.follow_end();
        ctx.notify();
    }

    fn follow_end(&self) {
        if self.follow {
            self.scroll.scroll_to(Pixels::new(f32::MAX / 4.));
        }
    }

    pub(super) fn mouse(&self, kind: &'static str, key: &str) -> MouseStateHandle {
        self.mouse_states
            .borrow_mut()
            .entry((kind, key.to_owned()))
            .or_default()
            .clone()
    }

    pub(super) fn shows_all(&self) -> bool {
        self.only.is_empty()
    }

    pub(super) fn is_chosen(&self, service: &str) -> bool {
        self.only.contains(service)
    }

    pub(super) fn has_lines(&self) -> bool {
        !self.lines.is_empty()
    }

    /// Lines that pass the filters, oldest first.
    pub(super) fn visible_lines(&self) -> Vec<&ShownLine> {
        let matches = log_matcher(&self.filter, self.errors_only);
        self.lines
            .iter()
            .filter(|line| self.only.is_empty() || self.only.contains(&self.services[line.service]))
            .filter(|line| matches(&line.text))
            .collect()
    }

    fn visible_text(&self, count: usize) -> String {
        let lines = self.visible_lines();
        lines[lines.len().saturating_sub(count)..]
            .iter()
            .map(|line| plain_line(&line.time, &self.services[line.service], &line.text))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn handle(&mut self, action: &LogsAction, ctx: &mut ViewContext<Self>) {
        match action {
            LogsAction::ShowAll => {
                self.only.clear();
                self.follow_end();
            }
            LogsAction::ToggleService(name) => {
                if !self.only.remove(name) {
                    self.only.insert(name.clone());
                }
                self.follow_end();
            }
            LogsAction::ToggleErrorsOnly => {
                self.errors_only = !self.errors_only;
                self.follow_end();
            }
            LogsAction::ToggleFollow => {
                self.follow = !self.follow;
                self.follow_end();
            }
            LogsAction::Copy => {
                let text = self.visible_text(usize::MAX);
                ctx.clipboard().write(ClipboardContent::plain_text(text));
                self.copied = true;
            }
            LogsAction::SendToChat => {
                let excerpt = self.visible_text(CHAT_LINES);
                ctx.emit(LogsEvent::SendToChat(format!(
                    "Logs do ambiente {}:\n```\n{excerpt}\n```\n",
                    self.key.name
                )));
            }
        }
        ctx.notify();
    }
}

impl Entity for EnvironmentLogs {
    type Event = LogsEvent;
}

impl View for EnvironmentLogs {
    fn ui_name() -> &'static str {
        "EnvironmentLogs"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        logs_render::render(self, Appearance::as_ref(app), app)
    }
}

impl TypedActionView for EnvironmentLogs {
    type Action = LogsAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        self.handle(action, ctx);
    }
}

#[cfg(test)]
#[path = "logs_tests.rs"]
mod tests;
