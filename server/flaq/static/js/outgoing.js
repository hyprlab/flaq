/* What leaves the composer: text with its mentions turned into tokens, sealed
 * for the conversation, with the facts the server needs beside it (who it
 * mentions, its search hashes) and nothing more (docs/ENCRYPTION.md#messages).
 *
 * The server can't read text, so this does what it once did: "@ana" becomes
 * <@7>, "#general" <#3>, "@here" <!here>, outside code. Slash commands that
 * change a message's text (/me, /shrug) are carried out here; the others go
 * to the server, which sees their arguments anyway.
 */
import { api, patch } from "./api.js";
import { forgetEpoch, identity, sendKey } from "./e2e-keyring.js";
import { indexTokens, sealMessage } from "./e2e-seal.js";
import { state } from "./store.js";

var CODE = /```[\s\S]*?```|`[^`\n]*`/g;
var SHRUG = "¯\\_(ツ)_/¯";
var SPECIAL = { here: "<!here>", channel: "<!channel>", everyone: "<!channel>" };

function outsideCode(text, fn) {
  var out = "", last = 0;
  text.replace(CODE, function (code, at) { out += fn(text.slice(last, at)) + code; last = at + code.length; return code; });
  return out + fn(text.slice(last));
}

function tokensFor(part) {
  var byHandle = new Map(Array.from(state.users.values(), function (u) { return [u.handle, u.id]; }));
  var channels = new Map();
  state.convs.forEach(function (c) { if (c.kind === "channel" || c.kind === "private") channels.set(c.name, c.id); });
  return part
    .replace(/(^|[^\w<@.])@([a-z0-9][a-z0-9._-]{0,39})(?![\w-])/gi, function (all, pre, raw) {
      var word = raw.toLowerCase().replace(/\.+$/, ""), rest = raw.slice(word.length);
      if (SPECIAL[word]) return pre + SPECIAL[word] + rest;
      return byHandle.has(word) ? pre + "<@" + byHandle.get(word) + ">" + rest : all;
    })
    .replace(/(^|[^\w<&#])#([a-z0-9][a-z0-9_-]{0,79})(?![\w-])/gi, function (all, pre, name) {
      var id = channels.get(name.toLowerCase());
      return id ? pre + "<#" + id + ">" : all;
    });
}

export function normalize(text) {
  return outsideCode((text || "").replace(/\r\n/g, "\n").trim(), tokensFor);
}

function mentionsOf(text) {
  var plain = text.replace(CODE, ""), ids = new Set();
  plain.replace(/<@(\d+)>/g, function (_, id) { ids.add(Number(id)); return ""; });
  var all = /<!channel>/.test(plain) ? "channel" : (/<!here>/.test(plain) ? "here" : null);
  return { mentions: Array.from(ids), mention_all: all };
}

// The body fields of a sealed message: cipher, tokens, mentions, mention_all.
export async function seal(convId, text, files, kind) {
  var me = identity(), key = await sendKey(convId);
  text = normalize(text);
  var payload = { text: text, kind: kind || "text", files: files || [] };
  var names = [text].concat((files || []).map(function (f) { return f.name || ""; })).join(" ");
  var fields = mentionsOf(text);
  fields.cipher = await sealMessage(payload, key.keys, convId, key.epoch, me);
  fields.tokens = await indexTokens(names, key.keys.search);
  return fields;
}

// Sealing raced a new epoch (someone joined, left or was deactivated): ask
// the server for the conversation's keys afresh and seal again, once.
async function withReseal(convId, fn) {
  try { return await fn(); } catch (err) {
    if (err.status !== 409) throw err;
    forgetEpoch(convId);
    return fn();
  }
}

// extra: thread_id, broadcast, local_id.
export function send(convId, text, files, kind, extra) {
  return withReseal(convId, async function () {
    var body = Object.assign(await seal(convId, text, files, kind), extra);
    body.file_ids = (files || []).map(function (f) { return f.id; });
    return api("/api/v1/conversations/" + convId + "/messages", body);
  });
}

var SEALED_FILE = ["id", "key", "name", "mime", "size", "width", "height", "thumb"];

// A file entry as it is sealed: what the server adds (url, kind) left out.
function sealedEntry(f) {
  var out = {};
  SEALED_FILE.forEach(function (k) { if (f[k] !== undefined) out[k] = f[k]; });
  return out;
}

export function edit(m, text) {
  return withReseal(m.conversation_id, async function () {
    var files = (m.files || []).map(sealedEntry);
    return patch("/api/v1/messages/" + m.id, await seal(m.conversation_id, text, files, m.kind));
  });
}

// What a "/word ..." message is: {local: {kind, text}} for /me and /shrug,
// {server: {name, args}} for the rest, {unknown: name}, or null for text.
export function command(text) {
  var m = /^\/([a-z]+)(?:\s+([\s\S]*))?$/.exec(text.replace(/\s+$/, ""));
  if (!m || text.split(/\s/)[0].slice(1).indexOf("/") !== -1) return null;
  var name = m[1], rest = (m[2] || "").trim();
  if (name === "me") return { local: { kind: "me", text: rest } };
  if (name === "shrug") return { local: { kind: "text", text: (rest + " " + SHRUG).trim() } };
  var known = state.commands.some(function (c) { return c.name === name; });
  return known ? { server: { name: name, args: rest } } : { unknown: name };
}
