//! Dates and numbers in the language a catalog's messages are shown in, so
//! a German page says "Freitag, 20. November" and "1.234,5", and an English
//! one "Friday, November 20" and "1,234.5". The order of a date is the
//! translator's: each pattern is a message, such as `tr!("%A, %B %-d")`,
//! and the month and day names come from the language's own locale data.

use chrono::{DateTime, Locale, NaiveDate, TimeZone};
use pure_rust_locales::locale_match;
use std::fmt::Display;

/// The usual country of a language whose locale isn't named
/// `<lang>_<LANG>`, such as `de_DE`.
const USUAL: &[(&str, &str)] = &[
    ("en", "en_US"),
    ("ja", "ja_JP"),
    ("zh", "zh_CN"),
    ("ko", "ko_KR"),
    ("sv", "sv_SE"),
    ("da", "da_DK"),
    ("nb", "nb_NO"),
    ("nn", "nn_NO"),
    ("cs", "cs_CZ"),
    ("uk", "uk_UA"),
    ("el", "el_GR"),
    ("he", "he_IL"),
    ("ar", "ar_EG"),
    ("hi", "hi_IN"),
    ("vi", "vi_VN"),
    ("ca", "ca_ES"),
    ("et", "et_EE"),
    ("sl", "sl_SI"),
    ("sr", "sr_RS"),
    ("fa", "fa_IR"),
    ("ga", "ga_IE"),
    ("eu", "eu_ES"),
    ("gl", "gl_ES"),
    ("sq", "sq_AL"),
    ("be", "be_BY"),
    ("ka", "ka_GE"),
    ("hy", "hy_AM"),
    ("kk", "kk_KZ"),
    ("ms", "ms_MY"),
    ("id", "id_ID"),
    ("th", "th_TH"),
    ("bn", "bn_BD"),
    ("ta", "ta_IN"),
    ("ur", "ur_PK"),
    ("sw", "sw_KE"),
    ("cy", "cy_GB"),
    ("lb", "lb_LU"),
    ("fil", "fil_PH"),
];

/// The locale for `domain`'s messages: the language they are shown in, in
/// the region asked for when it is that language's.
pub fn locale(domain: &str) -> Locale {
    let asked = crate::language();
    let shown = crate::pick(&crate::languages(domain), &asked).unwrap_or("en");
    locale_for(&asked, shown)
}

fn locale_for(asked: &str, shown: &str) -> Locale {
    let base = shown.split('_').next().unwrap_or("en");
    let mut tries = Vec::new();
    if asked.split('_').next() == Some(base) {
        tries.push(asked.to_owned());
    }
    tries.push(shown.to_owned());
    tries.push(format!("{base}_{}", base.to_uppercase()));
    tries.extend(USUAL.iter().filter(|(lang, _)| *lang == base).map(|(_, l)| (*l).to_owned()));
    tries.iter().find_map(|t| Locale::try_from(t.as_str()).ok()).unwrap_or(Locale::en_US)
}

/// A time, as `pattern` (strftime) lays it out, with the language's names.
pub fn time<Tz: TimeZone>(t: &DateTime<Tz>, pattern: &str, domain: &str) -> String
where
    Tz::Offset: Display,
{
    t.format_localized(pattern, locale(domain)).to_string()
}

/// A date, as `pattern` (strftime) lays it out, with the language's names.
pub fn date(d: NaiveDate, pattern: &str, domain: &str) -> String {
    d.format_localized(pattern, locale(domain)).to_string()
}

/// `n` with `decimals` places, the language's decimal point and its
/// thousands separator: 1,234.5 or 1.234,5.
pub fn number(n: f64, decimals: usize, domain: &str) -> String {
    number_in(n, decimals, locale(domain))
}

fn number_in(n: f64, decimals: usize, l: Locale) -> String {
    let (point, sep) = (locale_match!(l => LC_NUMERIC::DECIMAL_POINT), locale_match!(l => LC_NUMERIC::THOUSANDS_SEP));
    let text = format!("{:.*}", decimals, n.abs());
    let (whole, frac) = text.split_once('.').unwrap_or((&text, ""));
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push_str(sep);
        }
        grouped.push(c);
    }
    let sign = if n < 0.0 && text.bytes().any(|c| c.is_ascii_digit() && c != b'0') { "-" } else { "" };
    if frac.is_empty() { format!("{sign}{grouped}") } else { format!("{sign}{grouped}{point}{frac}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_locale_follows_the_language_shown_in_the_region_asked() {
        assert_eq!(locale_for("de_AT", "de"), Locale::de_AT);
        assert_eq!(locale_for("de", "de"), Locale::de_DE);
        assert_eq!(locale_for("ja", "ja"), Locale::ja_JP);
        assert_eq!(locale_for("pt_BR", "pt_BR"), Locale::pt_BR);
        assert_eq!(locale_for("de_DE", "en"), Locale::en_US, "a page in English has English dates");
    }

    #[test]
    fn numbers_take_the_languages_separators() {
        assert_eq!(number_in(1234.56, 1, Locale::en_US), "1,234.6");
        assert_eq!(number_in(1234.56, 1, Locale::de_DE), "1.234,6");
        assert_eq!(number_in(12.0, 0, Locale::de_DE), "12");
        assert_eq!(number_in(-0.04, 1, Locale::en_US), "0.0");
        assert_eq!(number_in(-1234567.0, 0, Locale::en_US), "-1,234,567");
    }

    #[test]
    fn dates_take_the_languages_names() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 20).unwrap();
        assert_eq!(d.format_localized("%A, %B %-d", locale_for("en", "en")).to_string(), "Friday, November 20");
        assert_eq!(d.format_localized("%A, %-d. %B", Locale::de_DE).to_string(), "Freitag, 20. November");
    }
}
