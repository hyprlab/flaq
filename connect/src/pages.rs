//! What a browser sees: the home page, an invite link's page, and a plain
//! page for an address that leads nowhere, each from page.html, in the
//! asker's language.

use std::sync::LazyLock;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use flaq_i18n::tr;
use minijinja::{Environment, Value, context};

use crate::Connect;

/// What the public pages and `/.well-known/flaq` say about this Connect: the
/// console's settings, or the environment's until one is saved there.
pub struct Face {
    pub host: String,
    pub operator: String,
    pub policy_url: String,
    pub download_url: String,
}

/// The console's setting names.
pub const OPERATOR: &str = "operator";
pub const POLICY_URL: &str = "policy_url";
pub const DOWNLOAD_URL: &str = "download_url";

impl Face {
    pub fn of(connect: &Connect) -> Self {
        let (store, config) = (&connect.store, &connect.config);
        let saved = |key: &str, env: &str| store.setting(key).unwrap_or_else(|| env.to_owned());
        Self {
            host: config.host.clone(),
            operator: saved(OPERATOR, &config.operator),
            policy_url: saved(POLICY_URL, &config.policy_url),
            download_url: saved(DOWNLOAD_URL, &config.download_url),
        }
    }
}

/// A web address, as a link may lead to: never `javascript:` or the like.
pub fn web_address(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

const TEMPLATES: &[(&str, &str)] = &[
    ("page.html", include_str!("page.html")),
    ("home.html", include_str!("home.html")),
    ("invite.html", include_str!("invite.html")),
    ("message.html", include_str!("message.html")),
];

static PAGES: LazyLock<Environment<'static>> = LazyLock::new(|| crate::i18n::environment(TEMPLATES));

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// `text` escaped here, so the template writes it as it is: an address keeps its slashes.
fn safe(text: &str) -> Value {
    Value::from_safe_string(escape(text))
}

fn page(status: StatusCode, name: &str, title: String, ctx: Value) -> Response {
    let rendered = PAGES.get_template(name).and_then(|t| t.render(context! { title, ..ctx }));
    let Ok(html) = rendered else {
        return (StatusCode::INTERNAL_SERVER_ERROR, tr!("This page could not be shown.")).into_response();
    };
    let mut resp = (status, Html(html)).into_response();
    let policy = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; base-uri 'none'; \
                  form-action 'self'";
    resp.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(policy));
    resp.headers_mut().insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    resp
}

/// What this Connect is and who runs it, at `/`.
pub fn home(config: &Face) -> Response {
    let policy_url = web_address(&config.policy_url).then(|| safe(&config.policy_url));
    let ctx = context! { operator => safe(&config.operator), policy_url, host => safe(&config.host),
    download => safe(&config.download_url) };
    page(StatusCode::OK, "home.html", "Flaq Connect".into(), ctx)
}

/// The page an invite link opens in a browser, for the server `id`.
pub fn invite(config: &Face, id: &str) -> Response {
    let ctx = context! { id => safe(id), host => safe(&config.host), download => safe(&config.download_url) };
    page(StatusCode::OK, "invite.html", tr!("Join a Flaq server"), ctx)
}

/// A page that says `heading` and `why`, with a button that posts back
/// to the same address when there is an `action` to confirm.
pub fn message(status: StatusCode, heading: &str, why: &str, action: Option<&str>) -> Response {
    page(status, "message.html", heading.to_owned(), context! { heading, why, action })
}

/// A 404 for a person, saying `why`.
pub fn not_found(why: &str) -> Response {
    page(StatusCode::NOT_FOUND, "page.html", tr!("Not found"), context! { why })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(operator: &str, policy_url: &str) -> Face {
        Face {
            host: "connect.test".into(),
            operator: operator.into(),
            policy_url: policy_url.into(),
            download_url: "https://example.com/get".into(),
        }
    }

    async fn text(resp: Response) -> String {
        let body = axum::body::to_bytes(resp.into_body(), 1 << 20).await.unwrap();
        String::from_utf8(body.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn the_home_page_says_who_runs_it_and_leaves_out_a_link_that_isnt_a_web_address() {
        let page = text(home(&config("Ana <& Co>", "https://example.com/policy"))).await;
        assert!(page.contains("<title>Flaq Connect</title>") && page.contains("connect.test"));
        assert!(page.contains("Run by Ana &lt;&amp; Co&gt;.") && page.contains("https://example.com/policy"));
        let page = text(home(&config("", "javascript:alert(1)"))).await;
        assert!(!page.contains("Run by") && !page.contains("javascript:"));
    }

    #[tokio::test]
    async fn an_invite_page_opens_the_app_and_a_dead_end_says_so() {
        let page = text(invite(&config("", ""), "abc234")).await;
        assert!(page.contains("flaq://join/abc234?via=") && page.contains("https://example.com/get"));
        let resp = not_found("No server goes by that name here.");
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        assert!(text(resp).await.contains("No server goes by that name here."));
    }
}
