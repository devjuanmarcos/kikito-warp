use std::time::Duration;

use kikito_environments::{Task, TaskFile, TaskKind};
use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::elements::{
    Align, Border, ChildView, ConstrainedBox, Container, CrossAxisAlignment, DragBarSide, Element,
    Expanded, Flex, Hoverable, MainAxisSize, ParentElement, Resizable, Wrap,
};
use warpui::platform::Cursor;

use super::super::environments::{GRAY_DOT, RED_DOT};
use super::super::panel_widgets::{
    self as widgets, AMBER_DOT, AMBER_TEXT, ButtonVariant, GREEN_DOT, GREEN_TEXT, RED_TEXT, Tone,
};
use super::super::ws_style::{radius, sized_icon};
use super::run::{Phase, TaskRun};
use super::{Goal, Question, TaskId, TasksAction, TasksPanel};
use crate::appearance::Appearance;

const HEADER_HEIGHT: f32 = 40.;
const MINIMUM_WIDTH: f32 = 360.;
/// Lines of a definition shown before the user agrees to run it.
const SHOWN_LINES: usize = 12;
const FILTERS: [(&str, Option<TaskKind>); 5] = [
    ("Todas", None),
    ("Testes", Some(TaskKind::Test)),
    ("Lint", Some(TaskKind::Lint)),
    ("Build", Some(TaskKind::Build)),
    ("Outras", Some(TaskKind::Other)),
];

pub(super) fn render(panel: &TasksPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut content = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(header(panel, appearance));
    if let Some(error) = &panel.error {
        content.add_child(padded(
            widgets::paragraph(appearance, error, 11., Fill::Solid(RED_TEXT)),
            14.,
            10.,
        ));
    }
    if !panel.files.is_empty() {
        content.add_child(padded(filters(panel, appearance), 14., 10.));
    }
    content.add_child(Expanded::new(1., list(panel, appearance)).finish());
    if let Some(run) = panel.shown_run()
        && let Some(terminal) = &run.terminal
    {
        content.add_child(terminal_bar(panel, run, appearance));
        content.add_child(
            Expanded::new(
                1.,
                Container::new(ChildView::new(&terminal.pane_group).finish())
                    .with_background(theme.background())
                    .finish(),
            )
            .finish(),
        );
    }
    Resizable::new(
        panel.width.clone(),
        Container::new(content.finish())
            .with_background(theme.surface_1())
            .with_border(Border::left(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_dragbar_side(DragBarSide::Left)
    .on_resize(|ctx, _| ctx.notify())
    .with_bounds_callback(Box::new(|window| {
        let maximum = (window.x() - 300.).max(MINIMUM_WIDTH);
        (MINIMUM_WIDTH, maximum)
    }))
    .finish()
}

fn padded(content: Box<dyn Element>, horizontal: f32, top: f32) -> Box<dyn Element> {
    Container::new(content)
        .with_padding_left(horizontal)
        .with_padding_right(horizontal)
        .with_padding_top(top)
        .finish()
}

fn row(spacing: f32) -> Flex {
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(spacing)
}

fn column(spacing: f32) -> Flex {
    Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(spacing)
}

fn header(panel: &TasksPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let running = panel
        .project_runs()
        .filter(|run| run.phase.is_active())
        .count();
    let repeating = panel
        .project_repeats()
        .filter(|repeat| repeat.paused.is_none())
        .count();
    let tone = if running + repeating > 0 {
        Tone::Ok
    } else {
        Tone::Neutral
    };
    let title = widgets::strong(
        appearance,
        "Tarefas",
        13.,
        theme.main_text_color(background),
    );
    let row = row(8.)
        .with_child(sized_icon(
            Icon::TaskListBlock,
            theme.sub_text_color(background),
            14.,
        ))
        .with_child(Expanded::new(1., title).finish())
        .with_child(widgets::tag(
            appearance,
            &summary(running, repeating),
            tone,
            running > 0,
        ))
        .with_child(widgets::icon_button(
            appearance,
            Icon::Refresh,
            panel.mouse("header", "refresh"),
            TasksAction::Refresh,
            Some("Atualizar"),
            false,
        ))
        .with_child(widgets::icon_button(
            appearance,
            Icon::X,
            panel.mouse("header", "close"),
            TasksAction::Close,
            Some("Fechar painel"),
            false,
        ))
        .finish();
    ConstrainedBox::new(
        Container::new(row)
            .with_padding_left(14.)
            .with_padding_right(8.)
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_height(HEADER_HEIGHT)
    .finish()
}

fn summary(running: usize, repeating: usize) -> String {
    match (running, repeating) {
        (0, 0) => "nada rodando".to_owned(),
        (running, 0) => format!("{running} rodando"),
        (0, repeating) => format!("{repeating} repetindo"),
        (running, repeating) => format!("{running} rodando · {repeating} repetindo"),
    }
}

fn filters(panel: &TasksPanel, appearance: &Appearance) -> Box<dyn Element> {
    let mut row = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(2.);
    for (text, kind) in FILTERS {
        row.add_child(widgets::segment(
            appearance,
            text,
            panel.filter == kind,
            panel.mouse("filter", text),
            TasksAction::Filter(kind),
        ));
    }
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_child(row.finish())
        .finish()
}

fn list(panel: &TasksPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let muted = theme.sub_text_color(background);
    if panel.files.is_empty() {
        return if panel.loading {
            Align::new(widgets::label(
                appearance,
                "Procurando as tarefas…",
                12.,
                muted,
            ))
            .finish()
        } else {
            let empty = column(6.)
                .with_child(widgets::strong(
                    appearance,
                    "Nenhuma tarefa encontrada",
                    13.,
                    theme.main_text_color(background),
                ))
                .with_child(widgets::paragraph(
                    appearance,
                    "Procuro em package.json, Cargo.toml, Makefile, justfile, Taskfile, \
                     composer.json e pyproject.toml, até duas pastas abaixo do projeto.",
                    11.,
                    muted,
                ));
            padded(empty.finish(), 14., 14.)
        };
    }
    let mut list = column(6.);
    let mut is_empty = true;
    for file in &panel.files {
        let tasks: Vec<&Task> = file
            .tasks
            .iter()
            .filter(|task| panel.filter.is_none_or(|kind| task.kind == kind))
            .collect();
        if tasks.is_empty() && file.problem.is_none() {
            continue;
        }
        is_empty = false;
        list.add_child(file_title(file, appearance));
        if let Some(problem) = &file.problem {
            list.add_child(widgets::paragraph(
                appearance,
                format!("Não consegui ler as tarefas: {problem}"),
                11.,
                Fill::Solid(RED_TEXT),
            ));
        }
        for task in tasks {
            list.add_child(task_card(panel, file, task, appearance));
        }
    }
    list.add_child(padded(
        widgets::paragraph(
            appearance,
            if is_empty {
                "Nenhuma tarefa deste tipo."
            } else {
                "Nada roda ao abrir o projeto. O botão de repetir ao salvar vem desligado em \
                 todas as tarefas."
            },
            11.,
            theme.hint_text_color(background),
        ),
        0.,
        8.,
    ));
    widgets::scrollable(
        appearance,
        panel.scroll.clone(),
        Container::new(list.finish())
            .with_uniform_padding(14.)
            .finish(),
    )
}

fn file_title(file: &TaskFile, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let hint = theme.hint_text_color(theme.surface_1());
    let path = widgets::mono(appearance, file.path.clone(), 11., hint);
    padded(
        row(8.)
            .with_child(Expanded::new(1., path).finish())
            .with_child(widgets::label(appearance, file.tool.label(), 10., hint))
            .finish(),
        0.,
        6.,
    )
}

fn task_card(
    panel: &TasksPanel,
    file: &TaskFile,
    task: &Task,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let id = TaskId {
        file: file.path.clone(),
        command: task.command.clone(),
    };
    let key = format!("{}\n{}", id.file, id.command);
    let run = panel.run_of(&id);
    let repeat = panel.repeat_of(&id);
    let repeats = repeat.is_some_and(|repeat| repeat.paused.is_none());
    let is_active = run.is_some_and(|run| run.phase.is_active());
    let mut card = column(6.).with_child(
        row(6.)
            .with_child(Expanded::new(1., task_text(panel, task, &id, &key, appearance)).finish())
            .with_child(widgets::icon_button(
                appearance,
                Icon::Repeat,
                panel.mouse("repeat", &key),
                TasksAction::ToggleRepeat(id.clone()),
                Some(if repeats {
                    "Parar de repetir ao salvar"
                } else {
                    "Repetir ao salvar"
                }),
                repeats,
            ))
            .with_child(if is_active {
                widgets::button(
                    appearance,
                    Some(Icon::Stop),
                    "Parar",
                    ButtonVariant::Outline,
                    panel.mouse("stop", &key),
                    TasksAction::Stop(id.clone()),
                )
            } else {
                widgets::button(
                    appearance,
                    Some(Icon::Play),
                    "Rodar",
                    ButtonVariant::Outline,
                    panel.mouse("run", &key),
                    TasksAction::Run(id.clone()),
                )
            })
            .finish(),
    );
    if let Some(Phase::Failed {
        error: Some(error), ..
    }) = run.map(|run| &run.phase)
    {
        card.add_child(widgets::paragraph(
            appearance,
            error,
            10.,
            Fill::Solid(RED_TEXT),
        ));
    }
    match repeat.map(|repeat| repeat.paused.as_ref()) {
        Some(Some(reason)) => card.add_child(widgets::paragraph(
            appearance,
            format!("Repetição pausada: {reason}."),
            10.,
            Fill::Solid(AMBER_TEXT),
        )),
        Some(None) => card.add_child(widgets::label(
            appearance,
            "repete ao salvar",
            10.,
            Fill::Solid(GREEN_TEXT),
        )),
        None => {}
    }
    if let Some(question) = panel
        .question
        .as_ref()
        .filter(|question| question.task == id)
    {
        card.add_child(confirmation(panel, question, file, task, appearance));
    }
    widgets::outlined_row(appearance, card.finish())
}

/// Name, state and definition. Opens the terminal of the task when it has one.
fn task_text(
    panel: &TasksPanel,
    task: &Task,
    id: &TaskId,
    key: &str,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let run = panel.run_of(id);
    let text = || {
        let mut title = row(6.)
            .with_child(widgets::dot(
                run.map_or(GRAY_DOT, |run| dot_color(&run.phase)),
                7.,
            ))
            .with_child(widgets::strong(
                appearance,
                task.name.clone(),
                12.,
                theme.main_text_color(background),
            ));
        if let Some(run) = run {
            let state = widgets::label(
                appearance,
                phase_label(&run.phase, run.started.elapsed()),
                11.,
                theme.sub_text_color(background),
            );
            title.add_child(Expanded::new(1., state).finish());
        }
        column(2.)
            .with_child(title.finish())
            .with_child(widgets::mono(
                appearance,
                one_line(&task.definition),
                10.,
                theme.hint_text_color(background),
            ))
            .finish()
    };
    if run.is_none_or(|run| run.terminal.is_none()) {
        return text();
    }
    let action = TasksAction::ShowTerminal(id.clone());
    Hoverable::new(panel.mouse("show", key), move |_| text())
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
        .finish()
}

fn confirmation(
    panel: &TasksPanel,
    question: &Question,
    file: &TaskFile,
    task: &Task,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let main = theme.main_text_color(background);
    let muted = theme.sub_text_color(background);
    let (title, text) = if question.changed {
        (
            "Os comandos mudaram",
            format!(
                "{} não é mais como na última vez que você confiou nele.",
                file.path
            ),
        )
    } else {
        (
            "Confira antes de rodar",
            format!(
                "As tarefas de {} ainda não rodaram por aqui. Elas executam comandos escritos por \
                 quem fez o projeto.",
                file.path
            ),
        )
    };
    let mut lines = column(2.).with_child(widgets::mono(
        appearance,
        format!("> {}", task.command),
        11.,
        main,
    ));
    let total = task.definition.lines().count();
    for line in task.definition.lines().take(SHOWN_LINES) {
        lines.add_child(widgets::mono(appearance, line.to_owned(), 10., muted));
    }
    if total > SHOWN_LINES {
        lines.add_child(widgets::label(
            appearance,
            format!("… e mais {} linhas", total - SHOWN_LINES),
            10.,
            muted,
        ));
    }
    let buttons = Wrap::row()
        .with_spacing(6.)
        .with_run_spacing(6.)
        .with_child(widgets::button(
            appearance,
            None,
            match question.goal {
                Goal::Run => "Confiar e rodar",
                Goal::Repeat => "Confiar e repetir ao salvar",
            },
            ButtonVariant::Primary,
            panel.mouse("question", "trust"),
            TasksAction::Trust,
        ))
        .with_child(widgets::button(
            appearance,
            None,
            "Cancelar",
            ButtonVariant::Naked,
            panel.mouse("question", "cancel"),
            TasksAction::CancelQuestion,
        ));
    column(6.)
        .with_child(widgets::strong(appearance, title, 12., main))
        .with_child(widgets::paragraph(appearance, text, 11., muted))
        .with_child(
            Container::new(lines.finish())
                .with_uniform_padding(8.)
                .with_background(theme.background())
                .with_corner_radius(radius(4.))
                .finish(),
        )
        .with_child(buttons.finish())
        .finish()
}

fn terminal_bar(panel: &TasksPanel, run: &TaskRun, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let title = widgets::strong(
        appearance,
        format!("{} · {}", run.task.file, run.name),
        12.,
        theme.main_text_color(background),
    );
    let bar = row(8.)
        .with_child(widgets::dot(dot_color(&run.phase), 7.))
        .with_child(Expanded::new(1., title).finish())
        .with_child(widgets::label(
            appearance,
            phase_label(&run.phase, run.started.elapsed()),
            11.,
            theme.sub_text_color(background),
        ))
        .with_child(widgets::icon_button(
            appearance,
            Icon::X,
            panel.mouse("terminal", "hide"),
            TasksAction::HideTerminal,
            Some("Esconder o terminal"),
            false,
        ))
        .finish();
    ConstrainedBox::new(
        Container::new(bar)
            .with_padding_left(14.)
            .with_padding_right(8.)
            .with_border(Border::top(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_height(34.)
    .finish()
}

fn dot_color(phase: &Phase) -> ColorU {
    match phase {
        Phase::Starting | Phase::Running | Phase::Stopping { .. } => AMBER_DOT,
        Phase::Passed { .. } => GREEN_DOT,
        Phase::Failed { .. } => RED_DOT,
        Phase::Interrupted | Phase::TerminalClosed => GRAY_DOT,
    }
}

fn phase_label(phase: &Phase, elapsed: Duration) -> String {
    match phase {
        Phase::Starting => "começando…".to_owned(),
        Phase::Running => format!("rodando há {}", duration(elapsed)),
        Phase::Stopping { again: true } => "recomeçando…".to_owned(),
        Phase::Stopping { again: false } => "parando…".to_owned(),
        Phase::Passed { took } => format!("passou em {}", duration(*took)),
        Phase::Failed { took, .. } => format!("falhou em {}", duration(*took)),
        Phase::Interrupted => "interrompida".to_owned(),
        Phase::TerminalClosed => "terminal fechado".to_owned(),
    }
}

fn duration(time: Duration) -> String {
    let seconds = time.as_secs().max(1);
    match (seconds / 60, seconds % 60) {
        (0, seconds) => format!("{seconds} s"),
        (minutes, 0) => format!("{minutes} min"),
        (minutes, seconds) => format!("{minutes} min {seconds} s"),
    }
}

fn one_line(definition: &str) -> String {
    definition
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
