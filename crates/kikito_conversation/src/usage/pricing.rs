use super::report::Tokens;

const PER_MILLION: f64 = 1_000_000.;
const FIVE_MINUTE_WRITE: f64 = 1.25;
const ONE_HOUR_WRITE: f64 = 2.;
const WEB_SEARCH: f64 = 0.01;
const FAST_MODE: f64 = 2.;
const US_ONLY: f64 = 1.1;
const LONG_PROMPT: u64 = 100_000;

/// Dollars per million tokens.
struct Price {
    model: &'static str,
    input: f64,
    output: f64,
    cache_read: f64,
}

const fn price(model: &'static str, input: f64, output: f64, cache_read: f64) -> Price {
    Price {
        model,
        input,
        output,
        cache_read,
    }
}

/// From <https://platform.claude.com/docs/en/about-claude/pricing>, read on 2026-12-24.
const PRICES: &[Price] = &[
    price("fable-5-2", 8., 40., 0.2),
    price("mythos-5-2", 8., 40., 0.2),
    price("fable-5-1", 10., 50., 0.25),
    price("mythos-5-1", 10., 50., 0.25),
    price("fable-5", 10., 50., 1.),
    price("mythos-5", 10., 50., 1.),
    price("opus-5-6", 4., 20., 0.2),
    price("opus-5-5", 4., 20., 0.2),
    price("opus-5", 5., 25., 0.5),
    price("opus-4-8", 5., 25., 0.5),
    price("opus-4-7", 5., 25., 0.5),
    price("opus-4-6", 5., 25., 0.5),
    price("opus-4-5", 5., 25., 0.5),
    price("opus-4-1", 15., 75., 1.5),
    price("opus-4", 15., 75., 1.5),
    price("sonnet-5-6", 2., 10., 0.1),
    price("sonnet-5-5", 2., 10., 0.1),
    price("sonnet-5", 2., 10., 0.2),
    price("sonnet-4-6", 3., 15., 0.3),
    price("sonnet-4-5", 3., 15., 0.3),
    price("sonnet-4", 3., 15., 0.3),
    price("haiku-5-5", 0.1, 0.5, 0.01),
    price("haiku-4-5", 1., 5., 0.1),
];

const FAST_MODELS: &[&str] = &["fable-5-2", "mythos-5-2", "opus-5-6", "opus-5-5", "opus-5"];

/// What one request would cost on the API, in dollars. `None` for a model without a known price.
pub(super) fn cost(model: &str, tokens: &Tokens, fast: bool, us_only: bool) -> Option<f64> {
    let model = plain_name(model);
    let price = PRICES.iter().find(|price| price.model == model)?;
    let mut factor = 1.;
    if model == "haiku-5-5" && tokens.prompt() > LONG_PROMPT {
        factor *= 5.;
    }
    if fast && FAST_MODELS.contains(&model) {
        factor *= FAST_MODE;
    }
    if us_only {
        factor *= US_ONLY;
    }
    let input = tokens.input as f64
        + tokens.cache_write_5m as f64 * FIVE_MINUTE_WRITE
        + tokens.cache_write_1h as f64 * ONE_HOUR_WRITE;
    let millions = input * price.input
        + tokens.cache_read as f64 * price.cache_read
        + tokens.output as f64 * price.output;
    Some(millions / PER_MILLION * factor + tokens.web_searches as f64 * WEB_SEARCH)
}

/// `claude-opus-4-5-20251101` and `claude-opus-4-5[1m]` are both `opus-4-5`.
fn plain_name(model: &str) -> &str {
    let name = model.split('[').next().unwrap_or(model);
    let name = name
        .rfind("claude-")
        .map_or(name, |start| &name[start + "claude-".len()..]);
    match name.rsplit_once('-') {
        Some((name, date))
            if date.len() == 8 && date.bytes().all(|digit| digit.is_ascii_digit()) =>
        {
            name
        }
        _ => name,
    }
}
