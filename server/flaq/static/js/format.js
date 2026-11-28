/* Message text to HTML, Slack's way: *bold*, _italic_, ~strike~, `code`,
 * ```blocks```, > quotes, links, and the <@7> <#3> <!here> tokens drawn as
 * mentions with today's names.
 *
 * Everything is escaped first; the only markup in the result is what this
 * module writes, so the result is safe to set as innerHTML. Code and links
 * are lifted out into placeholders before any other rule runs, so nothing
 * inside them is formatted. Providers of "format:text" (emoji) run last.
 */
import { run } from "./hooks.js";
import { convPath } from "./router.js";
import { conv, state, user } from "./store.js";

var HOLE = "\u0000";

export function escape(s) {
  return String(s).replace(/[&<>"']/g, function (c) {
    return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c];
  });
}

function hold(holes, html) {
  holes.push(html);
  return HOLE + (holes.length - 1) + HOLE;
}

function liftCode(text, holes) {
  text = text.replace(/```\n?([\s\S]*?)```\n?/g, function (_, code) {
    return hold(holes, '<pre class="md-pre"><code>' + escape(code.replace(/\n$/, "")) + "</code></pre>");
  });
  return text.replace(/`([^`\n]+)`/g, function (_, code) {
    return hold(holes, '<code class="md-code">' + escape(code) + "</code>");
  });
}

var URL_RE = /\bhttps?:\/\/[^\s<]+[^\s<.,:;"')\]!?*_~]/g;

function liftLinks(html, holes) {
  return html.replace(URL_RE, function (url) {
    return hold(holes, '<a href="' + url + '" target="_blank" rel="noopener noreferrer">' + url + "</a>");
  });
}

function mentionHtml(id) {
  var u = user(id), me = state.me && state.me.id === id;
  return '<button type="button" class="mention' + (me ? " mention--me" : "") + '" data-user="' + id + '">@' +
    escape(u.display_name) + "</button>";
}

function channelHtml(id) {
  var c = conv(id);
  if (!c) return '<span class="mention mention--channel">#private-channel</span>';
  return '<a class="mention mention--channel" data-nav href="' + convPath(id) + '">#' + escape(c.name) + "</a>";
}

function tokens(html) {
  return html
    .replace(/&lt;@(\d+)&gt;/g, function (_, id) { return mentionHtml(Number(id)); })
    .replace(/&lt;#(\d+)&gt;/g, function (_, id) { return channelHtml(Number(id)); })
    .replace(/&lt;!(here|channel|everyone)&gt;/g, '<span class="mention mention--all">@$1</span>');
}

function inline(html) {
  var edge = "(^|[\\s(>\\u0000])", end = "(?=$|[\\s).,!?:;<\\u0000])";
  return html
    .replace(new RegExp(edge + "\\*(?!\\s)([^*\\n]+?)\\*" + end, "g"), "$1<strong>$2</strong>")
    .replace(new RegExp(edge + "_(?!\\s)([^_\\n]+?)_" + end, "g"), "$1<em>$2</em>")
    .replace(new RegExp(edge + "~(?!\\s)([^~\\n]+?)~" + end, "g"), "$1<del>$2</del>");
}

function blocks(html) {
  var out = [], quote = [];
  function flush() {
    if (quote.length) out.push("<blockquote>" + quote.join("<br>") + "</blockquote>");
    quote = [];
  }
  html.split("\n").forEach(function (line) {
    var m = /^&gt;\s?(.*)$/.exec(line);
    if (m) { quote.push(m[1]); return; }
    flush();
    out.push(line);
  });
  flush();
  return out.join("\n").replace(/\n?(<\/?blockquote>)\n?/g, "$1").replace(/\n/g, "<br>");
}

function restore(html, holes) {
  return html.replace(/\u0000(\d+)\u0000/g, function (_, i) { return holes[Number(i)]; });
}

export function render(text) {
  var holes = [];
  var html = escape(liftCode((text || "").replace(/\u0000/g, ""), holes));
  html = liftLinks(html, holes);
  var box = { html: blocks(inline(tokens(html))) };
  run("format:text", box);
  return restore(box.html, holes);
}

// One line of plain text: previews, notifications, titles.
export function plain(text, limit) {
  var s = (text || "")
    .replace(/<@(\d+)>/g, function (_, id) { return "@" + user(Number(id)).display_name; })
    .replace(/<#(\d+)>/g, function (_, id) { var c = conv(Number(id)); return "#" + (c ? c.name : "channel"); })
    .replace(/<!(here|channel|everyone)>/g, "@$1")
    .replace(/```|`/g, "")
    .replace(/\s+/g, " ")
    .trim();
  limit = limit || 140;
  return s.length > limit ? s.slice(0, limit - 1) + "…" : s;
}

// Message text as the composer edits it: tokens back to @handle and #name.
export function toEditable(text) {
  return (text || "")
    .replace(/<@(\d+)>/g, function (_, id) { return "@" + user(Number(id)).handle; })
    .replace(/<#(\d+)>/g, function (_, id) { var c = conv(Number(id)); return c ? "#" + c.name : ""; })
    .replace(/<!(here|channel|everyone)>/g, "@$1");
}
