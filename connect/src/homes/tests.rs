//! A Connect as a home, through its own router: signing up and in, the
//! keys, passports once the address is confirmed, the sealed list, a new
//! password, a reset by emailed link, and a name's subdomain as a home.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use flaq_proto::account;
use flaq_proto::codec::{new_key, spki};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::people;
use crate::Connect;
use crate::console::tests::{configured, connect};

const AUTH: &str = "an-auth-secret-derived-from-a-password-by-the-app";

async fn call(c: &Arc<Connect>, method: &str, path: &str, token: &str, body: Option<Value>) -> (StatusCode, Value) {
    call_at(c, method, path, token, body, "connect.test").await
}

async fn call_at(
    c: &Arc<Connect>,
    method: &str,
    path: &str,
    token: &str,
    body: Option<Value>,
    host: &str,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(path).header("host", host);
    if !token.is_empty() {
        req = req.header("authorization", format!("Bearer {token}"));
    }
    let req = match body {
        Some(body) => req.header("content-type", "application/json").body(Body::from(body.to_string())),
        None => req.body(Body::empty()),
    };
    let resp = crate::http::router(c.clone()).oneshot(req.unwrap()).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn home(on: bool) -> Arc<Connect> {
    turn_on(connect(), on)
}

fn turn_on(c: Arc<Connect>, on: bool) -> Arc<Connect> {
    if on {
        c.store.set_setting(super::ON, "1").unwrap();
        for (key, value) in
            [("smtp_host", "127.0.0.1"), ("smtp_port", "9"), ("smtp_security", "none"), ("smtp_from", "a@connect.test")]
        {
            c.store.set_setting(key, value).unwrap();
        }
    }
    c
}

async fn sign_up(c: &Arc<Connect>) -> String {
    let body = json!({"name": "Ana", "email": "Ana@Example.com", "auth": AUTH, "device": "Laptop"});
    let (status, said) = call(c, "POST", "/api/v1/auth/register", "", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{said}");
    assert_eq!(
        (said["user"]["handle"].as_str(), said["user"]["email"].as_str()),
        (Some("ana"), Some("ana@example.com"))
    );
    said["token"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_connect_is_no_home_until_its_admin_says() {
    let c = home(false);
    let (_, said) = call(&c, "GET", "/.well-known/flaq", "", None).await;
    assert_eq!((said["kind"].as_str(), &said["home"]), (Some("connect"), &Value::Null));
    assert_eq!(call(&c, "GET", "/api/v1/server", "", None).await.0, StatusCode::NOT_FOUND);
    c.store.set_setting(super::ON, "1").unwrap();
    let body = json!({"email": "ana@example.com", "auth": AUTH});
    let (status, said) = call(&c, "POST", "/api/v1/auth/register", "", Some(body)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "no mail server yet: {said}");
    let (_, said) = call(&c, "GET", "/.well-known/flaq", "", None).await;
    assert_eq!((said["home"]["domain"].as_str(), said["sign_ups"].as_bool()), (Some("connect.test"), Some(false)));
}

#[tokio::test]
async fn signing_up_and_in_works_as_on_a_server() {
    let c = home(true);
    let (_, pre) = call(&c, "GET", "/api/v1/auth/prelogin?email=ana@example.com", "", None).await;
    let token = sign_up(&c).await;
    let (_, again) = call(&c, "GET", "/api/v1/auth/prelogin?email=ana@example.com", "", None).await;
    assert_eq!(pre["salt"], again["salt"], "the salt given before the account is the account's");
    let (_, by_handle) = call(&c, "GET", "/api/v1/auth/prelogin?email=@ana@connect.test", "", None).await;
    assert_eq!(by_handle["salt"], again["salt"]);
    let taken = json!({"email": "ana@example.com", "auth": AUTH});
    assert_eq!(call(&c, "POST", "/api/v1/auth/register", "", Some(taken)).await.0, StatusCode::CONFLICT);
    let wrong = json!({"email": "@ana@connect.test", "auth": "wrong-but-long-enough-to-look-like-one-1234"});
    assert_eq!(call(&c, "POST", "/api/v1/auth/token", "", Some(wrong)).await.0, StatusCode::UNAUTHORIZED);
    let right = json!({"email": "ana", "auth": AUTH, "device": "Phone"});
    let (status, said) = call(&c, "POST", "/api/v1/auth/token", "", Some(right)).await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, devices) = call(&c, "GET", "/api/v1/auth/tokens", &token, None).await;
    assert_eq!(devices["tokens"].as_array().unwrap().len(), 2);
    assert_eq!(call(&c, "DELETE", "/api/v1/auth/token", said["token"].as_str().unwrap(), None).await.0, StatusCode::OK);
    let (_, server) = call(&c, "GET", "/api/v1/server", "", None).await;
    assert_eq!(
        (server["server"]["kind"].as_str(), server["server"]["registration"].as_str()),
        (Some("connect"), Some("open"))
    );
}

#[tokio::test]
async fn a_passport_waits_for_the_keys_and_a_confirmed_address() {
    let c = home(true);
    let token = sign_up(&c).await;
    let (ecdh, sign) = (spki(&new_key().public_key()), spki(&new_key().public_key()));
    let keys = json!({"public_key": ecdh, "signing_key": sign, "key_backup": "c2VhbGVk"});
    let (status, made) = call(&c, "PUT", "/api/v1/keys/identity", &token, Some(keys.clone())).await;
    assert_eq!((status, made["keys_version"].as_i64()), (StatusCode::OK, Some(1)));
    assert_eq!(call(&c, "PUT", "/api/v1/keys/identity", &token, Some(keys)).await.0, StatusCode::CONFLICT);
    assert_eq!(call(&c, "POST", "/api/v1/me/passport", &token, Some(json!({}))).await.0, StatusCode::FORBIDDEN);

    let ana = people::find(&c.store, "ana").unwrap();
    let link = people::new_link(&c.store, ana.id, "confirm").unwrap();
    assert_eq!(call(&c, "GET", &format!("/account/confirm/{link}"), "", None).await.0, StatusCode::OK);
    assert_eq!(call(&c, "GET", &format!("/account/confirm/{link}"), "", None).await.0, StatusCode::GONE, "once");

    let (status, got) = call(&c, "POST", "/api/v1/me/passport", &token, Some(json!({}))).await;
    assert_eq!((status, got["handle"].as_str()), (StatusCode::OK, Some("@ana@connect.test")));
    let (_, known) = call(&c, "GET", "/.well-known/flaq", "", None).await;
    let passport: account::Passport = serde_json::from_value(got["passport"].clone()).unwrap();
    let (body, _) = account::open(&passport, known["home"]["key"].as_str().unwrap(), chrono::Utc::now()).unwrap();
    assert_eq!((body.account, body.keys.sign), (account::account_id(&sign).unwrap(), sign));
}

#[tokio::test]
async fn the_confirmation_email_can_be_sent_again() {
    let c = home(true);
    let token = sign_up(&c).await;
    let (status, said) = call(&c, "POST", "/api/v1/me/confirm", &token, None).await;
    assert_eq!((status, said["sent"].as_bool()), (StatusCode::OK, Some(true)));
    let (_, me) = call(&c, "GET", "/api/v1/me", &token, None).await;
    assert_eq!(me["user"]["confirmed"].as_bool(), Some(false));
    let ana = people::find(&c.store, "ana").unwrap();
    let link = people::new_link(&c.store, ana.id, "confirm").unwrap();
    call(&c, "GET", &format!("/account/confirm/{link}"), "", None).await;
    let (_, said) = call(&c, "POST", "/api/v1/me/confirm", &token, None).await;
    assert_eq!(said["confirmed"].as_bool(), Some(true), "nothing to send once confirmed");
}

#[tokio::test]
async fn people_choose_their_handle_when_they_sign_up() {
    let c = home(true);
    let body = |email: &str, handle: &str| json!({"email": email, "handle": handle, "auth": AUTH});
    let (status, said) = call(&c, "POST", "/api/v1/auth/register", "", Some(body("ana@example.com", "@Ana.B"))).await;
    assert_eq!((status, said["user"]["handle"].as_str()), (StatusCode::CREATED, Some("ana.b")), "{said}");
    let (status, said) = call(&c, "POST", "/api/v1/auth/register", "", Some(body("bo@example.com", "ana.b"))).await;
    assert_eq!((status, said["error"].as_str()), (StatusCode::CONFLICT, Some("@ana.b is taken.")));
    assert_eq!(
        call(&c, "POST", "/api/v1/auth/register", "", Some(body("bo@example.com", "here"))).await.0,
        StatusCode::CONFLICT
    );
    for bad in ["bo b", ".bo", "bö", &"b".repeat(41)] {
        let (status, _) = call(&c, "POST", "/api/v1/auth/register", "", Some(body("bo@example.com", bad))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let (_, said) = call(&c, "POST", "/api/v1/auth/register", "", Some(body("bo@example.com", ""))).await;
    assert_eq!(said["user"]["handle"].as_str(), Some("bo"), "an app too old to ask gets one from the address");
}

#[tokio::test]
async fn handles_can_name_another_domain_than_the_connects_own() {
    let c = turn_on(configured(|config| config.handle_domain = "example.test".into()), true);
    let (_, known) = call(&c, "GET", "/.well-known/flaq", "", None).await;
    assert_eq!(
        (known["home"]["domain"].as_str(), known["home"]["server"].as_str()),
        (Some("example.test"), Some("https://connect.test")),
        "the handles' domain, and where the apps sign in"
    );
    let token = sign_up(&c).await;
    let (ecdh, sign) = (spki(&new_key().public_key()), spki(&new_key().public_key()));
    let keys = json!({"public_key": ecdh, "signing_key": sign, "key_backup": "c2VhbGVk"});
    call(&c, "PUT", "/api/v1/keys/identity", &token, Some(keys)).await;
    let ana = people::find(&c.store, "@ana@example.test").unwrap();
    let link = people::new_link(&c.store, ana.id, "confirm").unwrap();
    call(&c, "GET", &format!("/account/confirm/{link}"), "", None).await;
    let (_, got) = call(&c, "POST", "/api/v1/me/passport", &token, Some(json!({}))).await;
    assert_eq!(got["handle"].as_str(), Some("@ana@example.test"));
    let passport: account::Passport = serde_json::from_value(got["passport"].clone()).unwrap();
    let (body, _) = account::open(&passport, known["home"]["key"].as_str().unwrap(), chrono::Utc::now()).unwrap();
    assert_eq!(body.handle, "@ana@example.test");
}

#[tokio::test]
async fn the_list_of_servers_and_a_new_password() {
    let c = home(true);
    let token = sign_up(&c).await;
    let (_, other) = call(&c, "POST", "/api/v1/auth/token", "", Some(json!({"email": "ana", "auth": AUTH}))).await;
    assert_eq!(call(&c, "GET", "/api/v1/me/servers", &token, None).await.1["servers"], Value::Null);
    assert_eq!(
        call(&c, "PUT", "/api/v1/me/servers", &token, Some(json!({"servers": "c2VhbGVk"}))).await.0,
        StatusCode::OK
    );
    assert_eq!(call(&c, "GET", "/api/v1/me/servers", &token, None).await.1["servers"], "c2VhbGVk");
    let wrong = json!({"current": "not-it", "new": "a-new-secret", "key_backup": "bmV3"});
    assert_eq!(call(&c, "POST", "/api/v1/me/password", &token, Some(wrong)).await.0, StatusCode::FORBIDDEN);
    let right = json!({"current": AUTH, "new": format!("{AUTH}-new"), "key_backup": "bmV3"});
    assert_eq!(call(&c, "POST", "/api/v1/me/password", &token, Some(right)).await.0, StatusCode::OK);
    let elsewhere = other["token"].as_str().unwrap();
    assert_eq!(call(&c, "GET", "/api/v1/me", elsewhere, None).await.0, StatusCode::UNAUTHORIZED, "signed out");
    assert_eq!(call(&c, "GET", "/api/v1/me", &token, None).await.0, StatusCode::OK, "this one stays");
}

#[tokio::test]
async fn a_reset_by_link_starts_a_new_identity_and_signs_everyone_out() {
    let c = home(true);
    let token = sign_up(&c).await;
    let keys = json!({"public_key": spki(&new_key().public_key()), "signing_key": spki(&new_key().public_key()), "key_backup": "eA"});
    call(&c, "PUT", "/api/v1/keys/identity", &token, Some(keys)).await;
    assert_eq!(
        call(&c, "POST", "/api/v1/auth/forgot", "", Some(json!({"email": "nobody@x.dev"}))).await.0,
        StatusCode::OK
    );
    let ana = people::find(&c.store, "ana").unwrap();
    let link = people::new_link(&c.store, ana.id, "reset").unwrap();
    let path = format!("/account/reset/{link}");
    let new = json!({"auth": format!("{AUTH}-reset")});
    assert_eq!(call(&c, "POST", &path, "", Some(new.clone())).await.0, StatusCode::OK);
    assert_eq!(call(&c, "POST", &path, "", Some(new)).await.0, StatusCode::GONE);
    assert_eq!(call(&c, "GET", "/api/v1/me", &token, None).await.0, StatusCode::UNAUTHORIZED);
    let ana = people::find(&c.store, "ana").unwrap();
    assert!(ana.public_key.is_none() && ana.keys_version == 1, "the next sign-in makes identity 2");
}

#[tokio::test]
async fn a_listed_servers_subdomain_answers_as_its_home() {
    let c = home(false);
    let server = new_key();
    let draft =
        flaq_proto::record::Draft { seq: 1, name: "Ana's", access: Default::default(), https: None, connect: &[] };
    let record = flaq_proto::record::make(&server, &draft, chrono::Utc::now(), chrono::Duration::hours(1));
    let id = flaq_proto::id::id_of(&server.public_key());
    c.store.put(&id, &record, 1).unwrap();
    crate::names::claim(&c.store, &id, "anas-place", "").unwrap();
    let (status, said) = call_at(&c, "GET", "/.well-known/flaq", "", None, "anas-place.connect.test").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (said["kind"].as_str(), said["home"]["domain"].as_str()),
        (Some("listed"), Some("anas-place.connect.test"))
    );
    assert_eq!(said["home"]["key"].as_str(), Some(spki(&server.public_key()).as_str()));
    let (status, _) = call_at(&c, "GET", "/.well-known/flaq", "", None, "nobody.connect.test").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_new_account_takes_an_identity_moving_in_from_another_home() {
    let c = home(true);
    let token = sign_up(&c).await;
    let signing = new_key();
    let keys = json!({"public_key": spki(&new_key().public_key()), "signing_key": spki(&signing.public_key()), "key_backup": "eA"});
    let to = |handle: &str| account::move_proof(&signing, &"a".repeat(26), &account::Handle::parse(handle).unwrap());
    let mut bad = keys.clone();
    bad["moving"] = json!({"account": "a".repeat(26), "keys_version": 3, "proof": to("@ana@elsewhere.test")});
    assert_eq!(call(&c, "PUT", "/api/v1/keys/identity", &token, Some(bad)).await.0, StatusCode::BAD_REQUEST);
    let mut good = keys;
    good["moving"] = json!({"account": "a".repeat(26), "keys_version": 3, "proof": to("@ana@connect.test")});
    let (status, made) = call(&c, "PUT", "/api/v1/keys/identity", &token, Some(good)).await;
    assert_eq!((status, made["keys_version"].as_i64()), (StatusCode::OK, Some(3)));
    assert_eq!(people::find(&c.store, "ana").unwrap().account.as_deref(), Some("a".repeat(26).as_str()));
}
