use chrono::Duration;

use super::*;

#[test]
fn tells_the_time_in_words() {
    let now = Utc::now();
    let words = |elapsed| ago(now - elapsed, now);
    assert_eq!(words(Duration::seconds(-5)), "agora");
    assert_eq!(words(Duration::seconds(59)), "agora");
    assert_eq!(words(Duration::minutes(59)), "há 59 min");
    assert_eq!(words(Duration::hours(23)), "há 23 h");
    assert_eq!(words(Duration::hours(47)), "há 1 dia");
    assert_eq!(words(Duration::days(29)), "há 29 dias");
    assert!(words(Duration::days(40)).starts_with("em "));
}
