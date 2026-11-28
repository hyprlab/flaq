/* Opening messages as they arrive, in one place: every API answer and every
 * socket event passes through openAll() before any view sees it (api.js and
 * socket.js call it), so the rest of the client reads m.text and m.files as
 * if nothing were encrypted.
 *
 * A message whose key this browser doesn't hold yet is marked m.locked; when
 * the key arrives (the keyring's "keys" event) it is opened where it lies
 * and redrawn. One whose signature doesn't check out is marked m.broken and
 * never shown.
 */
import { identity, keysFor, signer, started } from "./e2e-keyring.js";
import { openMessage } from "./e2e-seal.js";
import { provide } from "./hooks.js";
import { emit, findMessage, on, replaceMessage, state } from "./store.js";

// Files as the message describes them (name, type, key, preview), joined to
// what the server knows (url, size) by id.
function joinFiles(sealedFiles, serverFiles) {
  var byId = new Map((serverFiles || []).map(function (f) { return [f.id, f]; }));
  return (sealedFiles || []).filter(function (f) { return byId.has(f.id); }).map(function (f) {
    return Object.assign({}, byId.get(f.id), f, { size: f.size, kind: byId.get(f.id).kind });
  });
}

function lock(m, why) {
  m.text = "";
  m.files = [];
  m.locked = why !== "broken";
  m.waiting = why === "unlock";
  m.broken = why === "broken";
}

async function openOne(m) {
  if (!m.cipher || m.kind === "system") return;
  var serverFiles = m.serverFiles || m.files;
  m.serverFiles = serverFiles;
  await started;
  var keys = identity() && await keysFor(m.conversation_id, m.cipher.epoch);
  if (!keys) { lock(m, identity() ? "locked" : "unlock"); return; }
  try {
    var payload = await openMessage(m.cipher, keys, m.conversation_id, m.user_id, await signer(m.user_id, m.cipher.kv));
    m.text = String(payload.text || "");
    m.kind = payload.kind === "me" ? "me" : "text";
    m.files = joinFiles(payload.files, serverFiles);
    m.locked = m.broken = m.waiting = false;
  } catch (_) {
    lock(m, "broken");
  }
}

function collect(value, found) {
  if (!value || typeof value !== "object") return found;
  if (Array.isArray(value)) { value.forEach(function (v) { collect(v, found); }); return found; }
  if (value.cipher && value.conversation_id) found.push(value);
  Object.keys(value).forEach(function (k) { if (k !== "cipher") collect(value[k], found); });
  return found;
}

// Open every message anywhere in data, in place.
export function openAll(data) {
  var found = collect(data, []);
  return found.length ? Promise.all(found.map(openOne)).then(function () { return data; }) : Promise.resolve(data);
}

// The opened form of a payload a person just sealed, without a round trip:
// the composer's copy of what it sent.
export function asOpened(m, payload) {
  m.text = payload.text;
  m.kind = payload.kind === "me" ? "me" : "text";
  return m;
}

function lockedMessages(match) {
  var out = [];
  state.buckets.forEach(function (b) { b.list.forEach(function (m) { if (m.locked && match(m)) out.push(m); }); });
  state.threads.forEach(function (t) {
    [t.root].concat(t.replies).forEach(function (m) { if (m && m.locked && match(m)) out.push(m); });
  });
  return out;
}

// Keys arrived: open what was waiting for them, and redraw it.
on("keys", function (d) {
  var match = d.all ? function () { return true; } : function (m) {
    return m.conversation_id === d.conversation_id && m.cipher.epoch === d.epoch;
  };
  lockedMessages(match).forEach(function (m) {
    openOne(m).then(function () {
      if (m.locked) return;
      replaceMessage(m);
      emit("message", { message: findMessage(m.id) || m, kind: "updated" });
    });
  });
});

provide("e2e:open", openAll);
