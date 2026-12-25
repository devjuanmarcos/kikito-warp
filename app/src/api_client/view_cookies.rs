//! Cookies tab of the request: what the environment in use keeps, without the values.

use pathfinder_color::ColorU;
use url::Url;
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::elements::new_scrollable::{ScrollableAppearance, SingleAxisConfig};
use warpui::elements::{
    Border, Container, Element, Expanded, Fill as ElementFill, NewScrollable, ParentElement,
    ScrollbarWidth,
};
use warpui::{AppContext, ViewContext};

use super::cookies::{CookieJar, CookieKey, StoredCookie};
use super::session::Session;
use super::storage;
use super::variables::REDACTED;
use super::view::{ApiClientAction, ApiClientView, now};
use super::view_auth::time_left;
use super::view_style::{
    ButtonKind, PASS_TEXT, button, by_width, column, fixed_height, fixed_width, icon_button, label,
    mono, overline, paragraph, radius, rgb, row, text_id, wrapping_row,
};
use crate::appearance::Appearance;

/// Below this width a row has only the name, the address and the button.
const NARROW_TABLE: f32 = 700.;
const COLUMNS: [(&str, f32); 5] = [
    ("Nome", 120.),
    ("Valor", 56.),
    ("Domínio", 150.),
    ("Caminho", 80.),
    ("Validade", 100.),
];
const ROW_HEIGHT: f32 = 30.;

fn pill(appearance: &Appearance, text: &str, color: ColorU) -> Box<dyn Element> {
    Container::new(label(appearance, text, 10., color))
        .with_padding_left(6.)
        .with_padding_right(6.)
        .with_padding_top(2.)
        .with_padding_bottom(2.)
        .with_margin_right(6.)
        .with_border(Border::all(1.).with_border_fill(Fill::Solid(color)))
        .with_corner_radius(radius(9.))
        .finish()
}

/// `domain` with the dot that tells it also reaches the subdomains.
fn shown_domain(cookie: &StoredCookie) -> String {
    if cookie.host_only {
        cookie.domain.clone()
    } else {
        format!(".{}", cookie.domain)
    }
}

impl ApiClientView {
    fn jar(&self) -> Option<&CookieJar> {
        self.cookies.get(&self.place()?)
    }

    pub(super) fn cookie_count(&self) -> usize {
        self.jar().map_or(0, |jar| jar.alive(now()).count())
    }

    /// Runs `change` on the cookies of the environment in use.
    fn change_cookies(
        &mut self,
        change: impl FnOnce(&Session) -> Result<(), String> + Send + 'static,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(session) = self.session() else {
            return;
        };
        let project = self.project_path.clone();
        ctx.spawn(
            async move {
                let result = change(&session);
                (result, storage::load_cookies(&project))
            },
            |view, (result, cookies), ctx| {
                view.cookies = cookies;
                if let Err(error) = result {
                    view.show_toast(error, ctx);
                }
                ctx.notify();
            },
        );
    }

    pub(super) fn clear_cookies(&mut self, ctx: &mut ViewContext<Self>) {
        self.change_cookies(Session::clear_cookies, ctx);
    }

    pub(super) fn remove_cookie(&mut self, key: CookieKey, ctx: &mut ViewContext<Self>) {
        self.change_cookies(move |session| session.remove_cookie(&key), ctx);
    }

    pub(super) fn cookies_tab(
        &self,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let sub = theme.sub_text_color(theme.background());
        let environment = self.active_environment_name();
        let now = now();
        let cookies: Vec<&StoredCookie> = self
            .jar()
            .map(|jar| jar.alive(now).collect())
            .unwrap_or_default();
        let mut content = column().with_spacing(8.);
        let mut top = row().with_spacing(8.);
        let text = if cookies.is_empty() {
            format!(
                "Nenhum cookie guardado em {environment}. Os que as respostas trouxerem ficam aqui e voltam nas próximas requisições."
            )
        } else {
            format!("Cookies guardados em {environment}. Cada ambiente tem os seus.")
        };
        top.add_child(Expanded::new(1., paragraph(appearance, text, 12., sub)).finish());
        if !cookies.is_empty() {
            top.add_child(button(
                appearance,
                ("cookies-clear", 0),
                "Limpar cookies",
                Some(Icon::Trash),
                ButtonKind::Outline,
                26.,
                true,
                ApiClientAction::ClearCookies,
            ));
        }
        content.add_child(top.finish());
        if !cookies.is_empty() {
            let address = self.url_editor.as_ref(app).buffer_text(app);
            let address = self
                .preview_scope(&self.active_environment)
                .substitute(address.trim())
                .text;
            let sent: Vec<CookieKey> = Url::parse(&address)
                .ok()
                .zip(self.jar())
                .map(|(url, jar)| jar.sent_to(&url, now).iter().map(|c| c.key()).collect())
                .unwrap_or_default();
            content.add_child(by_width(
                NARROW_TABLE,
                self.cookie_table(appearance, &cookies, &sent, now, true),
                self.cookie_table(appearance, &cookies, &sent, now, false),
            ));
        }
        content.add_child(paragraph(
            appearance,
            "Os valores ficam só neste computador. Um header Cookie escrito por você substitui estes.",
            11.,
            theme.hint_text_color(theme.background()),
        ));
        NewScrollable::vertical(
            SingleAxisConfig::Clipped {
                handle: self.cookies_scroll.clone(),
                child: Container::new(content.finish())
                    .with_padding_left(16.)
                    .with_padding_right(12.)
                    .with_padding_top(10.)
                    .with_padding_bottom(10.)
                    .finish(),
            },
            sub.into(),
            theme.font_color(theme.background()).into(),
            ElementFill::None,
        )
        .with_vertical_scrollbar(ScrollableAppearance::new(ScrollbarWidth::Auto, true))
        .finish()
    }

    fn cookie_table(
        &self,
        appearance: &Appearance,
        cookies: &[&StoredCookie],
        sent: &[CookieKey],
        now: i64,
        narrow: bool,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let main = theme.main_text_color(theme.background());
        let sub = theme.sub_text_color(theme.background());
        let mut table = column();
        if !narrow {
            let mut heading = row().with_spacing(10.);
            for (text, width) in COLUMNS {
                heading.add_child(fixed_width(overline(appearance, text), width));
            }
            table.add_child(fixed_height(heading.finish(), 24.));
        }
        for cookie in cookies {
            let key = cookie.key();
            let mut line = row().with_spacing(10.);
            let name = mono(appearance, cookie.name.clone(), 12., main);
            if narrow {
                let address = format!("{}{}", shown_domain(cookie), cookie.path);
                line.add_child(Expanded::new(1., name).finish());
                line.add_child(Expanded::new(1., mono(appearance, address, 11., sub)).finish());
            } else {
                let validity = match cookie.expires {
                    Some(expires) => time_left(expires - now),
                    None => "sem prazo".to_owned(),
                };
                let cells = [
                    name,
                    mono(appearance, REDACTED, 12., sub),
                    mono(appearance, shown_domain(cookie), 12., sub),
                    mono(appearance, cookie.path.clone(), 12., sub),
                    label(appearance, validity, 12., sub),
                ];
                for (cell, (_, width)) in cells.into_iter().zip(COLUMNS) {
                    line.add_child(fixed_width(cell, width));
                }
                let mut marks = wrapping_row();
                if sent.contains(&key) {
                    marks.add_child(pill(appearance, "enviado aqui", rgb(PASS_TEXT)));
                }
                if cookie.http_only {
                    marks.add_child(pill(appearance, "HttpOnly", sub.into()));
                }
                if cookie.secure {
                    marks.add_child(pill(appearance, "só HTTPS", sub.into()));
                }
                line.add_child(Expanded::new(1., marks.finish()).finish());
            }
            let id = text_id(&format!("{} {} {}", key.name, key.domain, key.path));
            line.add_child(icon_button(
                theme,
                ("cookie-remove", id),
                Icon::X,
                false,
                ApiClientAction::RemoveCookie(key),
            ));
            table.add_child(fixed_height(line.finish(), ROW_HEIGHT));
        }
        table.finish()
    }
}
