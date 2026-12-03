//! AutoMod's keyword and link rules, which the apps enforce since the server
//! can't read messages (docs/API.md#automod). A keyword rule's words are
//! hidden from members' apps: each is kept as a salted hash of how it
//! matches and its letters, and a message is checked by hashing every way
//! its words could match (each word, its beginnings, endings and pieces, and
//! runs of words) and looking for one of them. Hidden is not secret: an app
//! holding the hashes can test guesses against them, one at a time.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{LazyLock, Mutex};

use regex::Regex;
use sha2::{Digest, Sha256};

use crate::codec::random;
use crate::moderation::Rule;

static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bhttps?://([a-z0-9.-]+)").expect("the link pattern compiles"));
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}_*'-]+").expect("the word pattern compiles"));

/// Words longer than this are not searched for pieces inside them.
const LONGEST: usize = 48;
/// The most words a hidden phrase may run to.
const PHRASE: usize = 8;

/// Words as a keyword rule keeps them: a fresh salt, and each word hidden.
pub fn hide(words: &[String]) -> (String, Vec<String>) {
    let salt = hex(&random::<16>());
    let hidden = words.iter().filter_map(|w| form_of(w)).map(|f| digest(&salt, &f)).collect();
    (salt, hidden)
}

/// Whether a rule's entry is a hidden word (`#` and 32 hex digits).
pub fn is_hidden(entry: &str) -> bool {
    entry.len() == 33 && entry.starts_with('#') && entry[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// How a keyword matches, then its letters: `=` the whole word, `^` its
/// beginning (`spam*`), `$` its end (`*ware`), `~` anywhere in it (`*oo*`),
/// `&` words in a row (`free money`).
fn form_of(word: &str) -> Option<String> {
    let w = word.trim().to_lowercase();
    let core = w.trim_matches('*');
    if core.is_empty() {
        return None;
    }
    if core.contains(char::is_whitespace) {
        let run: Vec<&str> = WORD.find_iter(core).map(|m| m.as_str()).collect();
        return (!run.is_empty()).then(|| format!("&{}", run.join(" ")));
    }
    let how = match (w.starts_with('*'), w.ends_with('*')) {
        (true, true) => '~',
        (true, false) => '$',
        (false, true) => '^',
        (false, false) => '=',
    };
    Some(format!("{how}{core}"))
}

fn digest(salt: &str, form: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"flaq-automod\0");
    h.update(salt.as_bytes());
    h.update(b"\0");
    h.update(form.as_bytes());
    format!("#{}", hex(&h.finalize()[..16]))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Every form in which `text` (lower case) could match a keyword.
fn forms(text: &str) -> Vec<String> {
    let words: Vec<&str> = WORD.find_iter(text).map(|m| m.as_str()).collect();
    let mut out = Vec::new();
    for w in &words {
        let cuts: Vec<usize> = w.char_indices().map(|(i, _)| i).chain([w.len()]).collect();
        let n = cuts.len() - 1;
        out.push(format!("={w}"));
        out.extend((1..=n).map(|i| format!("^{}", &w[..cuts[i]])));
        out.extend((0..n).map(|i| format!("${}", &w[cuts[i]..])));
        if n <= LONGEST {
            out.extend(
                (0..n)
                    .flat_map(|i| (i + 1..=n).map(move |j| (i, j)))
                    .map(|(i, j)| format!("~{}", &w[cuts[i]..cuts[j]])),
            );
        }
    }
    for len in 2..=PHRASE.min(words.len()) {
        out.extend(words.windows(len).map(|run| format!("&{}", run.join(" "))));
    }
    out
}

/// Whether `text` says one of a rule's hidden words. Messages are checked
/// as they are drawn, so each answer is kept.
fn says_hidden(rule: &Rule, text: &str) -> bool {
    static MEMO: LazyLock<Mutex<HashMap<u64, bool>>> = LazyLock::new(Mutex::default);
    let mut key = DefaultHasher::new();
    (&rule.salt, &rule.words, text).hash(&mut key);
    let key = key.finish();
    if let Some(&known) = MEMO.lock().ok().and_then(|m| m.get(&key).copied()).as_ref() {
        return known;
    }
    let hidden: HashSet<&str> = rule.words.iter().map(String::as_str).filter(|w| is_hidden(w)).collect();
    let said = forms(text).iter().any(|f| hidden.contains(digest(&rule.salt, f).as_str()));
    if let Ok(mut memo) = MEMO.lock() {
        if memo.len() > 4096 {
            memo.clear();
        }
        memo.insert(key, said);
    }
    said
}

/// Whether `word` (with `*` standing for any letters at either end) is in
/// `text`: a rule written before words were hidden.
fn says(text: &str, word: &str) -> bool {
    let (starts, ends) = (word.starts_with('*'), word.ends_with('*'));
    let core = word.trim_matches('*');
    if core.is_empty() {
        return false;
    }
    if core.contains(' ') {
        return text.contains(core);
    }
    WORD.find_iter(text).any(|w| {
        let w = w.as_str();
        match (starts, ends) {
            (true, true) => w.contains(core),
            (true, false) => w.ends_with(core),
            (false, true) => w.starts_with(core),
            (false, false) => w == core,
        }
    })
}

fn says_any(rule: &Rule, text: &str) -> bool {
    rule.words.iter().any(|w| !is_hidden(w) && says(text, w))
        || (rule.words.iter().any(|w| is_hidden(w)) && says_hidden(rule, text))
}

/// The first enabled keyword or link rule `text` breaks, for someone holding
/// `roles`; mentions are the server's to count.
pub fn breaks<'a>(rules: &'a [Rule], text: &str, roles: &[i64]) -> Option<&'a Rule> {
    let lower = text.to_lowercase();
    rules.iter().filter(|r| r.enabled && !r.exempt_role_ids.iter().any(|id| roles.contains(id))).find(|r| {
        match r.kind.as_str() {
            "keyword" => says_any(r, &lower),
            "links" => LINK.captures_iter(&lower).any(|c| {
                let host = c[1].trim_start_matches("www.");
                !r.words.iter().any(|d| host == d.as_str() || host.ends_with(&format!(".{d}")))
            }),
            _ => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(kind: &str, words: &[&str]) -> Rule {
        Rule {
            kind: kind.into(),
            words: words.iter().map(|w| w.to_string()).collect(),
            enabled: true,
            ..Rule::default()
        }
    }

    fn hidden(words: &[&str]) -> Rule {
        let (salt, words) = hide(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>());
        Rule { kind: "keyword".into(), salt, words, enabled: true, ..Rule::default() }
    }

    #[test]
    fn keywords_match_whole_words_and_wildcards() {
        for rules in [
            [rule("keyword", &["bad", "spam*", "*ware", "free money", "*oo*"])],
            [hidden(&["bad", "spam*", "*ware", "Free  Money", "*oo*"])],
        ] {
            assert!(breaks(&rules, "That is BAD.", &[]).is_some());
            assert!(breaks(&rules, "badge", &[]).is_none());
            assert!(breaks(&rules, "spammers", &[]).is_some());
            assert!(breaks(&rules, "malware here", &[]).is_some());
            assert!(breaks(&rules, "get free money now", &[]).is_some());
            assert!(breaks(&rules, "so cool", &[]).is_some());
            assert!(breaks(&rules, "all fine", &[]).is_none());
        }
    }

    #[test]
    fn hidden_words_keep_no_letters() {
        // Words with letters no hex digit has, so a digest can't hold them by chance.
        let rule = hidden(&["spam", "worm hole"]);
        assert_eq!(rule.words.len(), 2);
        assert!(rule.words.iter().all(|w| is_hidden(w) && !w.contains("spam") && !w.contains("worm")));
        assert_ne!(hidden(&["bad"]).words, hidden(&["bad"]).words, "each rule has its own salt");
        // docs/API.md#automod
        assert_eq!(digest("0123456789abcdef", "=bad"), "#d8563bbf00e3d27fbd40695e2cdb62c1");
    }

    #[test]
    fn links_only_from_allowed_domains_and_exempt_roles() {
        let mut rules = [rule("links", &["example.com"])];
        assert!(breaks(&rules, "see https://docs.example.com/a", &[]).is_none());
        assert!(breaks(&rules, "see http://evil.test/a", &[]).is_some());
        rules[0].exempt_role_ids = vec![7];
        assert!(breaks(&rules, "see http://evil.test/a", &[7]).is_none());
        rules[0].enabled = false;
        assert!(breaks(&rules, "see http://evil.test/a", &[]).is_none());
    }
}
