/* The keyring: which conversation keys this browser holds, and keeping them
 * flowing (docs/ENCRYPTION.md#conversation-keys). It opens envelopes into
 * message and search keys, makes a new epoch when sending needs one, and
 * shares keys with members who lack them whenever the server says there are
 * some, without anyone doing anything. Emits "keys" when new keys arrive, so
 * locked messages open themselves, and "e2e:locked" when this browser has
 * no keys for the person yet. */
import { api, get } from "./api.js";
import { random, signingPublic } from "./e2e-codec.js";
import { unwrap, wrap } from "./e2e-envelope.js";
import { stored } from "./e2e-identity.js";
import { deriveKeys } from "./e2e-seal.js";
import { load, save } from "./e2e-store.js";
import { conv, emit, on, state } from "./store.js";

var me = null;              // {id, version, ecdh, sign}
var envelopes = new Map();  // "conv:epoch" -> the envelope addressed to me
var derived = new Map();    // "conv:epoch" -> Promise of {msg, search}
var histories = new Map();  // user id -> Promise of Map(version -> {publicKey, signer})
var shareTimer = null;
// Settles once start() has run, either way: until then, opening a message
// waits, rather than calling it locked for the moment the page is loading.
var startedResolve;
export var started = new Promise(function (resolve) { startedResolve = resolve; });

function slot(convId, epoch) { return convId + ":" + epoch; }

export function identity() { return me; }

export async function start() {
  var id = await stored();
  var mine = state.me;
  if (!id || id.userId !== mine.id || id.version !== mine.keys_version || !mine.public_key) {
    startedResolve(false);
    emit("e2e:locked", {});
    return false;
  }
  me = { id: id.userId, version: id.version, ecdh: id.ecdh, sign: id.sign };
  await loadEnvelopes().catch(function () {});
  startedResolve(true);
  emit("keys", { all: true });
  shareSoon();
  return true;
}

async function loadEnvelopes() {
  var after = 0, page;
  do {
    page = await get("/api/v1/keys?after=" + after);
    page.keys.forEach(function (k) { envelopes.set(slot(k.conversation_id, k.epoch), k.envelope); after = k.id; });
  } while (page.more);
}

// ———— other people's identities ————

function history(userId) {
  if (!histories.has(userId)) {
    histories.set(userId, get("/api/v1/users/" + userId + "/keys").then(function (d) {
      var versions = new Map();
      d.keys.forEach(function (k) {
        versions.set(k.version, { publicKey: k.public_key, signer: signingPublic(k.signing_key) });
      });
      emit("e2e:keys", { user_id: userId, keys: d.keys });  // e2e-trust.js pins them
      return versions;
    }, function (err) { histories.delete(userId); throw err; }));
  }
  return histories.get(userId);
}

async function identityOf(userId, version) {
  var found = (await history(userId)).get(version);
  if (!found) {  // a newer identity than the one cached
    histories.delete(userId);
    found = (await history(userId)).get(version);
  }
  if (!found) throw new Error("unknown identity");
  return found;
}

export async function signer(userId, version) { return (await identityOf(userId, version)).signer; }

// ———— keys ————

async function secretFor(convId, epoch) {
  var env = envelopes.get(slot(convId, epoch));
  if (!env || !me) return null;
  return unwrap(env, convId, epoch, me, await signer(env.by, env.kv));
}

async function derive(convId, epoch) {
  var key = slot(convId, epoch), cached = await load("epochs", key);
  if (cached) return cached;
  var secret = await secretFor(convId, epoch);
  if (!secret) return null;
  var keys = await deriveKeys(secret, convId, epoch);
  await save("epochs", key, keys);
  return keys;
}

// {msg, search} for an epoch, or null while this browser holds no key for it.
export function keysFor(convId, epoch) {
  var key = slot(convId, epoch);
  if (!derived.has(key)) {
    derived.set(key, derive(convId, epoch).then(function (keys) {
      if (!keys) derived.delete(key);
      return keys;
    }, function () { derived.delete(key); return null; }));
  }
  return derived.get(key);
}

export function heldEpochs() {
  return Array.from(envelopes.keys(), function (k) { var p = k.split(":"); return [Number(p[0]), Number(p[1])]; });
}

// ———— sending ————

function usable(convId, epoch, needsRotation) {
  return epoch > 0 && !needsRotation && envelopes.has(slot(convId, epoch));
}

async function recipientEnvelopes(secret, convId, epoch, recipients) {
  var out = {};
  await Promise.all(recipients.map(async function (r) {
    var them = await identityOf(r.user_id, r.keys_version);
    out[r.user_id] = await wrap(secret, convId, epoch, { id: r.user_id, version: r.keys_version, publicKey: them.publicKey }, me);
  }));
  return out;
}

async function rotate(convId, info) {
  var epoch = info.current_epoch + 1, secret = random(32);
  var made = await recipientEnvelopes(secret, convId, epoch, info.recipients);
  await api("/api/v1/conversations/" + convId + "/epochs", { epoch: epoch, envelopes: made });
  envelopes.set(slot(convId, epoch), made[me.id]);
  derived.set(slot(convId, epoch), deriveKeys(secret, convId, epoch));
  return epoch;
}

function noteEpoch(convId, epoch) {
  var c = conv(convId);
  if (c) { c.current_epoch = epoch; c.needs_rotation = false; }
}

// The server refused the epoch this app sealed with: the next sendKey asks it.
export function forgetEpoch(convId) {
  var c = conv(convId);
  if (c) c.current_epoch = 0;
}

// {epoch, keys} to seal a message with, making the epoch first if needed.
// A second app rotating at the same moment wins; then this one tries again.
export async function sendKey(convId, retry) {
  if (!me) throw new Error("Your keys are locked. Enter your password to unlock them.");
  var c = conv(convId);
  if (c && usable(convId, c.current_epoch, c.needs_rotation)) {
    return { epoch: c.current_epoch, keys: await keysFor(convId, c.current_epoch) };
  }
  var info = await get("/api/v1/conversations/" + convId + "/keys");
  info.keys.forEach(function (k) { envelopes.set(slot(convId, k.epoch), k.envelope); });
  var epoch = info.current_epoch;
  try {
    if (!usable(convId, epoch, info.needs_rotation)) epoch = await rotate(convId, info);
  } catch (err) {
    if (retry) throw err;
    return sendKey(convId, true);
  }
  noteEpoch(convId, epoch);
  return { epoch: epoch, keys: await keysFor(convId, epoch) };
}

// ———— sharing with members who lack keys ————

async function shareOne(r) {
  var secret = await secretFor(r.conversation_id, r.epoch);
  if (!secret) return null;
  var them = await identityOf(r.user_id, r.keys_version);
  var to = { id: r.user_id, version: r.keys_version, publicKey: them.publicKey };
  return { conversation_id: r.conversation_id, epoch: r.epoch, user_id: r.user_id,
           envelope: await wrap(secret, r.conversation_id, r.epoch, to, me) };
}

export async function shareAll() {
  if (!me) return 0;
  var asked = (await get("/api/v1/keys/requests")).requests;
  var made = (await Promise.all(asked.map(function (r) { return shareOne(r).catch(function () { return null; }); })))
    .filter(Boolean);
  if (made.length) await api("/api/v1/keys/share", { envelopes: made });
  return made.length;
}

// Many apps hear the same nudge: a random pause spreads their answers out.
function shareSoon() {
  clearTimeout(shareTimer);
  shareTimer = setTimeout(function () { shareAll().catch(function () {}); }, 800 + Math.random() * 2500);
}

// ———— live ————

on("ws:keys.added", function (d) {
  envelopes.set(slot(d.conversation_id, d.epoch), d.envelope);
  derived.delete(slot(d.conversation_id, d.epoch));
  emit("keys", { conversation_id: d.conversation_id, epoch: d.epoch });
});
on("ws:conversation.epoch", function (d) { noteEpoch(d.conversation_id, d.epoch); });
on("ws:conversation.rotate", function (d) { var c = conv(d.conversation_id); if (c) c.needs_rotation = true; });
on("ws:keys.needed", shareSoon);
on("ws:user.updated", function (d) { histories.delete(d.user.id); });
on("ws:reconnected", function () {
  if (!me) return;
  loadEnvelopes().then(function () { emit("keys", { all: true }); shareSoon(); }, function () {});
});
