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

/// What survives a restart: kept in the vault, never shown.
#[derive(Clone, Serialize, Deserialize)]
pub struct Saved {
    pub server: String,
    pub token: String,
    pub user_id: i64,
    pub keys_version: i64,
    pub ecdh: String,
    pub sign: String,
}

pub struct Session {
    pub client: Client,
    pub user_id: i64,
    pub keyring: Arc<Keyring>,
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
            .map_err(|_| ApiError::new("Your keys couldn't be opened with that password."))?;
        return Ok((identity, version));
    }
    let identity = Identity::generate();
    let body = json!({
        "public_key": identity.public_key(),
        "signing_key": identity.signing_key(),
        "key_backup": identity.backup(backupk, user_id),
    });
    let made: IdentityInfo = client.put("/api/v1/keys/identity", &body).await?;
    let version = made.keys_version.ok_or_else(|| ApiError::new("The server didn't number the new keys."))?;
    Ok((identity, version))
}

pub async fn sign_in(server: &str, email: &str, password: &str, device: &str) -> ApiResult<(Session, Saved)> {
    let anon = Client::new(server, None);
    let (auth, backupk) = derive_for(&anon, email, password).await?;
    let signed: Signed =
        anon.post("/api/v1/auth/token", &json!({"email": email.trim(), "auth": auth, "device": device})).await?;
    let client = anon.with_token(signed.token.clone());
    let (identity, version) = establish(&client, signed.user.id, &signed.identity, &backupk).await?;
    let (ecdh, sign) = identity.export();
    let saved = Saved {
        server: client.server().to_owned(),
        token: signed.token,
        user_id: signed.user.id,
        keys_version: version,
        ecdh,
        sign,
    };
    Ok((restore(&saved)?, saved))
}

pub fn restore(saved: &Saved) -> ApiResult<Session> {
    let client = Client::new(&saved.server, Some(saved.token.clone()));
    let identity = Identity::import(&saved.ecdh, &saved.sign)?;
    let keyring = Keyring::new(client.clone(), saved.user_id, saved.keys_version, identity);
    Ok(Session { client, user_id: saved.user_id, keyring: Arc::new(keyring) })
}

/// This app's token stops working; the vault is the caller's to clear.
pub async fn sign_out(client: &Client) -> ApiResult<()> {
    client.act(Method::DELETE, "/api/v1/auth/token", None).await
}
