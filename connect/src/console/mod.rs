//! The operator's console at /admin (docs/CONNECT.md#the-console): what
//! Connect is doing, the servers listed and the names they go by, settings,
//! and the admins. It never shows where a server connects from.
//!
//! Signed in by a session cookie; every change is a JSON POST carrying the
//! session's CSRF token (static/js/api.js sends it as X-CSRF).

pub(crate) mod accounts;
mod actions;
mod assets;
mod catalog;
mod data;
pub(crate) mod views;

use std::sync::Arc;

use axum::Router;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Json, Redirect, Response};
use axum::routing::{get, post};
use flaq_i18n::tr;
use serde_json::json;

pub use accounts::{first_link, list as admins, new_link};

use crate::Connect;
use crate::store::Store;

const COOKIE: &str = "flaq_connect";

pub fn router() -> Router<Arc<Connect>> {
    Router::new()
        .route("/", get(views::overview))
        .route("/servers", get(views::servers))
        .route("/names", get(views::names))
        .route("/settings", get(views::settings).post(actions::settings))
        .route("/login", get(views::login).post(actions::login))
        .route("/setup", get(views::setup).post(actions::setup))
        .route("/logout", post(actions::logout))
        .route("/password", post(actions::password))
        .route("/admins", post(actions::add_admin))
        .route("/admins/{id}/remove", post(actions::remove_admin))
        .route("/servers/{id}/{action}", post(actions::server))
        .route("/names/{name}/{action}", post(actions::name))
        .route("/accounts", get(views::accounts))
        .route("/accounts/{id}/delete", post(actions::delete_account))
        .route("/homes/{state}", post(actions::homes))
        .route("/mail", post(actions::mail))
        .route("/mail/test", post(actions::mail_test))
        .route("/static/{*path}", get(assets::serve))
}

/// `{"error": "..."}`, written for the person: console.js shows it as it is.
pub fn refuse(status: StatusCode, text: &str) -> Response {
    (status, Json(json!({"error": text}))).into_response()
}

pub fn done() -> Response {
    Json(json!({"ok": true})).into_response()
}

fn token(headers: &HeaderMap) -> Option<String> {
    let cookies = headers.get_all(header::COOKIE).into_iter().filter_map(|v| v.to_str().ok());
    let mut pairs = cookies.flat_map(|v| v.split(';')).filter_map(|p| p.trim().split_once('='));
    pairs.find(|(k, _)| *k == COOKIE).map(|(_, v)| v.to_owned())
}

/// The session cookie, or with `None` one that ends it.
fn cookie(token: Option<&str>) -> HeaderValue {
    let value = match token {
        Some(t) => format!("{COOKIE}={t}; Path=/admin; Max-Age=2592000; HttpOnly; Secure; SameSite=Strict"),
        None => format!("{COOKIE}=; Path=/admin; Max-Age=0; HttpOnly; Secure; SameSite=Strict"),
    };
    HeaderValue::from_str(&value).expect("a cookie is ASCII")
}

/// A browser's own request, not one another site's page made: what stands
/// in for a CSRF token before anyone is signed in (sign-in and setup).
fn same_site(headers: &HeaderMap, host: &str) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else { return true };
    let origin = origin.strip_prefix("https://").unwrap_or(origin);
    origin.split(':').next() == Some(host)
}

/// The admin signed in: a page sends anyone else to sign in, a change gets a
/// 401, and a change without the session's CSRF token a 403.
pub struct Signed {
    pub admin: accounts::Admin,
    pub token: String,
}

impl FromRequestParts<Arc<Connect>> for Signed {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, connect: &Arc<Connect>) -> Result<Self, Response> {
        let reading = parts.method == Method::GET || parts.method == Method::HEAD;
        let found = token(&parts.headers).and_then(|t| Some((accounts::session(&connect.store, &t)?, t)));
        let Some((admin, token)) = found else {
            return Err(if reading {
                Redirect::to("/admin/login").into_response()
            } else {
                refuse(StatusCode::UNAUTHORIZED, &tr!("You are signed out. Sign in again."))
            });
        };
        let csrf = parts.headers.get("x-csrf").and_then(|v| v.to_str().ok());
        if !reading && csrf != Some(admin.csrf.as_str()) {
            return Err(refuse(StatusCode::FORBIDDEN, &tr!("Reload the page and try again.")));
        }
        Ok(Signed { admin, token })
    }
}

/// Signs `admin` in: `{"ok": true}` with the session cookie set.
fn signed_in(store: &Store, admin: i64) -> Response {
    match accounts::open_session(store, admin) {
        Ok(token) => {
            let mut resp = done();
            resp.headers_mut().insert(header::SET_COOKIE, cookie(Some(&token)));
            resp
        }
        Err(_) => refuse(StatusCode::INTERNAL_SERVER_ERROR, &tr!("Could not sign you in. Try again.")),
    }
}

#[cfg(test)]
pub(crate) mod tests;
