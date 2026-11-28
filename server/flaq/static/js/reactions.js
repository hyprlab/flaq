/* Reactions under a message (the "message:reactions" hook): a pill per
 * emoji with its count, yours marked, a tooltip naming who reacted, a click
 * to add or take back yours, and a last pill that opens the picker.
 *
 * A change is drawn at once by playing the socket event it will cause
 * through live.js, and played back the other way if the server refuses. */
import { api, del } from "./api.js";
import { codeFor, emojiNode, noteUse } from "./emojidata.js";
import { first, provide } from "./hooks.js";
import { icon } from "./icons.js";
import { el } from "./names.js";
import { emit, on, state, user } from "./store.js";
import { toastError } from "./toast.js";

var tip = null, tipFor = null;

function mine(m, value) {
  var group = (m.reactions || []).find(function (r) { return r.emoji === value; });
  return !!group && group.user_ids.indexOf(state.me.id) !== -1;
}

function play(add, m, value) {
  var type = add ? "reaction.added" : "reaction.removed";
  emit("ws:" + type, { type: type, message_id: m.id, conversation_id: m.conversation_id, emoji: value, user_id: state.me.id });
}

// noted: the picker has already counted this use.
export function react(m, value, add, noted) {
  if (add && !noted) noteUse(value);
  play(add, m, value);
  (add ? api : del)("/api/v1/messages/" + m.id + "/reactions", { emoji: value }).catch(function (err) {
    play(!add, m, value);
    toastError(err);
  });
}

// Picking an emoji you already reacted with takes it back, as in Slack.
export function toggle(m, value, noted) {
  react(m, value, !mine(m, value), noted);
}

// "You, Ada and 3 others reacted with :tada:"
export function whoReacted(r) {
  var ids = r.user_ids.slice().sort(function (a, b) { return (b === state.me.id) - (a === state.me.id); });
  var names = ids.map(function (id) { return id === state.me.id ? "You" : user(id).display_name; });
  var shown = names.length > 3 ? names.slice(0, 2).concat([(names.length - 2) + " others"]) : names;
  var list = shown.length > 1 ? shown.slice(0, -1).join(", ") + " and " + shown[shown.length - 1] : shown[0];
  return list + " reacted with " + codeFor(r.emoji);
}

function showTip(pill, r) {
  hideTip();
  tipFor = pill;
  tip = el("div", "reaction-tip");
  tip.setAttribute("role", "tooltip");
  var glyph = emojiNode(r.emoji);
  glyph.classList.add("reaction-tip-emoji");
  tip.appendChild(glyph);
  tip.appendChild(el("span", null, whoReacted(r)));
  document.body.appendChild(tip);
  var box = pill.getBoundingClientRect(), w = tip.offsetWidth, h = tip.offsetHeight;
  var left = Math.min(Math.max(8, box.left + box.width / 2 - w / 2), innerWidth - w - 8);
  var top = box.top - h - 8 < 8 ? box.bottom + 8 : box.top - h - 8;
  tip.style.left = left + "px";
  tip.style.top = top + "px";
}

function hideTip() {
  if (tip) tip.remove();
  tip = null;
}

function pill(m, r) {
  var on = r.user_ids.indexOf(state.me.id) !== -1;
  var b = el("button", "reaction" + (on ? " is-mine" : ""));
  b.type = "button";
  b.setAttribute("aria-pressed", on ? "true" : "false");
  b.setAttribute("aria-label", whoReacted(r));
  b.setAttribute("data-emoji", r.emoji);
  b.appendChild(emojiNode(r.emoji));
  b.appendChild(el("span", "reaction-count", String(r.count)));
  b.addEventListener("click", function () { hideTip(); react(m, r.emoji, !on); });
  b.addEventListener("pointerenter", function (e) { if (e.pointerType === "mouse") showTip(b, r); });
  b.addEventListener("pointerleave", hideTip);
  return b;
}

export function openPickerFor(m, anchor) {
  first("picker:open", anchor, function (value) { toggle(m, value, true); });
}

function addPill(m) {
  var b = el("button", "reaction reaction--add");
  b.type = "button";
  b.setAttribute("aria-label", "Add reaction");
  b.title = "Add reaction";
  b.appendChild(icon("emoji-add"));
  b.addEventListener("click", function () { openPickerFor(m, b); });
  return b;
}

provide("message:reactions", function (m) {
  if (!m.reactions || !m.reactions.length) return null;
  var box = el("div", "reactions");
  m.reactions.forEach(function (r) { box.appendChild(pill(m, r)); });
  box.appendChild(addPill(m));
  return box;
});

document.addEventListener("scroll", hideTip, true);
// A pill redrawn under the pointer (someone else reacted) takes its tip with it.
on("message", function () {
  setTimeout(function () { if (tipFor && !tipFor.isConnected) hideTip(); }, 0);
});
