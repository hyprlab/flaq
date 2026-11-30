//! The account API of a Connect that is a home: the Messaging Server's own
//! routes for signing up and in, the identity, the passport and the sealed
//! list of servers (docs/API.md), answered the same way.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use flaq_i18n::tr;
use flaq_proto::account::{self, Keys, account_id};
use serde::Deserialize;
use serde_json::{Value, json};

use super::handle;
use super::people::{self, Person};
use super::{key, mail, on, taking};
use crate::Connect;
use crate::console::accounts;
use crate::http::Client;
use crate::i18n::blocking;

type Shared = State<Arc<Connect>>;

/// Sign-ups one address may make an hour.
const SIGN_UPS_AN_HOUR: usize = if cfg!(test) { 1_000 } else { 5 };
const MOST_LIST: usize = 65536;

pub fn refuse(status: StatusCode, text: &str) -> Response {
    (status, Json(json!({"error": text}))).into_response()
}

fn not_a_home() -> Response {
    refuse(StatusCode::NOT_FOUND, &tr!("This Connect does not keep accounts."))
}

fn failed() -> Response {
    refuse(StatusCode::INTERNAL_SERVER_ERROR, &tr!("Something went wrong here. Try again."))
}

/// The person a device's bearer token belongs to.
pub struct Me {
    pub person: Person,
    pub device: i64,
}

impl FromRequestParts<Arc<Connect>> for Me {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, c: &Arc<Connect>) -> Result<Self, Response> {
        if !on(&c.store) {
            return Err(not_a_home());
        }
        let header = parts.headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("");
        let token = header.strip_prefix("Bearer ").unwrap_or("").trim();
        match people::by_token(&c.store, token) {
            Some((person, device)) => Ok(Me { person, device }),
            None => Err(refuse(StatusCode::UNAUTHORIZED, &tr!("You are signed out. Sign in again."))),
        }
    }
}

fn user_json(p: &Person) -> Value {
    let display = if p.display.is_empty() { p.name.clone() } else { p.display.clone() };
    json!({"id": p.id, "handle": p.name, "name": p.display, "display_name": display, "email": p.email,
           "account": p.account, "home": null, "home_name": null, "public_key": p.public_key,
           "signing_key": p.signing_key, "keys_version": p.keys_version, "is_admin": false, "is_active": true,
           "confirmed": p.confirmed})
}

fn identity_json(p: &Person) -> Value {
    json!({"public_key": p.public_key, "signing_key": p.signing_key, "key_backup": p.key_backup,
           "keys_version": p.keys_version})
}

pub async fn server(State(c): Shared) -> Response {
    if !on(&c.store) {
        return not_a_home();
    }
    let registration = if taking(&c.store) { "open" } else { "closed" };
    Json(json!({"server": {"kind": "connect", "name": tr!("Flaq Connect"), "icon_url": null, "id": "",
                           "registration": registration, "home": super::home_json(&c)}}))
    .into_response()
}

pub async fn prelogin(State(c): Shared, Query(q): Query<HashMap<String, String>>) -> Response {
    let who = q.get("email").map(String::as_str).unwrap_or("");
    let salt = people::find(&c.store, who).map_or_else(|| people::salt_for(&c.store, who), |p| p.salt);
    Json(json!({"salt": salt, "iterations": people::ITERATIONS})).into_response()
}

static SIGN_UPS: LazyLock<Mutex<HashMap<IpAddr, Vec<Instant>>>> = LazyLock::new(Mutex::default);

fn too_many_sign_ups(ip: IpAddr) -> bool {
    let mut all = SIGN_UPS.lock().unwrap();
    let times = all.entry(ip).or_default();
    times.retain(|t| t.elapsed() < Duration::from_secs(3600));
    times.push(Instant::now());
    times.len() > SIGN_UPS_AN_HOUR
}

fn link(c: &Connect, kind: &str, token: &str) -> String {
    format!("https://{}/account/{kind}/{token}", c.config.host)
}

/// The answer to signing up or in: a device's token, shown once.
fn signed_in(c: &Connect, person: &Person, device_name: &str, status: StatusCode) -> Response {
    let Ok((token, device)) = people::open_device(&c.store, person.id, device_name) else { return failed() };
    let body =
        json!({"token": token, "user": user_json(person), "identity": identity_json(person), "device_id": device});
    (status, Json(body)).into_response()
}

#[derive(Deserialize)]
pub struct SignUp {
    #[serde(default)]
    name: String,
    /// The handle's name, chosen; made from the email address when absent.
    #[serde(default)]
    handle: String,
    email: String,
    auth: String,
    #[serde(default)]
    device: String,
}

fn looks_like_email(email: &str) -> bool {
    let (local, domain) = email.split_once('@').unwrap_or(("", ""));
    !local.is_empty() && domain.contains('.') && email.len() <= 254 && !email.contains(char::is_whitespace)
}

pub async fn register(State(c): Shared, Client(ip): Client, Json(f): Json<SignUp>) -> Response {
    if !on(&c.store) {
        return not_a_home();
    }
    if !taking(&c.store) {
        return refuse(StatusCode::FORBIDDEN, &tr!("This Connect is not taking new accounts yet."));
    }
    if too_many_sign_ups(ip) {
        return refuse(StatusCode::TOO_MANY_REQUESTS, &tr!("Too many attempts. Wait a few minutes and try again."));
    }
    let email = f.email.trim().to_lowercase();
    if !looks_like_email(&email) {
        return refuse(StatusCode::BAD_REQUEST, &tr!("Enter a valid email address."));
    }
    if f.auth.len() < 40 {
        return refuse(StatusCode::BAD_REQUEST, &tr!("This app is out of date. Please update it."));
    }
    if people::find(&c.store, &email).is_some() {
        return refuse(StatusCode::CONFLICT, &tr!("That email address has an account here already."));
    }
    let chosen = f.handle.trim().trim_start_matches('@').to_lowercase();
    if !chosen.is_empty()
        && let Some((taken, why)) = people::name_problem(&c.store, &chosen)
    {
        return refuse(if taken { StatusCode::CONFLICT } else { StatusCode::BAD_REQUEST }, &why);
    }
    let display: String = f.name.trim().chars().take(120).collect();
    let (connect, auth, at) = (c.clone(), f.auth.clone(), email.clone());
    let chosen = Some(chosen).filter(|n| !n.is_empty());
    let made = blocking(move || people::create(&connect.store, &at, chosen.as_deref(), &display, &auth)).await;
    let Ok(id) = made else { return failed() };
    let Some(person) = people::by_id(&c.store, id) else { return failed() };
    send_confirmation(&c, &person);
    signed_in(&c, &person, &f.device, StatusCode::CREATED)
}

/// Emails the link that confirms the person's address.
fn send_confirmation(c: &Connect, person: &Person) {
    if let Ok(token) = people::new_link(&c.store, person.id, "confirm") {
        let (handle, link) = (handle(c, person).to_string(), link(c, "confirm", &token));
        mail::later(&c.store, &person.email, mail::Mail::Confirm { handle: &handle, link: &link });
    }
}

/// The confirmation email again, for a link that ran out or never came.
pub async fn confirm_again(State(c): Shared, Client(ip): Client, me: Me) -> Response {
    if me.person.confirmed {
        return Json(json!({"confirmed": true})).into_response();
    }
    if too_many_sign_ups(ip) {
        return refuse(StatusCode::TOO_MANY_REQUESTS, &tr!("Too many attempts. Wait a few minutes and try again."));
    }
    send_confirmation(&c, &me.person);
    Json(json!({"confirmed": false, "sent": true})).into_response()
}

#[derive(Deserialize)]
pub struct SignIn {
    #[serde(alias = "username")]
    email: String,
    auth: String,
    #[serde(default)]
    device: String,
}

pub async fn token(State(c): Shared, Client(ip): Client, Json(f): Json<SignIn>) -> Response {
    if !on(&c.store) {
        return not_a_home();
    }
    if accounts::throttled(&f.email, ip) {
        return refuse(StatusCode::TOO_MANY_REQUESTS, &tr!("Too many attempts. Wait 15 minutes and try again."));
    }
    let (connect, who, auth) = (c.clone(), f.email.clone(), f.auth.clone());
    let found = blocking(move || people::find(&connect.store, &who).filter(|p| people::holds(p, &auth))).await;
    let Some(person) = found else {
        accounts::failed(&f.email, ip);
        return refuse(StatusCode::UNAUTHORIZED, &tr!("Wrong email or password."));
    };
    if let Ok(token) = people::new_link(&c.store, person.id, "sign-out") {
        let (handle, link) = (handle(&c, &person).to_string(), link(&c, "sign-out", &token));
        let device = if f.device.is_empty() { tr!("A device") } else { f.device.clone() };
        mail::later(&c.store, &person.email, mail::Mail::NewDevice { handle: &handle, device: &device, link: &link });
    }
    signed_in(&c, &person, &f.device, StatusCode::CREATED)
}

pub async fn sign_out(State(c): Shared, me: Me) -> Response {
    match people::close_devices(&c.store, me.person.id, Some(me.device), None) {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(_) => failed(),
    }
}

pub async fn devices(State(c): Shared, me: Me) -> Response {
    Json(json!({"tokens": people::devices(&c.store, me.person.id, me.device)})).into_response()
}

pub async fn sign_out_device(State(c): Shared, me: Me, Path(id): Path<i64>) -> Response {
    match people::close_devices(&c.store, me.person.id, Some(id), None) {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(_) => failed(),
    }
}

#[derive(Deserialize)]
pub struct Forgot {
    email: String,
}

/// Emails a link that sets a new password, if the address has an account;
/// the answer is the same either way.
pub async fn forgot(State(c): Shared, Client(ip): Client, Json(f): Json<Forgot>) -> Response {
    if !on(&c.store) {
        return not_a_home();
    }
    if too_many_sign_ups(ip) {
        return refuse(StatusCode::TOO_MANY_REQUESTS, &tr!("Too many attempts. Wait a few minutes and try again."));
    }
    let person = people::find(&c.store, &f.email);
    let token = person.as_ref().and_then(|p| people::new_link(&c.store, p.id, "reset").ok());
    if let (Some(person), Some(token)) = (person, token) {
        let (handle, link) = (handle(&c, &person).to_string(), link(&c, "reset", &token));
        mail::later(&c.store, &person.email, mail::Mail::Reset { handle: &handle, link: &link });
    }
    Json(json!({"ok": true})).into_response()
}

pub async fn me(me: Me) -> Response {
    Json(json!({"user": user_json(&me.person)})).into_response()
}

pub async fn identity(me: Me) -> Response {
    Json(identity_json(&me.person)).into_response()
}

#[derive(Deserialize)]
pub struct Identity {
    public_key: String,
    signing_key: String,
    key_backup: String,
    /// An identity moving in from another home (docs/IDENTITY.md#moving-homes).
    moving: Option<Moving>,
}

#[derive(Deserialize)]
pub struct Moving {
    account: String,
    keys_version: i64,
    proof: String,
}

/// A new account taking an identity from another home: its own key signed
/// the new handle, which the servers it is on check against the keys they know.
fn moving_in(c: &Connect, me: &Person, f: &Identity) -> Result<Option<(String, i64)>, (StatusCode, String)> {
    let Some(m) = &f.moving else { return Ok(None) };
    if me.keys_version != 0 || m.keys_version < 1 {
        return Err((StatusCode::CONFLICT, tr!("Only a new account here can take keys from another home.")));
    }
    if account::move_check(&f.signing_key, &m.account, &handle(c, me), &m.proof).is_err() {
        return Err((StatusCode::BAD_REQUEST, tr!("That move did not check out.")));
    }
    Ok(Some((m.account.clone(), m.keys_version)))
}

/// The first identity, or the next after a reset; one in place is never replaced.
pub async fn make_identity(State(c): Shared, me: Me, Json(f): Json<Identity>) -> Response {
    if me.person.public_key.is_some() {
        return refuse(StatusCode::CONFLICT, &tr!("This account already has its keys."));
    }
    let checked = flaq_proto::codec::load_public(&f.public_key).and(flaq_proto::codec::load_public(&f.signing_key));
    if checked.is_err() || f.key_backup.is_empty() || f.key_backup.len() > 4000 {
        return refuse(StatusCode::BAD_REQUEST, &tr!("Those keys could not be read."));
    }
    let moved = match moving_in(&c, &me.person, &f) {
        Ok(moved) => moved,
        Err((status, why)) => return refuse(status, &why),
    };
    let Ok(first) = account_id(&f.signing_key) else { return failed() };
    let (account, version) = moved.clone().unwrap_or((first, 0));
    let keys = [f.public_key.as_str(), f.signing_key.as_str(), f.key_backup.as_str()];
    match people::set_identity(&c.store, me.person.id, keys, &account, moved.is_some(), version) {
        Ok(_) => people::by_id(&c.store, me.person.id).map_or_else(failed, |p| Json(identity_json(&p)).into_response()),
        Err(_) => failed(),
    }
}

/// A passport for a day, once the address is confirmed and the keys made.
pub async fn passport(State(c): Shared, me: Me) -> Response {
    let p = &me.person;
    if !p.confirmed {
        return refuse(StatusCode::FORBIDDEN, &tr!("Confirm your email address first: the link is in your inbox."));
    }
    let (Some(ecdh), Some(sign), Some(account)) = (&p.public_key, &p.signing_key, &p.account) else {
        return refuse(StatusCode::CONFLICT, &tr!("Set up your keys first, by signing in to the app."));
    };
    let handle = handle(&c, p);
    let keys = Keys { ecdh: ecdh.clone(), sign: sign.clone() };
    let draft = account::Draft { handle: &handle, account, keys: &keys, keys_version: p.keys_version as u64 };
    let issued = account::issue(&key(&c.store), &draft, chrono::Utc::now(), account::LONGEST);
    Json(json!({"passport": issued, "handle": handle.to_string()})).into_response()
}

pub async fn servers(me: Me) -> Response {
    Json(json!({"servers": me.person.servers})).into_response()
}

pub async fn keep_servers(State(c): Shared, me: Me, Json(body): Json<Value>) -> Response {
    let Some(sealed) = body.get("servers").and_then(Value::as_str).filter(|s| !s.is_empty() && s.len() <= MOST_LIST)
    else {
        return refuse(StatusCode::BAD_REQUEST, &tr!("That list of servers could not be read."));
    };
    match people::set(&c.store, me.person.id, "servers", Some(sealed)) {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(_) => failed(),
    }
}

#[derive(Deserialize)]
pub struct NewPassword {
    current: String,
    new: String,
    key_backup: Option<String>,
}

/// A new password, with the backup sealed again under it by the app; the
/// account's other devices are signed out.
pub async fn password(State(c): Shared, me: Me, Json(f): Json<NewPassword>) -> Response {
    let (current, person) = (f.current.clone(), me.person);
    let (person, holds) = blocking(move || {
        let holds = people::holds(&person, &current);
        (person, holds)
    })
    .await;
    if !holds {
        return refuse(StatusCode::FORBIDDEN, &tr!("Your current password is not right."));
    }
    let (connect, new, id) = (c.clone(), f.new.clone(), person.id);
    let saved = blocking(move || people::set_password(&connect.store, id, &new)).await;
    let backup = f.key_backup.as_deref().map(|b| people::set(&c.store, id, "key_backup", Some(b)));
    if saved.is_err() || backup.is_some_and(|b| b.is_err()) {
        return failed();
    }
    match people::close_devices(&c.store, id, None, Some(me.device)) {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(_) => failed(),
    }
}
