//! Every request answered in the asker's language (docs/TRANSLATING.md):
//! the best of Connect's catalogs for its Accept-Language, for tr! in the
//! handlers and for the pages' templates.
//!
//! Templates mark text as Jinja's i18n extension does, which is how
//! tools/i18n.py reads them (Babel): `{{ _("Saved") }}`,
//! `{{ _("Signed in as %(name)s", name=me.name) }}` and
//! `{{ ngettext("%(num)s server", "%(num)s servers", n) }}`, with Python's
//! `%(name)s` placeholders, never tr!'s `{name}`. The text is translated
//! first and then filled in; as with Jinja's, the translation is the page's
//! own markup and each value filled into it is escaped, unless already safe.

use axum::extract::Request;
use axum::http::header;
use axum::middleware::Next;
use axum::response::Response;
use minijinja::value::Kwargs;
use minijinja::{Environment, Error, Value};

use crate::pages::escape;

/// Middleware: runs the rest of the request in the asker's language.
pub async fn in_their_language(request: Request, next: Next) -> Response {
    let asked = request.headers().get(header::ACCEPT_LANGUAGE).and_then(|v| v.to_str().ok()).unwrap_or("");
    flaq_i18n::scope(flaq_i18n::negotiate(crate::I18N_DOMAIN, asked), next.run(request)).await
}

/// `work` on a thread of its own, its text still in the asker's language.
pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (language, runtime) = (flaq_i18n::language(), tokio::runtime::Handle::current());
    let work = move || runtime.block_on(flaq_i18n::scope(language, async move { work() }));
    tokio::task::spawn_blocking(work).await.expect("the work finishes")
}

/// Templates that can say `_()`, `ngettext()` and `<html lang="{{ lang() }}">`.
pub fn environment(templates: &[(&'static str, &'static str)]) -> Environment<'static> {
    let mut env = Environment::new();
    for (name, source) in templates {
        env.add_template(name, source).expect("Connect's templates parse");
    }
    env.add_function("_", gettext);
    env.add_function("ngettext", ngettext);
    env.add_function("lang", || flaq_i18n::language().replace('_', "-"));
    env
}

fn gettext(msgid: String, values: Kwargs) -> Result<Value, Error> {
    let text = flaq_i18n::gettext(crate::I18N_DOMAIN, &msgid);
    Ok(Value::from_safe_string(fill(&text, &named(&values)?)))
}

fn ngettext(one: String, other: String, n: i64, values: Kwargs) -> Result<Value, Error> {
    let text = flaq_i18n::ngettext(crate::I18N_DOMAIN, &one, &other, n.max(0) as u64);
    let mut values = named(&values)?;
    if !values.iter().any(|(name, _)| name == "num") {
        values.push(("num".into(), Value::from(n)));
    }
    Ok(Value::from_safe_string(fill(&text, &values)))
}

fn named(values: &Kwargs) -> Result<Vec<(String, Value)>, Error> {
    values.args().map(|name| Ok((name.to_owned(), values.get::<Value>(name)?))).collect()
}

/// `text` with each `%(name)s` filled in, escaped unless it is safe already,
/// and `%%` as `%`. A placeholder with no value stays as it is.
fn fill(text: &str, values: &[(String, Value)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix('%') {
            out.push('%');
            rest = after;
            continue;
        }
        let placeholder = rest.strip_prefix('(').and_then(|r| r.split_once(")s"));
        let found = placeholder.and_then(|(name, after)| Some((values.iter().find(|(n, _)| n == name)?, after)));
        let Some(((_, value), after)) = found else {
            out.push('%');
            continue;
        };
        out.push_str(&if value.is_safe() { value.to_string() } else { escape(&value.to_string()) });
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use minijinja::context;

    #[test]
    fn placeholders_are_filled_after_translating_and_escaped_unless_safe() {
        let values =
            [("name".to_owned(), Value::from("<Ana>")), ("link".to_owned(), Value::from_safe_string("<b>".into()))];
        assert_eq!(fill("Signed in as %(name)s, %(link)s, 100%%", &values), "Signed in as &lt;Ana&gt;, <b>, 100%");
        assert_eq!(fill("%(missing)s and 5% off", &values), "%(missing)s and 5% off");
    }

    #[test]
    fn a_template_without_a_catalog_reads_in_english() {
        let env = environment(&[(
            "t.html",
            r#"<html lang="{{ lang() }}">{{ _("Signed in as %(name)s", name=who) }}. {{ ngettext("%(num)s server", "%(num)s servers", n) }}"#,
        )]);
        let html = env.get_template("t.html").unwrap().render(context! { who => "Ana & Bo", n => 3 }).unwrap();
        assert_eq!(html, r#"<html lang="en">Signed in as Ana &amp; Bo. 3 servers"#);
    }
}
