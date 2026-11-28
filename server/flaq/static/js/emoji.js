/* Emoji in text: :shortcodes: drawn as emoji (format:text), a message of
 * nothing but a few emoji drawn large, :emoji completion in the composer,
 * the composer's emoji button, and keeping custom emoji current. */
import { get } from "./api.js";
import { register } from "./autocomplete.js";
import { emojiHtml, emojiNode, lookup, ready, search, setCustom, textFor } from "./emojidata.js";
import { first, provide } from "./hooks.js";
import { icon } from "./icons.js";
import { el } from "./names.js";
import { emit, on, state } from "./store.js";

var CODE_RE = /:([a-z0-9_+-]+):/g;
var CUSTOM_RE = /<img class="emoji-custom"[^>]*>/g;
// An emoji drawn as one: a flag, a keycap, or a picture character shown as
// an emoji (by default or by U+FE0F), with its skin tone and ZWJ parts.
var EMOJI_RE = /\p{RI}\p{RI}|[#*0-9]\uFE0F?\u20E3|(?:\p{Emoji_Presentation}|\p{Extended_Pictographic}\uFE0F)\p{EMod}?(?:\u200D\p{Extended_Pictographic}\uFE0F?\p{EMod}?)*/gu;
var JUMBO_MAX = 6;

// Only emoji (and space) and at most JUMBO_MAX of them. Code and links are
// placeholders by now, so a message with any is never jumbo.
function onlyEmoji(html) {
  var count = (html.match(CUSTOM_RE) || []).length + (html.match(EMOJI_RE) || []).length;
  if (!count || count > JUMBO_MAX) return false;
  return !html.replace(CUSTOM_RE, "").replace(EMOJI_RE, "").replace(/<br>|\s/g, "");
}

provide("format:text", function (box) {
  box.html = box.html.replace(CODE_RE, function (whole, code) {
    var e = lookup(code);
    return e ? emojiHtml(e.char) : whole;
  });
  var jumbo = onlyEmoji(box.html);
  // In a span of their own, so they take the color emoji font.
  box.html = box.html.replace(EMOJI_RE, '<span class="emoji">$&</span>');
  if (jumbo) box.html = '<span class="emoji-jumbo">' + box.html + "</span>";
});

register(":", function (q) {
  return search(q, 8).map(function (e) {
    return { label: ":" + e.codes[0] + ":", insert: textFor(e.char), icon: emojiNode(e.char) };
  });
});

provide("composer:tools", function (composer) {
  var tools = composer.form.querySelector(".composer-tools");
  if (!tools) return;
  var b = el("button", "iconbtn iconbtn--sm composer-emoji");
  b.type = "button";
  b.setAttribute("aria-label", "Emoji");
  b.title = "Emoji";
  b.appendChild(icon("emoji"));
  b.addEventListener("click", function () {
    first("picker:open", b, function (value) { composer.insert(textFor(value)); });
  });
  tools.appendChild(b);
});

// Redraw what is on screen and could look different now: messages that
// name a shortcode, or carry a custom emoji reaction.
function redraw(withReactions) {
  function check(m) {
    var named = m && /:[a-z0-9_+-]+:/.test(m.text || "");
    var custom = withReactions && m && (m.reactions || []).some(function (r) { return r.emoji.charAt(0) === ":"; });
    if (named || custom) emit("message", { message: m, kind: "updated" });
  }
  state.buckets.forEach(function (b) { b.list.forEach(check); });
  state.threads.forEach(function (t) { check(t.root); t.replies.forEach(check); });
  emit("users", state.me);
}

ready.then(function () { redraw(false); });

on("ws:emoji.changed", function () {
  get("/api/v1/emoji").then(function (d) {
    setCustom(d.emoji);
    emit("emoji", {});
    redraw(true);
  }, function () {});
});
