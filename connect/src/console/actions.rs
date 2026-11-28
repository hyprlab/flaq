//! What the console changes, each a JSON POST answered `{"ok": true}` or
//! `{"error": "..."}`. Password work runs off the async threads.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use super::{Signed, accounts, cookie, data, done, refuse, same_site, signed_in};
use crate::Connect;
use crate::http::Client;
use crate::pages::{DOWNLOAD_URL, OPERATOR, POLICY_URL, web_address};

type Shared = State<Arc<Connect>>;

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work).await.expect("the work finishes")
}

#[derive(Deserialize)]
pub struct SignIn {
    email: String,
    password: String,
}

pub async fn login(State(c): Shared, Client(ip): Client, headers: HeaderMap, Json(form): Json<SignIn>) -> Response {
    if !same_site(&headers, &c.config.host) {
        return refuse(StatusCode::FORBIDDEN, "Sign in from this Connect's own page.");
    }
    if accounts::throttled(&form.email, ip) {
        return refuse(StatusCode::TOO_MANY_REQUESTS, "Too many attempts. Wait a quarter of an hour and try again.");
    }
    let (connect, email) = (c.clone(), form.email.clone());
    match blocking(move || accounts::sign_in(&connect.store, &email, &form.password)).await {
        Some(id) => signed_in(&c.store, id),
        None => {
            accounts::failed(&form.email, ip);
            refuse(StatusCode::UNAUTHORIZED, "That email and password don't match an admin here.")
        }
    }
}

#[derive(Deserialize)]
pub struct Setup {
    token: String,
    name: String,
    email: String,
    password: String,
}

pub async fn setup(State(c): Shared, headers: HeaderMap, Json(form): Json<Setup>) -> Response {
    if !same_site(&headers, &c.config.host) {
        return refuse(StatusCode::FORBIDDEN, "Open the link in a browser.");
    }
    let connect = c.clone();
    let made = blocking(move || accounts::create(&connect.store, &form.token, &form.name, &form.email, &form.password));
    match made.await {
        Ok(id) => signed_in(&c.store, id),
        Err(why) => refuse(StatusCode::BAD_REQUEST, &why),
    }
}

pub async fn logout(State(c): Shared, me: Signed) -> Response {
    accounts::close_session(&c.store, &me.token);
    let mut resp = done();
    resp.headers_mut().insert(header::SET_COOKIE, cookie(None));
    resp
}

#[derive(Deserialize)]
pub struct Password {
    current: String,
    password: String,
}

pub async fn password(State(c): Shared, me: Signed, Json(form): Json<Password>) -> Response {
    let changed =
        blocking(move || accounts::change_password(&c.store, me.admin.id, &me.token, &form.current, &form.password));
    match changed.await {
        Ok(()) => done(),
        Err(why) => refuse(StatusCode::BAD_REQUEST, &why),
    }
}

pub async fn add_admin(State(c): Shared, _me: Signed) -> Response {
    match accounts::new_link(&c.store, &c.config.host) {
        Ok(link) => Json(json!({"link": link})).into_response(),
        Err(_) => refuse(StatusCode::INTERNAL_SERVER_ERROR, "Couldn't make a link. Try again."),
    }
}

pub async fn remove_admin(State(c): Shared, me: Signed, Path(id): Path<i64>) -> Response {
    match accounts::remove(&c.store, me.admin.id, id) {
        Ok(()) => done(),
        Err(why) => refuse(StatusCode::BAD_REQUEST, &why),
    }
}

#[derive(Deserialize)]
pub struct Settings {
    operator: String,
    policy_url: String,
    download_url: String,
}

pub async fn settings(State(c): Shared, _me: Signed, Json(form): Json<Settings>) -> Response {
    let (policy, download) = (form.policy_url.trim(), form.download_url.trim());
    if !policy.is_empty() && !web_address(policy) || !web_address(download) {
        return refuse(StatusCode::BAD_REQUEST, "Links start with https://.");
    }
    let operator: String = form.operator.trim().chars().take(120).collect();
    let saved = [(OPERATOR, operator.as_str()), (POLICY_URL, policy), (DOWNLOAD_URL, download)]
        .iter()
        .try_for_each(|(key, value)| c.store.set_setting(key, value));
    match saved {
        Ok(()) => done(),
        Err(_) => refuse(StatusCode::INTERNAL_SERVER_ERROR, "Couldn't save. Try again."),
    }
}

pub async fn server(State(c): Shared, _me: Signed, Path((id, action)): Path<(String, String)>) -> Response {
    let result = match action.as_str() {
        "remove" => data::remove(&c.store, &id),
        "block" => data::block(&c, &id),
        "unblock" => data::unblock(&c.store, &id),
        _ => return refuse(StatusCode::NOT_FOUND, "There is no such action."),
    };
    match result {
        Ok(()) => done(),
        Err(_) => refuse(StatusCode::INTERNAL_SERVER_ERROR, "Couldn't do that. Try again."),
    }
}

pub async fn name(State(c): Shared, _me: Signed, Path((name, action)): Path<(String, String)>) -> Response {
    let result = match action.as_str() {
        "suspend" => crate::names::suspend(&c.store, &name, true),
        "restore" => crate::names::suspend(&c.store, &name, false),
        "release" => crate::names::release(&c.store, &name),
        _ => return refuse(StatusCode::NOT_FOUND, "There is no such action."),
    };
    match result {
        Ok(()) => done(),
        Err(why) => refuse(StatusCode::BAD_REQUEST, &why),
    }
}
