//! The console end to end, through Connect's own router: the first admin by
//! the link from the log, signing in and out, the CSRF token, the settings
//! the public pages show, and blocking a server.

use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use flaq_proto::codec::new_key;
use flaq_proto::record::Record;
use flaq_proto::tls::certificate;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::Connect;
use crate::config::Config;
use crate::gates::Gates;
use crate::store::Store;

const PASSWORD: &str = "a long enough password";

pub(crate) fn connect() -> Arc<Connect> {
    configured(|_| {})
}

fn behind_proxy(trust_proxy: bool) -> Arc<Connect> {
    configured(|config| config.trust_proxy = trust_proxy)
}

/// A Connect for tests, with its configuration changed by `change`.
pub(crate) fn configured(change: impl FnOnce(&mut Config)) -> Arc<Connect> {
    let (cert, key) = certificate(&new_key());
    let any = "127.0.0.1:0".parse().unwrap();
    let mut config = Config {
        host: "connect.test".into(),
        handle_domain: "connect.test".into(),
        certs: vec![cert],
        key,
        https_bind: any,
        quic_bind: any,
        quic_port: 443,
        db: ":memory:".into(),
        operator: "From the environment".into(),
        policy_url: String::new(),
        download_url: "https://example.com/get".into(),
        probe_private: false,
        trust_proxy: false,
    };
    change(&mut config);
    let endpoint = quinn::Endpoint::client(any).unwrap();
    let store = Store::open(Path::new(":memory:")).unwrap();
    Arc::new(Connect { config, store, gates: Gates::default(), prober: endpoint.clone(), endpoint })
}

struct Browser {
    app: Router,
    cookie: String,
    csrf: String,
}

impl Browser {
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, HeaderMap, String) {
        let mut req = Request::builder().method(method).uri(path).header(header::ORIGIN, "https://connect.test");
        if !self.cookie.is_empty() {
            req = req.header(header::COOKIE, format!("flaq_connect={}", self.cookie));
        }
        if !self.csrf.is_empty() {
            req = req.header("x-csrf", &self.csrf);
        }
        let body = body.map_or(Body::empty(), |b| Body::from(b.to_string()));
        let req = req.header(header::CONTENT_TYPE, "application/json").body(body).unwrap();
        let resp = self.app.clone().oneshot(req).await.unwrap();
        let (status, headers) = (resp.status(), resp.headers().clone());
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 22).await.unwrap();
        (status, headers, String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Keeps the session cookie a response sets, and the CSRF token of a page.
    async fn keep(&mut self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, String) {
        let (status, headers, text) = self.send(method, path, body).await;
        if let Some(set) = headers.get(header::SET_COOKIE).and_then(|v| v.to_str().ok()) {
            self.cookie = set.split(';').next().unwrap().split_once('=').unwrap().1.to_owned();
        }
        if let Some((_, rest)) = text.split_once(r#"<meta name="csrf" content=""#) {
            self.csrf = rest.split('"').next().unwrap().to_owned();
        }
        (status, text)
    }
}

/// A browser signed in as the first admin, made by the link in the log.
async fn first_admin(connect: &Arc<Connect>) -> Browser {
    let link = super::first_link(&connect.store, "connect.test").unwrap().unwrap();
    let token = link.split_once('#').unwrap().1;
    let mut browser = Browser { app: crate::http::router(connect.clone()), cookie: String::new(), csrf: String::new() };
    let signed_out = browser.send("GET", "/admin", None).await.0;
    assert_eq!(signed_out, StatusCode::SEE_OTHER, "signed out, a page sends you to sign in");
    let form = json!({"token": token, "name": "Ana", "email": "ana@example.com", "password": PASSWORD});
    assert_eq!(browser.keep("POST", "/admin/setup", Some(form)).await.0, StatusCode::OK);
    assert_eq!(browser.keep("GET", "/admin", None).await.0, StatusCode::OK);
    browser
}

#[tokio::test]
async fn the_first_admin_signs_in_sees_every_page_and_signs_out() {
    let connect = connect();
    let mut browser = first_admin(&connect).await;
    for page in ["/admin", "/admin/servers", "/admin/names", "/admin/settings"] {
        let (status, text) = browser.keep("GET", page, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert!(text.contains("Signed in as Ana"), "{page}");
    }
    assert_eq!(browser.keep("POST", "/admin/logout", None).await.0, StatusCode::OK);
    assert_eq!(browser.send("GET", "/admin", None).await.0, StatusCode::SEE_OTHER);
    let wrong = json!({"email": "ana@example.com", "password": "not the password"});
    assert_eq!(browser.keep("POST", "/admin/login", Some(wrong)).await.0, StatusCode::UNAUTHORIZED);
    let right = json!({"email": "ana@example.com", "password": PASSWORD});
    assert_eq!(browser.keep("POST", "/admin/login", Some(right)).await.0, StatusCode::OK);
    assert_eq!(browser.keep("GET", "/admin/settings", None).await.0, StatusCode::OK);
}

#[tokio::test]
async fn a_change_needs_the_session_csrf_token_and_settings_reach_the_public_pages() {
    let connect = connect();
    let mut browser = first_admin(&connect).await;
    let form = json!({"operator": "Hyprlab", "policy_url": "", "download_url": "https://example.com/flaq"});
    let csrf = std::mem::take(&mut browser.csrf);
    assert_eq!(browser.send("POST", "/admin/settings", Some(form.clone())).await.0, StatusCode::FORBIDDEN);
    browser.csrf = csrf;
    assert_eq!(browser.send("POST", "/admin/settings", Some(form)).await.0, StatusCode::OK);
    let (_, _, home) = browser.send("GET", "/", None).await;
    assert!(home.contains("Run by Hyprlab.") && home.contains("https://example.com/flaq"));
    let sneaky = json!({"operator": "", "policy_url": "javascript:alert(1)", "download_url": "https://example.com"});
    assert_eq!(browser.send("POST", "/admin/settings", Some(sneaky)).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_blocked_server_loses_its_listing_and_names_until_unblocked() {
    let connect = connect();
    let browser = first_admin(&connect).await;
    connect.store.put("abcserver", &Record { body: "b".into(), sig: "s".into() }, 1).unwrap();
    crate::names::claim(&connect.store, "abcserver", "anas-place", "").unwrap();
    let (_, _, page) = browser.send("GET", "/admin/servers", None).await;
    assert!(page.contains("abcserver") && page.contains("anas-place") && page.contains("Offline"));
    assert_eq!(browser.send("POST", "/admin/servers/abcserver/block", None).await.0, StatusCode::OK);
    assert!(connect.store.blocked("abcserver") && connect.store.record("abcserver").is_none());
    assert_eq!(crate::names::lookup(&connect.store, "anas-place"), None);
    assert_eq!(browser.send("POST", "/admin/servers/abcserver/unblock", None).await.0, StatusCode::OK);
    assert!(!connect.store.blocked("abcserver"));
}

#[tokio::test]
async fn another_sites_page_cant_sign_in_and_the_files_are_served() {
    let connect = connect();
    let browser = first_admin(&connect).await;
    let req = Request::builder()
        .method("POST")
        .uri("/admin/login")
        .header(header::ORIGIN, "https://evil.example")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({"email": "ana@example.com", "password": PASSWORD}).to_string()))
        .unwrap();
    assert_eq!(browser.app.clone().oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);
    let (status, headers, _) = browser.send("GET", "/admin/static/css/tokens.css", None).await;
    assert_eq!((status, headers[header::CONTENT_TYPE].to_str().unwrap()), (StatusCode::OK, "text/css; charset=utf-8"));
    assert_eq!(browser.send("GET", "/admin/static/nothing.js", None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn behind_a_trusted_proxy_guessing_is_counted_by_the_address_the_proxy_saw() {
    let connect = behind_proxy(true);
    let app = crate::http::router(connect.clone());
    let attempt = |forwarded: &'static str, email: &'static str| {
        let body = json!({"email": email, "password": "a wrong password"}).to_string();
        let req = Request::builder()
            .method("POST")
            .uri("/admin/login")
            .header("x-forwarded-for", forwarded)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .unwrap();
        let app = app.clone();
        async move { app.oneshot(req).await.unwrap().status() }
    };
    for n in 0..8 {
        let email = ["a@x.test", "b@x.test", "c@x.test", "d@x.test", "e@x.test", "f@x.test", "g@x.test", "h@x.test"][n];
        assert_eq!(attempt("10.9.9.9, 198.51.100.4", email).await, StatusCode::UNAUTHORIZED);
    }
    let blocked = attempt("10.9.9.9, 198.51.100.4", "i@x.test").await;
    assert_eq!(blocked, StatusCode::TOO_MANY_REQUESTS, "the last address is the one that counts");
    let elsewhere = attempt("198.51.100.4, 198.51.100.5", "j@x.test").await;
    assert_eq!(elsewhere, StatusCode::UNAUTHORIZED, "an address the client wrote first is not trusted");
}

#[tokio::test]
async fn a_language_with_no_catalog_is_answered_in_english() {
    let app = crate::http::router(connect());
    let pages = [
        ("/", "To join a server listed here"),
        ("/admin/login", "There is no admin yet."),
        ("/nowhere/at/all", "There is no page at this address."),
        ("/v1/servers/nothing", "No server with that id is listed here."),
    ];
    for (path, english) in pages {
        let req = Request::builder().uri(path).header(header::ACCEPT_LANGUAGE, "tlh-KL, tlh;q=0.9").body(Body::empty());
        let resp = app.clone().oneshot(req.unwrap()).await.unwrap();
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 22).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains(english), "{path}");
        assert!(path.starts_with("/v1/") || text.contains(r#"<html lang="en">"#), "{path}");
        assert!(!text.contains(r#"id="i18n""#), "{path}: English needs no catalog for its scripts");
    }
}
