//! Flaq Connect as a home for accounts (docs/IDENTITY.md#a-connect-as-a-home):
//! off until an admin turns it on in the console. It keeps each person's
//! sign-in check, sealed key backup and sealed list of servers, signs the
//! passports they join servers with, and emails them (mail.rs). It speaks
//! the Messaging Server's account API (docs/API.md), so the apps sign in
//! here as they do there. Never a message, a password, or where its
//! people's servers are.

mod api;
mod links;
pub mod mail;
pub mod people;

use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use flaq_proto::account::Handle;
use flaq_proto::codec::{load_private, new_key, pkcs8, spki};
use p256::SecretKey;
use serde_json::{Value, json};

use crate::Connect;
use crate::store::Store;

/// The setting the console's switch keeps.
pub const ON: &str = "home_accounts";

pub fn on(store: &Store) -> bool {
    store.setting(ON).as_deref() == Some("1")
}

/// Taking new accounts: on, with a mail server to confirm their addresses.
pub fn taking(store: &Store) -> bool {
    on(store) && mail::smtp(store).is_some()
}

/// The key passports are signed with, made the first time it is needed.
pub fn key(store: &Store) -> SecretKey {
    if let Some(key) = store.setting("home_key").and_then(|k| load_private(&k).ok()) {
        return key;
    }
    let made = new_key();
    let _ = store.set_setting("home_key", &pkcs8(&made));
    made
}

/// What `/.well-known/flaq` says of this Connect as a home, when it is one:
/// the domain of its handles, and where the apps sign in, which is its own
/// address even when the handles name another domain.
pub fn home_json(connect: &Connect) -> Option<Value> {
    on(&connect.store).then(|| {
        json!({"domain": connect.config.handle_domain, "key": spki(&key(&connect.store).public_key()),
               "passports": true, "server": format!("https://{}", connect.config.host)})
    })
}

/// A person's handle: their name at this Connect's handle domain.
pub fn handle(c: &Connect, p: &people::Person) -> Handle {
    Handle { name: p.name.clone(), home: c.config.handle_domain.clone() }
}

pub fn router() -> Router<Arc<Connect>> {
    Router::new()
        .route("/api/v1/server", get(api::server))
        .route("/api/v1/auth/prelogin", get(api::prelogin))
        .route("/api/v1/auth/register", post(api::register))
        .route("/api/v1/auth/token", post(api::token).delete(api::sign_out))
        .route("/api/v1/auth/tokens", get(api::devices))
        .route("/api/v1/auth/tokens/{id}", axum::routing::delete(api::sign_out_device))
        .route("/api/v1/auth/forgot", post(api::forgot))
        .route("/api/v1/me", get(api::me))
        .route("/api/v1/me/password", post(api::password))
        .route("/api/v1/me/passport", post(api::passport))
        .route("/api/v1/me/confirm", post(api::confirm_again))
        .route("/api/v1/me/servers", get(api::servers).put(api::keep_servers))
        .route("/api/v1/keys/identity", get(api::identity).put(api::make_identity))
        .route("/account/confirm/{token}", get(links::confirm))
        .route("/account/sign-out/{token}", get(links::sign_out_page).post(links::sign_out))
        .route("/account/reset/{token}", get(links::reset_page).post(links::reset))
        .layer(DefaultBodyLimit::max(128 * 1024))
}

#[cfg(test)]
mod tests;
