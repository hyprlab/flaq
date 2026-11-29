//! Signing in as a native app (docs/API.md#signing-in): the password is
//! turned into the sign-in secret here and only that is sent; the key
//! backup the server answers with is opened with the same password, or a
//! first identity made. The token and the opened keys are then kept, and
//! the password forgotten.

use std::sync::Arc;

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::api::{ApiError, ApiResult, Client};
use crate::codec::b64d;
use crate::identity::{Identity, derive};
use crate::keyring::Keyring;
use crate::models::{IdentityInfo, User};
use crate::reach::Via;

/// What survives a restart: kept in the vault, never shown.
#[derive(Clone, Serialize, Deserialize)]
pub struct Saved {
    pub server: String,
    pub token: String,
    pub user_id: i64,
    pub keys_version: i64,
    pub ecdh: String,
    pub sign: String,
    /// For a server added through Flaq Connect: how to find it.
    #[serde(default)]
    pub via: Option<Via>,
    /// The server's id when it was added (docs/CONNECT.md#identity): one
    /// answering with another is refused. None for a server too old to have
    /// one, or a session saved before ids were kept.
    #[serde(default)]
    pub server_id: Option<String>,
}

#[derive(Clone)]
pub struct Session {
    pub client: Client,
    pub user_id: i64,
    pub keyring: Arc<Keyring>,
    /// The id pinned for the server, if any.
    pub server_id: Option<String>,
}

/// Refuses a server that answers with an id other than the one pinned.
pub fn check_server(pinned: Option<&str>, info: &crate::models::ServerInfo) -> ApiResult<()> {
    match pinned {
        Some(id) if !info.id.is_empty() && info.id != id => Err(ApiError::new(tr!(
            "This server's identity changed since you added it, so it may not be the same server. \
             Ask its admin: if they set it up again, sign out of it and add it again."
        ))),
        _ => Ok(()),
    }
}

#[derive(Deserialize)]
struct Prelogin {
    salt: String,
    iterations: u32,
}

#[derive(Deserialize)]
struct Signed {
    token: String,
    user: User,
    identity: IdentityInfo,
    #[serde(default)]
    device_id: Option<i64>,
    #[serde(default)]
    route_secret: Option<String>,
}

/// (auth, backupk) for an address, the slow way by design.
async fn derive_for(client: &Client, email: &str, password: &str) -> ApiResult<(String, [u8; 32])> {
    let path = format!("/api/v1/auth/prelogin?email={}", urlencode(email.trim()));
    let pre: Prelogin = client.get(&path).await?;
    let salt = b64d(&pre.salt)?;
    let password = password.to_owned();
    tokio::task::spawn_blocking(move || derive(&password, &salt, pre.iterations))
        .await
        .map_err(|e| ApiError::new(e.to_string()))
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Opens the backup, or makes and uploads the first identity.
async fn establish(
    client: &Client,
    user_id: i64,
    info: &IdentityInfo,
    backupk: &[u8; 32],
) -> ApiResult<(Identity, i64)> {
    if let (Some(backup), Some(version)) = (&info.key_backup, info.keys_version) {
        let identity = Identity::from_backup(backup, backupk, user_id)
            .map_err(|_| ApiError::new(tr!("Your keys could not be opened with that password.")))?;
        return Ok((identity, version));
    }
    let identity = Identity::generate();
    let body = json!({
        "public_key": identity.public_key(),
        "signing_key": identity.signing_key(),
        "key_backup": identity.backup(backupk, user_id),
    });
    let made: IdentityInfo = client.put("/api/v1/keys/identity", &body).await?;
    let version = made.keys_version.ok_or_else(|| ApiError::new(tr!("The server did not number the new keys.")))?;
    Ok((identity, version))
}

/// The shortest password any app accepts; the server never sees the
/// password, so the apps hold this rule.
pub const MIN_PASSWORD: usize = 8;

/// What's wrong with a new password, worded for a person, or nothing.
pub fn password_problem(password: &str, again: &str) -> Option<String> {
    if password.chars().count() < MIN_PASSWORD {
        return Some(trn!(
            "Passwords need at least {n} character.",
            "Passwords need at least {n} characters.",
            MIN_PASSWORD
        ));
    }
    (password != again).then(|| tr!("Passwords do not match."))
}

pub async fn sign_in(server: &str, email: &str, password: &str, device: &str) -> ApiResult<(Session, Saved)> {
    let anon = Client::new(server, None);
    let (auth, backupk) = derive_for(&anon, email, password).await?;
    let body = json!({"email": email.trim(), "auth": auth, "device": device});
    let signed: Signed = anon.post("/api/v1/auth/token", &body).await?;
    opened(anon, signed, &backupk).await
}

/// A new account on a server that takes them (POST /api/v1/auth/register):
/// the same derivation as signing in, then the first identity.
pub async fn sign_up(
    server: &str,
    name: &str,
    email: &str,
    password: &str,
    device: &str,
) -> ApiResult<(Session, Saved)> {
    let anon = Client::new(server, None);
    let (auth, backupk) = derive_for(&anon, email, password).await?;
    let body = json!({"name": name.trim(), "email": email.trim(), "auth": auth, "device": device});
    let signed: Signed = anon.post("/api/v1/auth/register", &body).await?;
    opened(anon, signed, &backupk).await
}

/// The same keys under a new password: the backup is opened with the
/// current one and sealed with the new one here; the server sees only the
/// two sign-in secrets and the sealed backup. The server signs this
/// account's other apps out.
pub async fn change_password(client: &Client, user_id: i64, email: &str, current: &str, new: &str) -> ApiResult<()> {
    let (old_auth, old_key) = derive_for(client, email, current).await?;
    let (new_auth, new_key) = derive_for(client, email, new).await?;
    let info: IdentityInfo = client.get("/api/v1/keys/identity").await?;
    let sealed = match &info.key_backup {
        Some(backup) => Some(
            Identity::from_backup(backup, &old_key, user_id)
                .map_err(|_| ApiError::new(tr!("Your current password is not right.")))?
                .backup(&new_key, user_id),
        ),
        None => None,
    };
    let body = json!({"current": old_auth, "new": new_auth, "key_backup": sealed});
    client.act(Method::POST, "/api/v1/me/password", Some(&body)).await
}

async fn opened(anon: Client, signed: Signed, backupk: &[u8; 32]) -> ApiResult<(Session, Saved)> {
    let client = anon.with_token(signed.token.clone());
    let (identity, version) = establish(&client, signed.user.id, &signed.identity, backupk).await?;
    let (ecdh, sign) = identity.export();
    #[derive(Deserialize)]
    struct Server {
        server: crate::models::ServerInfo,
    }
    let server_id = client.get::<Server>("/api/v1/server").await.ok().map(|s| s.server.id).filter(|id| !id.is_empty());
    let device = signed.device_id.zip(signed.route_secret);
    let via = device.and_then(|(id, secret)| crate::reach::signed_in(client.server(), id, secret));
    let saved = Saved {
        server: client.server().to_owned(),
        token: signed.token,
        user_id: signed.user.id,
        keys_version: version,
        ecdh,
        sign,
        via,
        server_id,
    };
    Ok((restore(&saved)?, saved))
}

pub fn restore(saved: &Saved) -> ApiResult<Session> {
    if let Some(via) = &saved.via {
        crate::reach::bridge(via).map_err(|e| ApiError::new(crate::reach::no_local_connection(&e)))?;
    }
    let client = Client::new(&saved.server, Some(saved.token.clone()));
    let identity = Identity::import(&saved.ecdh, &saved.sign)?;
    let keyring = Keyring::new(client.clone(), saved.user_id, saved.keys_version, identity);
    Ok(Session { client, user_id: saved.user_id, keyring: Arc::new(keyring), server_id: saved.server_id.clone() })
}

/// This app's token stops working; the vault is the caller's to clear.
pub async fn sign_out(client: &Client) -> ApiResult<()> {
    client.act(Method::DELETE, "/api/v1/auth/token", None).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ServerInfo;

    #[test]
    fn a_server_answering_with_another_id_is_refused() {
        let info = |id: &str| ServerInfo { id: id.into(), ..Default::default() };
        assert!(check_server(Some("abc"), &info("abc")).is_ok());
        assert!(check_server(Some("abc"), &info("xyz")).is_err());
        assert!(check_server(None, &info("xyz")).is_ok(), "nothing pinned yet");
        assert!(check_server(Some("abc"), &info("")).is_ok(), "a server too old to say");
    }
}
