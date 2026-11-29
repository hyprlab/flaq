//! The pages a person's emailed links open (docs/IDENTITY.md#email):
//! confirming an address, signing every device out, and setting a new
//! password, which the browser derives from as the apps do, so the password
//! never leaves it. Each link works once, within an hour; a page asks
//! before it changes anything, so a mail scanner that follows links can't.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use flaq_i18n::tr;
use minijinja::context;
use serde::Deserialize;
use serde_json::json;

use super::api::refuse;
use super::people;
use crate::Connect;
use crate::i18n::blocking;
use crate::pages::message;

type Shared = State<Arc<Connect>>;

fn gone() -> Response {
    let why = tr!("This link was used already, or is more than an hour old. Ask for a new one in the app.");
    message(StatusCode::GONE, &tr!("This link has run out"), &why, None)
}

fn handle(c: &Connect, p: &people::Person) -> String {
    format!("@{}@{}", p.name, c.config.host)
}

pub async fn confirm(State(c): Shared, Path(token): Path<String>) -> Response {
    let Some(person) = people::link(&c.store, &token, "confirm") else { return gone() };
    people::use_link(&c.store, &token);
    if people::confirm(&c.store, person.id).is_err() {
        return gone();
    }
    let why = tr!("You can join servers as {handle} now.", handle = handle(&c, &person));
    message(StatusCode::OK, &tr!("Address confirmed"), &why, None)
}

pub async fn sign_out_page(State(c): Shared, Path(token): Path<String>) -> Response {
    let Some(person) = people::link(&c.store, &token, "sign-out") else { return gone() };
    let why = tr!("Every app signed in as {handle} is signed out, this one's too.", handle = handle(&c, &person));
    message(StatusCode::OK, &tr!("Sign every device out?"), &why, Some(&tr!("Sign every device out")))
}

pub async fn sign_out(State(c): Shared, Path(token): Path<String>) -> Response {
    let Some(person) = people::link(&c.store, &token, "sign-out") else { return gone() };
    people::use_link(&c.store, &token);
    if people::close_devices(&c.store, person.id, None, None).is_err() {
        return gone();
    }
    let why =
        tr!("If someone else may know your password, ask the app for a new one: Forgot your password, at sign-in.");
    message(StatusCode::OK, &tr!("Every device is signed out"), &why, None)
}

pub async fn reset_page(State(c): Shared, Path(token): Path<String>) -> Response {
    let Some(person) = people::link(&c.store, &token, "reset") else { return gone() };
    let ctx = context! { title => tr!("Set a new password"), host => c.config.host, email => person.email,
    handle => handle(&c, &person) };
    crate::console::views::render("reset.html", ctx)
}

#[derive(Deserialize)]
pub struct Reset {
    auth: String,
}

/// The new password's sign-in secret: the old identity goes, since only the
/// old password opens its backup, and every device is signed out.
pub async fn reset(State(c): Shared, Path(token): Path<String>, Json(f): Json<Reset>) -> Response {
    let Some(person) = people::link(&c.store, &token, "reset") else {
        return refuse(StatusCode::GONE, &tr!("This link was used already, or is more than an hour old."));
    };
    if f.auth.len() < 40 {
        return refuse(StatusCode::BAD_REQUEST, &tr!("This page is out of date. Reload it."));
    }
    people::use_link(&c.store, &token);
    let (connect, id) = (c.clone(), person.id);
    let done = blocking(move || {
        people::set_password(&connect.store, id, &f.auth)?;
        people::forget_identity(&connect.store, id)?;
        people::close_devices(&connect.store, id, None, None)
    })
    .await;
    match done {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(_) => refuse(StatusCode::INTERNAL_SERVER_ERROR, &tr!("Something went wrong here. Try again.")),
    }
}
