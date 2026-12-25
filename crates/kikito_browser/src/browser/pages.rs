//! Which pages of Kikito's browser are this agent's, and how they are kept running off screen.
//!
//! Every project and agent shares one browser, so an agent only works on the tabs it opened, on
//! those of its own terminal, and on the user's when told to.

use std::collections::HashMap;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use local_control::{ActionKind, TargetSelector};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{idle, screen};

/// Kikito keeps a page running for a few minutes after each request, so asking on every call would
/// only slow the agent down.
const WAKE_EVERY: Duration = Duration::from_secs(60);
/// The browser may have to start, along with the tabs of the last run.
const OPEN_TIMEOUT: Duration = Duration::from_secs(40);

#[derive(Clone)]
struct Opened {
    /// How Kikito knows the tab even after it releases the page and creates another.
    request: String,
    target: String,
    /// Ids of the pages Kikito released, which an agent may still use for the tab.
    former: Vec<String>,
    instance: Value,
}

static OPENED: Mutex<Vec<Opened>> = Mutex::new(Vec::new());
static WOKEN: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

fn terminal_session() -> Option<String> {
    std::env::var("WARP_TERMINAL_SESSION_UUID")
        .ok()
        .filter(|session| !session.trim().is_empty())
}

/// Ids of the pages opened by this agent, oldest first.
pub(super) fn opened() -> Vec<String> {
    OPENED
        .lock()
        .map(|opened| opened.iter().map(|page| page.target.clone()).collect())
        .unwrap_or_default()
}

/// The id the tab of page `target` has now.
pub(super) fn latest(target: &str) -> String {
    OPENED
        .lock()
        .ok()
        .and_then(|opened| {
            opened
                .iter()
                .find(|page| page.former.iter().any(|former| former == target))
                .map(|page| page.target.clone())
        })
        .unwrap_or_else(|| target.to_owned())
}

pub(super) fn forget(target: &str) {
    idle::forget(target);
    if let Ok(mut opened) = OPENED.lock() {
        opened.retain(|page| page.target != target);
    }
}

fn select(params: Value, instance: &Value) -> Result<Value, String> {
    crate::kikito::perform(
        ActionKind::SurfaceBrowserSelect,
        params,
        TargetSelector::default(),
        &json!({ "instance_id": instance }),
    )
}

/// Opens `url` in a tab of this agent without showing it, and returns its page id.
pub(super) fn open(url: &str, instance: &Value) -> Result<String, String> {
    let request = Uuid::new_v4().to_string();
    let mut params = json!({ "query": url, "background": true, "request": request });
    if let Some(session) = terminal_session() {
        params["terminal_session"] = json!(session);
    }
    crate::kikito::perform(
        ActionKind::SurfaceBrowserOpen,
        params,
        TargetSelector::default(),
        &json!({ "instance_id": instance }),
    )?;
    let target = await_page(&request, instance)?;
    if let Ok(mut opened) = OPENED.lock() {
        opened.push(Opened {
            request,
            target: target.clone(),
            former: Vec::new(),
            instance: instance.clone(),
        });
    }
    Ok(target)
}

fn await_page(request: &str, instance: &Value) -> Result<String, String> {
    let deadline = Instant::now() + OPEN_TIMEOUT;
    loop {
        let page = select(json!({ "request": request, "background": true }), instance)?;
        if let Some(target) = page["target_id"].as_str() {
            return Ok(target.to_owned());
        }
        if let Some(error) = page["error"].as_str() {
            return Err(format!("o Kikito não conseguiu abrir a página: {error}"));
        }
        if Instant::now() > deadline {
            return Err(
                "o Kikito criou a aba, mas a página não carregou a tempo. Tente browser_open de \
                 novo em instantes."
                    .to_owned(),
            );
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// The new page of a tab this agent opened, after Kikito released the one it had.
pub(super) fn revive(target: &str) -> Option<String> {
    let page = OPENED
        .lock()
        .ok()?
        .iter()
        .find(|page| page.target == target)?
        .clone();
    let revived = await_page(&page.request, &page.instance).ok()?;
    if let Ok(mut opened) = OPENED.lock()
        && let Some(page) = opened
            .iter_mut()
            .find(|opened| opened.request == page.request)
    {
        let released = std::mem::replace(&mut page.target, revived.clone());
        if released != revived {
            page.former.push(released);
        }
    }
    screen::carry(target, &revived);
    Some(revived)
}

/// Keeps `target` running off screen. Refuses the pages of another terminal's agent.
pub(super) fn claim(target: &str) -> Result<(), String> {
    let recent = WOKEN.lock().is_ok_and(|woken| {
        woken
            .as_ref()
            .and_then(|woken| woken.get(target))
            .is_some_and(|at| at.elapsed() < WAKE_EVERY)
    });
    if recent {
        return Ok(());
    }
    // A page Kikito has no tab for, such as a sign-in pop-up, has no owner to respect.
    let Ok(page) = select(
        json!({ "target_id": target, "background": true }),
        &Value::Null,
    ) else {
        return Ok(());
    };
    let owner = page["terminal_session"].as_str();
    if !opened().iter().any(|mine| mine == target)
        && belongs_to_another(owner, terminal_session().as_deref())
    {
        return Err(format!(
            "a aba {target} é de outro agente, que está em outro terminal. Abra a sua com \
             browser_open."
        ));
    }
    if let Ok(mut woken) = WOKEN.lock() {
        woken
            .get_or_insert_default()
            .insert(target.to_owned(), Instant::now());
    }
    Ok(())
}

/// Whether the tab that has just appeared with page `target` is of this agent's terminal, such as
/// one a page of it opened.
pub(super) fn is_mine(target: &str) -> bool {
    let Some(mine) = terminal_session() else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        // The page exists a moment before Kikito ties it to a tab.
        if let Ok(page) = select(
            json!({ "target_id": target, "background": true }),
            &Value::Null,
        ) {
            let owner = page["terminal_session"].as_str();
            return owner.is_some() && !belongs_to_another(owner, Some(&mine));
        }
        if Instant::now() > deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Like [`claim`], for a page found asleep although it was woken a moment ago.
pub(super) fn wake_again(target: &str) -> Result<(), String> {
    if let Ok(mut woken) = WOKEN.lock()
        && let Some(woken) = woken.as_mut()
    {
        woken.remove(target);
    }
    claim(target)
}

/// Whether a tab of terminal `owner` is off limits to an agent in terminal `mine`. The user's own
/// tabs have no owner.
fn belongs_to_another(owner: Option<&str>, mine: Option<&str>) -> bool {
    let id = |session: &str| Uuid::parse_str(session.trim()).ok();
    owner.is_some_and(|owner| mine.and_then(id) != id(owner))
}

/// Brings the tab to the front for the user.
pub(super) fn show(target: &str) -> Result<(), String> {
    select(json!({ "target_id": target }), &Value::Null).map(|_| ())
}

#[cfg(test)]
#[path = "pages_tests.rs"]
mod tests;
