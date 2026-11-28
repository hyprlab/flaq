/* A search, made ready for the server (docs/ENCRYPTION.md#search): each word
 * typed becomes one group, its hash under every epoch this browser holds, and
 * only the hashes and the modifiers leave the browser. Search keys are derived
 * once, a few at a time, and kept; so are a word's hashes, so a second search,
 * or the next page, hashes only what is new.
 *
 * A person in many conversations holds many epochs: the server takes at most
 * 5000 hashes a word, so the most recently active conversations' newest epochs
 * come first, and an in: modifier hashes only for the conversations it names. */
import { heldEpochs, keysFor, started } from "./e2e-keyring.js";
import { queryToken, queryWords } from "./e2e-seal.js";
import { conversationNamed } from "./searchplaces.js";
import { excluded, hasOn, mods, modText, words } from "./searchmods.js";
import { conv } from "./store.js";

var PARALLEL = 8;        // keys derived at once
var MAX_WORDS = 10;      // the server's limit, for words and left-out words each
var MAX_GROUP = 5000;    // the server's limit of hashes for one word
var BUDGET = 24000;      // hashes in one search, every group together
var KEEP_WORDS = 300;    // words whose hashes are kept
var LINK = ["http", "www"];

var searchKeys = new Map();   // "conv:epoch" -> HMAC key
var hashed = new Map();       // word -> Map("conv:epoch" -> hash), least recently used first

function slotOf(e) { return e[0] + ":" + e[1]; }

// fn on each item, at most PARALLEL at a time.
async function eachLimited(items, fn) {
  var next = 0;
  async function worker() {
    while (next < items.length) await fn(items[next++]);
  }
  await Promise.all(Array.from({ length: Math.min(PARALLEL, items.length) }, worker));
}

function lastActive(convId) {
  var c = conv(convId);
  return (c && (c.last_message_at || c.created_at)) || "";
}

// The conversations in: names, or null for anywhere (or for a name this
// browser can't place, which the server may still know).
function onlyIn(q) {
  var named = (mods(q).in || []).map(conversationNamed);
  if (!named.length || named.some(function (c) { return !c; })) return null;
  return new Set(named.map(function (c) { return c.id; }));
}

// Up to count epochs: the most recently active conversations', newest first.
function chosen(only, count) {
  return heldEpochs().filter(function (e) { return !only || only.has(e[0]); }).sort(function (a, b) {
    return lastActive(b[0]).localeCompare(lastActive(a[0])) || b[0] - a[0] || b[1] - a[1];
  }).slice(0, count);
}

// The slots among these whose search keys this browser has, deriving the rest.
async function withKeys(epochs) {
  var missing = epochs.filter(function (e) { return !searchKeys.has(slotOf(e)); });
  await eachLimited(missing, async function (e) {
    var keys = await keysFor(e[0], e[1]).catch(function () { return null; });
    if (keys) searchKeys.set(slotOf(e), keys.search);
  });
  return epochs.map(slotOf).filter(function (s) { return searchKeys.has(s); });
}

function remembered(word) {
  var have = hashed.get(word) || new Map();
  hashed.delete(word);
  hashed.set(word, have);
  if (hashed.size > KEEP_WORDS) hashed.delete(hashed.keys().next().value);
  return have;
}

async function group(word, slots) {
  var have = remembered(word);
  await Promise.all(slots.filter(function (s) { return !have.has(s); }).map(async function (s) {
    have.set(s, await queryToken(word, searchKeys.get(s)));
  }));
  return slots.map(function (s) { return have.get(s); });
}

function groups(list, slots) {
  return Promise.all(list.map(function (w) { return group(w, slots); }));
}

// Derive the search keys ahead of a search, while the person is typing one.
export function warm() {
  started.then(function () { return withKeys(chosen(null, MAX_GROUP)); }).catch(function () {});
}

// What to send for q: {body: the request, terms: the words, to mark in results}.
export async function prepare(q, page, tz) {
  var plain = queryWords(words(q).join(" ")).slice(0, MAX_WORDS);
  var minus = queryWords(excluded(q).join(" ")).slice(0, MAX_WORDS);
  var link = hasOn(q, "link") ? LINK : [];
  var body = { q: modText(q), words: [], exclude: [], link: [], page: page, tz: tz };
  var count = plain.length + minus.length + link.length;
  if (count) {
    await started;
    var per = Math.min(Math.floor(BUDGET / count), MAX_GROUP / (link.length || 1));
    var slots = await withKeys(chosen(onlyIn(q), per));
    body.words = await groups(plain, slots);
    body.exclude = await groups(minus, slots);
    body.link = [].concat.apply([], await groups(link, slots));
  }
  return { body: body, terms: plain };
}
