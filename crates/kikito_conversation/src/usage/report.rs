use std::collections::BTreeMap;
use std::ops::AddAssign;
use std::path::PathBuf;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Tokens {
    #[serde(rename = "i")]
    pub input: u64,
    #[serde(rename = "o")]
    pub output: u64,
    #[serde(rename = "w5")]
    pub cache_write_5m: u64,
    #[serde(rename = "w1")]
    pub cache_write_1h: u64,
    #[serde(rename = "r")]
    pub cache_read: u64,
    #[serde(default, rename = "s")]
    pub web_searches: u64,
}

impl Tokens {
    /// Everything sent to the model, cached or not.
    pub fn prompt(&self) -> u64 {
        self.input + self.cache_write_5m + self.cache_write_1h + self.cache_read
    }

    pub fn all(&self) -> u64 {
        self.prompt() + self.output
    }
}

impl AddAssign for Tokens {
    fn add_assign(&mut self, other: Self) {
        self.input += other.input;
        self.output += other.output;
        self.cache_write_5m += other.cache_write_5m;
        self.cache_write_1h += other.cache_write_1h;
        self.cache_read += other.cache_read;
        self.web_searches += other.web_searches;
    }
}

/// What one conversation used on one day with one model.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Settings folder of the account that paid for it.
    pub claude: PathBuf,
    /// In the time zone of this computer.
    pub day: NaiveDate,
    /// Where Claude Code was started.
    pub folder: PathBuf,
    pub session: String,
    pub title: Option<String>,
    pub model: String,
    pub requests: u64,
    pub tokens: Tokens,
    /// API price in dollars. `None` when the price of the model is not known.
    pub cost: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Total {
    pub requests: u64,
    pub tokens: Tokens,
    pub cost: f64,
    /// Requests left out of `cost`.
    pub unpriced: u64,
}

impl Total {
    fn add(&mut self, row: &Row) {
        self.requests += row.requests;
        self.tokens += row.tokens;
        match row.cost {
            Some(cost) => self.cost += cost,
            None => self.unpriced += row.requests,
        }
    }
}

pub fn total<'a>(rows: impl IntoIterator<Item = &'a Row>) -> Total {
    let mut total = Total::default();
    for row in rows {
        total.add(row);
    }
    total
}

pub fn totals_by<'a, K: Ord>(
    rows: impl IntoIterator<Item = &'a Row>,
    key: impl Fn(&'a Row) -> K,
) -> BTreeMap<K, Total> {
    let mut totals = BTreeMap::<K, Total>::new();
    for row in rows {
        totals.entry(key(row)).or_default().add(row);
    }
    totals
}
