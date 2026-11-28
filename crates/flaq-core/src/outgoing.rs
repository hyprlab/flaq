//! What leaves the composer, as every app makes it:
//! "@ana" becomes <@7>, "#general" <#3>, "@here" <!here>, outside code,
//! and the facts the server needs beside the cipher (who it mentions).

use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};

static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"```[\s\S]*?```|`[^`\n]*`").expect("valid"));
static AT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(^|[^\w<@.])@([a-z0-9][a-z0-9._-]{0,39})(?![\w-])").expect("valid"));
static HASH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(^|[^\w<&#])#([a-z0-9][a-z0-9_-]{0,79})(?![\w-])").expect("valid"));
static USER_TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<@(\d+)>").expect("valid"));
static ANY_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<@(\d+)>|<#(\d+)>|<!(here|channel)>").expect("valid"));

/// Who can be named: handles and channel names to ids.
pub struct Names<'a> {
    pub handles: &'a HashMap<String, i64>,
    pub channels: &'a HashMap<String, i64>,
}

fn outside_code(text: &str, f: impl Fn(&str) -> String) -> String {
    let (mut out, mut last) = (String::new(), 0);
    for m in CODE.find_iter(text).flatten() {
        out.push_str(&f(&text[last..m.start()]));
        out.push_str(m.as_str());
        last = m.end();
    }
    out + &f(&text[last..])
}

fn tokens_for(part: &str, names: &Names) -> String {
    let at = AT.replace_all(part, |c: &Captures| {
        let raw = &c[2];
        let word = raw.to_lowercase().trim_end_matches('.').to_owned();
        let rest = &raw[word.len()..];
        let special = match word.as_str() {
            "here" => Some("<!here>"),
            "channel" | "everyone" => Some("<!channel>"),
            _ => None,
        };
        match (special, names.handles.get(&word)) {
            (Some(s), _) => format!("{}{s}{rest}", &c[1]),
            (None, Some(id)) => format!("{}<@{id}>{rest}", &c[1]),
            _ => c[0].to_owned(),
        }
    });
    HASH.replace_all(&at, |c: &Captures| match names.channels.get(&c[2].to_lowercase()) {
        Some(id) => format!("{}<#{id}>", &c[1]),
        None => c[0].to_owned(),
    })
    .into_owned()
}

pub fn normalize(text: &str, names: &Names) -> String {
    outside_code(text.replace("\r\n", "\n").trim(), |part| tokens_for(part, names))
}

/// Normalized text as it was typed, for editing: tokens back to `@handle`,
/// `#channel`, `@here`; a token for someone no longer known stays as it is.
pub fn editable(text: &str, handles: &HashMap<i64, String>, channels: &HashMap<i64, String>) -> String {
    outside_code(text, |part| {
        ANY_TOKEN
            .replace_all(part, |c: &Captures| {
                let id = |i: usize| c.get(i).and_then(|m| m.as_str().parse::<i64>().ok());
                if let Some(name) = id(1).and_then(|id| handles.get(&id)) {
                    format!("@{name}")
                } else if let Some(name) = id(2).and_then(|id| channels.get(&id)) {
                    format!("#{name}")
                } else if let Some(all) = c.get(3) {
                    format!("@{}", all.as_str())
                } else {
                    c[0].to_owned()
                }
            })
            .into_owned()
    })
}

/// (mentions, mention_all) of normalized text.
pub fn mentions_of(text: &str) -> (Vec<i64>, Option<&'static str>) {
    let plain = CODE.replace_all(text, "");
    let ids: BTreeSet<i64> = USER_TOKEN.captures_iter(&plain).flatten().filter_map(|c| c[1].parse().ok()).collect();
    let all = if plain.contains("<!channel>") {
        Some("channel")
    } else if plain.contains("<!here>") {
        Some("here")
    } else {
        None
    };
    (ids.into_iter().collect(), all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_tokens_outside_code() {
        let handles = HashMap::from([("ana".to_owned(), 7)]);
        let channels = HashMap::from([("general".to_owned(), 3)]);
        let names = Names { handles: &handles, channels: &channels };
        assert_eq!(normalize(" hi @Ana. see #general `@ana` @here ", &names), "hi <@7>. see <#3> `@ana` <!here>");
        assert_eq!(normalize("mail me@ana.com or @nobody", &names), "mail me@ana.com or @nobody");
        assert_eq!(mentions_of("<@7> and <@7> <!here> `<@9>`"), (vec![7], Some("here")));
    }

    #[test]
    fn tokens_read_back_as_typed_for_editing() {
        let handles = HashMap::from([(7, "ana".to_owned())]);
        let channels = HashMap::from([(3, "general".to_owned())]);
        let text = "hi <@7>, see <#3> <!here> `<@7>` <@99>";
        assert_eq!(editable(text, &handles, &channels), "hi @ana, see #general @here `<@7>` <@99>");
    }
}
