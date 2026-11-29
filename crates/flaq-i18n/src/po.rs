//! Reading a gettext .po file: each translated message, its plural forms,
//! and the language's rule for choosing among them. Fuzzy entries and
//! untranslated ones are left out, so English shows instead.

use std::collections::HashMap;

use crate::plural::Rule;

pub struct Catalog {
    /// msgid -> its translations: one, or one per plural form.
    pub messages: HashMap<String, Vec<String>>,
    pub plural: Rule,
    /// The Plural-Forms header as written, for a script to read the same rule.
    pub plural_forms: String,
}

#[derive(Default)]
struct Entry {
    fuzzy: bool,
    /// Messages with a context are for another kind of caller; Flaq uses none.
    context: bool,
    id: String,
    strs: Vec<String>,
}

/// What a line of only a quoted string continues.
#[derive(Clone, Copy)]
enum Target {
    Nothing,
    Context,
    Id,
    Str(usize),
}

/// A quoted .po string, with its escapes undone.
fn unquote(text: &str) -> String {
    let inner = text.trim().strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or("");
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

impl Catalog {
    pub fn parse(text: &str) -> Self {
        let mut entries = Vec::new();
        let mut entry = Entry::default();
        let mut target = Target::Nothing;
        for line in text.lines().map(str::trim) {
            if line.is_empty() {
                entries.push(std::mem::take(&mut entry));
                target = Target::Nothing;
            } else if line.starts_with('#') {
                let flags = line.strip_prefix("#,").unwrap_or("");
                entry.fuzzy |= flags.split(',').any(|f| f.trim() == "fuzzy");
            } else if line.starts_with('"') {
                let more = unquote(line);
                match target {
                    Target::Id => entry.id.push_str(&more),
                    Target::Str(n) => entry.strs[n].push_str(&more),
                    Target::Context => entry.context |= !more.is_empty(),
                    Target::Nothing => {}
                }
            } else {
                target = Self::keyword(&mut entry, line);
            }
        }
        entries.push(entry);
        Self::from_entries(entries)
    }

    /// A line starting with a keyword: msgctxt, msgid, msgid_plural, msgstr.
    fn keyword(entry: &mut Entry, line: &str) -> Target {
        let (word, value) = line.split_once(' ').unwrap_or((line, ""));
        if let Some(n) = word.strip_prefix("msgstr[").and_then(|w| w.strip_suffix(']')) {
            let n: usize = n.parse().unwrap_or(0);
            entry.strs.resize(entry.strs.len().max(n + 1), String::new());
            entry.strs[n] = unquote(value);
            return Target::Str(n);
        }
        match word {
            "msgctxt" => {
                entry.context = !unquote(value).is_empty();
                Target::Context
            }
            "msgid" => {
                entry.id = unquote(value);
                Target::Id
            }
            "msgstr" => {
                entry.strs = vec![unquote(value)];
                Target::Str(0)
            }
            _ => Target::Nothing, // msgid_plural: the English plural, already in the code
        }
    }

    fn from_entries(entries: Vec<Entry>) -> Self {
        let mut plural = Rule::english();
        let mut plural_forms = String::from("nplurals=2; plural=(n != 1);");
        let mut messages = HashMap::new();
        for e in entries {
            if e.id.is_empty() {
                let header = e.strs.first().map(String::as_str).unwrap_or("");
                if let Some(rule) = header.lines().find_map(|l| l.strip_prefix("Plural-Forms:"))
                    && let Some(parsed) = Rule::parse(rule)
                {
                    (plural, plural_forms) = (parsed, rule.trim().to_owned());
                }
                continue;
            }
            let translated = !e.strs.is_empty() && e.strs.iter().all(|s| !s.is_empty());
            if translated && !e.fuzzy && !e.context {
                messages.insert(e.id, e.strs);
            }
        }
        Self { messages, plural, plural_forms }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PO: &str = r#"
msgid ""
msgstr ""
"Content-Type: text/plain; charset=UTF-8\n"
"Plural-Forms: nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);\n"

#: clients/desktop/src/sidebar.rs:12
msgid "Threads"
msgstr "Wątki"

msgid "A long "
"message"
msgstr "Długa "
"wiadomość \"cytat\""

#, fuzzy
msgid "Saved"
msgstr "Zapisane?"

msgid "Not yet"
msgstr ""

msgid "{n} reply"
msgid_plural "{n} replies"
msgstr[0] "{n} odpowiedź"
msgstr[1] "{n} odpowiedzi"
msgstr[2] "{n} odpowiedzi"
"#;

    #[test]
    fn a_catalog_keeps_translations_and_leaves_out_fuzzy_and_empty_ones() {
        let c = Catalog::parse(PO);
        assert_eq!(c.messages["Threads"], vec!["Wątki"]);
        assert_eq!(c.messages["A long message"], vec!["Długa wiadomość \"cytat\""]);
        assert!(!c.messages.contains_key("Saved") && !c.messages.contains_key("Not yet"));
        assert_eq!(c.messages["{n} reply"].len(), 3);
        assert_eq!((c.plural.form(1), c.plural.form(3), c.plural.form(5), c.plural.form(22)), (0, 1, 2, 1));
        assert!(c.plural_forms.starts_with("nplurals=3; plural=(n%10==1"));
    }
}
