use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use settings::Setting as _;

use warpui::assets::asset_cache::AssetSource;
use warpui::clipboard::ClipboardContent;
use warpui::elements::{
    Border, CacheOption, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Element,
    Expanded, Flex, Hoverable, Image, MainAxisSize, MouseStateHandle, ParentElement, Radius, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::platform::{Cursor, GraphicsBackend};
use warpui::{
    AppContext, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle, WindowId,
};

use super::SettingsSection;
use super::kt_style::{
    ButtonKind, fg_overlay, group_title, outline, section_title, settings_box, settings_folder_row,
    settings_kv_row, settings_row, small_button, t_hint, t_sub,
};
use super::settings_page::{
    MatchData, PageType, SettingsPageEvent, SettingsPageMeta, SettingsPageViewHandle,
    SettingsWidget,
};
use crate::appearance::Appearance;
use crate::channel::{Channel, ChannelState};
use crate::settings::{GPUSettings, user_preferences_toml_file_path};
use crate::ui_components::icons::Icon;
use crate::window_settings::WindowSettings;

/// Public repository of the fork, the same URL `script/windows/bundle.ps1` ships as the installer's
/// product site for the OSS channel.
const REPOSITORY_URL: &str = "https://github.com/devjuanmarcos/kikito-warp";
const ICON_PATH: &str = "bundled/png/kikito-terminal-icon.png";
const ICON_SIZE: f32 = 56.;
const UNKNOWN_VERSION_LABEL: &str = "desenvolvimento";
const UNAVAILABLE: &str = "Indisponível";
const LICENSE_FILES: [&str; 2] = ["LICENSE-AGPL", "LICENSE-MIT"];

#[cfg(windows)]
const HOME_PLACEHOLDER: &str = "%USERPROFILE%";
#[cfg(not(windows))]
const HOME_PLACEHOLDER: &str = "~";

/// Facts about the running binary that are fixed at compile time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BuildInfo {
    /// `GIT_RELEASE_TAG` baked into the build, if any.
    pub(super) version: Option<&'static str>,
    pub(super) channel: Channel,
    /// `std::env::consts::OS`.
    pub(super) os: &'static str,
    /// `std::env::consts::ARCH`.
    pub(super) arch: &'static str,
    /// Short commit hash embedded by `app/build.rs`, with a `-dirty` suffix for uncommitted changes.
    pub(super) commit: Option<&'static str>,
    /// Commit date (`YYYY-MM-DD`) embedded by `app/build.rs`.
    pub(super) date: Option<&'static str>,
}

impl BuildInfo {
    pub(super) fn current() -> Self {
        Self {
            version: ChannelState::app_version(),
            channel: ChannelState::channel(),
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            commit: option_env!("KIKITO_GIT_COMMIT"),
            date: option_env!("KIKITO_BUILD_DATE"),
        }
    }

    pub(super) fn version_label(&self) -> &str {
        self.version.unwrap_or(UNKNOWN_VERSION_LABEL)
    }

    pub(super) fn platform_label(&self) -> String {
        format!("{} {}", os_label(self.os), arch_label(self.arch))
    }

    /// `versão · canal · plataforma · commit · data`, leaving out what the build did not embed.
    pub(super) fn summary_line(&self) -> String {
        let mut parts = vec![
            self.version_label().to_owned(),
            channel_label(self.channel).to_owned(),
            self.platform_label(),
        ];
        parts.extend(self.commit.map(str::to_owned));
        parts.extend(self.date.map(str::to_owned));
        parts.join(" · ")
    }

    /// The commit whose published source matches this build, without the `-dirty` marker.
    pub(super) fn source_commit(&self) -> Option<&str> {
        self.commit
            .map(|commit| commit.strip_suffix("-dirty").unwrap_or(commit))
    }
}

fn channel_label(channel: Channel) -> &'static str {
    match channel {
        Channel::Stable => "Estável",
        Channel::Preview => "Preview",
        Channel::Dev => "Dev",
        Channel::Local => "Local",
        Channel::Oss => "OSS",
        Channel::Integration => "Integração",
    }
}

fn os_label(os: &str) -> &str {
    match os {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        "freebsd" => "FreeBSD",
        other => other,
    }
}

fn arch_label(arch: &str) -> &str {
    match arch {
        "x86_64" => "x64",
        "aarch64" => "ARM64",
        "x86" => "x86",
        other => other,
    }
}

/// Runtime environment shown in the Diagnostics box and copied by "Copiar diagnóstico".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Diagnostics {
    pub(super) system: Option<String>,
    pub(super) graphics_backend: Option<String>,
    /// Version of the installed WebView2 Evergreen runtime.
    pub(super) webview2_version: Option<String>,
    /// Display scale of the window, in percent.
    pub(super) scale_percent: Option<u32>,
    pub(super) zoom_percent: u16,
    pub(super) data_profile: Option<String>,
}

impl Diagnostics {
    pub(super) fn rows(&self) -> Vec<(&'static str, String)> {
        let scale = self
            .scale_percent
            .map(|scale| format!("{scale}%"))
            .unwrap_or_else(|| UNAVAILABLE.to_owned());
        vec![
            (
                "Sistema",
                self.system
                    .clone()
                    .unwrap_or_else(|| UNAVAILABLE.to_owned()),
            ),
            (
                "Backend gráfico",
                self.graphics_backend
                    .clone()
                    .unwrap_or_else(|| UNAVAILABLE.to_owned()),
            ),
            (
                "Motor do navegador",
                match &self.webview2_version {
                    Some(version) => format!("WebView2 {version}"),
                    None => "WebView2 não detectado".to_owned(),
                },
            ),
            (
                "Escala e zoom",
                format!("{scale} · zoom {}%", self.zoom_percent),
            ),
            (
                "Perfil de dados",
                self.data_profile
                    .clone()
                    .unwrap_or_else(|| "Padrão".to_owned()),
            ),
        ]
    }
}

/// Plain-text report for bug reports. Paths under the home directory are written relative to it
/// so the user name does not leak.
pub(super) fn diagnostics_text(
    build: &BuildInfo,
    diagnostics: &Diagnostics,
    folders: &[(&str, Option<String>)],
) -> String {
    let mut lines = vec![
        "Kikito Terminal".to_owned(),
        format!("Versão: {}", build.version_label()),
        format!("Canal: {}", channel_label(build.channel)),
        format!("Plataforma: {}", build.platform_label()),
        format!("Commit: {}", build.commit.unwrap_or(UNAVAILABLE)),
        format!("Data do commit: {}", build.date.unwrap_or(UNAVAILABLE)),
    ];
    lines.extend(
        diagnostics
            .rows()
            .into_iter()
            .map(|(key, value)| format!("{key}: {value}")),
    );
    lines.push(String::new());
    lines.push("Pastas:".to_owned());
    lines.extend(
        folders
            .iter()
            .map(|(label, path)| format!("{label}: {}", path.as_deref().unwrap_or(UNAVAILABLE))),
    );
    lines.join("\n")
}

/// Renders `path` with the home directory replaced by [`HOME_PLACEHOLDER`].
pub(super) fn display_path(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home
        && let Ok(relative) = path.strip_prefix(home)
    {
        return if relative.as_os_str().is_empty() {
            HOME_PLACEHOLDER.to_owned()
        } else {
            format!("{HOME_PLACEHOLDER}{MAIN_SEPARATOR}{}", relative.display())
        };
    }
    path.display().to_string()
}

pub(super) fn releases_url() -> String {
    format!("{REPOSITORY_URL}/releases")
}

pub(super) fn issues_url() -> String {
    format!("{REPOSITORY_URL}/issues/new")
}

pub(super) fn license_url(file: &str) -> String {
    format!("{REPOSITORY_URL}/blob/HEAD/{file}")
}

/// The source tree of the commit this binary was built from, as the AGPL requires.
pub(super) fn source_code_url(build: &BuildInfo) -> String {
    match build.source_commit() {
        Some(commit) => format!("{REPOSITORY_URL}/tree/{commit}"),
        None => REPOSITORY_URL.to_owned(),
    }
}

/// The release page of this version's tag. Versions derived by `git describe` past a tag
/// (`<tag>-<n>-g<hash>`) or from a bare hash have no release, so they get the release list.
pub(super) fn release_notes_url(build: &BuildInfo) -> String {
    match build.version {
        Some(version) if is_exact_release_tag(version) => {
            format!("{REPOSITORY_URL}/releases/tag/{version}")
        }
        Some(_) | None => releases_url(),
    }
}

fn is_exact_release_tag(version: &str) -> bool {
    let is_hex = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_hexdigit());
    let mut parts = version.rsplitn(3, '-');
    let last = parts.next().unwrap_or_default();
    let middle = parts.next();
    let is_describe_suffix = middle
        .is_some_and(|count| !count.is_empty() && count.chars().all(|c| c.is_ascii_digit()))
        && last.strip_prefix('g').is_some_and(is_hex)
        && parts.next().is_some();
    version.starts_with('v') && !is_describe_suffix
}

/// Recognizes the `pv` registry value of an installed WebView2 runtime; Microsoft documents an
/// empty value or `0.0.0.0` as "not installed".
#[cfg(any(windows, test))]
pub(super) fn is_installed_webview2_version(version: &str) -> bool {
    let version = version.trim();
    !version.is_empty() && version != "0.0.0.0"
}

/// Reads the WebView2 Evergreen runtime version the way Microsoft documents its detection: the
/// per-machine EdgeUpdate client key first, then the per-user one.
#[cfg(windows)]
fn webview2_runtime_version() -> Option<String> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY};

    const CLIENT_KEY: &str =
        r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    [
        (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, KEY_READ),
    ]
    .into_iter()
    .find_map(|(hive, flags)| {
        let key = RegKey::predef(hive)
            .open_subkey_with_flags(CLIENT_KEY, flags)
            .ok()?;
        let version: String = key.get_value("pv").ok()?;
        is_installed_webview2_version(&version).then(|| version.trim().to_owned())
    })
}

#[cfg(not(windows))]
fn webview2_runtime_version() -> Option<String> {
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AboutFolder {
    Settings,
    Keybindings,
    Logs,
    LocalData,
    BrowserProfile,
}

impl AboutFolder {
    const ALL: [AboutFolder; 5] = [
        AboutFolder::Settings,
        AboutFolder::Keybindings,
        AboutFolder::Logs,
        AboutFolder::LocalData,
        AboutFolder::BrowserProfile,
    ];

    fn label(self) -> &'static str {
        match self {
            AboutFolder::Settings => "Configurações",
            AboutFolder::Keybindings => "Atalhos",
            AboutFolder::Logs => "Logs",
            AboutFolder::LocalData => "Dados locais",
            AboutFolder::BrowserProfile => "Perfil do navegador",
        }
    }

    /// The file or folder on disk; files are revealed through their parent folder.
    fn path(self) -> Option<PathBuf> {
        match self {
            AboutFolder::Settings => Some(user_preferences_toml_file_path()),
            AboutFolder::Keybindings => Some(crate::keyboard::keybinding_file_path()),
            AboutFolder::Logs => log_directory(),
            // Same base directory as the GUI's SQLite database (`persistence/sqlite.rs`) and the
            // embedded browser profile (`browser/native.rs`).
            AboutFolder::LocalData => Some(app_state_dir()),
            AboutFolder::BrowserProfile => Some(app_state_dir().join("browser").join("profile")),
        }
    }
}

fn app_state_dir() -> PathBuf {
    warp_core::paths::secure_state_dir().unwrap_or_else(warp_core::paths::state_dir)
}

#[cfg(not(target_family = "wasm"))]
fn log_directory() -> Option<PathBuf> {
    warp_logging::log_directory().ok()
}

#[cfg(target_family = "wasm")]
fn log_directory() -> Option<PathBuf> {
    None
}

fn folder_display_paths() -> Vec<(&'static str, Option<String>)> {
    let home = dirs::home_dir();
    AboutFolder::ALL
        .into_iter()
        .map(|folder| {
            (
                folder.label(),
                folder
                    .path()
                    .map(|path| display_path(&path, home.as_deref())),
            )
        })
        .collect()
}

#[derive(Clone, Debug)]
pub enum AboutPageAction {
    CopyDiagnostics,
    OpenFolder(AboutFolder),
    OpenUrl(String),
    OpenLicenses,
}

pub struct AboutPageView {
    page: PageType<Self>,
    window_id: WindowId,
    webview2_version: Option<String>,
}

impl AboutPageView {
    pub fn new(ctx: &mut ViewContext<AboutPageView>) -> Self {
        AboutPageView {
            page: PageType::new_monolith(AboutPageWidget::default(), None, true),
            window_id: ctx.window_id(),
            webview2_version: webview2_runtime_version(),
        }
    }

    fn diagnostics(&self, app: &AppContext) -> Diagnostics {
        let window = app.windows().platform_window(self.window_id);
        let effective_backend = window
            .as_ref()
            .map(|window| window.graphics_backend())
            .filter(|backend| *backend != GraphicsBackend::Empty);
        let preferred_backend = *GPUSettings::as_ref(app).preferred_backend.value();
        let graphics_backend = effective_backend.map(|backend| match preferred_backend {
            Some(preferred) if preferred != backend => format!(
                "{} (preferido: {})",
                backend.to_label(),
                preferred.to_label()
            ),
            Some(_) | None => backend.to_label().to_owned(),
        });
        Diagnostics {
            system: crate::system::long_os_version(app),
            graphics_backend,
            webview2_version: self.webview2_version.clone(),
            scale_percent: window
                .as_ref()
                .map(|window| (window.backing_scale_factor() * 100.).round() as u32),
            zoom_percent: *WindowSettings::as_ref(app).zoom_level.value(),
            data_profile: ChannelState::data_profile(),
        }
    }

    fn open_folder(&self, folder: AboutFolder, ctx: &mut ViewContext<Self>) {
        // A folder that was never created (e.g. no custom keybindings yet) opens its nearest
        // existing parent instead of doing nothing.
        let Some(target) = folder
            .path()
            .and_then(|path| path.ancestors().find(|p| p.exists()).map(Path::to_path_buf))
        else {
            return;
        };
        ctx.open_file_path_in_explorer(&target);
    }
}

impl Entity for AboutPageView {
    type Event = SettingsPageEvent;
}

impl TypedActionView for AboutPageView {
    type Action = AboutPageAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            AboutPageAction::CopyDiagnostics => {
                let text = diagnostics_text(
                    &BuildInfo::current(),
                    &self.diagnostics(ctx),
                    &folder_display_paths(),
                );
                ctx.clipboard().write(ClipboardContent::plain_text(text));
            }
            AboutPageAction::OpenFolder(folder) => self.open_folder(*folder, ctx),
            AboutPageAction::OpenUrl(url) => ctx.open_url(url),
            AboutPageAction::OpenLicenses => {
                for file in LICENSE_FILES {
                    ctx.open_url(&license_url(file));
                }
            }
        }
    }
}

impl View for AboutPageView {
    fn ui_name() -> &'static str {
        "AboutPage"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        self.page.render(self, app)
    }
}

#[derive(Default)]
struct AboutPageWidget {
    copy_diagnostics: MouseStateHandle,
    view_releases: MouseStateHandle,
    open_folder: [MouseStateHandle; 5],
    source_code: MouseStateHandle,
    licenses: MouseStateHandle,
    links: [MouseStateHandle; 3],
}

impl AboutPageWidget {
    fn render_header(&self, build: &BuildInfo, appearance: &Appearance) -> Box<dyn Element> {
        let icon = ConstrainedBox::new(
            Image::new(
                AssetSource::Bundled { path: ICON_PATH },
                CacheOption::BySize,
            )
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(12.)))
            .finish(),
        )
        .with_width(ICON_SIZE)
        .with_height(ICON_SIZE)
        .finish();
        let identity = Flex::column()
            .with_spacing(4.)
            .with_child(section_title("Kikito Terminal", appearance))
            .with_child(
                Text::new_inline(
                    build.summary_line(),
                    appearance.monospace_font_family(),
                    12.,
                )
                .with_color(t_sub(appearance.theme()).into_solid())
                .finish(),
            )
            .finish();
        let copy = small_button(
            "Copiar diagnóstico",
            Some(Icon::Copy),
            ButtonKind::Outline,
            self.copy_diagnostics.clone(),
            |ctx| ctx.dispatch_typed_action(AboutPageAction::CopyDiagnostics),
            appearance,
        );
        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(16.)
            .with_child(icon)
            .with_child(Expanded::new(1., identity).finish())
            .with_child(copy)
            .finish()
    }

    fn render_update_notice(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let color = t_sub(theme);
        let icon = ConstrainedBox::new(Icon::Info.to_warpui_icon(color).finish())
            .with_width(14.)
            .with_height(14.)
            .finish();
        let text = Text::new(
            "Esta versão não se atualiza sozinha. Novas versões saem no repositório do projeto."
                .to_owned(),
            appearance.ui_font_family(),
            12.,
        )
        .with_color(color.into_solid())
        .finish();
        let button = small_button(
            "Ver versões",
            None,
            ButtonKind::Naked,
            self.view_releases.clone(),
            |ctx| ctx.dispatch_typed_action(AboutPageAction::OpenUrl(releases_url())),
            appearance,
        );
        Container::new(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.)
                .with_child(icon)
                .with_child(Expanded::new(1., text).finish())
                .with_child(button)
                .finish(),
        )
        .with_vertical_padding(10.)
        .with_horizontal_padding(12.)
        .with_border(Border::all(1.).with_border_fill(outline(theme)))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
        .with_background(fg_overlay(theme, 5))
        .finish()
    }

    fn render_diagnostics(
        &self,
        diagnostics: &Diagnostics,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let rows = diagnostics
            .rows()
            .into_iter()
            .map(|(key, value)| settings_kv_row(key, &value, appearance))
            .collect();
        group("Diagnóstico", settings_box(rows, appearance), appearance)
    }

    fn render_folders(&self, appearance: &Appearance) -> Box<dyn Element> {
        let rows = AboutFolder::ALL
            .into_iter()
            .zip(folder_display_paths())
            .zip(&self.open_folder)
            .map(|((folder, (label, path)), mouse_state)| {
                let open = small_button(
                    "Abrir",
                    None,
                    ButtonKind::Naked,
                    mouse_state.clone(),
                    move |ctx| ctx.dispatch_typed_action(AboutPageAction::OpenFolder(folder)),
                    appearance,
                );
                settings_folder_row(
                    label,
                    path.as_deref().unwrap_or(UNAVAILABLE),
                    open,
                    appearance,
                )
            })
            .collect();
        group("Pastas", settings_box(rows, appearance), appearance)
    }

    fn render_licenses(&self, build: &BuildInfo, appearance: &Appearance) -> Box<dyn Element> {
        let source_url = source_code_url(build);
        let source = small_button(
            "Código-fonte",
            None,
            ButtonKind::Outline,
            self.source_code.clone(),
            move |ctx| ctx.dispatch_typed_action(AboutPageAction::OpenUrl(source_url.clone())),
            appearance,
        );
        let licenses = small_button(
            "Licenças",
            None,
            ButtonKind::Naked,
            self.licenses.clone(),
            |ctx| ctx.dispatch_typed_action(AboutPageAction::OpenLicenses),
            appearance,
        );
        let license_actions = Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(source)
            .with_child(licenses)
            .finish();
        let rows = vec![
            settings_row(
                "Código aberto sob AGPL-3.0 e MIT",
                Some(
                    "Você pode obter o código-fonte desta versão, inclusive as modificações do \
                     Kikito.",
                ),
                Some(license_actions),
                appearance,
            ),
            settings_row(
                "Baseado no Warp",
                Some(
                    "Projeto original de Denver Technologies, Inc., distribuído sob as mesmas \
                     licenças.",
                ),
                // No third-party license report ships with the app yet.
                Some(disabled_button("Componentes de terceiros", appearance)),
                appearance,
            ),
        ];
        group(
            "Licença e créditos",
            settings_box(rows, appearance),
            appearance,
        )
    }

    fn render_links(&self, build: &BuildInfo, appearance: &Appearance) -> Box<dyn Element> {
        let links = [
            ("Relatar um problema", issues_url()),
            ("Repositório", REPOSITORY_URL.to_owned()),
            ("Notas da versão", release_notes_url(build)),
        ];
        Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_spacing(16.)
            .with_children(
                links
                    .into_iter()
                    .zip(&self.links)
                    .map(|((label, url), mouse_state)| {
                        link(label, url, mouse_state.clone(), appearance)
                    }),
            )
            .finish()
    }
}

fn group(title: &str, content: Box<dyn Element>, appearance: &Appearance) -> Box<dyn Element> {
    Flex::column()
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(8.)
        .with_child(group_title(title, appearance))
        .with_child(content)
        .finish()
}

fn link(
    label: &str,
    url: String,
    mouse_state: MouseStateHandle,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    Hoverable::new(mouse_state, |mouse| {
        let color = if mouse.is_mouse_over_element() {
            theme.accent().with_opacity(85)
        } else {
            theme.accent()
        };
        Text::new_inline(label.to_owned(), appearance.ui_font_family(), 12.)
            .with_color(color.into_solid())
            .finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(AboutPageAction::OpenUrl(url.clone())))
    .finish()
}

/// A small naked button with no action, for links whose target does not exist yet.
fn disabled_button(label: &str, appearance: &Appearance) -> Box<dyn Element> {
    let text = Text::new_inline(label.to_owned(), appearance.ui_font_family(), 12.)
        .with_color(t_hint(appearance.theme()).into_solid())
        .with_style(Properties::default().weight(Weight::Medium))
        .finish();
    ConstrainedBox::new(Container::new(text).with_horizontal_padding(8.).finish())
        .with_height(24.)
        .finish()
}

impl SettingsWidget for AboutPageWidget {
    type View = AboutPageView;

    fn search_terms(&self) -> &str {
        "sobre about kikito terminal versão version diagnóstico pastas logs licença créditos \
         código-fonte repositório"
    }

    fn render(
        &self,
        view: &AboutPageView,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let build = BuildInfo::current();
        let diagnostics = view.diagnostics(app);
        let columns = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_spacing(16.)
            .with_child(
                Expanded::new(1., self.render_diagnostics(&diagnostics, appearance)).finish(),
            )
            .with_child(Expanded::new(1., self.render_folders(appearance)).finish())
            .finish();
        Container::new(
            Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_spacing(16.)
                .with_child(self.render_header(&build, appearance))
                .with_child(self.render_update_notice(appearance))
                .with_child(columns)
                .with_child(self.render_licenses(&build, appearance))
                .with_child(self.render_links(&build, appearance))
                .finish(),
        )
        .with_padding_top(8.)
        .finish()
    }
}

impl SettingsPageMeta for AboutPageView {
    fn section() -> SettingsSection {
        SettingsSection::About
    }

    fn should_render(&self, _ctx: &AppContext) -> bool {
        true
    }

    fn update_filter(&mut self, query: &str, ctx: &mut ViewContext<Self>) -> MatchData {
        self.page.update_filter(query, ctx)
    }

    fn scroll_to_widget(&mut self, widget_id: &'static str) {
        self.page.scroll_to_widget(widget_id)
    }

    fn clear_highlighted_widget(&mut self) {
        self.page.clear_highlighted_widget();
    }
}

impl From<ViewHandle<AboutPageView>> for SettingsPageViewHandle {
    fn from(view_handle: ViewHandle<AboutPageView>) -> Self {
        SettingsPageViewHandle::About(view_handle)
    }
}

#[cfg(test)]
#[path = "about_page_tests.rs"]
mod tests;
