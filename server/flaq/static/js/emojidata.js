/* The emoji everyone can use: the standard set from static/emoji/emoji.json
 * (built by tools/emoji-data.py) and this instance's custom emoji, with
 * lookup by shortcode, search, and what this person reacts and writes with
 * most (kept in localStorage, per device).
 *
 * An emoji "value" is what a reaction stores and a picker hands back: the
 * character itself, or ":name:" for a custom emoji.
 */
import { escape } from "./format.js";
import { el } from "./names.js";
import { state } from "./store.js";

var USED = "flaq-emoji-used";
var QUICK = ["👍", "✅", "👀", "😂", "🎉", "❤️", "🙏", "🔥"];
var groups = [], byCode = new Map(), byChar = new Map(), custom = new Map();

function index(data) {
  groups = data.groups.map(function (g) {
    var items = g[2].map(function (row) {
      var e = { char: row[0], name: row[1], codes: row[2], keywords: row[3], group: g[0] };
      byChar.set(e.char, e);
      e.codes.forEach(function (code) { if (!byCode.has(code)) byCode.set(code, e); });
      return e;
    });
    return { id: g[0], label: g[1], items: items };
  });
}

// Settles once the standard set is in (or failed to load): either way the
// app works, with shortcodes left as typed.
export var ready = fetch(new URL("../emoji/emoji.json", import.meta.url))
  .then(function (resp) { return resp.json(); })
  .then(index)
  .catch(function () {});

export function setCustom(list) {
  state.customEmoji = list || [];
  custom = new Map(state.customEmoji.map(function (c) {
    return [c.name, { char: ":" + c.name + ":", name: c.name, codes: [c.name], keywords: "", url: c.url, custom: true }];
  }));
}
setCustom(state.customEmoji);

export function standardGroups() { return groups; }
export function customEntries() { return Array.from(custom.values()); }

// The emoji a shortcode names: standard first, then custom.
export function lookup(code) {
  return byCode.get(code) || custom.get(code) || null;
}

// The entry for a value: a character (with or without its U+FE0F) or ":name:".
export function entryFor(value) {
  var m = /^:([a-z0-9_+-]+):$/.exec(value);
  if (m) return lookup(m[1]);
  return byChar.get(value) || byChar.get(value + "\uFE0F") || byChar.get(value.replace(/\uFE0F/g, "")) || null;
}

// ":tada:" for 🎉, the way a person would type it.
export function codeFor(value) {
  var e = entryFor(value);
  return e ? ":" + e.codes[0] + ":" : value;
}

// What to put in a text box for a value: the character, or ":name: ".
export function textFor(value) {
  return value.charAt(0) === ":" ? value + " " : value;
}

export function emojiHtml(value) {
  var e = entryFor(value);
  if (e && e.custom) {
    var code = escape(":" + e.name + ":");
    return '<img class="emoji-custom" src="' + escape(e.url) + '" alt="' + code + '" title="' + code + '">';
  }
  return escape(e ? e.char : value);
}

export function emojiNode(value) {
  var span = el("span", "emoji");
  span.innerHTML = emojiHtml(value);
  return span;
}

function matchCodes(e, q) {
  var best = -1;
  e.codes.forEach(function (code, i) {
    if (code === q) best = Math.max(best, 100 - i);
    else if (code.indexOf(q) === 0) best = Math.max(best, 80 - i);
    else if (code.indexOf("_" + q) !== -1 || code.indexOf("-" + q) !== -1) best = Math.max(best, 60);
  });
  return best;
}

// How well an entry answers a query: shortcodes first, then name, then keywords.
function score(e, q) {
  var best = matchCodes(e, q.replace(/\s+/g, "_"));
  if (best >= 0) return best;
  if ((" " + e.name.toLowerCase()).indexOf(" " + q) !== -1) return 50;
  if ((" " + e.keywords).indexOf(" " + q) !== -1) return 40;
  return e.codes[0].indexOf(q) !== -1 ? 20 : -1;
}

export function search(query, limit) {
  var q = query.trim().toLowerCase(), uses = usage();
  if (!q) return [];
  var found = [];
  customEntries().concat(...groups.map(function (g) { return g.items; })).forEach(function (e) {
    var s = score(e, q);
    if (s >= 0) found.push({ e: e, s: s + Math.min((uses[e.char] || [0])[0], 15) });
  });
  found.sort(function (a, b) { return b.s - a.s; });
  return found.slice(0, limit || 200).map(function (f) { return f.e; });
}

function usage() {
  try { return JSON.parse(localStorage.getItem(USED) || "{}"); } catch (_) { return {}; }
}

// Count a use, keeping the 60 most used.
export function noteUse(value) {
  var all = usage(), prev = all[value] || [0, 0];
  all[value] = [prev[0] + 1, Date.now()];
  var keep = Object.keys(all).sort(function (a, b) { return all[b][0] - all[a][0]; }).slice(0, 60);
  var trimmed = {};
  keep.forEach(function (k) { trimmed[k] = all[k]; });
  try { localStorage.setItem(USED, JSON.stringify(trimmed)); } catch (_) {}
}

// The values used most, most recent breaking ties, that still exist.
export function frequent(limit) {
  var all = usage();
  return Object.keys(all).filter(function (v) { return entryFor(v); }).sort(function (a, b) {
    return all[b][0] - all[a][0] || all[b][1] - all[a][1];
  }).slice(0, limit);
}

// The reactions offered at a glance: most used first, then the defaults.
export function quickReactions(count) {
  var list = frequent(count);
  QUICK.forEach(function (v) { if (list.indexOf(v) === -1) list.push(v); });
  return list.slice(0, count);
}
