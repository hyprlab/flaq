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
use crate::codec::{b64d, b64e};
use crate::home::Home;
use crate::identity::{Derived, Identity, derive_all};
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
    /// The identity's ML-KEM seed; None in a session saved before ML-KEM,
    /// until the password is typed once (add_kem).
    #[serde(default)]
    pub kem: Option<String>,
    /// For a server added through Flaq Connect: how to find it.
    #[serde(default)]
    pub via: Option<Via>,
    /// The server's id when it was added (docs/CONNECT.md#identity): one
    /// answering with another is refused. None for a server too old to have
    /// one, or a session saved before ids were kept.
    #[serde(default)]
    pub server_id: Option<String>,
    /// Signed in with a passport from this home (docs/IDENTITY.md), not a
    /// password: the session lasts until `expires_at` unless renewed.
    #[serde(default)]
    pub home: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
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

/// A server's answer to signing in, whichever way.
#[derive(Deserialize)]
pub(crate) struct Signed {
    pub token: String,
    pub user: User,
    pub identity: IdentityInfo,
    #[serde(default)]
    pub device_id: Option<i64>,
    #[serde(default)]
    pub route_secret: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
}

/// What a password gives for an address, the slow way by design.
pub(crate) async fn derive_full(client: &Client, email: &str, password: &str) -> ApiResult<Derived> {
    let path = format!("/api/v1/auth/prelogin?email={}", crate::api::urlencode(email.trim()));
    let pre: Prelogin = client.get(&path).await?;
    let salt = b64d(&pre.salt)?;
    let password = password.to_owned();
    tokio::task::spawn_blocking(move || derive_all(&password, &salt, pre.iterations))
        .await
        .map_err(|e| ApiError::new(e.to_string()))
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
        // A server too old to take an ML-KEM key leaves the identity as it was.
        let completed = complete(client, user_id, identity.clone(), backupk).await;
        return Ok((completed.unwrap_or(identity), version));
    }
    let identity = Identity::generate();
    let body = json!({
        "public_key": identity.public_key(),
        "signing_key": identity.signing_key(),
        "kem_key": identity.kem_key(),
        "kem_sig": identity.kem_sig(),
        "key_backup": identity.backup(backupk, user_id),
    });
    let made: IdentityInfo = client.put("/api/v1/keys/identity", &body).await?;
    let version = made.keys_version.ok_or_else(|| ApiError::new(tr!("The server did not number the new keys.")))?;
    Ok((identity, version))
}

/// An identity made before ML-KEM given an ML-KEM key, which goes into the
/// backup, sealed again with `backupk`, and to the server, signed. One that
/// has one already is as it was.
async fn complete(client: &Client, user_id: i64, mut identity: Identity, backupk: &[u8; 32]) -> ApiResult<Identity> {
    if identity.kem.is_some() {
        return Ok(identity);
    }
    identity.kem = Some(crate::kem::new_seed());
    let body = json!({
        "kem_key": identity.kem_key(),
        "kem_sig": identity.kem_sig(),
        "key_backup": identity.backup(backupk, user_id),
    });
    client.act(Method::PUT, "/api/v1/keys/kem", Some(&body)).await?;
    Ok(identity)
}

/// For an app signed in before ML-KEM: the password, typed once, opens the
/// backup where the account's keys are kept (`client` is that server: the
/// home, for an account from one), and the ML-KEM key comes from it, or is
/// added to it now. The vault then keeps it, as it keeps the other keys.
pub async fn add_kem(client: &Client, password: &str) -> ApiResult<Identity> {
    #[derive(Deserialize)]
    struct Me {
        user: User,
    }
    let me = client.get::<Me>("/api/v1/me").await?.user;
    let (user_id, email) = (me.id, me.email.unwrap_or_default());
    let derived = derive_full(client, &email, password).await?;
    let info: IdentityInfo = client.get("/api/v1/keys/identity").await?;
    let backup = info.key_backup.ok_or_else(|| ApiError::new(tr!("Your keys are not set up yet. Sign in again.")))?;
    let identity = Identity::from_backup(&backup, &derived.backupk, user_id)
        .map_err(|_| ApiError::new(tr!("That password is not right.")))?;
    complete(client, user_id, identity, &derived.backupk).await
}

/// Whether the server keeps identities' ML-KEM keys: one from before
/// doesn't say, and an app signed in to it goes on without one.
pub async fn takes_kem(client: &Client) -> bool {
    let info = client.get::<serde_json::Value>("/api/v1/keys/identity").await;
    info.is_ok_and(|i| i.get("kem_key").is_some())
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

/// Signed in: the session, what to keep of it, and the account's home when
/// this server is one (docs/IDENTITY.md).
pub struct SignedIn {
    pub session: Session,
    pub saved: Saved,
    pub home: Option<Home>,
}

pub async fn sign_in(server: &str, email: &str, password: &str, device: &str) -> ApiResult<SignedIn> {
    let anon = Client::new(server, None);
    let derived = derive_full(&anon, email, password).await?;
    let body = json!({"email": email.trim(), "auth": derived.auth, "device": device});
    let signed: Signed = anon.post("/api/v1/auth/token", &body).await?;
    opened(anon, signed, &derived).await
}

/// What a new account is made with. An empty `handle` lets the home make
/// one from the email address.
pub struct NewAccount<'a> {
    pub name: &'a str,
    pub handle: &'a str,
    pub email: &'a str,
    pub password: &'a str,
    /// The server's invite link code, where it takes no one new without one.
    pub invite: Option<&'a str>,
}

impl NewAccount<'_> {
    fn body(&self, auth: &str, device: &str) -> serde_json::Value {
        let handle = self.handle.trim().trim_start_matches('@');
        json!({"name": self.name.trim(), "handle": handle, "email": self.email.trim(), "auth": auth, "device": device,
               "invite": self.invite})
    }
}

/// A new account on a server that takes them (POST /api/v1/auth/register):
/// the same derivation as signing in, then the first identity.
pub async fn sign_up(server: &str, new: &NewAccount<'_>, device: &str) -> ApiResult<SignedIn> {
    let anon = Client::new(server, None);
    let derived = derive_full(&anon, new.email, new.password).await?;
    let signed: Signed = anon.post("/api/v1/auth/register", &new.body(&derived.auth, device)).await?;
    opened(anon, signed, &derived).await
}

/// A new account at `server` that takes `identity`, moving from `old`
/// (crate::home::move_home): its keys sealed under the new password, its
/// account id and identity version kept, vouched for by its own signature
/// over the new handle.
pub(crate) async fn move_in(
    server: &str,
    new: &NewAccount<'_>,
    device: &str,
    old: &Home,
    identity: &Identity,
) -> ApiResult<(Home, Option<(Session, Saved)>)> {
    let anon = Client::new(server, None);
    let derived = derive_full(&anon, new.email, new.password).await?;
    let signed: Signed = anon.post("/api/v1/auth/register", &new.body(&derived.auth, device)).await?;
    let client = anon.with_token(signed.token.clone());
    let info = server_info(&client).await.unwrap_or_default();
    let domain = info
        .home
        .as_ref()
        .map(|h| h.domain.clone())
        .ok_or_else(|| ApiError::new(tr!("That address is not a home for accounts.")))?;
    let handle = flaq_proto::account::Handle::parse(&format!("@{}@{domain}", signed.user.handle))?;
    let proof = flaq_proto::account::move_proof(&identity.signing, &old.account, &handle);
    let moving = json!({"account": old.account, "keys_version": old.keys_version, "proof": proof});
    let body = json!({
        "public_key": identity.public_key(),
        "signing_key": identity.signing_key(),
        "kem_key": identity.kem_key(),
        "kem_sig": identity.kem_sig(),
        "key_backup": identity.backup(&derived.backupk, signed.user.id),
        "moving": moving,
    });
    let _: IdentityInfo = client.put("/api/v1/keys/identity", &body).await?;
    let home = Home {
        server: client.server().to_owned(),
        token: signed.token.clone(),
        handle: handle.to_string(),
        domain,
        account: old.account.clone(),
        listk: b64e(&derived.listk),
        ecdh: old.ecdh.clone(),
        sign: old.sign.clone(),
        kem: identity.export_kem(),
        keys_version: old.keys_version,
    };
    // A Flaq Server as the new home is one to talk on too.
    let server_id = Some(info.id.clone()).filter(|id| !id.is_empty());
    let session = if info.is_home_only() {
        None
    } else {
        Some(finish(client, signed, identity, old.keys_version, server_id, None)?)
    };
    Ok((home, session))
}

/// Asks a Connect that is a home to email a link that sets a new password
/// (docs/IDENTITY.md#email). The answer is the same whether or not the
/// address has an account there.
pub async fn forgot(home: &str, email: &str) -> ApiResult<()> {
    Client::new(home, None).act(Method::POST, "/api/v1/auth/forgot", Some(&json!({"email": email.trim()}))).await
}

/// The same keys under a new password: the backup is opened with the
/// current one and sealed with the new one here, and so is the list of the
/// account's servers; the server sees only the two sign-in secrets and what
/// is sealed. The server signs this account's other apps out. The answer is
/// the new key for the list, base64url, for the home the vault keeps.
pub async fn change_password(
    client: &Client,
    user_id: i64,
    email: &str,
    current: &str,
    new: &str,
) -> ApiResult<String> {
    let old = derive_full(client, email, current).await?;
    let fresh = derive_full(client, email, new).await?;
    let info: IdentityInfo = client.get("/api/v1/keys/identity").await?;
    let sealed = match &info.key_backup {
        Some(backup) => Some(
            Identity::from_backup(backup, &old.backupk, user_id)
                .map_err(|_| ApiError::new(tr!("Your current password is not right.")))?
                .backup(&fresh.backupk, user_id),
        ),
        None => None,
    };
    let body = json!({"current": old.auth, "new": fresh.auth, "key_backup": sealed});
    let list = crate::home::reseal_servers(client, &old.listk, &fresh.listk).await?;
    client.act(Method::POST, "/api/v1/me/password", Some(&body)).await?;
    if let Some(list) = list {
        client.act(Method::PUT, "/api/v1/me/servers", Some(&json!({"servers": list}))).await?;
    }
    Ok(b64e(&fresh.listk))
}

async fn opened(anon: Client, signed: Signed, derived: &Derived) -> ApiResult<SignedIn> {
    let client = anon.with_token(signed.token.clone());
    let (identity, version) = establish(&client, signed.user.id, &signed.identity, &derived.backupk).await?;
    let info = server_info(&client).await;
    let home = info.as_ref().and_then(|i| i.home.clone()).map(|h| {
        let account = signed.user.account.clone().unwrap_or_else(|| first_account(&identity));
        let (ecdh, sign) = identity.export();
        Home {
            server: client.server().to_owned(),
            token: signed.token.clone(),
            handle: format!("@{}@{}", signed.user.handle, h.domain),
            domain: h.domain,
            account,
            listk: b64e(&derived.listk),
            ecdh,
            sign,
            kem: identity.export_kem(),
            keys_version: version,
        }
    });
    let server_id = info.map(|i| i.id).filter(|id| !id.is_empty());
    let (session, saved) = finish(client, signed, &identity, version, server_id, None)?;
    Ok(SignedIn { session, saved, home })
}

fn first_account(identity: &Identity) -> String {
    flaq_proto::account::account_id(&identity.signing_key()).expect("a key just made encodes")
}

async fn server_info(client: &Client) -> Option<crate::models::ServerInfo> {
    #[derive(Deserialize)]
    struct Server {
        server: crate::models::ServerInfo,
    }
    client.get::<Server>("/api/v1/server").await.ok().map(|s| s.server)
}

/// The session a sign-in made, and what to keep of it; `home` for one made
/// with a passport.
pub(crate) fn finish(
    client: Client,
    signed: Signed,
    identity: &Identity,
    version: i64,
    server_id: Option<String>,
    home: Option<String>,
) -> ApiResult<(Session, Saved)> {
    let (ecdh, sign) = identity.export();
    let device = signed.device_id.zip(signed.route_secret);
    let via = device.and_then(|(id, secret)| crate::reach::signed_in(client.server(), id, secret));
    let saved = Saved {
        server: client.server().to_owned(),
        token: signed.token,
        user_id: signed.user.id,
        keys_version: version,
        ecdh,
        sign,
        kem: identity.export_kem(),
        via,
        server_id,
        home,
        expires_at: signed.expires_at,
    };
    Ok((restore(&saved)?, saved))
}

pub fn restore(saved: &Saved) -> ApiResult<Session> {
    if let Some(via) = &saved.via {
        crate::reach::bridge(via).map_err(|e| ApiError::new(crate::reach::no_local_connection(&e)))?;
    }
    let client = Client::new(&saved.server, Some(saved.token.clone()));
    let identity = Identity::import(&saved.ecdh, &saved.sign, saved.kem.as_deref())?;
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
