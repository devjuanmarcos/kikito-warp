//! The Kikito MCP block at the top of the "Agentes" settings page: server status, copyable client
//! configuration for Claude Code and Codex, and the list of active agent connections.

use warp_core::ui::theme::Fill;
use warpui::clipboard::ClipboardContent;
use warpui::elements::{
    Border, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Element, Expanded, Flex,
    MainAxisAlignment, MainAxisSize, MouseStateHandle, ParentElement, Radius, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::{AppContext, ViewContext};

use super::cli_agents_page::{CLIAgentsPageAction, CLIAgentsPageView};
use super::kt_style::{
    ButtonKind, TagTone, fg_overlay, group_title, outline, settings_box, settings_row,
    small_button, status_dot, t_hint, t_main, t_sub, tag,
};
use super::settings_page::SettingsWidget;
use crate::appearance::Appearance;
use crate::ui_components::icons::Icon;

/// Name the Kikito server is registered under in each client's MCP configuration.
const SERVER_NAME: &str = "kikito";
const SERVER_COMMAND: &str = "kikito-browser";
const CLIENT_CARD_MIN_HEIGHT: f32 = 180.;

/// An MCP client the page knows how to configure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpClient {
    ClaudeCode,
    Codex,
}

impl McpClient {
    fn name(self) -> &'static str {
        match self {
            McpClient::ClaudeCode => "Claude Code",
            McpClient::Codex => "Codex",
        }
    }

    fn badge(self) -> &'static str {
        match self {
            McpClient::ClaudeCode => "CC",
            McpClient::Codex => "CX",
        }
    }

    fn config_location(self) -> &'static str {
        match self {
            McpClient::ClaudeCode => "Grava em .mcp.json",
            McpClient::Codex => "Vai em ~/.codex/config.toml",
        }
    }

    fn copy_label(self) -> &'static str {
        match self {
            McpClient::ClaudeCode => "Copiar comando",
            McpClient::Codex => "Copiar configuração",
        }
    }

    /// Text copied to the clipboard. It never carries a token: the agent inherits the project and
    /// terminal of the process that launched it.
    pub(super) fn snippet(self) -> String {
        match self {
            McpClient::ClaudeCode => {
                format!("claude mcp add {SERVER_NAME} -- {SERVER_COMMAND} mcp")
            }
            McpClient::Codex => format!(
                "[mcp_servers.{SERVER_NAME}]\ncommand = \"{SERVER_COMMAND}\"\nargs = [\"mcp\"]"
            ),
        }
    }
}

/// Whether this build publishes the local control plane the MCP server talks to.
pub(super) fn mcp_server_available() -> bool {
    cfg!(any(unix, windows))
}

pub(super) fn copy_snippet(client: McpClient, ctx: &mut ViewContext<CLIAgentsPageView>) {
    ctx.clipboard()
        .write(ClipboardContent::plain_text(client.snippet()));
}

#[derive(Default)]
pub(super) struct AgentsMcpWidget {
    copy_claude_code: MouseStateHandle,
    copy_codex: MouseStateHandle,
}

impl AgentsMcpWidget {
    fn render_server(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let available = mcp_server_available();
        let (dot, title, status) = if available {
            (
                theme.ui_green_color(),
                "Servidor MCP do Kikito pronto",
                tag("Nenhum conectado", TagTone::Neutral, appearance),
            )
        } else {
            (
                theme.ui_yellow_color(),
                "Servidor MCP do Kikito ainda não disponível no Windows",
                tag("Indisponível", TagTone::Warn, appearance),
            )
        };
        let text = Flex::column()
            .with_child(
                Text::new_inline(title.to_owned(), appearance.ui_font_family(), 13.)
                    .with_color(t_main(theme).into_solid())
                    .with_style(Properties::default().weight(Weight::Semibold))
                    .finish(),
            )
            .with_child(
                Container::new(
                    Text::new_inline(
                        format!("{SERVER_COMMAND} mcp · stdio · um processo por agente"),
                        appearance.monospace_font_family(),
                        11.,
                    )
                    .with_color(t_sub(theme).into_solid())
                    .finish(),
                )
                .with_padding_top(2.)
                .finish(),
            )
            .finish();
        let status_row = ConstrainedBox::new(
            Container::new(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(12.)
                    .with_child(status_dot(Fill::Solid(dot)))
                    .with_child(Expanded::new(1., text).finish())
                    .with_child(status)
                    .finish(),
            )
            .with_vertical_padding(10.)
            .with_horizontal_padding(14.)
            .finish(),
        )
        .with_min_height(56.)
        .finish();

        let detail = if available {
            settings_row(
                "Acesso dos agentes",
                Some(
                    "Cada agente enxerga só o projeto e o terminal de onde foi aberto, e pede \
                     controle de uma aba antes de agir nela.",
                ),
                None,
                appearance,
            )
        } else {
            settings_row(
                "O que falta",
                Some(
                    "O canal de controle local que o servidor usa ainda não é publicado no \
                     Windows. A configuração abaixo já é a definitiva e passa a funcionar quando \
                     ele sair.",
                ),
                None,
                appearance,
            )
        };
        settings_box(vec![status_row, detail], appearance)
    }

    fn render_client_card(
        &self,
        client: McpClient,
        mouse_state: MouseStateHandle,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let badge = ConstrainedBox::new(
            Container::new(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_main_axis_alignment(MainAxisAlignment::Center)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(
                        Text::new_inline(
                            client.badge().to_owned(),
                            appearance.ui_font_family(),
                            12.,
                        )
                        .with_color(t_main(theme).into_solid())
                        .with_style(Properties::default().weight(Weight::Bold))
                        .finish(),
                    )
                    .finish(),
            )
            .with_background(fg_overlay(theme, 12))
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
            .finish(),
        )
        .with_width(28.)
        .with_height(28.)
        .finish();
        let heading_text = Flex::column()
            .with_child(
                Text::new_inline(client.name().to_owned(), appearance.ui_font_family(), 13.)
                    .with_color(t_main(theme).into_solid())
                    .with_style(Properties::default().weight(Weight::Semibold))
                    .finish(),
            )
            .with_child(
                Container::new(
                    Text::new_inline(
                        client.config_location().to_owned(),
                        appearance.ui_font_family(),
                        11.,
                    )
                    .with_color(t_sub(theme).into_solid())
                    .finish(),
                )
                .with_padding_top(2.)
                .finish(),
            )
            .finish();
        let status = if mcp_server_available() {
            tag("Pronto para configurar", TagTone::Neutral, appearance)
        } else {
            tag("Aguardando servidor", TagTone::Warn, appearance)
        };
        let heading = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(10.)
            .with_child(badge)
            .with_child(Expanded::new(1., heading_text).finish())
            .with_child(status)
            .finish();
        let copy = small_button(
            client.copy_label(),
            Some(Icon::Copy),
            ButtonKind::Primary,
            mouse_state,
            move |ctx| ctx.dispatch_typed_action(CLIAgentsPageAction::CopyMcpSnippet(client)),
            appearance,
        );
        let actions = Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_child(copy)
            .finish();
        let card = Container::new(
            Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_spacing(10.)
                .with_child(heading)
                .with_child(code_lines(&client.snippet(), appearance))
                .with_child(actions)
                .finish(),
        )
        .with_uniform_padding(14.)
        .with_background(fg_overlay(theme, 5))
        .with_border(Border::all(1.).with_border_fill(outline(theme)))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
        .finish();
        // Both cards share the height of the tallest one (Codex's three-line snippet), like the
        // two-column grid in the design.
        ConstrainedBox::new(card)
            .with_min_height(CLIENT_CARD_MIN_HEIGHT)
            .finish()
    }

    fn render_clients(&self, appearance: &Appearance) -> Box<dyn Element> {
        let cards = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(12.)
            .with_child(
                Expanded::new(
                    1.,
                    self.render_client_card(
                        McpClient::ClaudeCode,
                        self.copy_claude_code.clone(),
                        appearance,
                    ),
                )
                .finish(),
            )
            .with_child(
                Expanded::new(
                    1.,
                    self.render_client_card(McpClient::Codex, self.copy_codex.clone(), appearance),
                )
                .finish(),
            )
            .finish();
        let hint = Text::new_inline(
            "Nenhum token entra no texto copiado. O agente herda o projeto e o terminal do \
             processo que o abriu."
                .to_owned(),
            appearance.ui_font_family(),
            11.,
        )
        .with_color(t_hint(appearance.theme()).into_solid())
        .finish();
        group("Conectar um cliente", vec![cards, hint], appearance)
    }

    fn render_connections(&self, appearance: &Appearance) -> Box<dyn Element> {
        let body = settings_box(
            vec![settings_row(
                "Nenhuma conexão ativa",
                Some(
                    "Cada agente conectado aparece aqui com o terminal de onde veio, as abas que \
                     controla e a opção de revogar.",
                ),
                None,
                appearance,
            )],
            appearance,
        );
        group("Conexões ativas", vec![body], appearance)
    }
}

fn group(
    title: &str,
    children: Vec<Box<dyn Element>>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    Flex::column()
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(8.)
        .with_child(group_title(title, appearance))
        .with_children(children)
        .finish()
}

/// `.code` block that keeps the snippet's line breaks.
fn code_lines(text: &str, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let lines = Flex::column().with_children(text.lines().map(|line| {
        Text::new_inline(line.to_owned(), appearance.monospace_font_family(), 11.)
            .with_color(t_sub(theme).into_solid())
            .with_line_height_ratio(18. / 11.)
            .finish()
    }));
    Container::new(lines.finish())
        .with_vertical_padding(10.)
        .with_horizontal_padding(12.)
        .with_background(theme.background())
        .with_border(Border::all(1.).with_border_fill(outline(theme)))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
        .finish()
}

impl SettingsWidget for AgentsMcpWidget {
    type View = CLIAgentsPageView;

    fn search_terms(&self) -> &str {
        "mcp servidor server claude code codex conectar connect agente agent kikito-browser \
         config.toml mcp.json conexões"
    }

    fn render(
        &self,
        _view: &CLIAgentsPageView,
        appearance: &Appearance,
        _app: &AppContext,
    ) -> Box<dyn Element> {
        Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(20.)
            .with_child(self.render_server(appearance))
            .with_child(self.render_clients(appearance))
            .with_child(self.render_connections(appearance))
            .finish()
    }
}

#[cfg(test)]
#[path = "agents_mcp_tests.rs"]
mod tests;
