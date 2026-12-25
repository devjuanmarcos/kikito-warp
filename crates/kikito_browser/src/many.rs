//! `browser_batch` over many addresses: each in a test page of its own, several at a time, with
//! an answer short enough for a hundred of them.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Instant;

use serde_json::{Value, json};

use crate::browser;
use crate::tools::{self, Content, string_arg, truncate_output};

pub(crate) const MAX_URLS: usize = 200;
const MAX_PARALLEL: usize = 16;
/// Tools whose answer matters only when they fail, besides `browser_eval`, whose value is kept.
const ACCEPTED: [&str; 9] = [
    "browser_navigate",
    "browser_click",
    "browser_type",
    "browser_upload",
    "browser_press",
    "browser_wait",
    "browser_eval",
    "browser_resize",
    "browser_cdp",
];

/// How the work on one address ended.
struct Outcome {
    /// What `browser_eval` returned, in the order of the steps.
    values: Vec<String>,
    /// The step that failed and why.
    failure: Option<(String, String)>,
    /// How many errors the page logged, and the first one.
    console: Option<(usize, String)>,
}

fn default_parallel() -> usize {
    thread::available_parallelism().map_or(4, |cores| (cores.get() / 2).clamp(2, 8))
}

fn cut(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// Runs `steps` on every address of `urls`.
pub(crate) fn run(
    arguments: &Value,
    urls: &[Value],
    steps: &[Value],
) -> Result<Vec<Content>, String> {
    let urls: Vec<&str> = urls
        .iter()
        .map(|url| url.as_str().filter(|url| !url.trim().is_empty()))
        .collect::<Option<_>>()
        .ok_or("urls aceita só endereços em texto")?;
    if urls.is_empty() || urls.len() > MAX_URLS {
        return Err(format!("urls aceita de 1 a {MAX_URLS} endereços"));
    }
    if string_arg(arguments, "target_id").is_some() {
        return Err("use urls ou target_id, não os dois".to_owned());
    }
    for (index, step) in steps.iter().enumerate() {
        let name = step["tool"].as_str().unwrap_or_default();
        if !ACCEPTED.contains(&name) {
            return Err(format!(
                "passo {}: com urls, os passos aceitos são {}. Para colher um valor da página, use \
                 browser_eval.",
                index + 1,
                ACCEPTED.join(", ")
            ));
        }
        if step["arguments"]["target_id"].is_string() {
            return Err(format!(
                "passo {}: com urls, cada passo roda na aba do próprio endereço; tire o target_id",
                index + 1
            ));
        }
    }
    let parallel = arguments["parallel"]
        .as_u64()
        .and_then(|parallel| usize::try_from(parallel).ok())
        .unwrap_or_else(default_parallel)
        .clamp(1, MAX_PARALLEL)
        .min(urls.len());
    let context = string_arg(arguments, "context").unwrap_or_default();

    let started = Instant::now();
    let outcomes = each(&urls, parallel, |url| check(url, context, steps));
    report(&urls, &outcomes, started.elapsed().as_secs_f64())
}

/// Calls `work` on every item, `parallel` at a time, and returns the results in the same order.
fn each<T: Sync, R: Send>(items: &[T], parallel: usize, work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, R)>> = Mutex::default();
    thread::scope(|scope| {
        for _ in 0..parallel {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(index) else {
                        return;
                    };
                    let result = work(item);
                    results
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push((index, result));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap_or_else(PoisonError::into_inner);
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

fn check(url: &str, context: &str, steps: &[Value]) -> Outcome {
    let mut outcome = Outcome {
        values: Vec::new(),
        failure: None,
        console: None,
    };
    let page = match browser::open_test_page(url, context) {
        Ok(page) => page,
        Err(error) => {
            outcome.failure = Some(("abrir".to_owned(), error));
            return outcome;
        }
    };
    browser::on_page(Some(page.clone()), || {
        for (index, step) in steps.iter().enumerate() {
            let name = step["tool"].as_str().unwrap_or_default();
            match tools::call(name, &step["arguments"]) {
                Some(Ok(result)) if name == "browser_eval" => {
                    outcome.values.push(cut(&tools::texts(&result), 500));
                }
                Some(Ok(_)) => {}
                Some(Err(error)) => {
                    outcome.failure = Some((format!("{} {name}", index + 1), error));
                    break;
                }
                None => {
                    outcome.failure = Some((
                        format!("{} {name}", index + 1),
                        "ferramenta desconhecida".to_owned(),
                    ));
                    break;
                }
            }
        }
    });
    outcome.console = browser::logged_errors(&page);
    // The page may have closed itself, which is what some flows end with.
    let _ = browser::close_test_page(&page);
    outcome
}

fn report(urls: &[&str], outcomes: &[Outcome], seconds: f64) -> Result<Vec<Content>, String> {
    let of = |name: fn(&Outcome) -> Option<Value>| -> Vec<Value> {
        urls.iter()
            .zip(outcomes)
            .filter_map(|(url, outcome)| {
                let mut entry = name(outcome)?;
                entry["url"] = json!(url);
                Some(entry)
            })
            .collect()
    };
    let failed = of(|outcome| {
        let (step, error) = outcome.failure.as_ref()?;
        Some(json!({ "step": step, "error": cut(error, 300) }))
    });
    let values =
        of(|outcome| (!outcome.values.is_empty()).then(|| json!({ "values": outcome.values })));
    let console = of(|outcome| {
        let (count, first) = outcome.console.as_ref()?;
        Some(json!({ "errors": count, "first": cut(first, 200) }))
    });
    let mut report = json!({
        "passed": outcomes.len() - failed.len(),
        "failed": failed,
        "seconds": (seconds * 10.).round() / 10.,
    });
    for (name, entries) in [("values", values), ("console_errors", console)] {
        if !entries.is_empty() {
            report[name] = json!(entries);
        }
    }
    let report = serde_json::to_string_pretty(&report).map_err(|err| err.to_string())?;
    Ok(vec![Content::Text(truncate_output(report))])
}

#[cfg(test)]
#[path = "many_tests.rs"]
mod tests;
