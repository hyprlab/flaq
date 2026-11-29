//! Times as Flaq shows them, in this computer's time zone.

use chrono::{DateTime, Datelike, Local, NaiveDate};

pub fn parse(iso: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(iso).ok().map(|t| t.with_timezone(&Local))
}

/// "9:03 AM".
pub fn clock(t: &DateTime<Local>) -> String {
    t.format("%-I:%M %p").to_string()
}

/// "Today", "Yesterday", "Friday, November 20", or "March 1, 2024" in
/// another year.
pub fn day(date: NaiveDate) -> String {
    let today = Local::now().date_naive();
    if date == today {
        tr!("Today")
    } else if Some(date) == today.pred_opt() {
        tr!("Yesterday")
    } else if date.year() != today.year() {
        date.format("%B %-d, %Y").to_string()
    } else {
        date.format("%A, %B %-d").to_string()
    }
}

/// "now", "5m", "3h", "Mon", "Nov 3": where space is short.
pub fn ago(t: &DateTime<Local>) -> String {
    let seconds = (Local::now() - *t).num_seconds();
    match seconds {
        s if s < 60 => tr!("now"),
        // Translators: minutes ago, as short as it can be ("5m").
        s if s < 3600 => tr!("{n}m", n = s / 60),
        // Translators: hours ago, as short as it can be ("3h").
        s if s < 86400 => tr!("{n}h", n = s / 3600),
        s if s < 6 * 86400 => day(t.date_naive()).chars().take(3).collect(),
        _ => t.format("%b %-d").to_string(),
    }
}
