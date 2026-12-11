//! Accounts across servers, the app's side (docs/IDENTITY.md): the
//! account's home, which the vault keeps; passports from it; joining a
//! server with one, and keeping the day-long session that gives going; and
//! the list of the account's servers, which the home keeps sealed.

use chrono::{DateTime, Duration, Utc};
use flaq_proto::account::{Passport, join_proof, open_servers, seal_servers};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::api::{ApiError, ApiResult, Client};
use crate::codec::{b64d, key32, load_private};
use crate::identity::Identity;
use crate::session::{Saved, Session, Signed, finish};

/// The account's home, as the vault keeps it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Home {
    /// The home's address, as the app signed in to it.
    pub server: String,
    pub token: String,
    /// `@name@domain`.
    pub handle: String,
    pub domain: String,
    pub account: String,
    /// The key the password gives for the list of servers, base64url.
    pub listk: String,
    /// The identity's private keys, as a session keeps them.
    pub ecdh: String,
    pub sign: String,
    #[serde(default)]
    pub kem: Option<String>,
    pub keys_version: i64,
}

/// One of the account's servers, as the sealed list keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    /// The server's id (docs/CONNECT.md#identity).
    pub id: String,
    /// Where the app reaches it: its address, or its Connect label.
    pub address: String,
}

#[derive(Deserialize)]
struct Issued {
    passport: Passport,
}

#[derive(Deserialize)]
struct Challenge {
    nonce: String,
    ticket: String,
    server_id: String,
}

#[derive(Deserialize)]
struct List {
    servers: Option<String>,
}

#[derive(Deserialize)]
struct Renewed {
    expires_at: String,
}

fn list_key(text: &str) -> ApiResult<[u8; 32]> {
    Ok(key32(&b64d(text)?)?)
}

/// The list sealed under `old`, sealed again under `new`, if there is one:
/// for a new password.
pub(crate) async fn reseal_servers(client: &Client, old: &[u8; 32], new: &[u8; 32]) -> ApiResult<Option<String>> {
    let Some(sealed) = client.get::<List>("/api/v1/me/servers").await?.servers else { return Ok(None) };
    let me: crate::models::User = client.get::<Me>("/api/v1/me").await?.user;
    let account = me.account.unwrap_or_default();
    let plain = open_servers(old, &account, &sealed)?;
    Ok(Some(seal_servers(new, &account, &plain)))
}

#[derive(Deserialize)]
struct Me {
    user: crate::models::User,
}

impl Home {
    /// Signed in at the home.
    pub fn client(&self) -> Client {
        Client::new(&self.server, Some(self.token.clone()))
    }

    /// A passport from the home, good for a day.
    pub async fn passport(&self) -> ApiResult<Passport> {
        Ok(self.client().post::<Issued>("/api/v1/me/passport", &json!({})).await?.passport)
    }

    /// The account's servers, as its list holds them.
    pub async fn servers(&self) -> ApiResult<Vec<Listed>> {
        let Some(sealed) = self.client().get::<List>("/api/v1/me/servers").await?.servers else { return Ok(vec![]) };
        let plain = open_servers(&list_key(&self.listk)?, &self.account, &sealed)?;
        serde_json::from_slice(&plain).map_err(|_| ApiError::new(tr!("Your list of servers could not be read.")))
    }

    /// Adds `server` to the list, in place of an entry with its id.
    pub async fn remember(&self, server: Listed) -> ApiResult<()> {
        let mut list = self.servers().await?;
        list.retain(|s| s.id != server.id);
        list.push(server);
        self.keep_servers(&list).await
    }

    /// The whole list, sealed and kept at the home.
    async fn keep_servers(&self, list: &[Listed]) -> ApiResult<()> {
        let plain = serde_json::to_vec(list).expect("the list serializes");
        let sealed = seal_servers(&list_key(&self.listk)?, &self.account, &plain);
        self.client().act(Method::PUT, "/api/v1/me/servers", Some(&json!({"servers": sealed}))).await
    }
}

/// Joins `server`, or signs in to it again, as the home's account: a
/// passport from the home, and the account's signature over the server's
/// challenge. No password is needed, or sent anywhere.
pub async fn join(home: &Home, server: &str, device: &str) -> ApiResult<(Session, Saved)> {
    join_moving(home, server, device, None, None).await
}

/// As `join`, with the code of the server's own invite link
/// (crate::models::ServerInfo::invite), which lets a new member in where
/// the server takes no one new.
pub async fn join_invited(
    home: &Home,
    server: &str,
    device: &str,
    invite: Option<&str>,
) -> ApiResult<(Session, Saved)> {
    join_moving(home, server, device, None, invite).await
}

/// As `join`, for an account that moved to `home`: `moved` is its own
/// signature over its new handle, which the server checks against the keys
/// it knows before following it.
async fn join_moving(
    home: &Home,
    server: &str,
    device: &str,
    moved: Option<&str>,
    invite: Option<&str>,
) -> ApiResult<(Session, Saved)> {
    let passport = home.passport().await?;
    let anon = Client::new(server, None);
    let asked: Challenge = anon.get("/api/v1/auth/passport").await?;
    let identity = Identity::import(&home.ecdh, &home.sign, home.kem.as_deref())?;
    let proof = join_proof(&load_private(&home.sign)?, &asked.server_id, &asked.nonce)?;
    let body = json!({
        "passport": passport, "nonce": asked.nonce, "ticket": asked.ticket, "proof": proof, "device": device,
        "move": moved, "invite": invite,
    });
    let signed: Signed = anon.post("/api/v1/auth/passport", &body).await?;
    let version = signed.identity.keys_version.unwrap_or(home.keys_version);
    let client = anon.with_token(signed.token.clone());
    finish(client, signed, &identity, version, Some(asked.server_id), Some(home.domain.clone()))
}

/// Whether a session made with a passport needs renewing now: it has less
/// than half its day left.
pub fn due(saved: &Saved, now: DateTime<Utc>) -> bool {
    let ends = saved.expires_at.as_deref().and_then(|t| DateTime::parse_from_rfc3339(t).ok());
    saved.home.is_some() && ends.is_none_or(|t| t.with_timezone(&Utc) - now < Duration::hours(12))
}

/// Keeps a session made with a passport going: renewed with a fresh
/// passport while it lasts, joined again once it has ended.
pub async fn renew(home: &Home, saved: &Saved, device: &str) -> ApiResult<(Session, Saved)> {
    let client = Client::new(&saved.server, Some(saved.token.clone()));
    let passport = home.passport().await?;
    match client.post::<Renewed>("/api/v1/auth/renew", &json!({"passport": passport})).await {
        Ok(renewed) => {
            let saved = Saved { expires_at: Some(renewed.expires_at), ..saved.clone() };
            Ok((crate::session::restore(&saved)?, saved))
        }
        Err(err) if err.is(401) => join(home, &saved.server, device).await,
        Err(err) => Err(err),
    }
}

/// Moves the account from `old` to a new home at `server`: a new account
/// there takes this identity, with the account's signature over its new
/// handle; the list of servers moves with it; and each server on it is
/// joined again from the new home, following the account there
/// (docs/IDENTITY.md#moving-homes). Neither home can make or stop a move:
/// only the account's own key signs one.
pub async fn move_home(
    old: &Home,
    server: &str,
    account: &crate::session::NewAccount<'_>,
    device: &str,
) -> ApiResult<(Home, Vec<(Session, Saved)>)> {
    let identity = Identity::import(&old.ecdh, &old.sign, old.kem.as_deref())?;
    let (new, at_home) = crate::session::move_in(server, account, device, old, &identity).await?;
    let list = old.servers().await?;
    new.keep_servers(&list).await?;
    let handle = flaq_proto::account::Handle::parse(&new.handle)?;
    let moved = flaq_proto::account::move_proof(&identity.signing, &new.account, &handle);
    let mut joined: Vec<_> = at_home.into_iter().collect();
    for listed in &list {
        // One not reached now follows the next time this app joins it.
        if let Ok(done) = join_moving(&new, &listed.address, device, Some(&moved), None).await {
            joined.push(done);
        }
    }
    Ok((new, joined))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(home: Option<&str>, expires_at: Option<&str>) -> Saved {
        Saved {
            server: "https://chat.example".into(),
            token: String::new(),
            user_id: 1,
            keys_version: 1,
            ecdh: String::new(),
            sign: String::new(),
            kem: None,
            via: None,
            server_id: None,
            home: home.map(str::to_owned),
            expires_at: expires_at.map(str::to_owned),
        }
    }

    #[test]
    fn a_passports_session_renews_in_the_second_half_of_its_day() {
        let now = DateTime::parse_from_rfc3339("2026-12-01T10:00:00Z").unwrap().with_timezone(&Utc);
        assert!(!due(&saved(None, None), now), "signed in with a password");
        assert!(!due(&saved(Some("home.example"), Some("2026-12-02T09:00:00Z")), now));
        assert!(due(&saved(Some("home.example"), Some("2026-12-01T20:00:00Z")), now));
        assert!(due(&saved(Some("home.example"), None), now), "an end not known");
    }
}
