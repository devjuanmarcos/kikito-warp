//! The screen a page is made to believe it is on. The settings end with the DevTools connection
//! that made them, so they go through the watcher's, which lasts as long as the agent's work.

use std::collections::HashMap;
use std::sync::Mutex;
use std::thread;

use serde_json::{Value, json};

use super::capture::LAYOUT_WAIT;
use super::{pretty, session, watch};
use crate::tools::{ToolResult, flag, string_arg};

/// Name, width, height, pixel ratio and whether it is a touch device.
const DEVICES: [(&str, u64, u64, f64, bool); 4] = [
    ("celular", 390, 844, 3., true),
    ("tablet", 820, 1180, 2., true),
    ("notebook", 1366, 768, 1., false),
    ("desktop", 1920, 1080, 1., false),
];

pub(super) fn device_names() -> Vec<&'static str> {
    DEVICES.iter().map(|(name, ..)| *name).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Metrics {
    width: u64,
    height: u64,
    scale: f64,
    mobile: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Screen {
    metrics: Option<Metrics>,
    theme: Option<String>,
    user_agent: Option<String>,
}

static SCREENS: Mutex<Option<HashMap<String, Screen>>> = Mutex::new(None);

fn screen_of(target: &str) -> Option<Screen> {
    SCREENS.lock().ok()?.as_ref()?.get(target).cloned()
}

fn keep(target: &str, screen: Screen) {
    if let Ok(mut screens) = SCREENS.lock() {
        screens
            .get_or_insert_default()
            .insert(target.to_owned(), screen);
    }
}

/// Gives the page that replaced `old` the same screen.
pub(super) fn carry(old: &str, new: &str) {
    if let Some(screen) = screen_of(old) {
        keep(new, screen);
    }
}

impl Screen {
    fn merged(&self, arguments: &Value) -> Result<Self, String> {
        if flag(arguments, "reset") {
            return Ok(Self::default());
        }
        let mut screen = self.clone();
        let device = string_arg(arguments, "device")
            .and_then(|name| DEVICES.iter().find(|(known, ..)| *known == name))
            .map(|(_, width, height, scale, mobile)| Metrics {
                width: *width,
                height: *height,
                scale: *scale,
                mobile: *mobile,
            });
        let sized = ["width", "height", "scale", "mobile"]
            .iter()
            .any(|name| !arguments[*name].is_null());
        if device.is_some() || sized {
            let mut metrics = device.or(screen.metrics).unwrap_or(Metrics {
                width: 1280,
                height: 800,
                scale: 1.,
                mobile: false,
            });
            metrics.width = arguments["width"].as_u64().unwrap_or(metrics.width);
            metrics.height = arguments["height"].as_u64().unwrap_or(metrics.height);
            metrics.scale = arguments["scale"].as_f64().unwrap_or(metrics.scale);
            metrics.mobile = arguments["mobile"].as_bool().unwrap_or(metrics.mobile);
            if !(200..=4000).contains(&metrics.width) || !(200..=4000).contains(&metrics.height) {
                return Err("width e height precisam ficar entre 200 e 4000".to_owned());
            }
            if !(0.5..=4.).contains(&metrics.scale) {
                return Err("scale precisa ficar entre 0.5 e 4".to_owned());
            }
            screen.metrics = Some(metrics);
        }
        if let Some(theme) = string_arg(arguments, "theme") {
            screen.theme = Some(theme.to_owned());
        }
        if let Some(user_agent) = string_arg(arguments, "user_agent") {
            screen.user_agent = Some(user_agent.to_owned());
        }
        if screen == *self && screen == Self::default() {
            return Err(
                "diga o que mudar: device, ou width e height, ou theme. Use reset para voltar ao \
                 normal."
                    .to_owned(),
            );
        }
        Ok(screen)
    }

    fn commands(&self) -> Vec<(&'static str, Value)> {
        let mut commands = Vec::new();
        match self.metrics {
            Some(metrics) => {
                // Chromium ignores a size equal to the last one this connection sent, even when
                // another connection has changed it since.
                for width in [metrics.width - 1, metrics.width] {
                    commands.push((
                        "Emulation.setDeviceMetricsOverride",
                        json!({
                            "width": width,
                            "height": metrics.height,
                            "deviceScaleFactor": metrics.scale,
                            "mobile": metrics.mobile,
                        }),
                    ));
                }
            }
            None => commands.push(("Emulation.clearDeviceMetricsOverride", json!({}))),
        }
        commands.push((
            "Emulation.setTouchEmulationEnabled",
            json!({ "enabled": self.metrics.is_some_and(|metrics| metrics.mobile) }),
        ));
        let features = match &self.theme {
            Some(theme) => json!([{ "name": "prefers-color-scheme", "value": theme }]),
            None => json!([]),
        };
        commands.push((
            "Emulation.setEmulatedMedia",
            json!({ "features": features }),
        ));
        commands.push((
            "Emulation.setUserAgentOverride",
            json!({ "userAgent": self.user_agent.as_deref().unwrap_or_default() }),
        ));
        commands
    }
}

/// What a new connection to `target` sends to keep the screen the agent chose.
pub(super) fn commands(target: &str) -> Vec<(&'static str, Value)> {
    screen_of(target)
        .filter(|screen| *screen != Screen::default())
        .map(|screen| screen.commands())
        .unwrap_or_default()
}

/// Puts back the screen the agent chose, after something else changed it for a moment.
pub(super) fn restore(target: &str) {
    if let Some(watcher) = watch::watcher(target) {
        for (method, params) in commands(target) {
            let _ = watcher.ask(method, params);
        }
    }
}

pub(crate) fn resize(arguments: &Value) -> ToolResult {
    let mut session = session(arguments)?;
    let target = session.target.id.clone();
    let screen = screen_of(&target).unwrap_or_default().merged(arguments)?;
    let watcher =
        watch::watcher(&target).ok_or("a página acabou de fechar; abra outra com browser_open")?;
    for (method, params) in screen.commands() {
        watcher.ask(method, params)?;
    }
    keep(&target, screen);
    thread::sleep(LAYOUT_WAIT);
    let mut info = session.page_info();
    info["screen"] = session.eval(
        "({ width: innerWidth, height: innerHeight, scale: devicePixelRatio, \
         touch: navigator.maxTouchPoints > 0, \
         theme: matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light' })",
    )?;
    pretty(&info)
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
