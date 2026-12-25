//! Screenshots of a page.

use std::io::Cursor;
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use image::{ImageFormat, RgbaImage, imageops};
use serde_json::{Value, json};

use super::{
    Session, has_element, heavy, is_apart, locate_element, pages, screen, session,
    target_expression,
};
use crate::tools::{Content, RichResult, flag};

/// Tallest full-page capture, in device pixels; longer pages are scaled down to fit.
const MAX_CAPTURE_HEIGHT: u32 = 8000;
const SCREENSHOT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a page takes to lay itself out for another screen size.
pub(super) const LAYOUT_WAIT: Duration = Duration::from_millis(400);

fn is_visible(session: &mut Session) -> Result<bool, String> {
    Ok(session.eval("document.visibilityState")? == json!("visible"))
}

/// Chromium only paints pages that run as visible, so a capture of a sleeping one never completes.
/// Kikito can run them so without showing them.
fn ensure_visible(session: &mut Session, arguments: &Value) -> Result<(), String> {
    if is_visible(session)? {
        return Ok(());
    }
    let woken = if is_apart(arguments, &session.target.id) {
        session.call("Page.bringToFront", json!({})).map(|_| ())
    } else {
        pages::wake_again(&session.target.id)
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    while woken.is_ok() && Instant::now() < deadline {
        if is_visible(session)? {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(50));
    }
    Err(format!(
        "a página está parada em segundo plano e não acordou, então não dá para capturá-la. Tente \
         de novo, ou mostre a aba ao usuário com browser_show.{}",
        woken
            .err()
            .map(|error| format!(" Motivo: {error}"))
            .unwrap_or_default()
    ))
}

fn capture_viewport(session: &mut Session) -> Result<RgbaImage, String> {
    let result = session.call_within(
        "Page.captureScreenshot",
        json!({ "format": "png" }),
        SCREENSHOT_TIMEOUT,
    )?;
    let data = result["data"]
        .as_str()
        .ok_or("o DevTools não devolveu a imagem")?;
    let bytes = BASE64
        .decode(data)
        .map_err(|err| format!("imagem inválida: {err}"))?;
    image::load_from_memory_with_format(&bytes, ImageFormat::Png)
        .map(|image| image.to_rgba8())
        .map_err(|err| format!("imagem inválida: {err}"))
}

/// Limits of the stitched image, whose height the page controls: 4 bytes per pixel, and one
/// capture per viewport.
const MAX_STITCHED_PIXELS: f64 = 64_000_000.;
const MAX_CAPTURES: f64 = 60.;

/// How much of `total` CSS pixels a full-page capture covers, given its first `shot`.
fn capture_height(total: f64, viewport: f64, shot: (u32, u32)) -> f64 {
    let (width, height) = (f64::from(shot.0.max(1)), f64::from(shot.1.max(1)));
    let scale = height / viewport;
    let by_pixels = (MAX_STITCHED_PIXELS / width / scale).max(viewport);
    total.min(viewport * MAX_CAPTURES).min(by_pixels)
}

/// Scrolls through the page one viewport at a time and stacks the captures, because
/// `captureBeyondViewport` never completes in a composited WebView2. Also returns whether the end
/// of a very tall page was left out.
fn capture_full_page(session: &mut Session) -> Result<(RgbaImage, bool), String> {
    let metrics = session.eval(
        "({ height: innerHeight, total: Math.max(document.documentElement.scrollHeight, \
         document.body ? document.body.scrollHeight : 0), start: scrollY })",
    )?;
    let viewport = metrics["height"]
        .as_f64()
        .filter(|h| *h > 0.)
        .ok_or("viewport sem altura")?;
    let page_height = metrics["total"].as_f64().unwrap_or(viewport).max(viewport);
    let mut total = page_height;
    let start = metrics["start"].as_f64().unwrap_or(0.);
    let mut canvas: Option<RgbaImage> = None;
    let mut scale = 1.;
    let mut offset = 0.;
    let result = (|| {
        while offset < total {
            let scrolled = session.eval(&format!("(scrollTo(0, {offset}), scrollY)"))?;
            thread::sleep(Duration::from_millis(250));
            let actual = scrolled.as_f64().unwrap_or(offset);
            let shot = capture_viewport(session)?;
            scale = f64::from(shot.height()) / viewport;
            let canvas = canvas.get_or_insert_with(|| {
                total = capture_height(page_height, viewport, shot.dimensions());
                RgbaImage::new(shot.width(), (total * scale).ceil() as u32)
            });
            // The last viewport stops at the bottom and repeats rows already captured.
            let skip = ((offset - actual).max(0.) * scale).round() as u32;
            let top = (offset * scale).round() as i64;
            let rows = imageops::crop_imm(
                &shot,
                0,
                skip.min(shot.height()),
                shot.width(),
                shot.height().saturating_sub(skip),
            )
            .to_image();
            imageops::replace(canvas, &rows, 0, top);
            offset += viewport;
        }
        Ok::<(), String>(())
    })();
    let _ = session.eval(&format!("scrollTo(0, {start})"));
    result?;
    let canvas = canvas.ok_or("página vazia")?;
    let cut = total < page_height;
    if canvas.height() <= MAX_CAPTURE_HEIGHT {
        return Ok((canvas, cut));
    }
    let width = (f64::from(canvas.width()) * f64::from(MAX_CAPTURE_HEIGHT)
        / f64::from(canvas.height()))
    .round() as u32;
    let resized = imageops::resize(
        &canvas,
        width.max(1),
        MAX_CAPTURE_HEIGHT,
        imageops::FilterType::Triangle,
    );
    Ok((resized, cut))
}

/// The visible part of `element`, and whether some of it did not fit on screen.
fn capture_element(session: &mut Session, element: &str) -> Result<(RgbaImage, bool), String> {
    let place = locate_element(session, element)?;
    let shot = capture_viewport(session)?;
    let scale = f64::from(shot.width()) / place.view.0.max(1.);
    let area = crop_area(&place.area, place.view, scale)
        .ok_or("o elemento está fora da área visível da página")?;
    let cut = place.area.2 > place.view.0 + 1. || place.area.3 > place.view.1 + 1.;
    let (x, y, width, height) = area;
    Ok((
        imageops::crop_imm(&shot, x, y, width, height).to_image(),
        cut,
    ))
}

/// The part of the element at `(left, top, width, height)` inside the view, in image pixels.
fn crop_area(
    (left, top, width, height): &(f64, f64, f64, f64),
    view: (f64, f64),
    scale: f64,
) -> Option<(u32, u32, u32, u32)> {
    let (x0, y0) = (left.max(0.), top.max(0.));
    let (x1, y1) = ((left + width).min(view.0), (top + height).min(view.1));
    let pixels = |value: f64| (value * scale).round() as u32;
    (x1 > x0 && y1 > y0).then(|| {
        (
            pixels(x0),
            pixels(y0),
            pixels(x1 - x0).max(1),
            pixels(y1 - y0).max(1),
        )
    })
}

/// The screen to simulate, or `None` for the tab's own size.
fn simulated_screen(arguments: &Value) -> Result<Option<(u64, u64, bool)>, String> {
    let mobile = flag(arguments, "mobile");
    let (width, height) = (arguments["width"].as_u64(), arguments["height"].as_u64());
    let (width, height) = match (width, height, mobile) {
        (None, None, false) => return Ok(None),
        (None, None, true) => (390, 844),
        (width, height, true) => (width.unwrap_or(390), height.unwrap_or(844)),
        (width, height, false) => (width.unwrap_or(1280), height.unwrap_or(800)),
    };
    if !(200..=4000).contains(&width) || !(200..=4000).contains(&height) {
        return Err("width e height precisam ficar entre 200 e 4000".to_owned());
    }
    Ok(Some((width, height, mobile)))
}

/// Width, height and whether it is a phone; `None` keeps the screen the page has.
type Screen = Option<(u64, u64, bool)>;

/// Most widths captured in one call; each is an image the agent has to look at.
const MAX_WIDTHS: usize = 6;
/// Widths below this are phones, the usual breakpoint for them.
const PHONE_BELOW: u64 = 640;

/// The screens to capture, one image each.
fn screens(arguments: &Value) -> Result<Vec<Screen>, String> {
    let Some(widths) = arguments["widths"].as_array() else {
        return Ok(vec![simulated_screen(arguments)?]);
    };
    if widths.is_empty() || widths.len() > MAX_WIDTHS {
        return Err(format!("widths aceita de 1 a {MAX_WIDTHS} larguras"));
    }
    widths
        .iter()
        .map(|width| {
            let mobile = width.as_u64().is_some_and(|width| width < PHONE_BELOW);
            simulated_screen(&json!({
                "width": width,
                "height": arguments["height"],
                "mobile": mobile,
            }))
        })
        .collect()
}

pub(crate) fn screenshot(arguments: &Value) -> RichResult {
    let screens = screens(arguments)?;
    if flag(arguments, "full_page") && has_element(arguments) {
        return Err("use full_page ou um elemento (ref, label, selector), não os dois".to_owned());
    }
    let mut session = session(arguments)?;
    ensure_visible(&mut session, arguments)?;
    let _place = heavy::place();
    let mut contents = Vec::new();
    let mut failure = None;
    for screen in &screens {
        match capture(&mut session, arguments, *screen) {
            Ok(captured) => contents.extend(captured),
            Err(error) => {
                failure = Some(error);
                break;
            }
        }
    }
    if screens.iter().any(Option::is_some) {
        let _ = session.call("Emulation.clearDeviceMetricsOverride", json!({}));
        screen::restore(&session.target.id);
    }
    match failure {
        Some(error) => Err(error),
        None => Ok(contents),
    }
}

fn capture(
    session: &mut Session,
    arguments: &Value,
    screen: Option<(u64, u64, bool)>,
) -> RichResult {
    if let Some((width, height, mobile)) = screen {
        session.call(
            "Emulation.setDeviceMetricsOverride",
            json!({ "width": width, "height": height, "deviceScaleFactor": 1, "mobile": mobile }),
        )?;
        thread::sleep(LAYOUT_WAIT);
    }
    let (image, cut) = if flag(arguments, "full_page") {
        capture_full_page(session)?
    } else if has_element(arguments) {
        capture_element(session, &target_expression(arguments)?)?
    } else {
        (capture_viewport(session)?, false)
    };
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .map_err(|err| format!("falha ao gerar a imagem: {err}"))?;
    let info = session.page_info();
    let mut caption = format!(
        "{} — {} ({} x {})",
        info["title"].as_str().unwrap_or_default(),
        info["url"].as_str().unwrap_or_default(),
        image.width(),
        image.height()
    );
    if cut {
        caption.push_str("\nNão coube tudo: a imagem mostra só o começo ou a parte visível.");
    }
    if let Some(note) = info["note"].as_str() {
        caption.push_str(&format!("\n{note}"));
    }
    Ok(vec![
        Content::Text(caption),
        Content::Image {
            data: BASE64.encode(png),
            mime: "image/png",
        },
    ])
}

#[cfg(test)]
#[path = "capture_tests.rs"]
mod tests;
