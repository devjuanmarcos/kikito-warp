use std::collections::HashMap;
use std::path::Path;

use chrono::{Days, NaiveDate};
use kikito_conversation::{Account, Row, Total, model_name, total, totals_by};

use super::super::claude_accounts::account_name;
use super::super::project_folders::{ProjectFolder, folder_label, owner};
use crate::containers::Scope;
use crate::local_workspace::model::ProjectId;

/// More bars than this do not fit in the panel; the chart shows the last ones.
const MAXIMUM_BARS: u64 = 60;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Period {
    Today,
    Week,
    Month,
    All,
}

impl Period {
    pub(super) const ALL: [Self; 4] = [Self::Today, Self::Week, Self::Month, Self::All];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Today => "Hoje",
            Self::Week => "7 dias",
            Self::Month => "30 dias",
            Self::All => "Tudo",
        }
    }

    fn first_day(self, today: NaiveDate) -> Option<NaiveDate> {
        let days = match self {
            Self::Today => 0,
            Self::Week => 6,
            Self::Month => 29,
            Self::All => return None,
        };
        today.checked_sub_days(Days::new(days))
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct Line {
    pub(super) name: String,
    pub(super) detail: Option<String>,
    pub(super) total: Total,
}

/// What the panel shows. No account means all of them.
#[derive(Clone, Copy)]
pub(super) struct Filter<'a> {
    pub(super) account: Option<&'a Path>,
    pub(super) project: Option<ProjectId>,
    pub(super) scope: Scope,
    pub(super) period: Period,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Summary {
    pub(super) total: Total,
    /// One entry for each day of the period, used or not, oldest first.
    pub(super) days: Vec<(NaiveDate, Total)>,
    /// Empty when only one account was used.
    pub(super) accounts: Vec<Line>,
    /// Empty when only one project is shown.
    pub(super) projects: Vec<Line>,
    pub(super) models: Vec<Line>,
    pub(super) conversations: Vec<Line>,
}

pub(super) fn summarize(
    rows: &[Row],
    projects: &[ProjectFolder],
    accounts: &[Account],
    filter: Filter,
    today: NaiveDate,
) -> Summary {
    let Filter {
        account,
        project: selected,
        scope,
        period,
    } = filter;
    let mut owners = HashMap::<&Path, Option<&ProjectFolder>>::new();
    for row in rows {
        owners
            .entry(&row.folder)
            .or_insert_with(|| owner(&row.folder, projects));
    }
    let owner_of = |row: &Row| owners.get(row.folder.as_path()).copied().flatten();
    let first_day = period.first_day(today);
    let shown: Vec<&Row> = rows
        .iter()
        .filter(|row| account.is_none_or(|account| row.claude == account))
        .filter(|row| first_day.is_none_or(|first_day| row.day >= first_day))
        .filter(|row| match scope {
            Scope::Project => {
                selected.is_some() && owner_of(row).map(|project| project.id) == selected
            }
            Scope::All => true,
        })
        .collect();
    if shown.is_empty() {
        return Summary::default();
    }
    let rows = || shown.iter().copied();

    let by_account = totals_by(rows(), |row| row.claude.as_path());
    let accounts = if by_account.len() > 1 {
        most_expensive_first(by_account.into_iter().map(|(claude, total)| {
            Line {
                name: account_name(accounts, claude)
                    .unwrap_or_default()
                    .to_owned(),
                detail: None,
                total,
            }
        }))
    } else {
        Vec::new()
    };
    let projects = match scope {
        Scope::Project => Vec::new(),
        Scope::All => {
            let by_project = totals_by(rows(), |row| match owner_of(row) {
                Some(project) => (project.name.clone(), None),
                None => (
                    folder_label(&row.folder),
                    Some(row.folder.to_string_lossy().into_owned()),
                ),
            });
            most_expensive_first(by_project.into_iter().map(|((name, detail), total)| Line {
                name,
                detail,
                total,
            }))
        }
    };
    let models = most_expensive_first(
        totals_by(rows(), |row| model_name(&row.model))
            .into_iter()
            .map(|(name, total)| Line {
                name,
                detail: None,
                total,
            }),
    );
    let about: HashMap<&str, &Row> = rows().map(|row| (row.session.as_str(), row)).collect();
    let conversations = most_expensive_first(
        totals_by(rows(), |row| row.session.as_str())
            .into_iter()
            .filter_map(|(session, total)| {
                // The rows are in the order of the days, so this is the last one.
                let row = about.get(session)?;
                let project = owner_of(row)
                    .map_or_else(|| folder_label(&row.folder), |project| project.name.clone());
                let day = row.day.format("%d/%m");
                Some(Line {
                    name: row
                        .title
                        .clone()
                        .unwrap_or_else(|| "Conversa sem título".to_owned()),
                    detail: Some(match scope {
                        Scope::Project => day.to_string(),
                        Scope::All => format!("{project} · {day}"),
                    }),
                    total,
                })
            }),
    );
    let by_day = totals_by(rows(), |row| row.day);
    let first_day = first_day
        .or_else(|| by_day.keys().next().copied())
        .unwrap_or(today)
        .max(
            today
                .checked_sub_days(Days::new(MAXIMUM_BARS - 1))
                .unwrap_or(today),
        );
    let days = first_day
        .iter_days()
        .take_while(|day| *day <= today)
        .map(|day| (day, by_day.get(&day).copied().unwrap_or_default()))
        .collect();

    Summary {
        total: total(rows()),
        days,
        accounts,
        projects,
        models,
        conversations,
    }
}

fn most_expensive_first(lines: impl Iterator<Item = Line>) -> Vec<Line> {
    let mut lines: Vec<Line> = lines.collect();
    lines.sort_by(|left, right| {
        right
            .total
            .cost
            .total_cmp(&left.total.cost)
            .then_with(|| right.total.tokens.all().cmp(&left.total.tokens.all()))
    });
    lines
}

/// `1234.5` reads as `US$ 1.234,50`.
pub(super) fn dollars(value: f64) -> String {
    if value > 0. && value < 0.01 {
        return "< US$ 0,01".to_owned();
    }
    let text = format!("{value:.2}");
    let (whole, cents) = text.split_once('.').unwrap_or((&text, "00"));
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    format!("US$ {grouped},{cents}")
}

/// `1234567` reads as `1,2 mi`.
pub(super) fn amount(value: u64) -> String {
    let (divisor, unit) = match value {
        0..1_000 => return value.to_string(),
        1_000..1_000_000 => (1e3, "mil"),
        1_000_000..1_000_000_000 => (1e6, "mi"),
        1_000_000_000.. => (1e9, "bi"),
    };
    format!("{:.1} {unit}", value as f64 / divisor).replace('.', ",")
}

/// The cost of a line, or why there is none.
pub(super) fn cost_label(total: &Total) -> String {
    if total.requests > 0 && total.unpriced == total.requests {
        "sem preço".to_owned()
    } else {
        dollars(total.cost)
    }
}

#[cfg(test)]
#[path = "summary_tests.rs"]
mod tests;
