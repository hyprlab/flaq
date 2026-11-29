//! The catalog a console page carries for its scripts, which
//! server/flaq/static/js/i18n.js reads from
//! `<script type="application/json" id="i18n">`:
//! `{"messages": {msgid: translation}, "plural": "<Plural-Forms>"}`, holding
//! each message the console's scripts mark with `_()` that the asker's
//! language translates. English needs none.

use std::sync::LazyLock;

use serde_json::{Map, json};

use super::assets;

/// What the console's scripts mark, found in them once.
static MARKED: LazyLock<Vec<String>> = LazyLock::new(|| assets::scripts().flat_map(marked).collect());

/// The page's catalog as JSON to put in a `<script>`, or None in English.
pub fn for_scripts() -> Option<String> {
    let found = flaq_i18n::messages(crate::I18N_DOMAIN)?;
    let mut messages = Map::new();
    for msgid in MARKED.iter() {
        match found.translations.get(msgid).map(Vec::as_slice) {
            Some([one]) => messages.insert(msgid.clone(), json!(one)),
            Some(forms) => messages.insert(msgid.clone(), json!(forms)),
            None => None,
        };
    }
    Some(script_safe(&json!({"messages": messages, "plural": found.plural_forms}).to_string()))
}

/// JSON that can't end its `<script>` early: a `<` is only ever inside a
/// string, where its escape reads the same.
fn script_safe(json: &str) -> String {
    json.replace('<', "\\u003c")
}

/// The text a script marks with `_("...")`, and the first form of each
/// `ngettext("...", ...)`, which is how a catalog keys a plural.
fn marked(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for call in ["_(", "ngettext("] {
        let starts = source.match_indices(call).filter(|(at, _)| {
            !source[..*at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || "_$.".contains(c))
        });
        found.extend(starts.filter_map(|(at, _)| literal(source[at + call.len()..].trim_start())));
    }
    found
}

/// The JavaScript string `code` starts with, its escapes undone.
fn literal(code: &str) -> Option<String> {
    let mut chars = code.chars();
    let quote = chars.next().filter(|q| *q == '"' || *q == '\'')?;
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(match chars.next()? {
                'n' => '\n',
                't' => '\t',
                other => other,
            }),
            c if c == quote => return Some(out),
            c => out.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scripts_marked_text_is_found_with_each_plurals_first_form() {
        let found = marked(
            r#"toast(_("Copied")); x._("no"); fail(_( 'It\'s "here"' )); _(name); ngettext("%(n)s day", "%(n)s days", n);"#,
        );
        assert_eq!(found, ["Copied", r#"It's "here""#, "%(n)s day"]);
        assert!(MARKED.iter().any(|m| m == "Copied") && MARKED.iter().any(|m| m == "Cannot reach the server."));
    }

    #[test]
    fn english_carries_no_catalog_and_a_catalog_cant_end_its_script() {
        assert_eq!(script_safe(r#"{"messages":{"a":"</script>"}}"#), r#"{"messages":{"a":"\u003c/script>"}}"#);
        assert_eq!(for_scripts(), None);
    }
}
