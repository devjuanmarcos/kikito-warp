use kikito_database::{Approval, Column, Connection, Failure, Grid, Table};
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::elements::new_scrollable::{
    ClippedAxisConfiguration, DualAxisConfig, NewScrollable, ScrollableAppearance,
};
use warpui::elements::{
    Border, ChildView, ConstrainedBox, Container, CrossAxisAlignment, DragBarSide, Element,
    Expanded, Fill as ElementFill, Flex, Hoverable, MainAxisSize, ParentElement, Resizable,
    ScrollbarWidth, Wrap,
};
use warpui::platform::Cursor;
use warpui::{AppContext, ViewHandle};

use super::super::panel_widgets::{
    self as widgets, AMBER_TEXT, ButtonVariant, RED_BACKGROUND, RED_BORDER, RED_TEXT, Tone,
};
use super::super::ws_style::{fg_overlay, radius, sized_icon};
use super::{DatabaseAction, DatabasePanel, Found, OpenDatabase, Question};
use crate::appearance::Appearance;
use crate::editor::EditorView;

const HEADER_HEIGHT: f32 = 40.;
const MINIMUM_WIDTH: f32 = 380.;
const TABLES_HEIGHT: f32 = 190.;
const SQL_MINIMUM_HEIGHT: f32 = 54.;
const SQL_MAXIMUM_HEIGHT: f32 = 160.;
/// Tables drawn at once; the filter reaches the others.
const SHOWN_TABLES: usize = 200;
const CELL_CHARS: usize = 120;
const CHARACTER_WIDTH: f32 = 6.8;
const CELL_PADDING: f32 = 8.;
const CELL_WIDTHS: (f32, f32) = (64., 280.);

pub(super) fn render(
    panel: &DatabasePanel,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut content = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(header(panel, appearance));
    if let Some(error) = &panel.error {
        content.add_child(padded(
            widgets::paragraph(appearance, error, 11., Fill::Solid(RED_TEXT)),
            10.,
            0.,
        ));
    }
    match &panel.open {
        Some(open) => database_page(panel, open, &mut content, appearance, app),
        None => content.add_child(Expanded::new(1., list_page(panel, appearance)).finish()),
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

fn header(panel: &DatabasePanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let mut row = row();
    let title = match &panel.open {
        Some(open) => {
            row.add_child(widgets::icon_button(
                appearance,
                Icon::ArrowLeft,
                panel.mouse("header", "back"),
                DatabaseAction::Back,
                Some("Voltar às conexões"),
                false,
            ));
            open.connection.title()
        }
        None => {
            row.add_child(sized_icon(
                Icon::CoinsStacked,
                theme.sub_text_color(background),
                14.,
            ));
            "Banco de dados"
        }
    };
    let title = widgets::strong(appearance, title, 13., theme.main_text_color(background));
    let row = row
        .with_child(Expanded::new(1., title).finish())
        .with_child(widgets::icon_button(
            appearance,
            Icon::Refresh,
            panel.mouse("header", "refresh"),
            DatabaseAction::Refresh,
            Some("Atualizar"),
            false,
        ))
        .with_child(widgets::icon_button(
            appearance,
            Icon::X,
            panel.mouse("header", "close"),
            DatabaseAction::Close,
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

fn list_page(panel: &DatabasePanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    let mut list = column(8.);
    match panel.found.as_deref() {
        None => list.add_child(widgets::label(
            appearance,
            "Procurando nos arquivos .env…",
            12.,
            muted,
        )),
        Some([]) => {
            list.add_child(widgets::paragraph(
                appearance,
                "Nenhuma conexão de Postgres ou MySQL nos arquivos .env deste projeto.",
                12.,
                theme.main_text_color(theme.surface_1()),
            ));
            list.add_child(widgets::paragraph(
                appearance,
                "Exemplo: DATABASE_URL=postgresql://usuario:senha@localhost:5432/banco",
                11.,
                muted,
            ));
        }
        Some(found) => {
            list.add_child(widgets::paragraph(
                appearance,
                "Conexões que o Kikito achou nos arquivos .env do projeto. Nenhuma é usada antes \
                 de você confirmar.",
                11.,
                muted,
            ));
            list.add_child(widgets::overline(appearance, "Encontradas no projeto"));
            for found in found {
                list.add_child(card(panel, found, appearance));
            }
        }
    }
    widgets::scrollable(
        appearance,
        panel.list_scroll.clone(),
        padded(list.finish(), 12., 14.),
    )
}

fn card(panel: &DatabasePanel, found: &Found, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let connection = &found.connection;
    let id = connection.id();
    let mut tags = Wrap::row().with_spacing(4.).with_run_spacing(4.);
    for (text, tone) in tags_of(connection, found.approval) {
        tags.add_child(widgets::tag(appearance, text, tone, false));
    }
    let mut card = column(4.)
        .with_child(widgets::strong(
            appearance,
            connection.title(),
            12.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::label(
            appearance,
            format!(
                "{} · {} · usuário {}",
                connection.engine.label(),
                connection.address(),
                connection.user
            ),
            11.,
            theme.sub_text_color(background),
        ))
        .with_child(widgets::mono(
            appearance,
            format!("{} · {}", connection.file, connection.variable),
            10.,
            theme.hint_text_color(background),
        ))
        .with_child(tags.finish());
    let question = panel.question.as_ref().filter(|question| question.id == id);
    if let Some(question) = question {
        card.add_child(confirmation(panel, connection, question, appearance));
        return widgets::outlined_row(appearance, card.finish());
    }
    let mut buttons = row();
    if found.approval.is_some() {
        buttons.add_child(widgets::button(
            appearance,
            None,
            "Abrir",
            ButtonVariant::Primary,
            panel.mouse("open", &id),
            DatabaseAction::Open(id.clone()),
        ));
        buttons.add_child(widgets::button(
            appearance,
            None,
            "Esquecer",
            ButtonVariant::Naked,
            panel.mouse("forget", &id),
            DatabaseAction::Forget(id),
        ));
    } else {
        buttons.add_child(widgets::button(
            appearance,
            None,
            "Usar…",
            ButtonVariant::Outline,
            panel.mouse("ask", &id),
            DatabaseAction::Ask(id.clone()),
        ));
    }
    card.add_child(buttons.finish());
    widgets::outlined_row(appearance, card.finish())
}

fn tags_of(connection: &Connection, approval: Option<Approval>) -> Vec<(&'static str, Tone)> {
    let mut tags = vec![if connection.is_local() {
        ("Neste computador", Tone::Ok)
    } else {
        ("Fora deste computador", Tone::Danger)
    }];
    if connection.is_local() && connection.may_be_production() {
        tags.push(("Arquivo de produção", Tone::Danger));
    }
    match approval {
        Some(Approval { agents }) => {
            tags.push(("Só leitura", Tone::Neutral));
            if agents {
                tags.push(("Agentes consultam", Tone::Neutral));
            }
        }
        None => tags.push(("Falta confirmar", Tone::Warn)),
    }
    tags
}

fn confirmation(
    panel: &DatabasePanel,
    connection: &Connection,
    question: &Question,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let text = theme.main_text_color(theme.surface_1());
    let guarded = connection.may_be_production();
    let mut content = column(8.);
    if guarded {
        content.add_child(production_warning(connection, appearance));
    }
    content.add_child(widgets::paragraph(
        appearance,
        "O Kikito vai ler a senha deste arquivo a cada conexão, sem guardar nem mostrar. As \
         consultas são só leitura. Se este endereço for um túnel, o banco pode ser de produção.",
        11.,
        text,
    ));
    content.add_child(agents_check(
        panel,
        question.agents,
        if guarded {
            "Desligado por padrão quando pode ser produção"
        } else {
            "Só leitura, pelas ferramentas banco_*"
        },
        DatabaseAction::SetAgents(!question.agents),
        appearance,
    ));
    let (accept, variant) = if guarded {
        ("Usar mesmo assim", ButtonVariant::Danger)
    } else {
        ("Usar esta conexão", ButtonVariant::Primary)
    };
    let buttons = row()
        .with_child(widgets::button(
            appearance,
            None,
            accept,
            variant,
            panel.mouse("approve", &question.id),
            DatabaseAction::Approve,
        ))
        .with_child(widgets::button(
            appearance,
            None,
            "Cancelar",
            ButtonVariant::Naked,
            panel.mouse("cancel", &question.id),
            DatabaseAction::Cancel,
        ));
    content.add_child(buttons.finish());
    Container::new(content.finish())
        .with_padding_top(6.)
        .finish()
}

fn production_warning(connection: &Connection, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let reason = if connection.is_local() {
        "O nome do arquivo é de produção."
    } else {
        "Este endereço não é deste computador."
    };
    let content = column(3.)
        .with_child(widgets::strong(
            appearance,
            "Pode ser o banco de produção",
            12.,
            Fill::Solid(RED_TEXT),
        ))
        .with_child(widgets::paragraph(
            appearance,
            format!(
                "{reason} As consultas são só leitura, mas uma consulta pesada pode deixar o \
                 sistema lento para quem usa."
            ),
            11.,
            theme.main_text_color(theme.surface_1()),
        ));
    Container::new(content.finish())
        .with_uniform_padding(10.)
        .with_background(Fill::Solid(RED_BACKGROUND))
        .with_border(Border::all(1.).with_border_fill(Fill::Solid(RED_BORDER)))
        .with_corner_radius(radius(6.))
        .finish()
}

fn agents_check(
    panel: &DatabasePanel,
    on: bool,
    help: &str,
    action: DatabaseAction,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let texts = column(2.)
        .with_child(widgets::label(
            appearance,
            "Agentes também podem consultar",
            12.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::label(
            appearance,
            help,
            10.,
            theme.sub_text_color(background),
        ));
    let content = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Start)
        .with_spacing(8.)
        .with_child(widgets::check_box(on, appearance))
        .with_child(Expanded::new(1., texts.finish()).finish())
        .finish();
    Hoverable::new(panel.mouse("check", "agents"), move |_| content)
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
        .finish()
}

fn database_page(
    panel: &DatabasePanel,
    open: &OpenDatabase,
    content: &mut Flex,
    appearance: &Appearance,
    app: &AppContext,
) {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let connection = &open.connection;
    let address = widgets::label(
        appearance,
        format!(
            "{} · {} · {}",
            connection.engine.label(),
            connection.address(),
            connection.file
        ),
        11.,
        theme.sub_text_color(background),
    );
    let mut top = column(8.).with_child(
        row()
            .with_child(Expanded::new(1., address).finish())
            .with_child(widgets::tag(appearance, "Só leitura", Tone::Neutral, false))
            .finish(),
    );
    if connection.may_be_production() {
        top.add_child(
            row()
                .with_child(widgets::tag(
                    appearance,
                    if connection.is_local() {
                        "Arquivo de produção"
                    } else {
                        "Fora deste computador: pode ser produção"
                    },
                    Tone::Danger,
                    true,
                ))
                .finish(),
        );
    }
    top.add_child(agents_check(
        panel,
        open.agents,
        "Só leitura, pelas ferramentas banco_*",
        DatabaseAction::AllowAgents(!open.agents),
        appearance,
    ));
    let filter = widgets::text_input(
        appearance,
        &panel.filter_input,
        panel.filter_input.is_focused(app),
    );
    top.add_child(
        row()
            .with_child(Expanded::new(1., widgets::overline(appearance, "Tabelas")).finish())
            .with_child(ConstrainedBox::new(filter).with_width(200.).finish())
            .finish(),
    );
    top.add_child(tables(panel, open, appearance, app));
    top.add_child(widgets::overline(appearance, "Consulta"));
    top.add_child(sql_box(
        panel,
        &panel.sql_input,
        panel.sql_input.is_focused(app),
        appearance,
    ));
    let mut buttons = row();
    if open.running {
        buttons.add_child(widgets::label(
            appearance,
            "Consultando…",
            11.,
            theme.sub_text_color(background),
        ));
    } else {
        buttons.add_child(widgets::button(
            appearance,
            None,
            "Consultar",
            ButtonVariant::Primary,
            panel.mouse("query", "run"),
            DatabaseAction::Run,
        ));
        buttons.add_child(widgets::label(
            appearance,
            "Ctrl Enter",
            10.,
            theme.hint_text_color(background),
        ));
    }
    if let Some(Ok(grid)) = &open.result
        && !grid.rows.is_empty()
    {
        buttons.add_child(widgets::button(
            appearance,
            None,
            "Copiar resultado",
            ButtonVariant::Naked,
            panel.mouse("query", "copy"),
            DatabaseAction::Copy,
        ));
        buttons.add_child(widgets::label(
            appearance,
            summary(grid),
            11.,
            theme.sub_text_color(background),
        ));
    }
    top.add_child(buttons.finish());
    content.add_child(padded(top.finish(), 12., 10.));
    let result = match &open.result {
        Some(Ok(grid)) if !grid.rows.is_empty() => grid_view(panel, grid, appearance),
        Some(Ok(_)) => padded(
            widgets::paragraph(
                appearance,
                "A consulta não devolveu nenhuma linha.",
                12.,
                theme.sub_text_color(background),
            ),
            4.,
            0.,
        ),
        Some(Err(failure)) => padded(problem(failure, appearance), 4., 0.),
        None => Flex::row().finish(),
    };
    content.add_child(Expanded::new(1., result).finish());
}

fn problem(failure: &Failure, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let (color, detail) = match failure {
        Failure::Refused(_) => (AMBER_TEXT, Some("Nada foi enviado ao banco.")),
        Failure::Timeout | Failure::Unreachable(_) | Failure::Server(_) => (RED_TEXT, None),
    };
    let mut content = column(4.).with_child(widgets::paragraph(
        appearance,
        failure.to_string(),
        12.,
        Fill::Solid(color),
    ));
    if let Some(detail) = detail {
        content.add_child(widgets::label(
            appearance,
            detail,
            11.,
            theme.sub_text_color(theme.surface_1()),
        ));
    }
    content.finish()
}

fn tables(
    panel: &DatabasePanel,
    open: &OpenDatabase,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    let tables = match &open.tables {
        None => return widgets::label(appearance, "Lendo as tabelas…", 12., muted),
        Some(Err(failure)) => {
            return column(8.)
                .with_child(problem(failure, appearance))
                .with_child(
                    row()
                        .with_child(widgets::button(
                            appearance,
                            None,
                            "Tentar de novo",
                            ButtonVariant::Outline,
                            panel.mouse("tables", "retry"),
                            DatabaseAction::Refresh,
                        ))
                        .finish(),
                )
                .finish();
        }
        Some(Ok(tables)) => tables,
    };
    let filter = panel.filter_input.as_ref(app).buffer_text(app);
    let matching = filtered(tables, &filter);
    if matching.is_empty() {
        return widgets::label(appearance, "Nenhuma tabela encontrada.", 12., muted);
    }
    let several_schemas = tables
        .windows(2)
        .any(|pair| pair[0].schema != pair[1].schema);
    let mut list = column(0.);
    for table in matching.iter().take(SHOWN_TABLES) {
        list.add_child(table_row(panel, table, several_schemas, appearance));
    }
    if matching.len() > SHOWN_TABLES {
        list.add_child(widgets::label(
            appearance,
            format!("Mais {}. Use o filtro.", matching.len() - SHOWN_TABLES),
            11.,
            muted,
        ));
    }
    ConstrainedBox::new(widgets::scrollable(
        appearance,
        panel.tables_scroll.clone(),
        list.finish(),
    ))
    .with_max_height(TABLES_HEIGHT)
    .finish()
}

fn filtered<'a>(tables: &'a [Table], filter: &str) -> Vec<&'a Table> {
    let filter = filter.trim().to_lowercase();
    tables
        .iter()
        .filter(|table| table.name.to_lowercase().contains(&filter))
        .collect()
}

fn table_row(
    panel: &DatabasePanel,
    table: &Table,
    with_schema: bool,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let full_name = format!("{}.{}", table.schema, table.name);
    let action = DatabaseAction::Preview {
        schema: table.schema.clone(),
        table: table.name.clone(),
    };
    let shown_name = if with_schema {
        full_name.clone()
    } else {
        table.name.clone()
    };
    let size = size_of(table);
    Hoverable::new(panel.mouse("table", &full_name), move |mouse| {
        let name = widgets::mono(
            appearance,
            shown_name.clone(),
            12.,
            theme.main_text_color(background),
        );
        let mut line = row().with_child(Expanded::new(1., name).finish());
        if let Some(size) = &size {
            line.add_child(widgets::label(
                appearance,
                size.clone(),
                10.,
                theme.hint_text_color(background),
            ));
        }
        let mut container = Container::new(line.finish())
            .with_padding_left(6.)
            .with_padding_right(10.)
            .with_padding_top(4.)
            .with_padding_bottom(4.)
            .with_corner_radius(radius(4.));
        if mouse.is_mouse_over_element() {
            container = container.with_background(fg_overlay(theme, 8));
        }
        container.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
    .finish()
}

fn size_of(table: &Table) -> Option<String> {
    if table.is_view {
        return Some("visão".to_owned());
    }
    table.rows.map(|rows| format!("≈ {}", thousands(rows)))
}

/// `1234567` as `1.234.567`.
fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push('.');
        }
        text.push(digit);
    }
    text
}

fn sql_box(
    panel: &DatabasePanel,
    input: &ViewHandle<EditorView>,
    focused: bool,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let editor = ConstrainedBox::new(ChildView::new(input).finish())
        .with_min_height(SQL_MINIMUM_HEIGHT)
        .finish();
    ConstrainedBox::new(
        Container::new(widgets::scrollable(
            appearance,
            panel.sql_scroll.clone(),
            editor,
        ))
        .with_uniform_padding(8.)
        .with_background(theme.background())
        .with_border(Border::all(1.).with_border_fill(if focused {
            theme.accent()
        } else {
            fg_overlay(theme, 20)
        }))
        .with_corner_radius(radius(4.))
        .finish(),
    )
    .with_max_height(SQL_MAXIMUM_HEIGHT)
    .finish()
}

fn grid_view(panel: &DatabasePanel, grid: &Grid, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let text = theme.main_text_color(background);
    let hint = theme.hint_text_color(background);
    let widths = column_widths(grid);
    let mut lines = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Start);
    let mut names = Flex::row().with_main_axis_size(MainAxisSize::Min);
    for (Column { name, kind }, width) in grid.columns.iter().zip(&widths) {
        let title = column(1.)
            .with_child(widgets::strong(appearance, one_line(name), 11., text))
            .with_child(widgets::label(appearance, kind, 10., hint))
            .finish();
        names.add_child(cell(title, *width));
    }
    lines.add_child(
        Container::new(names.finish())
            .with_background(fg_overlay(theme, 8))
            .finish(),
    );
    for (index, row) in grid.rows.iter().enumerate() {
        let mut line = Flex::row().with_main_axis_size(MainAxisSize::Min);
        for (value, width) in row.iter().zip(&widths) {
            let content = match value {
                Some(value) => widgets::mono(appearance, one_line(value), 11., text),
                None => widgets::mono(appearance, "NULL", 11., hint),
            };
            line.add_child(cell(content, *width));
        }
        let mut line = Container::new(line.finish());
        if index % 2 == 1 {
            line = line.with_background(fg_overlay(theme, 4));
        }
        lines.add_child(line.finish());
    }
    let (horizontal, vertical) = panel.grid_scroll.clone();
    let axis = |handle| ClippedAxisConfiguration {
        handle,
        max_size: None,
        stretch_child: false,
    };
    let scrollable = NewScrollable::horizontal_and_vertical(
        DualAxisConfig::Clipped {
            horizontal: axis(horizontal),
            vertical: axis(vertical),
            child: lines.finish(),
        },
        theme.sub_text_color(background).into(),
        theme.font_color(background).into(),
        ElementFill::None,
    )
    .with_vertical_scrollbar(ScrollableAppearance::new(ScrollbarWidth::Auto, true))
    .with_horizontal_scrollbar(ScrollableAppearance::new(ScrollbarWidth::Auto, true))
    .finish();
    Container::new(scrollable)
        .with_border(Border::top(1.).with_border_fill(theme.outline()))
        .finish()
}

fn cell(content: Box<dyn Element>, width: f32) -> Box<dyn Element> {
    ConstrainedBox::new(
        Container::new(content)
            .with_padding_left(CELL_PADDING)
            .with_padding_right(CELL_PADDING)
            .with_padding_top(4.)
            .with_padding_bottom(4.)
            .finish(),
    )
    .with_width(width)
    .finish()
}

/// Wide enough for the longest text of each column, within limits.
fn column_widths(grid: &Grid) -> Vec<f32> {
    grid.columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            let longest = grid
                .rows
                .iter()
                .filter_map(|row| row.get(index)?.as_deref())
                .chain([column.name.as_str(), column.kind.as_str()])
                .map(|text| text.chars().take(CELL_CHARS).count())
                .max()
                .unwrap_or_default();
            let width = longest as f32 * CHARACTER_WIDTH + 2. * CELL_PADDING;
            width.clamp(CELL_WIDTHS.0, CELL_WIDTHS.1)
        })
        .collect()
}

fn one_line(text: &str) -> String {
    text.chars()
        .take(CELL_CHARS)
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect()
}

fn summary(grid: &Grid) -> String {
    let count = grid.rows.len();
    let rows = if count == 1 { "linha" } else { "linhas" };
    let more = if grid.more { " · há mais" } else { "" };
    format!("{count} {rows}{more} · {} ms", grid.elapsed.as_millis())
}

/// The result for a spreadsheet: one line per row, with tabs between columns.
pub(super) fn as_text(grid: &Grid) -> String {
    let clean = |text: &str| text.replace(['\t', '\r', '\n'], " ");
    let names = grid.columns.iter().map(|column| clean(&column.name));
    let mut lines = vec![names.collect::<Vec<_>>().join("\t")];
    lines.extend(grid.rows.iter().map(|row| {
        row.iter()
            .map(|cell| cell.as_deref().map(clean).unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\t")
    }));
    lines.join("\n")
}

fn row() -> Flex {
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
}

fn column(spacing: f32) -> Flex {
    Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(spacing)
}

fn padded(content: Box<dyn Element>, top: f32, bottom: f32) -> Box<dyn Element> {
    Container::new(content)
        .with_padding_left(14.)
        .with_padding_right(14.)
        .with_padding_top(top)
        .with_padding_bottom(bottom)
        .finish()
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
