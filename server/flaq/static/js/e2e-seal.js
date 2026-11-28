/* Messages, search hashes and files, sealed and opened
 * (docs/ENCRYPTION.md#messages, #search, #files). Keys come from the
 * keyring; this module only does the cryptography and the formats. */
import { aesKey, b64d, b64e, concat, fromUtf8, hkdf, hmacHex, hmacKey, open, random, seal, sign, utf8, verify } from "./e2e-codec.js";

var CHUNK = 65536;
var MAGIC = utf8("FLAQE1");
var MIN_PREFIX = 3, MAX_WORD = 24, MAX_TERMS = 400;

// {msg, search}: an epoch's AES and HMAC keys, from its secret.
export async function deriveKeys(secret, convId, epoch) {
  return {
    msg: await aesKey(await hkdf(secret, "flaq/msg|" + convId + "|" + epoch)),
    search: await hmacKey(await hkdf(secret, "flaq/search|" + convId + "|" + epoch))
  };
}

function msgAad(convId, epoch, senderId, kv) {
  return utf8("flaq/msg|" + convId + "|" + epoch + "|" + senderId + "|" + kv);
}

// me: {id, version, sign}.
export async function sealMessage(payload, keys, convId, epoch, me) {
  var aad = msgAad(convId, epoch, me.id, me.version);
  var sealed = await seal(keys.msg, utf8(JSON.stringify(payload)), aad);
  var sig = await sign(me.sign, concat(aad, sealed.iv, sealed.ct));
  return { v: 1, epoch: epoch, kv: me.version, iv: b64e(sealed.iv), ct: b64e(sealed.ct), sig: sig };
}

// signer: the sender's signing key for identity cipher.kv.
export async function openMessage(cipher, keys, convId, senderId, signer) {
  var aad = msgAad(convId, cipher.epoch, senderId, cipher.kv);
  var iv = b64d(cipher.iv), ct = b64d(cipher.ct);
  if (!(await verify(signer, concat(aad, iv, ct), cipher.sig))) throw new Error("bad signature");
  return JSON.parse(fromUtf8(await open(keys.msg, iv, ct, aad)));
}

// ———— search ————

// Words as the index sees them: lower case, accents removed, mention tokens
// left out; letters and digits only. Lengths count characters, not UTF-16 units.
export function words(text) {
  var plain = (text || "").replace(/<[@#!][^>]*>/g, " ").toLowerCase().normalize("NFKD").replace(/\p{Mn}/gu, "");
  return plain.match(/[\p{L}\p{N}]+/gu) || [];
}

function terms(text) {
  var found = new Set();
  for (var word of words(text)) {
    var chars = Array.from(word).slice(0, MAX_WORD);
    if (chars.length < 2) continue;
    found.add(chars.join(""));
    for (var n = MIN_PREFIX; n < chars.length; n++) found.add(chars.slice(0, n).join(""));
    if (found.size >= MAX_TERMS) break;
  }
  return Array.from(found);
}

export async function indexTokens(text, searchKey) {
  var out = await Promise.all(terms(text).map(function (t) { return hmacHex(searchKey, t, 8); }));
  return out.sort();
}

// One hash a typed word, in order, each word once.
export function queryWords(query) {
  return Array.from(new Set(words(query))).filter(function (w) { return Array.from(w).length >= 2; })
    .map(function (w) { return Array.from(w).slice(0, MAX_WORD).join(""); });
}

export function queryToken(word, searchKey) { return hmacHex(searchKey, word, 8); }

// ———— files ————

function chunkIv(prefix, i) {
  var iv = new Uint8Array(12);
  iv.set(prefix);
  new DataView(iv.buffer).setUint32(8, i);
  return iv;
}

function chunkAad(i, last) {
  var aad = new Uint8Array(5);
  new DataView(aad.buffer).setUint32(0, i);
  aad[4] = last ? 1 : 0;
  return aad;
}

// A file's bytes (ArrayBuffer) sealed with a fresh key: {blob, key}.
export async function sealFile(buffer) {
  var raw = random(32), key = await aesKey(raw), prefix = random(8);
  var data = new Uint8Array(buffer), count = Math.max(1, Math.ceil(data.length / CHUNK)), parts = [MAGIC, prefix];
  for (var i = 0; i < count; i++) {
    var sealed = await seal(key, data.subarray(i * CHUNK, (i + 1) * CHUNK), chunkAad(i, i === count - 1), chunkIv(prefix, i));
    parts.push(sealed.ct);
  }
  return { blob: new Blob(parts), key: b64e(raw) };
}

export async function openFile(buffer, keyText) {
  var data = new Uint8Array(buffer);
  if (fromUtf8(data.subarray(0, 6)) !== "FLAQE1") throw new Error("not a Flaq file");
  var key = await aesKey(b64d(keyText)), prefix = data.subarray(6, 14), body = data.subarray(14);
  var sealed = CHUNK + 16, count = Math.max(1, Math.ceil(body.length / sealed)), parts = [];
  for (var i = 0; i < count; i++) {
    parts.push(await open(key, chunkIv(prefix, i), body.subarray(i * sealed, (i + 1) * sealed), chunkAad(i, i === count - 1)));
  }
  return new Blob(parts);
}
