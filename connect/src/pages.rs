//! What a browser sees: the home page, an invite link's page, and a plain
//! page for an address that leads nowhere, each inside page.html.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};

use crate::config::Config;

const SHELL: &str = include_str!("page.html");
const HOME: &str = include_str!("home.html");
const INVITE: &str = include_str!("invite.html");

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn page(status: StatusCode, title: &str, body: &str) -> Response {
    let html = SHELL.replacen("{{title}}", title, 1).replacen("{{body}}", body, 1);
    let mut resp = (status, Html(html)).into_response();
    let policy = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; base-uri 'none'";
    resp.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(policy));
    resp.headers_mut().insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    resp
}

/// What this Connect is and who runs it, at `/`.
pub fn home(config: &Config) -> Response {
    let mut about = String::new();
    if !config.operator.is_empty() {
        about += &format!("<p>Run by {}.</p>", escape(&config.operator));
    }
    if config.policy_url.starts_with("https://") || config.policy_url.starts_with("http://") {
        about += &format!("<p><a href=\"{}\">Its policy</a></p>", escape(&config.policy_url));
    }
    let body = HOME
        .replace("{{operator}}", &about)
        .replace("{{host}}", &escape(&config.host))
        .replace("{{download}}", &escape(&config.download_url));
    page(StatusCode::OK, "Flaq Connect", &body)
}

/// The page an invite link opens in a browser, for the server `id`.
pub fn invite(config: &Config, id: &str) -> Response {
    let body = INVITE
        .replace("{{id}}", &escape(id))
        .replace("{{host}}", &escape(&config.host))
        .replace("{{download}}", &escape(&config.download_url));
    page(StatusCode::OK, "Join a Flaq server", &body)
}

/// A 404 for a person, saying `why`.
pub fn not_found(why: &str) -> Response {
    page(StatusCode::NOT_FOUND, "Not found", &format!("<main><h1>Nothing here</h1><p>{}</p></main>", escape(why)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

    fn config(operator: &str, policy_url: &str) -> Config {
        Config {
            host: "connect.test".into(),
            certs: vec![CertificateDer::from(Vec::new())],
            key: PrivateKeyDer::from(PrivatePkcs8KeyDer::from(Vec::new())),
            https_bind: "127.0.0.1:0".parse().unwrap(),
            quic_bind: "127.0.0.1:0".parse().unwrap(),
            quic_port: 443,
            db: ":memory:".into(),
            operator: operator.into(),
            policy_url: policy_url.into(),
            download_url: "https://example.com/get".into(),
            probe_private: false,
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
