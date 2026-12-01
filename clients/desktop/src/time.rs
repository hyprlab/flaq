//! Times as Flaq shows them, in this computer's time zone and in the
//! language the app is shown in (flaq_i18n::formats). Each layout is a
//! message, so a translation puts the day, month and year in its own order.

use chrono::{DateTime, Datelike, Local, NaiveDate};
use flaq_i18n::formats;

pub fn parse(iso: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(iso).ok().map(|t| t.with_timezone(&Local))
}

/// "9:03 AM".
pub fn clock(t: &DateTime<Local>) -> String {
    // Translators: a time of day, as strftime lays it out: "9:03 AM". For a 24-hour clock use %H:%M.
    formats::time(t, &tr!("%-I:%M %p"), crate::I18N_DOMAIN)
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
        // Translators: a date in another year, as strftime lays it out: "March 1, 2024". %B is the month, %-d the day.
        formats::date(date, &tr!("%B %-d, %Y"), crate::I18N_DOMAIN)
    } else {
        // Translators: a date this year, as strftime lays it out: "Friday, November 20". %A is the day of the week.
        formats::date(date, &tr!("%A, %B %-d"), crate::I18N_DOMAIN)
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
        // Translators: the day of the week, short, as strftime writes it: "Mon".
        s if s < 6 * 86400 => formats::time(t, &tr!("%a"), crate::I18N_DOMAIN),
        // Translators: a date, short, as strftime lays it out: "Nov 3".
        _ => formats::time(t, &tr!("%b %-d"), crate::I18N_DOMAIN),
    }
}

/// A message's `<t:...>` time, in this computer's zone, in Discord's style:
/// t "9:03 AM", T "9:03:15 AM", d "11/30/2026", D "November 30, 2026",
/// f (the default) "November 30, 2026 9:03 AM", F with the weekday, R "in 3
/// hours" or "2 days ago".
pub fn stamp(unix: i64, style: char) -> String {
    let Some(t) = DateTime::from_timestamp(unix, 0).map(|t| t.with_timezone(&Local)) else { return unix.to_string() };
    let layout = match style {
        't' => return clock(&t),
        // Translators: a time with seconds, as strftime lays it out: "9:03:15 AM".
        'T' => tr!("%-I:%M:%S %p"),
        // Translators: a short date, as strftime lays it out: "11/30/2026".
        'd' => tr!("%m/%d/%Y"),
        'D' => tr!("%B %-d, %Y"),
        // Translators: a date and time, as strftime lays them out: "Monday, November 30, 2026 9:03 AM".
        'F' => tr!("%A, %B %-d, %Y %-I:%M %p"),
        'R' => return relative(&t),
        // Translators: a date and time, as strftime lays them out: "November 30, 2026 9:03 AM".
        _ => tr!("%B %-d, %Y %-I:%M %p"),
    };
    formats::time(&t, &layout, crate::I18N_DOMAIN)
}

/// "in 3 hours", "2 days ago".
fn relative(t: &DateTime<Local>) -> String {
    let seconds = (*t - Local::now()).num_seconds();
    let (n, unit) = match seconds.abs() {
        s if s < 60 => (s, 0),
        s if s < 3600 => (s / 60, 1),
        s if s < 86400 => (s / 3600, 2),
        s if s < 30 * 86400 => (s / 86400, 3),
        s if s < 365 * 86400 => (s / (30 * 86400), 4),
        s => (s / (365 * 86400), 5),
    };
    let amount = match unit {
        0 => trn!("{n} second", "{n} seconds", n),
        1 => trn!("{n} minute", "{n} minutes", n),
        2 => trn!("{n} hour", "{n} hours", n),
        3 => trn!("{n} day", "{n} days", n),
        4 => trn!("{n} month", "{n} months", n),
        _ => trn!("{n} year", "{n} years", n),
    };
    if seconds >= 0 { tr!("in {amount}", amount = amount) } else { tr!("{amount} ago", amount = amount) }
}
