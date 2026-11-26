/* Trusting other people's keys (docs/ENCRYPTION.md#trusting-keys).
 *
 * The first time this browser sees a person's identities it pins them. A
 * later answer with a new version is normal (their password was reset) and
 * leaves a quiet notice; a pinned version coming back with different keys
 * is not, and leaves a warning until the two people compare their security
 * code. "Mark as verified" remembers the code it was given, so it lapses by
 * itself when either person's keys change. Emits "trust" {user_id} when what
 * this browser knows about someone changes. */
import { get } from "./api.js";
import { agree, b64d, concat, ecdhPublic, newEcdh, random, sign, signingPublic, utf8, verify } from "./e2e-codec.js";
import { identity } from "./e2e-keyring.js";
import { load, save } from "./e2e-store.js";
import { emit, on, state, user } from "./store.js";

var queues = new Map();  // user id -> the pin being saved, so two never race

function blank() { return { versions: {}, latest: 0, changed: null, mismatch: [], verified: null }; }

function same(a, b) { return a.public_key === b.public_key && a.signing_key === b.signing_key; }

// What this answer changes in a person's record; true when anything did.
function merge(rec, keys, first) {
  var changed = false;
  keys.forEach(function (k) {
    var v = String(k.version), seen = rec.versions[v];
    if (!seen) {
      rec.versions[v] = { public_key: k.public_key, signing_key: k.signing_key };
      if (!first && k.version > rec.latest) rec.changed = { from: rec.latest, to: k.version };
      rec.latest = Math.max(rec.latest, k.version);
      changed = true;
    } else if (!same(seen, k) && rec.mismatch.indexOf(v) === -1) {
      rec.mismatch.push(v);
      changed = true;
    }
  });
  if (changed && !first) rec.verified = null;
  return changed;
}

async function pinNow(userId, keys) {
  var rec = await load("pins", String(userId)), first = !rec;
  rec = rec || blank();
  if (!merge(rec, keys, first)) return rec;
  await save("pins", String(userId), rec);
  if (!first) emit("trust", { user_id: userId });
  return rec;
}

// Pin what the server says a person's identities are: [{version, public_key, signing_key}].
export function pin(userId, keys) {
  var next = (queues.get(userId) || Promise.resolve()).then(function () { return pinNow(userId, keys); });
  queues.set(userId, next.catch(function () {}));
  return next;
}

// Fetch a person's identities, pin them, and return their record.
export async function check(userId) { return (await served(userId)).rec; }

// {rec, keys}: what the server lists now, and the record after pinning it.
async function served(userId) {
  var keys = (await get("/api/v1/users/" + userId + "/keys")).keys;
  return { rec: await pin(userId, keys), keys: keys };
}

async function update(userId, fn) {
  var rec = (await load("pins", String(userId))) || blank();
  fn(rec);
  await save("pins", String(userId), rec);
  emit("trust", { user_id: userId });
}

export function dismissChange(userId) { return update(userId, function (rec) { rec.changed = null; }); }

// Verifying trusts the keys the code was made from, and every identity the
// server lists for the person with them: what was pinned before is replaced.
export async function setVerified(userId, code, seen) {
  var keys = code ? (await get("/api/v1/users/" + userId + "/keys")).keys : null;
  var now = keys && keys.find(function (k) { return k.version === seen.version; });
  if (keys && !(now && same(now, seen))) throw new Error("Their keys changed just now. Compare the new code.");
  return update(userId, function (rec) {
    rec.verified = code;
    rec.verifiedAs = code && identity() ? identity().version : null;  // the code also holds my keys
    if (!keys) return;
    rec.versions = {};
    keys.forEach(function (k) { rec.versions[String(k.version)] = { public_key: k.public_key, signing_key: k.signing_key }; });
    rec.mismatch = [];
    rec.changed = null;
  });
}

// ———— the security code ————

// Six groups of five digits from one person's identity: SHA-256 over
// "flaq/safety|<id>|" ‖ ECDH SPKI ‖ signing SPKI, read five bytes at a time.
async function half(userId, keys) {
  var input = concat(utf8("flaq/safety|" + userId + "|"), b64d(keys.public_key), b64d(keys.signing_key));
  var hash = new Uint8Array(await crypto.subtle.digest("SHA-256", input)), groups = [];
  for (var i = 0; i < 6; i++) {
    var n = 0;
    for (var j = 0; j < 5; j++) n = n * 256 + hash[i * 5 + j];
    groups.push(String(n % 100000).padStart(5, "0"));
  }
  return groups;
}

// Twelve groups for a pair of people, the lower user id's half first, so
// both see the same code.
export async function safetyCode(a, aKeys, b, bKeys) {
  var pair = a < b ? [[a, aKeys], [b, bKeys]] : [[b, bKeys], [a, aKeys]];
  return (await half(pair[0][0], pair[0][1])).concat(await half(pair[1][0], pair[1][1]));
}

// True when the keys the server lists as mine are the ones this browser
// holds: a signature checks out, and an exchange agrees from both sides.
async function mine(keys) {
  var me = identity(), probe = random(32);
  if (!me) return false;
  var signed = await verify(await signingPublic(keys.signing_key), probe, await sign(me.sign, probe));
  var eph = await newEcdh(false);
  var one = await agree(me.ecdh, eph.publicKey), two = await agree(eph.privateKey, await ecdhPublic(keys.public_key));
  return signed && one.every(function (byte, i) { return byte === two[i]; });
}

// The identity as the server lists it now: what the keyring encrypts to and
// checks signatures with, so the code is made from it, not from the pin.
function current(list, version) {
  return list.find(function (k) { return k.version === version; }) || null;
}

// Everything the security code dialog shows about a person:
// {state: "locked"|"waiting"|"forged"|"ready", code, verified, changed, mismatch, keys}.
export async function trustWith(userId) {
  var me = identity();
  if (!me) return { state: "locked" };
  if (!user(userId).public_key) return { state: "waiting" };
  var them = await served(userId), us = await served(me.id), theirs = them.rec;
  var keys = current(them.keys, user(userId).keys_version), own = current(us.keys, me.version);
  if (!keys || !own) return { state: "waiting" };
  if (!(await mine(own).catch(function () { return false; }))) return { state: "forged" };
  var code = await safetyCode(me.id, own, userId, keys);
  return { state: "ready", code: code, keys: keys, verified: theirs.verified === code.join(" "),
           changed: theirs.changed, mismatch: theirs.mismatch.length > 0 };
}

// Verified, as far as this browser can tell without fetching anything.
export async function verifiedSoFar(userId) {
  var rec = await load("pins", String(userId)), me = identity();
  return !!(rec && rec.verified && me && rec.verifiedAs === me.version && !rec.mismatch.length);
}

export function record(userId) { return load("pins", String(userId)); }

// Every identity the keyring fetches is pinned on the way.
on("e2e:keys", function (d) { pin(d.user_id, d.keys).catch(function () {}); });
// A person made new keys: look at once, so an open direct message says so.
var versions = new Map();
state.users.forEach(function (u) { versions.set(u.id, u.keys_version); });
function renewed(u) {
  if (!u || u.keys_version === undefined) return false;
  var before = versions.get(u.id);
  versions.set(u.id, u.keys_version);
  return before !== undefined && before !== u.keys_version && !!u.public_key;
}
on("users", function (u) {
  if (renewed(u) && u.id !== state.me.id) check(u.id).catch(function () {});
});
