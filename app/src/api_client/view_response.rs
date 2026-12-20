//! Response half of the API client: status line, tabs and the read-only viewer.

use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::elements::new_scrollable::{ScrollableAppearance, SingleAxisConfig};
use warpui::elements::{
    Border, ChildView, Container, Element, Expanded, Fill as ElementFill, NewScrollable,
    ParentElement, ScrollbarWidth,
};
use warpui::{AppContext, SingletonEntity};

use super::format;
use super::view::{ApiClientAction, ApiClientView, Exchange, ResponseTab, now};
use super::view_style::{
    ButtonKind, ERROR_TEXT, PASS_TEXT, button, column, fixed_height, icon, icon_button, label,
    mono, overline, paragraph, radius, rgb, row, spacer, status_colors, strong, tab,
};
use crate::appearance::Appearance;

impl ApiClientView {
    pub(super) fn render_response(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let exchange = self.current_exchange();
        let mut content = column();
        content.add_child(self.response_header(appearance, exchange));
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
                inner.add_child(self.response_tabs(appearance, exchange));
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
            bar.add_child(mono(
                appearance,
                format::size(response.body.len()),
                11.,
                sub,
            ));
            bar.add_child(label(
                appearance,
                format!("{} · {}", format::relative_time(now(), *at), environment),
                11.,
                theme.hint_text_color(theme.background()),
            ));
        }
        bar.add_child(spacer());
        if let Some(toast) = &self.toast {
            bar.add_child(
                Container::new(label(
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
                .finish(),
            );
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
                "Enviar para o chat",
                Some(Icon::AgentMode),
                ButtonKind::Outline,
                24.,
                true,
                ApiClientAction::DeliverToChat,
            ));
        }
        Container::new(fixed_height(bar.finish(), 38.))
            .with_padding_left(16.)
            .with_padding_right(12.)
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish()
    }

    fn response_tabs(&self, appearance: &Appearance, exchange: &Exchange) -> Box<dyn Element> {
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
        let mut bar = row();
        for (index, (response_tab, text, badge)) in tabs.into_iter().enumerate() {
            bar.add_child(tab(
                appearance,
                ("response-tab", index as u64),
                text,
                self.response_tab == response_tab,
                badge,
                ApiClientAction::SelectResponseTab(response_tab),
            ));
        }
        bar.add_child(spacer());
        if self.response_tab == ResponseTab::Body && format::pretty_json(&response.text()).is_some()
        {
            bar.add_child(button(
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
            bar.add_child(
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
        Container::new(bar.finish())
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
            line.add_child(mono(
                appearance,
                result.label.clone(),
                12.,
                theme.main_text_color(theme.background()),
            ));
            if let Some(detail) = &result.detail {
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
                line.add_child(spacer());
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

fn centered_message(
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
