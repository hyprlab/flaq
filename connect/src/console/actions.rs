//! What the console changes, each a JSON POST answered `{"ok": true}` or
//! `{"error": "..."}`. Password work runs off the async threads.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flaq_i18n::tr;
use serde::Deserialize;
use serde_json::json;

use super::{Signed, accounts, cookie, data, done, refuse, same_site, signed_in};
use crate::Connect;
use crate::http::Client;
use crate::i18n::blocking;
use crate::pages::{DOWNLOAD_URL, OPERATOR, POLICY_URL, web_address};

type Shared = State<Arc<Connect>>;

#[derive(Deserialize)]
pub struct SignIn {
    email: String,
    password: String,
}

pub async fn login(State(c): Shared, Client(ip): Client, headers: HeaderMap, Json(form): Json<SignIn>) -> Response {
    if !same_site(&headers, &c.config.host) {
        return refuse(StatusCode::FORBIDDEN, &tr!("Sign in from this Connect's own page."));
    }
    if accounts::throttled(&form.email, ip) {
        return refuse(StatusCode::TOO_MANY_REQUESTS, &tr!("Too many attempts. Wait 15 minutes and try again."));
    }
    let (connect, email) = (c.clone(), form.email.clone());
    match blocking(move || accounts::sign_in(&connect.store, &email, &form.password)).await {
        Some(id) => signed_in(&c.store, id),
        None => {
            accounts::failed(&form.email, ip);
            refuse(StatusCode::UNAUTHORIZED, &tr!("That email and password do not match an admin here."))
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
        return refuse(StatusCode::FORBIDDEN, &tr!("Open the link in a browser."));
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
        Err(_) => refuse(StatusCode::INTERNAL_SERVER_ERROR, &tr!("Could not make a link. Try again.")),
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
        return refuse(StatusCode::BAD_REQUEST, &tr!("Give a link that starts with https:// or http://."));
    }
    let operator: String = form.operator.trim().chars().take(120).collect();
    let saved = [(OPERATOR, operator.as_str()), (POLICY_URL, policy), (DOWNLOAD_URL, download)]
        .iter()
        .try_for_each(|(key, value)| c.store.set_setting(key, value));
    match saved {
        Ok(()) => done(),
        Err(_) => refuse(StatusCode::INTERNAL_SERVER_ERROR, &tr!("Could not save. Try again.")),
    }
}

pub async fn server(State(c): Shared, _me: Signed, Path((id, action)): Path<(String, String)>) -> Response {
    let result = match action.as_str() {
        "remove" => data::remove(&c.store, &id),
        "block" => data::block(&c, &id),
        "unblock" => data::unblock(&c.store, &id),
        _ => return refuse(StatusCode::NOT_FOUND, &tr!("There is no such action.")),
    };
    match result {
        Ok(()) => done(),
        Err(_) => refuse(StatusCode::INTERNAL_SERVER_ERROR, &tr!("Could not do that. Try again.")),
    }
}

pub async fn name(State(c): Shared, _me: Signed, Path((name, action)): Path<(String, String)>) -> Response {
    let result = match action.as_str() {
        "suspend" => crate::names::suspend(&c.store, &name, true),
        "restore" => crate::names::suspend(&c.store, &name, false),
        "release" => crate::names::release(&c.store, &name),
        _ => return refuse(StatusCode::NOT_FOUND, &tr!("There is no such action.")),
    };
    match result {
        Ok(()) => done(),
        Err(why) => refuse(StatusCode::BAD_REQUEST, &why),
    }
}

/// Home accounts on or off (homes/): their data stays either way.
pub async fn homes(State(c): Shared, _me: Signed, Path(state): Path<String>) -> Response {
    let value = match state.as_str() {
        "on" => "1",
        "off" => "0",
        _ => return refuse(StatusCode::NOT_FOUND, &tr!("There is no such action.")),
    };
    match c.store.set_setting(crate::homes::ON, value) {
        Ok(()) => done(),
        Err(_) => refuse(StatusCode::INTERNAL_SERVER_ERROR, &tr!("Could not save. Try again.")),
    }
}

#[derive(Deserialize)]
pub struct Smtp {
    smtp_host: String,
    smtp_port: String,
    smtp_security: String,
    smtp_username: String,
    smtp_password: String,
    smtp_from: String,
}

/// The mail server; a password left empty keeps the one saved.
pub async fn mail(State(c): Shared, _me: Signed, Json(f): Json<Smtp>) -> Response {
    let port = f.smtp_port.trim();
    if !port.is_empty() && port.parse::<u16>().is_err() {
        return refuse(StatusCode::BAD_REQUEST, &tr!("The port is a number, such as 587."));
    }
    if !["starttls", "tls", "none"].contains(&f.smtp_security.as_str()) {
        return refuse(StatusCode::BAD_REQUEST, &tr!("Choose how to reach the mail server."));
    }
    let from = f.smtp_from.trim();
    if !from.is_empty() && from.parse::<lettre::message::Mailbox>().is_err() {
        return refuse(StatusCode::BAD_REQUEST, &tr!("The sender is not an email address."));
    }
    let mut values = vec![
        ("smtp_host", f.smtp_host.trim()),
        ("smtp_port", port),
        ("smtp_security", f.smtp_security.as_str()),
        ("smtp_username", f.smtp_username.trim()),
        ("smtp_from", from),
    ];
    if !f.smtp_password.is_empty() {
        values.push(("smtp_password", f.smtp_password.as_str()));
    }
    match values.iter().try_for_each(|(key, value)| c.store.set_setting(key, value)) {
        Ok(()) => done(),
        Err(_) => refuse(StatusCode::INTERNAL_SERVER_ERROR, &tr!("Could not save. Try again.")),
    }
}

/// A message to the admin asking, through the mail server as saved.
pub async fn mail_test(State(c): Shared, me: Signed) -> Response {
    let Some(smtp) = crate::homes::mail::smtp(&c.store) else {
        return refuse(StatusCode::BAD_REQUEST, &tr!("Set a mail server and a sender first."));
    };
    let (subject, body) = crate::homes::mail::Mail::Test.words();
    match crate::homes::mail::send(&smtp, &me.admin.email, &subject, body).await {
        Ok(()) => done(),
        Err(why) => refuse(StatusCode::BAD_GATEWAY, &tr!("The mail server said: {why}", why = why)),
    }
}

pub async fn delete_account(State(c): Shared, _me: Signed, Path(id): Path<i64>) -> Response {
    match crate::homes::people::delete(&c.store, id) {
        Ok(()) => done(),
        Err(_) => refuse(StatusCode::INTERNAL_SERVER_ERROR, &tr!("Could not do that. Try again.")),
    }
}
