/* A person's identity: deriving the sign-in secret and the backup key from
 * their password, making the two key pairs once, sealing them into a backup
 * only the password opens, and keeping them in this browser as keys that
 * can't be exported (docs/ENCRYPTION.md#passwords-and-the-identity). */
import { get, put } from "./api.js";
import {
  aesKey, b64d, b64e, concat, ecdhPrivate, fromUtf8, hkdf, newEcdh, newSigning, open, pbkdf2, pkcs8, seal,
  signingPrivate, spki, utf8
} from "./e2e-codec.js";
import { load, save } from "./e2e-store.js";

function backupAad(userId) { return utf8("flaq/backup|" + userId); }

// {auth, backupKey}: what is sent instead of the password, and the key that
// opens the backup, which never leaves the browser.
export async function derive(email, password) {
  var pre = await get("/api/v1/auth/prelogin?email=" + encodeURIComponent(email.trim()));
  var master = await pbkdf2(password, b64d(pre.salt), pre.iterations);
  return {
    auth: b64e(await hkdf(master, "flaq/auth")),
    backupKey: await aesKey(await hkdf(master, "flaq/backup"))
  };
}

async function sealBackup(privates, backupKey, userId) {
  var sealed = await seal(backupKey, utf8(JSON.stringify(privates)), backupAad(userId));
  return b64e(concat(sealed.iv, sealed.ct));
}

async function openBackup(backup, backupKey, userId) {
  var raw = b64d(backup);
  return JSON.parse(fromUtf8(await open(backupKey, raw.subarray(0, 12), raw.subarray(12), backupAad(userId))));
}

async function importPrivates(privates) {
  return { ecdh: await ecdhPrivate(privates.ecdh), sign: await signingPrivate(privates.sign) };
}

// A new identity: uploaded, then kept here non-extractable.
async function make(userId, backupKey) {
  var ecdh = await newEcdh(true), signing = await newSigning(true);
  var privates = { ecdh: await pkcs8(ecdh.privateKey), sign: await pkcs8(signing.privateKey) };
  var made = await put("/api/v1/keys/identity", {
    public_key: await spki(ecdh.publicKey),
    signing_key: await spki(signing.publicKey),
    key_backup: await sealBackup(privates, backupKey, userId)
  });
  return { version: made.keys_version, keys: await importPrivates(privates) };
}

export function remember(userId, version, keys) {
  return save("identity", "me", { userId: userId, version: version, ecdh: keys.ecdh, sign: keys.sign });
}

export function stored() { return load("identity", "me"); }

// After signing in or up: open the backup the server returned, or make the
// first identity. Refuses, as an Error, a password that doesn't open it.
export async function establish(userId, identity, backupKey) {
  if (identity && identity.key_backup) {
    var privates;
    try { privates = await openBackup(identity.key_backup, backupKey, userId); } catch (_) {
      throw new Error("Your keys couldn't be opened with that password.");
    }
    await remember(userId, identity.keys_version, await importPrivates(privates));
    return;
  }
  var made = await make(userId, backupKey);
  await remember(userId, made.version, made.keys);
}

// The same backup under a new password: for changing it.
export async function reseal(backup, oldKey, newKey, userId) {
  return sealBackup(await openBackup(backup, oldKey, userId), newKey, userId);
}
