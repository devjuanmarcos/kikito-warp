use chrono::{DateTime, Local, Utc};

/// How long ago `moment` was, in words.
pub fn ago(moment: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let elapsed = now.signed_duration_since(moment);
    if elapsed.num_minutes() < 1 {
        "agora".to_owned()
    } else if elapsed.num_hours() < 1 {
        format!("há {} min", elapsed.num_minutes())
    } else if elapsed.num_days() < 1 {
        format!("há {} h", elapsed.num_hours())
    } else if elapsed.num_days() == 1 {
        "há 1 dia".to_owned()
    } else if elapsed.num_days() < 30 {
        format!("há {} dias", elapsed.num_days())
    } else {
        format!("em {}", moment.with_timezone(&Local).format("%d/%m/%Y"))
    }
}

#[cfg(test)]
#[path = "time_tests.rs"]
mod tests;
