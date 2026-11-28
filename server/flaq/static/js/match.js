/* Matching typed text against names and messages, without regard to case
 * or accents ("cafe" finds "Café"): the quick switcher's ranking, the search
 * filters' pickers, and the highlighted words in search results.
 *
 *   fold(text)                 lower case, accents removed
 *   score(query, text)         0 for no match, higher for a better one
 *   marked(text, query)        a fragment with the matched part in <mark>
 *   markWords(root, terms)     wraps word beginnings matching terms in <mark>
 */
import { el } from "./names.js";

var LETTER = /[\p{L}\p{N}]/u;

function foldChar(ch) {
  return ch.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase();
}

export function fold(text) {
  return foldChar(String(text || ""));
}

// The folded text, and for each folded character the index of the original
// one it came from, so a match in one can be drawn in the other.
function folded(text) {
  var out = "", from = [], i = 0;
  Array.from(text).forEach(function (ch) {
    var f = foldChar(ch);
    for (var k = 0; k < f.length; k++) { out += f[k]; from.push(i); }
    i += ch.length;
  });
  from.push(i);
  return { text: out, from: from };
}

function wordStart(text, at) {
  return at === 0 || !LETTER.test(text[at - 1]);
}

// Where the query starts a word of the text, or -1.
function wordIndex(text, q) {
  for (var at = text.indexOf(q); at !== -1; at = text.indexOf(q, at + 1)) {
    if (wordStart(text, at)) return at;
  }
  return -1;
}

// Each letter of the query in order, as in "gnrl" for "general": scored by
// how many of them start words or follow the one before.
function subsequence(text, q) {
  var at = -1, points = 0;
  for (var i = 0; i < q.length; i++) {
    var next = text.indexOf(q[i], at + 1);
    if (next === -1) return 0;
    if (next === at + 1 || wordStart(text, next)) points++;
    at = next;
  }
  return points >= q.length / 2 ? 10 + points : 0;
}

export function score(query, text) {
  var q = fold(query).trim(), t = fold(text);
  if (!q) return 1;
  if (t === q) return 100;
  if (t.indexOf(q) === 0) return 80 - Math.min(10, t.length - q.length) / 2;
  if (wordIndex(t, q) !== -1) return 60;
  if (t.indexOf(q) !== -1) return 40;
  return subsequence(t, q);
}

function mark(text) { return el("mark", null, text); }

// The text with where the query matches (a word beginning first, then
// anywhere) drawn in <mark>; plain when it matches only letter by letter.
export function marked(text, query) {
  var frag = document.createDocumentFragment(), q = fold(query).trim();
  var f = folded(text), at = q ? wordIndex(f.text, q) : -1;
  if (q && at === -1) at = f.text.indexOf(q);
  if (at === -1) { frag.append(text); return frag; }
  var start = f.from[at], end = f.from[at + q.length];
  frag.append(text.slice(0, start), mark(text.slice(start, end)), text.slice(end));
  return frag;
}

// Ranges [start, end) of the original text where a term begins a word.
function ranges(text, terms) {
  var f = folded(text), found = [];
  terms.forEach(function (term) {
    for (var at = f.text.indexOf(term); at !== -1; at = f.text.indexOf(term, at + 1)) {
      if (wordStart(f.text, at)) found.push([f.from[at], f.from[at + term.length]]);
    }
  });
  return found.sort(function (a, b) { return a[0] - b[0]; }).filter(function (r, i, all) {
    return i === 0 || r[0] >= all[i - 1][1];
  });
}

function markNode(node, terms) {
  var text = node.nodeValue, found = ranges(text, terms);
  if (!found.length) return;
  var frag = document.createDocumentFragment(), last = 0;
  found.forEach(function (r) {
    frag.append(text.slice(last, r[0]), mark(text.slice(r[0], r[1])));
    last = r[1];
  });
  frag.append(text.slice(last));
  node.replaceWith(frag);
}

export function markWords(root, terms) {
  var wanted = (terms || []).map(fold).filter(function (t) { return t.length > 1; });
  if (!wanted.length) return;
  var walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT), nodes = [];
  while (walker.nextNode()) nodes.push(walker.currentNode);
  nodes.forEach(function (node) { markNode(node, wanted); });
}
