//! The blind search index (docs/ENCRYPTION.md#search), as every app makes
//! it: lower case, NFKD with nonspacing marks removed,
//! mention tokens left out, runs of letters and digits, lengths in characters.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use hmac::{Hmac, Mac};
use regex::Regex;
use sha2::Sha256;
use unicode_normalization::UnicodeNormalization;

const MIN_PREFIX: usize = 3;
const MAX_WORD: usize = 24;
const MAX_TERMS: usize = 400;

static MARKUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[@#!][^>]*>").expect("valid"));
static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Mn}").expect("valid"));
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]+").expect("valid"));

pub fn words(text: &str) -> Vec<String> {
    let plain: String = MARKUP.replace_all(text, " ").to_lowercase().nfkd().collect();
    let plain = MARKS.replace_all(&plain, "");
    WORD.find_iter(&plain).map(|m| m.as_str().to_owned()).collect()
}

fn token(search_key: &[u8; 32], term: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(search_key).expect("HMAC takes any key");
    mac.update(term.as_bytes());
    mac.finalize().into_bytes()[..8].iter().map(|b| format!("{b:02x}")).collect()
}

fn terms(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for word in words(text) {
        let chars: Vec<char> = word.chars().take(MAX_WORD).collect();
        if chars.len() < 2 {
            continue;
        }
        found.insert(chars.iter().collect());
        for n in MIN_PREFIX..chars.len() {
            found.insert(chars[..n].iter().collect());
        }
        if found.len() >= MAX_TERMS {
            break;
        }
    }
    found
}

/// A message's search hashes, sorted, sent beside its cipher as `tokens`.
pub fn index_tokens(text: &str, search_key: &[u8; 32]) -> Vec<String> {
    let mut out: Vec<String> = terms(text).iter().map(|t| token(search_key, t)).collect();
    out.sort();
    out
}

/// Each typed word once, in order, as the index stores it.
pub fn query_words(query: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    words(query)
        .into_iter()
        .filter(|w| seen.insert(w.clone()) && w.chars().count() >= 2)
        .map(|w| w.chars().take(MAX_WORD).collect())
        .collect()
}

pub fn query_token(word: &str, search_key: &[u8; 32]) -> String {
    token(search_key, word)
}

/// The modifiers the server reads as they are (docs/API.md#lists-and-search).
const MODIFIERS: [&str; 9] = ["from", "mentions", "in", "has", "pinned", "before", "after", "during", "on"];

/// A typed search, split: the modifiers, sent as text; the words to find;
/// the words after a `-`, to leave out; and whether `has:link` asks for the
/// hashes of "http" and "www".
#[derive(Debug, Default, PartialEq)]
pub struct Parsed {
    pub q: String,
    pub words: Vec<String>,
    pub exclude: Vec<String>,
    pub link: bool,
}

pub fn parse_query(typed: &str) -> Parsed {
    let mut out = Parsed::default();
    let mut mods = Vec::new();
    for part in typed.split_whitespace() {
        let (name, value) = part.split_once(':').unwrap_or(("", ""));
        if MODIFIERS.contains(&name.to_lowercase().as_str()) && !value.is_empty() {
            out.link |= name.eq_ignore_ascii_case("has") && value.eq_ignore_ascii_case("link");
            mods.push(part);
        } else if let Some(rest) = part.strip_prefix('-').filter(|r| !r.is_empty()) {
            out.exclude.extend(query_words(rest));
        } else {
            out.words.extend(query_words(part));
        }
    }
    out.q = mods.join(" ");
    let mut seen = BTreeSet::new();
    out.words.retain(|w| seen.insert(w.clone()));
    out
}

/// One word's hashes under each of these search keys: the group the server
/// matches any one of.
pub fn group(word: &str, keys: &[[u8; 32]]) -> Vec<String> {
    let mut out: Vec<String> = keys.iter().map(|k| token(k, word)).collect();
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_splits_into_modifiers_words_and_exclusions() {
        let p = parse_query("Release NOTES from:@ana in:#general -draft has:link notes");
        assert_eq!(p.q, "from:@ana in:#general has:link");
        assert_eq!(p.words, ["release", "notes"]);
        assert_eq!(p.exclude, ["draft"]);
        assert!(p.link);
        assert_eq!(parse_query("café").words, ["cafe"]);
    }

    #[test]
    fn a_group_holds_the_word_under_every_key() {
        let keys = [[1u8; 32], [2u8; 32], [1u8; 32]];
        let g = group("release", &keys);
        assert_eq!(g.len(), 2);
        assert!(g.contains(&query_token("release", &[2u8; 32])));
    }
}
