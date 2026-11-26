/* A search query taken apart: its modifiers (from:@ana in:#general has:link
 * before:2026-11-01), read and rewritten the way the server reads them
 * (tack/searchquery.py), so the filter chips and the text box agree; its
 * words, which only the browser ever sees (searchhash.js hashes them); and
 * the words it leaves out (-word). */
export var NAMES = ["from", "in", "has", "before", "after", "on"];

function parts(q) {
  return (q || "").trim().split(/\s+/).filter(Boolean);
}

function modOf(part) {
  var i = part.indexOf(":");
  if (i < 1) return null;
  var name = part.slice(0, i).toLowerCase(), value = part.slice(i + 1);
  return NAMES.indexOf(name) !== -1 && value.replace(/[@#<>,]/g, "") ? { name: name, value: value } : null;
}

// {from: ["@ana"], has: ["link", "file"], ...}
export function mods(q) {
  var out = {};
  parts(q).forEach(function (part) {
    var m = modOf(part);
    if (m) (out[m.name] = out[m.name] || []).push(m.value);
  });
  return out;
}

// The words of the query, without its modifiers or the words it leaves out.
export function words(q) {
  return parts(q).filter(function (p) { return !modOf(p) && p[0] !== "-"; });
}

// The words after a minus sign, without it.
export function excluded(q) {
  return parts(q).filter(function (p) { return !modOf(p) && p[0] === "-"; }).map(function (p) { return p.slice(1); });
}

// Only the modifiers, as text: what the server is sent of the query.
export function modText(q) {
  return parts(q).filter(modOf).join(" ");
}

// The query with every modifier of this name replaced by these values.
export function withMod(q, name, values) {
  var kept = parts(q).filter(function (p) { var m = modOf(p); return !m || m.name !== name; });
  return kept.concat((values || []).map(function (v) { return name + ":" + v; })).join(" ");
}

export function hasOn(q, value) {
  return (mods(q).has || []).some(function (v) { return v.toLowerCase().replace(/s$/, "") === value; });
}

export function toggleHas(q, value) {
  var rest = (mods(q).has || []).filter(function (v) { return v.toLowerCase().replace(/s$/, "") !== value; });
  return withMod(q, "has", hasOn(q, value) ? rest : rest.concat([value]));
}

// Whether the query asks for anything: a word of two letters or more, or a
// modifier.
export function asksForSomething(q) {
  var w = words(q).join(" ").match(/[\p{L}\p{N}_]+/gu) || [];
  return w.some(function (x) { return x.length > 1; }) || (!w.length && Object.keys(mods(q)).length > 0);
}
