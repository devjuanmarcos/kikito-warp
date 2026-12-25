use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use kikito_conversation::{Account, Row, Tokens, Total};

use super::{Filter, Period, ProjectFolder, ProjectId, amount, cost_label, dollars, summarize};
use crate::containers::Scope;

fn day(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
}

fn row(on: u32, folder: &str, session: &str, cost: f64) -> Row {
    Row {
        claude: PathBuf::from("/casa/.claude"),
        day: day(on),
        folder: PathBuf::from(folder),
        session: session.to_owned(),
        title: None,
        model: "claude-opus-5-6".to_owned(),
        requests: 1,
        tokens: Tokens::default(),
        cost: Some(cost),
    }
}

fn filter(project: Option<ProjectId>, scope: Scope, period: Period) -> Filter<'static> {
    Filter {
        account: None,
        project,
        scope,
        period,
    }
}

fn projects() -> Vec<ProjectFolder> {
    [
        (1, "Loja", "/work/loja"),
        (2, "Painel", "/work/loja/painel"),
    ]
    .map(|(id, name, folder)| ProjectFolder {
        id,
        name: name.to_owned(),
        folder: PathBuf::from(folder),
    })
    .into()
}

#[test]
fn a_folder_belongs_to_the_innermost_project() {
    let rows = [
        row(24, "/work/loja/api", "a", 1.),
        row(24, "/work/loja/painel/src", "b", 2.),
        row(24, "/work/loja-antiga", "c", 4.),
    ];
    let cost = |id| {
        summarize(
            &rows,
            &projects(),
            &[],
            filter(Some(id), Scope::Project, Period::All),
            day(24),
        )
        .total
        .cost
    };

    assert_eq!(cost(1), 1.);
    assert_eq!(cost(2), 2.);
}

#[test]
fn every_project_is_listed_by_cost() {
    let rows = [
        row(24, "/work/loja", "a", 1.),
        row(24, "/tmp/teste", "b", 5.),
    ];
    let summary = summarize(
        &rows,
        &projects(),
        &[],
        filter(None, Scope::All, Period::Today),
        day(24),
    );
    let names: Vec<&str> = summary
        .projects
        .iter()
        .map(|line| line.name.as_str())
        .collect();

    assert_eq!(names, ["teste", "Loja"]);
    assert_eq!(summary.projects[0].detail.as_deref(), Some("/tmp/teste"));
}

#[test]
fn no_selected_project_shows_nothing_for_this_project() {
    let rows = [row(24, "/tmp/teste", "a", 1.)];
    let summary = summarize(
        &rows,
        &projects(),
        &[],
        filter(None, Scope::Project, Period::All),
        day(24),
    );

    assert_eq!(summary.total, Total::default());
}

#[test]
fn the_period_limits_the_rows_and_fills_the_empty_days() {
    let rows = [
        row(17, "/work/loja", "a", 1.),
        row(18, "/work/loja", "a", 2.),
        row(24, "/work/loja", "a", 4.),
    ];
    let summary = summarize(
        &rows,
        &projects(),
        &[],
        filter(None, Scope::All, Period::Week),
        day(24),
    );

    assert_eq!(summary.total.cost, 6.);
    assert_eq!(summary.days.len(), 7);
    assert_eq!(summary.days[0].1.cost, 2.);
    assert_eq!(summary.days[1].1.cost, 0.);
    assert_eq!(summary.conversations.len(), 1);
}

#[test]
fn each_account_has_its_total_and_can_be_shown_alone() {
    let accounts = ["Padrão", "trabalho"].map(|name| Account {
        name: name.to_owned(),
        claude: PathBuf::from("/casa").join(name),
    });
    let used = |account: &Account, session, cost| Row {
        claude: account.claude.clone(),
        ..row(24, "/work/loja", session, cost)
    };
    let rows = [
        used(&accounts[0], "a", 1.),
        used(&accounts[1], "b", 2.),
        used(&accounts[1], "c", 3.),
    ];
    let shown = |account: Option<&Path>| {
        let filter = Filter {
            account,
            ..filter(None, Scope::All, Period::Today)
        };
        summarize(&rows, &projects(), &accounts, filter, day(24))
    };

    let all = shown(None);
    let costs: Vec<(&str, f64)> = all
        .accounts
        .iter()
        .map(|line| (line.name.as_str(), line.total.cost))
        .collect();
    assert_eq!(costs, [("trabalho", 5.), ("Padrão", 1.)]);

    let one = shown(Some(&accounts[1].claude));
    assert_eq!(one.total.cost, 5.);
    assert!(one.accounts.is_empty());
}

#[test]
fn numbers_read_in_portuguese() {
    assert_eq!(dollars(0.), "US$ 0,00");
    assert_eq!(dollars(0.004), "< US$ 0,01");
    assert_eq!(dollars(123.456), "US$ 123,46");
    assert_eq!(dollars(1_234_567.5), "US$ 1.234.567,50");
    assert_eq!(amount(999), "999");
    assert_eq!(amount(1_230_000), "1,2 mi");
}

#[test]
fn a_model_without_a_price_is_not_free() {
    let total = Total {
        requests: 2,
        unpriced: 2,
        ..Total::default()
    };
    assert_eq!(cost_label(&total), "sem preço");
}
