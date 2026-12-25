//! Environment manager (artboard A2): environment list, variables table and the variable form.

use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warpui::elements::new_scrollable::{ScrollableAppearance, SingleAxisConfig};
use warpui::elements::{
    Border, ChildView, Container, CrossAxisAlignment, Element, Expanded, Fill as ElementFill,
    Hoverable, NewScrollable, ParentElement, ScrollbarWidth,
};
use warpui::platform::Cursor;
use warpui::{AppContext, SingletonEntity};

use super::model::{Environment, VariableKind};
use super::variables::REDACTED;
use super::view::{ApiClientAction, ApiClientView, EnvironmentEditor, VariableForm};
use super::view_style::{
    ButtonKind, button, by_width, column, dispatch, dot, fg_overlay, field, fixed_height,
    fixed_width, icon, icon_button, label, mono, mouse_state, overline, paragraph, parse_color,
    radius, rgb, row, spacer, strong, text_id, wrapping_row,
};
use crate::appearance::Appearance;

const LIST_WIDTH: f32 = 210.;
/// Below this width the list goes above the variables, which show only name and value.
const NARROW_ENVIRONMENTS: f32 = 780.;
const VARIABLE_KINDS: [VariableKind; 3] = [
    VariableKind::Manual,
    VariableKind::Secret,
    VariableKind::Chained,
];

impl ApiClientView {
    pub(super) fn render_environments(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let Some(editor) = &self.environments else {
            return row().finish();
        };
        let environment = self
            .collection
            .as_ref()
            .and_then(|collection| collection.environment(&editor.environment));
        let detail = |narrow: bool| -> Box<dyn Element> {
            match environment {
                Some(environment) => {
                    self.environment_detail(appearance, editor, environment, narrow)
                }
                None => Container::new(paragraph(
                    appearance,
                    "Conjunto não encontrado. Escolha outro na lista.",
                    12.,
                    theme.sub_text_color(theme.background()),
                ))
                .with_uniform_padding(16.)
                .finish(),
            }
        };
        let list = |narrow: bool| self.environment_list(appearance, editor, narrow);
        let wide = row()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(fixed_width(list(false), LIST_WIDTH))
            .with_child(Expanded::new(1., detail(false)).finish())
            .finish();
        let narrow = column()
            .with_child(list(true))
            .with_child(Expanded::new(1., detail(true)).finish())
            .finish();
        Container::new(by_width(NARROW_ENVIRONMENTS, narrow, wide))
            .with_background(theme.background())
            .finish()
    }

    fn environment_list(
        &self,
        appearance: &Appearance,
        editor: &EnvironmentEditor,
        narrow: bool,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let mut list = column().with_spacing(2.);
        list.add_child(
            Container::new(overline(appearance, "Variáveis"))
                .with_padding_left(8.)
                .with_padding_bottom(6.)
                .finish(),
        );
        if let Some(collection) = &self.collection {
            for environment in &collection.environments {
                let selected = environment.id == editor.environment;
                let active = environment.id == self.active_environment;
                let id = environment.id.clone();
                let name = environment.name.clone();
                let color = parse_color(environment.color.as_deref());
                let count = environment.variables.len();
                let base = environment.is_base();
                list.add_child(
                    Hoverable::new(mouse_state("env-list", text_id(&id)), move |mouse| {
                        let mut content = row().with_spacing(8.);
                        content.add_child(dot(if base { rgb(0x6B6B75) } else { color }, 8.));
                        content.add_child(
                            Expanded::new(
                                1.,
                                label(
                                    appearance,
                                    name.clone(),
                                    12.,
                                    theme.main_text_color(theme.surface_1()),
                                ),
                            )
                            .finish(),
                        );
                        if active {
                            content.add_child(label(appearance, "ativo", 10., theme.accent()));
                        }
                        content.add_child(label(
                            appearance,
                            count.to_string(),
                            10.,
                            theme.sub_text_color(theme.surface_1()),
                        ));
                        let mut body = Container::new(fixed_height(content.finish(), 28.))
                            .with_padding_left(8.)
                            .with_padding_right(8.)
                            .with_corner_radius(radius(4.));
                        if selected {
                            body = body.with_background(fg_overlay(theme, 10));
                        } else if mouse.is_mouse_over_element() {
                            body = body.with_background(fg_overlay(theme, 5));
                        }
                        body.finish()
                    })
                    .with_cursor(Cursor::PointingHand)
                    .on_click(move |ctx, _, _| {
                        dispatch(ctx, ApiClientAction::EditEnvironment(id.clone()))
                    })
                    .finish(),
                );
            }
        }
        list.add_child(
            Container::new(button(
                appearance,
                ("env-new", 0),
                "Novo conjunto",
                Some(Icon::Plus),
                ButtonKind::Outline,
                26.,
                self.collection.is_some(),
                ApiClientAction::NewEnvironment,
            ))
            .with_margin_top(8.)
            .finish(),
        );
        if narrow {
            return Container::new(list.finish())
                .with_uniform_padding(10.)
                .with_background(theme.surface_1())
                .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
                .finish();
        }
        list.add_child(
            Container::new(paragraph(
                appearance,
                "Base vale para todos. Local, Staging e os outros herdam dela e só sobrescrevem o que muda.",
                11.,
                theme.hint_text_color(theme.surface_1()),
            ))
            .with_margin_top(10.)
            .with_padding_left(4.)
            .finish(),
        );
        Container::new(list.finish())
            .with_uniform_padding(10.)
            .with_background(theme.surface_1())
            .with_border(Border::right(1.).with_border_fill(theme.outline()))
            .finish()
    }

    fn environment_detail(
        &self,
        appearance: &Appearance,
        editor: &EnvironmentEditor,
        environment: &Environment,
        narrow: bool,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let mut content = column();
        let mut header = row().with_spacing(8.);
        let mut actions: Vec<Box<dyn Element>> = Vec::new();
        header.add_child(dot(parse_color(environment.color.as_deref()), 10.));
        if environment.is_base() {
            header.add_child(strong(
                appearance,
                environment.name.clone(),
                14.,
                theme.main_text_color(theme.background()),
            ));
            if narrow {
                header.add_child(spacer());
            }
        } else {
            let editor = ChildView::new(&self.environment_name_editor).finish();
            let name = field(theme, editor, 28.);
            header.add_child(if narrow {
                Expanded::new(1., name).finish()
            } else {
                fixed_width(name, 180.)
            });
            actions.push(button(
                appearance,
                ("env-rename", 0),
                "Renomear",
                None,
                ButtonKind::Outline,
                26.,
                true,
                ApiClientAction::SaveEnvironmentName,
            ));
        }
        if !narrow {
            let path = mono(
                appearance,
                format!("environments/{}.yaml", environment.id),
                11.,
                theme.hint_text_color(theme.background()),
            );
            header.extend(actions.drain(..));
            header.add_child(Expanded::new(1., path).finish());
        }
        if environment.id != self.active_environment {
            actions.push(button(
                appearance,
                ("env-activate", 0),
                "Usar este conjunto",
                None,
                ButtonKind::Outline,
                26.,
                true,
                ApiClientAction::SelectEnvironment(environment.id.clone()),
            ));
        }
        if !environment.is_base() {
            actions.push(button(
                appearance,
                ("env-delete", 0),
                "Excluir",
                Some(Icon::Trash),
                ButtonKind::Outline,
                26.,
                true,
                ApiClientAction::DeleteEnvironment,
            ));
        }
        if !narrow {
            header.extend(actions.drain(..));
        }
        header.add_child(icon_button(
            theme,
            ("env-close", 0),
            Icon::X,
            false,
            ApiClientAction::CloseEnvironments,
        ));
        let mut top = column();
        top.add_child(fixed_height(header.finish(), 44.));
        if !actions.is_empty() {
            let actions = wrapping_row()
                .with_spacing(8.)
                .with_run_spacing(6.)
                .with_children(actions);
            top.add_child(
                Container::new(actions.finish())
                    .with_padding_bottom(8.)
                    .finish(),
            );
        }
        content.add_child(
            Container::new(top.finish())
                .with_padding_left(16.)
                .with_padding_right(12.)
                .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
                .finish(),
        );
        if let Some(form) = &editor.form {
            content.add_child(self.variable_form(appearance, form));
        }
        let table = self.variables_table(appearance, environment, narrow);
        content.add_child(Expanded::new(1., table).finish());
        let mut notes = row().with_spacing(8.);
        notes.add_child(icon(
            Icon::Lock,
            theme.sub_text_color(theme.background()),
            12.,
        ));
        notes.add_child(
            Expanded::new(
                1.,
                paragraph(
                    appearance,
                    "Segredos ficam no Cofre do Windows deste computador, nunca no arquivo .yaml. Variáveis encadeadas são preenchidas pela última resposta da requisição de origem.",
                    11.,
                    theme.hint_text_color(theme.background()),
                ),
            )
            .finish(),
        );
        content.add_child(
            Container::new(notes.finish())
                .with_padding_left(16.)
                .with_padding_right(12.)
                .with_padding_top(8.)
                .with_padding_bottom(10.)
                .with_border(Border::top(1.).with_border_fill(theme.outline()))
                .finish(),
        );
        content.finish()
    }

    fn variables_table(
        &self,
        appearance: &Appearance,
        environment: &Environment,
        narrow: bool,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let sub = theme.sub_text_color(theme.background());
        let hint = theme.hint_text_color(theme.background());
        let scope = self.preview_scope(&environment.id);
        let mut table = column();
        let mut heading = row().with_spacing(12.);
        let name_cell = move |cell: Box<dyn Element>| {
            if narrow {
                Expanded::new(0.8, cell).finish()
            } else {
                fixed_width(cell, 170.)
            }
        };
        heading.add_child(name_cell(overline(appearance, "Variável")));
        heading.add_child(Expanded::new(1., overline(appearance, "Valor")).finish());
        if !narrow {
            heading.add_child(fixed_width(overline(appearance, "Tipo"), 130.));
            heading.add_child(fixed_width(overline(appearance, "Origem"), 110.));
        }
        table.add_child(
            Container::new(fixed_height(heading.finish(), 26.))
                .with_padding_left(8.)
                .with_padding_right(8.)
                .finish(),
        );
        if scope.variables().is_empty() {
            table.add_child(
                Container::new(paragraph(
                    appearance,
                    "Nenhuma variável ainda. Crie baseUrl, token e o que mais as requisições usarem como {{nome}}.",
                    12.,
                    sub,
                ))
                .with_uniform_padding(8.)
                .finish(),
            );
        }
        for variable in scope.variables() {
            let name = variable.name.clone();
            let kind = variable.kind;
            let value = match (kind, &variable.value) {
                (VariableKind::Secret, _) => format!("{REDACTED}  (Cofre)"),
                (VariableKind::Manual | VariableKind::Chained, Some(value))
                    if !value.is_empty() =>
                {
                    value.clone()
                }
                (VariableKind::Chained, _) => environment
                    .variable(&name)
                    .and_then(|own| own.from.clone())
                    .map(|from| format!("aguardando {} → {}", from.request, from.path))
                    .unwrap_or_else(|| "aguardando resposta".to_owned()),
                (VariableKind::Manual, _) => "(vazio)".to_owned(),
            };
            let origin = if variable.inherited {
                format!("herdada de {}", variable.origin)
            } else {
                variable.origin.clone()
            };
            let inherited = variable.inherited;
            let kind_color: ColorU = match kind {
                VariableKind::Manual => sub.into(),
                VariableKind::Secret => rgb(0xF0C062),
                VariableKind::Chained => rgb(0x7FD3EE),
            };
            let editing = self
                .environments
                .as_ref()
                .and_then(|editor| editor.form.as_ref())
                .and_then(|form| form.original.as_deref())
                == Some(name.as_str());
            table.add_child(
                Hoverable::new(mouse_state("variable", text_id(&name)), move |mouse| {
                    let text_color = if inherited {
                        sub
                    } else {
                        theme.main_text_color(theme.background())
                    };
                    let mut line = row().with_spacing(12.);
                    line.add_child(name_cell(mono(appearance, name.clone(), 12., text_color)));
                    line.add_child(
                        Expanded::new(1., mono(appearance, value.clone(), 12., sub)).finish(),
                    );
                    if !narrow {
                        line.add_child(fixed_width(
                            label(appearance, kind.label(), 11., kind_color),
                            130.,
                        ));
                        line.add_child(fixed_width(
                            label(appearance, origin.clone(), 11., hint),
                            110.,
                        ));
                    }
                    let mut body = Container::new(fixed_height(line.finish(), 28.))
                        .with_padding_left(8.)
                        .with_padding_right(8.)
                        .with_corner_radius(radius(4.));
                    if editing {
                        body = body.with_background(fg_overlay(theme, 10));
                    } else if mouse.is_mouse_over_element() {
                        body = body.with_background(fg_overlay(theme, 5));
                    }
                    body.finish()
                })
                .with_cursor(Cursor::PointingHand)
                .on_click({
                    let name = variable.name.clone();
                    move |ctx, _, _| dispatch(ctx, ApiClientAction::EditVariable(name.clone()))
                })
                .finish(),
            );
        }
        table.add_child(
            Container::new(button(
                appearance,
                ("variable-new", 0),
                "Nova variável",
                Some(Icon::Plus),
                ButtonKind::Outline,
                26.,
                true,
                ApiClientAction::NewVariable,
            ))
            .with_margin_top(8.)
            .with_padding_left(8.)
            .finish(),
        );
        NewScrollable::vertical(
            SingleAxisConfig::Clipped {
                handle: self.variables_scroll.clone(),
                child: Container::new(table.finish())
                    .with_padding_left(8.)
                    .with_padding_right(8.)
                    .with_padding_top(8.)
                    .with_padding_bottom(8.)
                    .finish(),
            },
            sub.into(),
            theme.font_color(theme.background()).into(),
            ElementFill::None,
        )
        .with_vertical_scrollbar(ScrollableAppearance::new(ScrollbarWidth::Auto, true))
        .finish()
    }

    fn variable_form(&self, appearance: &Appearance, form: &VariableForm) -> Box<dyn Element> {
        let theme = appearance.theme();
        let sub = theme.sub_text_color(theme.surface_1());
        let mut content = column().with_spacing(8.);
        let mut kinds = wrapping_row().with_spacing(6.).with_run_spacing(6.);
        kinds.add_child(fixed_width(label(appearance, "Tipo", 12., sub), 70.));
        for (index, kind) in VARIABLE_KINDS.into_iter().enumerate() {
            kinds.add_child(button(
                appearance,
                ("variable-kind", index as u64),
                kind.label(),
                None,
                if form.kind == kind {
                    ButtonKind::OutlineOn
                } else {
                    ButtonKind::Outline
                },
                24.,
                true,
                ApiClientAction::SetVariableKind(kind),
            ));
        }
        content.add_child(kinds.finish());
        let labeled = |text: &str, editor: Box<dyn Element>| {
            let mut line = row().with_spacing(6.);
            line.add_child(fixed_width(
                label(appearance, text.to_owned(), 12., sub),
                70.,
            ));
            line.add_child(Expanded::new(1., field(theme, editor, 28.)).finish());
            line.finish()
        };
        content.add_child(labeled(
            "Nome",
            ChildView::new(&self.variable_name_editor).finish(),
        ));
        match form.kind {
            VariableKind::Manual => {
                content.add_child(labeled(
                    "Valor",
                    ChildView::new(&self.variable_value_editor).finish(),
                ));
            }
            VariableKind::Secret => {
                content.add_child(labeled(
                    "Valor",
                    ChildView::new(&self.variable_value_editor).finish(),
                ));
                content.add_child(paragraph(
                    appearance,
                    "O valor vai para o Cofre do Windows. O arquivo de variáveis só guarda o nome.",
                    11.,
                    theme.hint_text_color(theme.surface_1()),
                ));
            }
            VariableKind::Chained => {
                content.add_child(labeled(
                    "Requisição",
                    ChildView::new(&self.variable_request_editor).finish(),
                ));
                content.add_child(labeled(
                    "Caminho",
                    ChildView::new(&self.variable_path_editor).finish(),
                ));
                content.add_child(paragraph(
                    appearance,
                    "Requisição como pasta/arquivo (por exemplo auth/login) e caminho JSON como $.token ou $.data[0].id.",
                    11.,
                    theme.hint_text_color(theme.surface_1()),
                ));
            }
        }
        let mut actions = row().with_spacing(8.);
        actions.add_child(spacer());
        if form.original.is_some() {
            actions.add_child(button(
                appearance,
                ("variable-delete", 0),
                "Excluir",
                Some(Icon::Trash),
                ButtonKind::Outline,
                26.,
                true,
                ApiClientAction::DeleteVariable,
            ));
        }
        actions.add_child(button(
            appearance,
            ("variable-cancel", 0),
            "Cancelar",
            None,
            ButtonKind::Outline,
            26.,
            true,
            ApiClientAction::CancelVariable,
        ));
        actions.add_child(button(
            appearance,
            ("variable-save", 0),
            "Salvar variável",
            None,
            ButtonKind::Primary,
            26.,
            true,
            ApiClientAction::SaveVariable,
        ));
        content.add_child(actions.finish());
        Container::new(
            Container::new(content.finish())
                .with_uniform_padding(12.)
                .with_background(theme.surface_1())
                .with_border(Border::all(1.).with_border_fill(fg_overlay(theme, 15)))
                .with_corner_radius(radius(5.))
                .finish(),
        )
        .with_padding_left(16.)
        .with_padding_right(12.)
        .with_padding_top(10.)
        .finish()
    }
}
