//! The console's pages, rendered from templates/ with minijinja: the same
//! Jinja, classes and stylesheets as the Messaging Server's console.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use minijinja::{Environment, Value, context};

use super::{Signed, accounts, data, token};
use crate::Connect;
use crate::pages::Face;
use crate::stats;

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
];

/// The rail: (address, section, label, icon).
const NAV: &[(&str, &str, &str, &str)] = &[
    ("/admin", "overview", "Overview", "activity"),
    ("/admin/servers", "servers", "Servers", "devices"),
    ("/admin/names", "names", "Names", "at"),
    ("/admin/settings", "settings", "Settings", "settings"),
];

fn icon(name: &str) -> Value {
    let path = ICONS.iter().find(|(n, _)| *n == name).map_or("", |(_, p)| p);
    Value::from_safe_string(format!(r#"<svg viewBox="0 0 24 24" aria-hidden="true">{path}</svg>"#))
}

/// "28 Nov 2026, 21:40 UTC" for a stored time, or "never".
fn when(at: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(at).map_or("never".into(), |t| t.format("%-d %b %Y, %H:%M UTC").to_string())
}

static ENV: LazyLock<Environment<'static>> = LazyLock::new(|| {
    let mut env = Environment::new();
    for (name, source) in TEMPLATES {
        env.add_template(name, source).expect("the console's templates parse");
    }
    env.add_function("icon", icon);
    env.add_filter("when", |at: String| when(&at));
    env
});

fn render(name: &str, ctx: Value) -> Response {
    let Ok(html) = ENV.get_template(name).and_then(|t| t.render(ctx)) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "The console couldn't draw this page.").into_response();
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
    let ctx = context! { csrf => me.admin.csrf, me => context! { id => me.admin.id, name => me.admin.name,
    email => me.admin.email }, nav => NAV, section, title, lede, ..extra };
    render(&format!("{name}.html"), ctx)
}

pub async fn login(State(c): Shared, headers: axum::http::HeaderMap) -> Response {
    if token(&headers).and_then(|t| accounts::session(&c.store, &t)).is_some() {
        return Redirect::to("/admin").into_response();
    }
    render(
        "login.html",
        context! { title => "Sign in", host => c.config.host, has_admins => accounts::any_admin(&c.store) },
    )
}

pub async fn setup(State(c): Shared) -> Response {
    render("setup.html", context! { title => "Make an admin account", host => c.config.host })
}

pub async fn overview(State(c): Shared, me: Signed) -> Response {
    let (day, week) = (stats::since(&c.store, 24), stats::since(&c.store, 24 * 7));
    let n = |m: &HashMap<String, i64>, kind: &str| m.get(kind).copied().unwrap_or(0);
    let counts = data::counts(&c.store);
    let tiles = [
        ("Listed", counts.listed),
        ("Online now", c.gates.online().len() as i64),
        ("Names", counts.names),
        ("Let in today", n(&day, stats::ADMITTED)),
        ("Punched today", n(&day, stats::PUNCHED)),
    ];
    let kinds = [
        ("Apps let in", stats::ADMITTED),
        ("Apps refused", stats::REFUSED),
        ("Asked for a server that was offline", stats::OFFLINE),
        ("Punched through", stats::PUNCHED),
        ("Punches that failed", stats::PUNCH_FAILED),
    ];
    let activity: Vec<_> = kinds.iter().map(|(label, k)| (label, n(&day, k), n(&week, k))).collect();
    let expires = c.config.certs.first().and_then(|cert| flaq_proto::tls::not_after(cert));
    let expires = expires
        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        .map_or("unknown".into(), |t| when(&t.to_rfc3339()));
    let addresses = if c.config.trust_proxy { "From the proxy's X-Forwarded-For" } else { "From each connection" };
    let facts = [
        ("Version", env!("CARGO_PKG_VERSION").to_owned()),
        ("Host", c.config.host.clone()),
        ("QUIC port", c.config.quic_port.to_string()),
        ("Certificate valid until", expires),
        ("Who is asking, for its limits", addresses.to_owned()),
        ("Blocked servers", counts.blocked.to_string()),
    ];
    let lede = "What this Connect is doing. It counts what it does, never who: no server's or app's address is kept.";
    page("overview", &me, "overview", "Overview", lede, context! { tiles, activity, facts })
}

pub async fn servers(State(c): Shared, me: Signed) -> Response {
    let lede = "Every server listed here. Online means its gate is connected now.";
    let ctx = context! { servers => data::servers(&c), blocked => data::blocked(&c.store) };
    page("servers", &me, "servers", "Servers", lede, ctx)
}

pub async fn names(State(c): Shared, me: Signed) -> Response {
    let online = c.gates.online();
    let rows: Vec<_> = crate::names::all(&c.store)
        .into_iter()
        .map(|n| context! { online => online.contains(&n.id), ..Value::from_serialize(&n) })
        .collect();
    let lede = "The names servers are listed under, first come, first served. A suspended name leads nowhere.";
    page("names", &me, "names", "Names", lede, context! { names => rows })
}

pub async fn settings(State(c): Shared, me: Signed) -> Response {
    let face = Face::of(&c);
    let ctx = context! { operator => face.operator, policy_url => face.policy_url, download_url => face.download_url,
    admins => accounts::list(&c.store) };
    page("settings", &me, "settings", "Settings", "What this Connect says about itself, and who runs it.", ctx)
}
