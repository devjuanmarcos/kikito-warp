use chrono::{Local, NaiveDate, TimeZone as _};
use kikito_conversation::Results;

use super::{summary, when};

#[test]
fn a_date_is_as_short_as_it_can_be() {
    let today = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let at = |year, month, day| {
        let time = Local
            .with_ymd_and_hms(year, month, day, 15, 4, 0)
            .earliest()
            .unwrap();
        when(time, today)
    };
    assert_eq!(at(2026, 1, 1), "hoje, 15:04");
    assert_eq!(at(2025, 12, 31), "ontem, 15:04");
    assert_eq!(at(2025, 12, 30), "30/12/2025");
}

#[test]
fn the_summary_counts_conversations() {
    let results = |total| Results {
        conversations: Vec::new(),
        total,
    };
    assert_eq!(summary(&results(9), false), "Mais recentes");
    assert_eq!(summary(&results(0), true), "0 conversas");
    assert_eq!(
        summary(&results(9), true),
        "9 conversas · as 0 mais recentes"
    );
}
