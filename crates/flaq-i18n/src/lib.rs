//! Flaq's translations for its Rust parts (docs/TRANSLATING.md): gettext
//! catalogs from locale/<lang>/LC_MESSAGES/<domain>.po, built into the
//! binary, and the macros that mark and translate text:
//!
//! ```ignore
//! const I18N_DOMAIN: &str = "desktop"; // at the crate's root: its catalog
//! tr!("Sign in")                             // a String, in the language chosen
//! tr!("Signed in as {name}", name = me.name) // {name} filled in after translating
//! trn!("{n} reply", "{n} replies", count)    // the plural form the count takes
//! const LABEL: &str = tr_noop!("Threads");   // marked for the .pot, translated later
//! tr_dyn!(LABEL)                             //   with this
//! ```
//!
//! tools/i18n.py finds these in the code and writes locale/<domain>.pot. A
//! message with no translation in the chosen language shows in English.

#[cfg(feature = "formats")]
pub mod formats;
mod plural;
mod po;

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

use po::Catalog;

include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));

static PARSED: LazyLock<HashMap<(&str, &str), Catalog>> =
    LazyLock::new(|| CATALOGS.iter().map(|(domain, lang, text)| ((*domain, *lang), Catalog::parse(text))).collect());

/// The language chosen for the whole program, as for the desktop app.
static LANGUAGE: RwLock<String> = RwLock::new(String::new());

#[cfg(feature = "tokio")]
tokio::task_local! {
    /// The language of the one asking, for a server answering requests.
    static ASKED: String;
}

/// `de_DE.UTF-8`, `de-de` or `de_DE@euro` as `de_DE`; `pt-br` as `pt_BR`.
pub fn normalize(tag: &str) -> String {
    let tag = tag.split(['.', '@']).next().unwrap_or("").trim().replace('-', "_");
    match tag.split_once('_') {
        Some((lang, region)) => format!("{}_{}", lang.to_lowercase(), region.to_uppercase()),
        None => tag.to_lowercase(),
    }
}

/// The language the system is set to (LC_ALL, LC_MESSAGES, then LANG; on
/// Windows, which has none of those, the display language), or English.
pub fn system_language() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|var| std::env::var(var).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX" && !v.starts_with("C."))
        .or_else(windows_language)
        .map_or_else(|| "en".into(), |v| normalize(&v))
}

/// Windows' display language for this user, such as `de-DE`.
#[cfg(windows)]
fn windows_language() -> Option<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
        fn LCIDToLocaleName(locale: u32, name: *mut u16, length: i32, flags: u32) -> i32;
    }
    let mut name = [0u16; 85];
    // SAFETY: the buffer is as long as the length given, and Windows writes
    // at most that many characters, the terminating zero included.
    let written = unsafe { LCIDToLocaleName(u32::from(GetUserDefaultUILanguage()), name.as_mut_ptr(), 85, 0) };
    let written = usize::try_from(written).ok().filter(|&n| n > 1)?;
    Some(String::from_utf16_lossy(&name[..written - 1]))
}

#[cfg(not(windows))]
fn windows_language() -> Option<String> {
    None
}

pub fn set_language(tag: &str) {
    *LANGUAGE.write().unwrap() = normalize(tag);
}

/// Runs `work` with `language` as the language of every message it makes.
#[cfg(feature = "tokio")]
pub async fn scope<F: std::future::Future>(language: String, work: F) -> F::Output {
    ASKED.scope(language, work).await
}

/// The language text is shown in now (`de`, `pt_BR`): the asker's inside
/// scope(), otherwise the one set for the program, English by default.
pub fn language() -> String {
    #[cfg(feature = "tokio")]
    if let Ok(asked) = ASKED.try_with(Clone::clone) {
        return asked;
    }
    let set = LANGUAGE.read().unwrap().clone();
    if set.is_empty() { "en".into() } else { set }
}

/// The current language's catalog of `domain`, as a script needs it: every
/// translated message (one form, or one per plural form) and the
/// Plural-Forms rule that picks among them. None in English.
pub struct Messages {
    pub translations: &'static HashMap<String, Vec<String>>,
    pub plural_forms: &'static str,
}

pub fn messages(domain: &str) -> Option<Messages> {
    catalog(domain).map(|c| Messages { translations: &c.messages, plural_forms: &c.plural_forms })
}

/// The languages `domain` has a catalog in, English (the code's own) first.
pub fn languages(domain: &str) -> Vec<&'static str> {
    let mut all = vec!["en"];
    all.extend(CATALOGS.iter().filter(|(d, _, _)| *d == domain).map(|(_, lang, _)| *lang));
    all
}

/// The language of `available` that suits `wanted`: itself, or its language without the region.
fn pick<'a>(available: &[&'a str], wanted: &str) -> Option<&'a str> {
    let base = wanted.split('_').next().unwrap_or(wanted);
    let found = available.iter().find(|l| **l == wanted).or_else(|| available.iter().find(|l| **l == base));
    found.copied()
}

/// The best of `domain`'s languages for an Accept-Language header, or English.
pub fn negotiate(domain: &str, accept: &str) -> String {
    let available = languages(domain);
    let mut wanted: Vec<(f32, String)> = accept
        .split(',')
        .filter_map(|part| {
            let mut bits = part.split(';');
            let tag = normalize(bits.next()?);
            let q = bits.find_map(|b| b.trim().strip_prefix("q=")?.parse().ok()).unwrap_or(1.0);
            (!tag.is_empty() && q > 0.0).then_some((q, tag))
        })
        .collect();
    wanted.sort_by(|a, b| b.0.total_cmp(&a.0));
    wanted.iter().find_map(|(_, tag)| pick(&available, tag)).unwrap_or("en").to_owned()
}

fn catalog(domain: &str) -> Option<&'static Catalog> {
    let mine: Vec<(&'static str, &'static str)> =
        CATALOGS.iter().filter(|(d, _, _)| *d == domain).map(|(d, l, _)| (*d, *l)).collect();
    let offered: Vec<&str> = mine.iter().map(|(_, lang)| *lang).collect();
    let lang = pick(&offered, &language())?;
    PARSED.get(&(mine[0].0, lang))
}

fn lookup<'a>(catalog: Option<&'static Catalog>, msgid: &'a str) -> Cow<'a, str> {
    match catalog.and_then(|c| c.messages.get(msgid)) {
        Some(forms) => Cow::Borrowed(forms[0].as_str()),
        None => Cow::Borrowed(msgid),
    }
}

fn lookup_plural<'a>(catalog: Option<&'static Catalog>, one: &'a str, other: &'a str, n: u64) -> Cow<'a, str> {
    if let Some(c) = catalog
        && let Some(forms) = c.messages.get(one)
        && let Some(form) = forms.get(c.plural.form(n))
    {
        return Cow::Borrowed(form.as_str());
    }
    Cow::Borrowed(if n == 1 { one } else { other })
}

/// `msgid` in the current language. tr! and tr_dyn! call this.
pub fn gettext<'a>(domain: &str, msgid: &'a str) -> Cow<'a, str> {
    lookup(catalog(domain), msgid)
}

/// The form of `one`/`other` that `n` takes in the current language. trn! calls this.
pub fn ngettext<'a>(domain: &str, one: &'a str, other: &'a str, n: u64) -> Cow<'a, str> {
    lookup_plural(catalog(domain), one, other, n)
}

/// `text` with each `{name}` replaced by its value, in one pass: a value
/// that itself holds `{name}`, such as a topic someone typed, stays as it is.
pub fn fill(text: &str, args: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let found = after.find('}').and_then(|close| {
            let value = args.iter().find(|(name, _)| *name == &after[..close])?;
            Some((close, &value.1))
        });
        match found {
            Some((close, value)) => {
                out.push_str(value);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Text in the caller's catalog (its crate's `I18N_DOMAIN`), translated now.
// `crate::I18N_DOMAIN` is the calling crate's own: which catalog it reads.
#[allow(clippy::crate_in_macro_def)]
#[macro_export]
macro_rules! tr {
    ($msg:literal $(,)?) => {
        $crate::gettext(crate::I18N_DOMAIN, $msg).into_owned()
    };
    ($msg:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::fill(
            &$crate::gettext(crate::I18N_DOMAIN, $msg),
            &[$((stringify!($name), ::std::string::ToString::to_string(&$value))),+],
        )
    };
}

/// A count's form of a message: `{n}` is the count; other `{name}`s as for tr!.
// `crate::I18N_DOMAIN` is the calling crate's own: which catalog it reads.
#[allow(clippy::crate_in_macro_def)]
#[macro_export]
macro_rules! trn {
    ($one:literal, $other:literal, $n:expr $(, $name:ident = $value:expr)* $(,)?) => {{
        let n = $n;
        $crate::fill(
            &$crate::ngettext(crate::I18N_DOMAIN, $one, $other, n as u64),
            &[("n", ::std::string::ToString::to_string(&n)) $(, (stringify!($name), ::std::string::ToString::to_string(&$value)))*],
        )
    }};
}

/// Marks text for the catalog where it can't be translated yet, as in a
/// constant table; tr_dyn! translates it where it is used.
#[macro_export]
macro_rules! tr_noop {
    ($msg:literal) => {
        $msg
    };
}

/// Text marked with tr_noop!, translated now.
// `crate::I18N_DOMAIN` is the calling crate's own: which catalog it reads.
#[allow(clippy::crate_in_macro_def)]
#[macro_export]
macro_rules! tr_dyn {
    ($msg:expr) => {
        $crate::gettext(crate::I18N_DOMAIN, $msg).into_owned()
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_system_settings_come_out_the_same() {
        assert_eq!(normalize("de_DE.UTF-8"), "de_DE");
        assert_eq!(normalize("pt-br"), "pt_BR");
        assert_eq!(normalize("sr_RS@latin"), "sr_RS");
        assert_eq!(normalize("FR"), "fr");
        assert_eq!(fill("{n} of {total}", &[("n", "2".into()), ("total", "5".into())]), "2 of 5");
        let typed = [("name", "Ada".into()), ("topic", "{name} {x}".into())];
        assert_eq!(fill("{name} set the topic: {topic} {", &typed), "Ada set the topic: {name} {x} {");
    }

    #[test]
    fn the_best_language_on_offer_wins_and_english_is_the_fallback() {
        let offered = ["en", "de", "pt_BR"];
        assert_eq!(pick(&offered, "de_AT"), Some("de"), "the language without its region");
        assert_eq!(pick(&offered, "pt_BR"), Some("pt_BR"));
        assert_eq!(pick(&offered, "pt_PT"), None, "no plain pt on offer");
        assert_eq!(negotiate("nothing-here", "de-DE,de;q=0.9,en;q=0.8"), "en");
    }

    #[test]
    fn a_message_without_a_translation_stays_as_it_is() {
        let c: &'static Catalog = Box::leak(Box::new(Catalog::parse(
            "msgid \"Threads\"\nmsgstr \"Fäden\"\n\nmsgid \"{n} reply\"\nmsgid_plural \"{n} replies\"\nmsgstr[0] \"{n} Antwort\"\nmsgstr[1] \"{n} Antworten\"\n",
        )));
        assert_eq!(lookup(Some(c), "Threads"), "Fäden");
        assert_eq!(lookup(Some(c), "Saved"), "Saved");
        assert_eq!(lookup(None, "Threads"), "Threads");
        assert_eq!(lookup_plural(Some(c), "{n} reply", "{n} replies", 1), "{n} Antwort");
        assert_eq!(lookup_plural(Some(c), "{n} reply", "{n} replies", 3), "{n} Antworten");
        assert_eq!(lookup_plural(None, "{n} reply", "{n} replies", 3), "{n} replies");
    }
}
