//! Response half of the API client: status line, tabs and the read-only viewer.

use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::elements::new_scrollable::{ScrollableAppearance, SingleAxisConfig};
use warpui::elements::{
    Border, ChildView, Container, Element, Expanded, Fill as ElementFill, MainAxisAlignment,
    NewScrollable, ParentElement, ScrollbarWidth, Shrinkable,
};
use warpui::{AppContext, SingletonEntity};

use super::format;
use super::view::{ApiClientAction, ApiClientView, Exchange, ResponseTab, now};
use super::view_style::{
    ButtonKind, ERROR_TEXT, PASS_TEXT, button, by_width, column, fixed_height, icon, icon_button,
    label, mono, overline, paragraph, radius, rgb, row, spacer, status_colors, strong, tab,
    wrapping_row,
};
use crate::appearance::Appearance;

/// Below this width the header leaves out the time and the tabs may take two lines.
const NARROW_RESPONSE: f32 = 640.;

impl ApiClientView {
    pub(super) fn render_response(&self, app: &AppContext) -> Box<dyn Element> {
        if self.is_socket() {
            return self.render_messages(app);
        }
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let exchange = self.current_exchange();
        let mut content = column();
        content.add_child(by_width(
            NARROW_RESPONSE,
            self.response_header(appearance, exchange, true),
            self.response_header(appearance, exchange, false),
        ));
        let body: Box<dyn Element> = match exchange {
            _ if self.is_sending() => centered_message(
                appearance,
                Icon::Loading,
                "Enviando…",
                "Esc ou Cancelar interrompe a requisição.",
            ),
            None => centered_message(
                appearance,
                Icon::Play,
                "Nenhuma resposta ainda",
                "Envie a requisição com Ctrl+Enter para ver status, corpo, headers e testes.",
            ),
            Some(Exchange {
                result: Err(message),
                ..
            }) => error_panel(appearance, message),
            Some(exchange @ Exchange { result: Ok(_), .. }) => {
                let mut inner = column();
                inner.add_child(by_width(
                    NARROW_RESPONSE,
                    self.response_tabs(appearance, exchange, true),
                    self.response_tabs(appearance, exchange, false),
                ));
                inner.add_child(
                    Expanded::new(1., self.response_tab_body(appearance, exchange)).finish(),
                );
                inner.finish()
            }
        };
        content.add_child(Expanded::new(1., body).finish());
        Container::new(content.finish())
            .with_background(theme.background())
            .finish()
    }

    fn response_header(
        &self,
        appearance: &Appearance,
        exchange: Option<&Exchange>,
        narrow: bool,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let sub = theme.sub_text_color(theme.background());
        let mut bar = row().with_spacing(10.);
        bar.add_child(overline(appearance, "Resposta"));
        if let Some(Exchange {
            result: Ok(response),
            at,
            environment,
            ..
        }) = exchange
        {
            let (text, background) = status_colors(response.status);
            bar.add_child(
                Container::new(strong(appearance, response.status_line(), 11., text))
                    .with_padding_left(8.)
                    .with_padding_right(8.)
                    .with_padding_top(2.)
                    .with_padding_bottom(2.)
                    .with_background(Fill::Solid(background))
                    .with_corner_radius(radius(10.))
                    .finish(),
            );
            bar.add_child(mono(
                appearance,
                format::duration(response.elapsed_ms),
                11.,
                sub,
            ));
            bar.add_child(mono(appearance, format::body_size(response), 11., sub));
            if !narrow {
                bar.add_child(label(
                    appearance,
                    format!("{} · {}", format::relative_time(now(), *at), environment),
                    11.,
                    theme.hint_text_color(theme.background()),
                ));
            }
        }
        let mut below = None;
        match &self.toast {
            Some(toast) if narrow => {
                below = Some(paragraph(
                    appearance,
                    toast.clone(),
                    11.,
                    theme.main_text_color(theme.surface_2()),
                ));
                bar.add_child(spacer());
            }
            Some(toast) => {
                let toast = Container::new(label(
                    appearance,
                    toast.clone(),
                    11.,
                    theme.main_text_color(theme.surface_2()),
                ))
                .with_padding_left(8.)
                .with_padding_right(8.)
                .with_padding_top(3.)
                .with_padding_bottom(3.)
                .with_background(theme.surface_2())
                .with_corner_radius(radius(4.))
                .finish();
                let toast = row()
                    .with_main_axis_alignment(MainAxisAlignment::End)
                    .with_child(Shrinkable::new(1., toast).finish());
                bar.add_child(Expanded::new(1., toast.finish()).finish());
            }
            None => bar.add_child(spacer()),
        }
        if matches!(exchange, Some(Exchange { result: Ok(_), .. })) {
            bar.add_child(icon_button(
                theme,
                ("response-copy", 0),
                Icon::Copy,
                false,
                ApiClientAction::CopyResponse,
            ));
            bar.add_child(button(
                appearance,
                ("response-chat", 0),
                if narrow { "" } else { "Enviar para o chat" },
                Some(Icon::AgentMode),
                ButtonKind::Outline,
                24.,
                true,
                ApiClientAction::DeliverToChat,
            ));
        }
        let mut content = column();
        content.add_child(fixed_height(bar.finish(), 38.));
        if let Some(toast) = below {
            content.add_child(
                Container::new(toast)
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

    fn response_tabs(
        &self,
        appearance: &Appearance,
        exchange: &Exchange,
        narrow: bool,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let Ok(response) = &exchange.result else {
            return row().finish();
        };
        let cookies = response.cookies().len();
        let failed = exchange
            .assertions
            .iter()
            .filter(|result| !result.passed)
            .count();
        let tests_badge = (!exchange.assertions.is_empty()).then(|| {
            format!(
                "{}/{}",
                exchange.assertions.len() - failed,
                exchange.assertions.len()
            )
        });
        let tabs: [(ResponseTab, &str, Option<String>); 5] = [
            (ResponseTab::Body, "Corpo", None),
            (
                ResponseTab::Headers,
                "Headers",
                Some(response.headers.len().to_string()),
            ),
            (
                ResponseTab::Cookies,
                "Cookies",
                (cookies > 0).then(|| cookies.to_string()),
            ),
            (ResponseTab::Tests, "Testes", tests_badge),
            (ResponseTab::Timeline, "Linha do tempo", None),
        ];
        let mut items: Vec<Box<dyn Element>> = Vec::new();
        for (index, (response_tab, text, badge)) in tabs.into_iter().enumerate() {
            items.push(tab(
                appearance,
                ("response-tab", index as u64),
                text,
                self.response_tab == response_tab,
                badge,
                ApiClientAction::SelectResponseTab(response_tab),
            ));
        }
        if !narrow {
            items.push(spacer());
        }
        if self.response_tab == ResponseTab::Body && exchange.is_json {
            items.push(button(
                appearance,
                ("response-pretty", 0),
                "Formatado",
                None,
                if self.raw_body {
                    ButtonKind::Outline
                } else {
                    ButtonKind::OutlineOn
                },
                22.,
                self.raw_body,
                ApiClientAction::ToggleRawBody,
            ));
            items.push(
                Container::new(button(
                    appearance,
                    ("response-raw", 0),
                    "Bruto",
                    None,
                    if self.raw_body {
                        ButtonKind::OutlineOn
                    } else {
                        ButtonKind::Outline
                    },
                    22.,
                    !self.raw_body,
                    ApiClientAction::ToggleRawBody,
                ))
                .with_margin_left(4.)
                .finish(),
            );
        }
        let bar = if narrow {
            wrapping_row().with_children(items).finish()
        } else {
            row().with_children(items).finish()
        };
        Container::new(bar)
            .with_padding_left(16.)
            .with_padding_right(12.)
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish()
    }

    fn response_tab_body(&self, appearance: &Appearance, exchange: &Exchange) -> Box<dyn Element> {
        match self.response_tab {
            ResponseTab::Tests => self.assertion_list(appearance, exchange),
            ResponseTab::Body
            | ResponseTab::Headers
            | ResponseTab::Cookies
            | ResponseTab::Timeline => {
                Container::new(ChildView::new(&self.response_editor).finish())
                    .with_padding_left(8.)
                    .with_padding_top(4.)
                    .finish()
            }
        }
    }

    fn assertion_list(&self, appearance: &Appearance, exchange: &Exchange) -> Box<dyn Element> {
        let theme = appearance.theme();
        let mut list = column().with_spacing(6.);
        if exchange.assertions.is_empty() {
            list.add_child(paragraph(
                appearance,
                "Nenhum teste nesta requisição. Escreva verificações na aba Testes da requisição, uma por linha (por exemplo status == 200).",
                12.,
                theme.sub_text_color(theme.background()),
            ));
        }
        for result in &exchange.assertions {
            let (glyph, color) = if result.passed {
                (Icon::Check, rgb(PASS_TEXT))
            } else {
                (Icon::X, rgb(ERROR_TEXT))
            };
            let mut line = row().with_spacing(8.);
            line.add_child(icon(glyph, color, 13.));
            let assertion = mono(
                appearance,
                result.label.clone(),
                12.,
                theme.main_text_color(theme.background()),
            );
            if let Some(detail) = &result.detail {
                line.add_child(Shrinkable::new(1., assertion).finish());
                line.add_child(
                    Expanded::new(
                        1.,
                        label(
                            appearance,
                            detail.clone(),
                            11.,
                            theme.sub_text_color(theme.background()),
                        ),
                    )
                    .finish(),
                );
            } else {
                line.add_child(Expanded::new(1., assertion).finish());
            }
            list.add_child(fixed_height(line.finish(), 22.));
        }
        NewScrollable::vertical(
            SingleAxisConfig::Clipped {
                handle: self.tests_scroll.clone(),
                child: Container::new(list.finish())
                    .with_padding_left(16.)
                    .with_padding_right(12.)
                    .with_padding_top(10.)
                    .with_padding_bottom(10.)
                    .finish(),
            },
            theme.sub_text_color(theme.background()).into(),
            theme.font_color(theme.background()).into(),
            ElementFill::None,
        )
        .with_vertical_scrollbar(ScrollableAppearance::new(ScrollbarWidth::Auto, true))
        .finish()
    }
}

pub(super) fn centered_message(
    appearance: &Appearance,
    glyph: Icon,
    title: &str,
    detail: &str,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut content = column().with_spacing(6.);
    let mut heading = row().with_spacing(8.);
    heading.add_child(icon(glyph, theme.sub_text_color(theme.background()), 14.));
    heading.add_child(strong(
        appearance,
        title.to_owned(),
        13.,
        theme.main_text_color(theme.background()),
    ));
    content.add_child(heading.finish());
    content.add_child(paragraph(
        appearance,
        detail.to_owned(),
        12.,
        theme.sub_text_color(theme.background()),
    ));
    Container::new(content.finish())
        .with_padding_left(16.)
        .with_padding_right(16.)
        .with_padding_top(18.)
        .finish()
}

fn error_panel(appearance: &Appearance, message: &str) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut content = column().with_spacing(6.);
    let mut heading = row().with_spacing(8.);
    heading.add_child(icon(Icon::AlertTriangle, rgb(ERROR_TEXT), 14.));
    heading.add_child(strong(
        appearance,
        "A requisição falhou",
        13.,
        rgb(ERROR_TEXT),
    ));
    content.add_child(heading.finish());
    content.add_child(paragraph(
        appearance,
        message.to_owned(),
        12.,
        theme.main_text_color(theme.background()),
    ));
    Container::new(
        Container::new(content.finish())
            .with_uniform_padding(12.)
            .with_background(Fill::Solid(super::view_style::rgba(0xBC362A, 36)))
            .with_border(
                Border::all(1.)
                    .with_border_fill(Fill::Solid(super::view_style::rgba(0xBC362A, 120))),
            )
            .with_corner_radius(radius(5.))
            .finish(),
    )
    .with_uniform_padding(16.)
    .finish()
}
