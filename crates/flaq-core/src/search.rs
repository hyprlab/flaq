//! The blind search index (docs/ENCRYPTION.md#search), as the web client's
//! e2e-seal.js makes it: lower case, NFKD with nonspacing marks removed,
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
