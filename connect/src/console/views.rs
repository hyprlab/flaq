//! The console's pages, rendered from templates/ with minijinja: the same
//! Jinja, classes and stylesheets as the Messaging Server's console, in the
//! asker's language (crate::i18n says how templates mark their text).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use flaq_i18n::{formats, tr, tr_dyn, tr_noop};
use minijinja::{Environment, Value, context};

use super::{Signed, accounts, catalog, data, token};
use crate::pages::Face;
use crate::stats;
use crate::{Connect, homes};

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

type Shared = State<Arc<Connect>>;

const TEMPLATES: &[(&str, &str)] = &[
    ("macros.html", include_str!("templates/macros.html")),
    ("frame.html", include_str!("templates/frame.html")),
    ("card.html", include_str!("templates/card.html")),
    ("shell.html", include_str!("templates/shell.html")),
    ("login.html", include_str!("templates/login.html")),
    ("setup.html", include_str!("templates/setup.html")),
    ("overview.html", include_str!("templates/overview.html")),
    ("servers.html", include_str!("templates/servers.html")),
    ("names.html", include_str!("templates/names.html")),
    ("settings.html", include_str!("templates/settings.html")),
    ("accounts.html", include_str!("templates/accounts.html")),
    ("reset.html", include_str!("templates/reset.html")),
];

/// The rail: (address, section, label, icon).
const NAV: &[(&str, &str, &str, &str)] = &[
    ("/admin", "overview", tr_noop!("Overview"), "activity"),
    ("/admin/servers", "servers", tr_noop!("Servers"), "devices"),
    ("/admin/names", "names", tr_noop!("Names"), "at"),
    ("/admin/accounts", "accounts", tr_noop!("Accounts"), "people"),
    ("/admin/settings", "settings", tr_noop!("Settings"), "settings"),
];

fn icon(name: &str) -> Value {
    let path = ICONS.iter().find(|(n, _)| *n == name).map_or("", |(_, p)| p);
    Value::from_safe_string(format!(r#"<svg viewBox="0 0 24 24" aria-hidden="true">{path}</svg>"#))
}

/// "28 Nov 2026, 21:40 UTC" for a stored time, or "never".
fn when(at: &str) -> String {
    // Translators: a date and time, as strftime lays it out: "28 Nov 2026, 21:40 UTC". Keep UTC.
    let pattern = tr!("%-d %b %Y, %H:%M UTC");
    chrono::DateTime::parse_from_rfc3339(at)
        .map_or_else(|_| tr!("never"), |t| formats::time(&t, &pattern, crate::I18N_DOMAIN))
}

/// 1,234 or 1.234: a count in the language of the page.
fn number(n: i64) -> String {
    formats::number(n as f64, 0, crate::I18N_DOMAIN)
}

static ENV: LazyLock<Environment<'static>> = LazyLock::new(|| {
    let mut env = crate::i18n::environment(TEMPLATES);
    env.add_function("icon", icon);
    env.add_global("shortest_password", accounts::SHORTEST_PASSWORD);
    env.add_filter("when", |at: String| when(&at));
    env.add_filter("number", number);
    env
});

pub(crate) fn render(name: &str, ctx: Value) -> Response {
    let ctx = context! { catalog => catalog::for_scripts().map(Value::from_safe_string), ..ctx };
    let Ok(html) = ENV.get_template(name).and_then(|t| t.render(ctx)) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, tr!("This page could not be shown.")).into_response();
    };
    let mut resp = Html(html).into_response();
    let policy =
        "default-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";
    let headers = resp.headers_mut();
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(policy));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    resp
}

/// A page inside the rail, for `me`, with `extra` for its template.
fn page(name: &str, me: &Signed, section: &str, title: &str, lede: &str, extra: Value) -> Response {
    let nav: Vec<_> = NAV.iter().map(|(href, name, label, glyph)| (href, name, tr_dyn!(label), glyph)).collect();
    let ctx = context! { csrf => me.admin.csrf, me => context! { id => me.admin.id, name => me.admin.name,
    email => me.admin.email }, nav, section, title, lede, ..extra };
    render(&format!("{name}.html"), ctx)
}

pub async fn login(State(c): Shared, headers: axum::http::HeaderMap) -> Response {
    if token(&headers).and_then(|t| accounts::session(&c.store, &t)).is_some() {
        return Redirect::to("/admin").into_response();
    }
    render(
        "login.html",
        context! { title => tr!("Sign in"), host => c.config.host, has_admins => accounts::any_admin(&c.store) },
    )
}

pub async fn setup(State(c): Shared) -> Response {
    render("setup.html", context! { title => tr!("Create an admin account"), host => c.config.host })
}

pub async fn overview(State(c): Shared, me: Signed) -> Response {
    let (day, week) = (stats::since(&c.store, 24), stats::since(&c.store, 24 * 7));
    let n = |m: &HashMap<String, i64>, kind: &str| m.get(kind).copied().unwrap_or(0);
    let counts = data::counts(&c.store);
    let tiles = [
        // Translators: the number of servers listed here.
        (tr!("Listed"), counts.listed),
        (tr!("Online now"), c.gates.online().len() as i64),
        (tr!("Names"), counts.names),
        (tr!("Let in today"), n(&day, stats::ADMITTED)),
        (tr!("Punched today"), n(&day, stats::PUNCHED)),
    ];
    let kinds = [
        (tr!("Apps let in"), stats::ADMITTED),
        (tr!("Apps refused"), stats::REFUSED),
        (tr!("Asked for a server that was offline"), stats::OFFLINE),
        (tr!("Punched through"), stats::PUNCHED),
        (tr!("Punches that failed"), stats::PUNCH_FAILED),
    ];
    let activity: Vec<_> = kinds.iter().map(|(label, k)| (label, n(&day, k), n(&week, k))).collect();
    let expires = c.config.certs.first().and_then(|cert| flaq_proto::tls::not_after(cert));
    let expires = expires
        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        .map_or_else(|| tr!("unknown"), |t| when(&t.to_rfc3339()));
    let addresses =
        if c.config.trust_proxy { tr!("From the proxy's X-Forwarded-For") } else { tr!("From each connection") };
    let facts = [
        (tr!("Version"), env!("CARGO_PKG_VERSION").to_owned()),
        (tr!("Host"), c.config.host.clone()),
        (tr!("QUIC port"), c.config.quic_port.to_string()),
        (tr!("Certificate valid until"), expires),
        (tr!("Where askers' addresses come from"), addresses),
        (tr!("Blocked servers"), number(counts.blocked)),
    ];
    let lede =
        tr!("What this Connect is doing. It counts what it does, never who: no server's or app's address is kept.");
    page("overview", &me, "overview", &tr!("Overview"), &lede, context! { tiles, activity, facts })
}

pub async fn servers(State(c): Shared, me: Signed) -> Response {
    let lede = tr!("Every server listed here. Online means it is connected now.");
    let ctx = context! { servers => data::servers(&c), blocked => data::blocked(&c.store) };
    page("servers", &me, "servers", &tr!("Servers"), &lede, ctx)
}

pub async fn names(State(c): Shared, me: Signed) -> Response {
    let online = c.gates.online();
    let rows: Vec<_> = crate::names::all(&c.store)
        .into_iter()
        .map(|n| context! { online => online.contains(&n.id), ..Value::from_serialize(&n) })
        .collect();
    let lede = tr!("The names servers are listed under, first come, first served.");
    page("names", &me, "names", &tr!("Names"), &lede, context! { names => rows })
}

pub async fn accounts(State(c): Shared, me: Signed) -> Response {
    let (on, mail) = (homes::on(&c.store), homes::mail::smtp(&c.store).is_some());
    let ctx = context! { people => homes::people::all(&c.store), domain => c.config.handle_domain, on, mail };
    let lede = tr!("The people whose home is this Connect: they sign in here, and join servers with it.");
    page("accounts", &me, "accounts", &tr!("Accounts"), &lede, ctx)
}

pub async fn settings(State(c): Shared, me: Signed) -> Response {
    let face = Face::of(&c);
    let get = |key: &str| c.store.setting(key).unwrap_or_default();
    let smtp = context! { host => get("smtp_host"), port => get("smtp_port"), security => get("smtp_security"),
    username => get("smtp_username"), from => get("smtp_from"), has_password => !get("smtp_password").is_empty() };
    let ctx = context! { operator => face.operator, policy_url => face.policy_url, download_url => face.download_url,
    admins => accounts::list(&c.store), homes_on => homes::on(&c.store), smtp, domain => c.config.handle_domain };
    let lede = tr!("What this Connect says about itself, and who runs it.");
    page("settings", &me, "settings", &tr!("Settings"), &lede, ctx)
}
