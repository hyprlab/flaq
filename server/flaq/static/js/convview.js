/* The open conversation: loading its history, drawing it, keeping it live,
 * paging back on scroll, and moving the read position as it is read. */
import { api, get } from "./api.js";
import { append, atBottom, drawAll, highlight, remove, replace, toBottom } from "./messagelist.js";
import { el } from "./names.js";
import { bucket, conv, emit, on, putMessages, state } from "./store.js";
import { toastError } from "./toast.js";

var scroller = document.getElementById("messages");
var list = document.getElementById("message-list");
var jump = document.getElementById("jump-recent");
var current = null, newAfter, loadingOlder = false, readTimer = null;

function messageUrl(id, query) { return "/api/v1/conversations/" + id + "/messages?" + query; }

function fetchInto(id, query, where) {
  return get(messageUrl(id, query)).then(function (d) {
    var b = putMessages(id, d.messages, where);
    if (where !== "after") b.moreBefore = d.more_before;
    b.moreAfter = d.more_after;
    b.loaded = true;
    return b;
  });
}

function firstLoad(c, messageId) {
  var b = bucket(c.id);
  b.list = [];
  b.byId.clear();
  var unreadFrom = c.membership && c.unread > 0 ? c.membership.last_read_id : 0;
  var around = messageId || (unreadFrom && c.unread > 25 ? unreadFrom : 0);
  return fetchInto(c.id, around ? "around=" + around : "limit=50", "before");
}

function prevOf(b, m) {
  var i = b.list.findIndex(function (x) { return x.id === m.id; });
  return i > 0 ? b.list[i - 1] : null;
}

// A channel previewed before joining: its messages open only for members, so
// rather than a wall of locked ones, one plain note says so.
function previewNote(c) {
  var note = el("div", "panel-empty preview-note");
  note.append(el("div", "panel-empty-title", "Join #" + c.name + " to read its messages"),
    el("p", null, "Only members can read what's said here. Once you join, the history appears in a moment."));
  return note;
}

function draw(b) {
  var c = conv(current), preview = !!(c && !c.membership);
  var shown = preview ? b.list.filter(function (m) { return !m.locked; }) : b.list;
  drawAll(list, shown, { newAfter: newAfter, me: state.me.id });
  if (shown.length < b.list.length) list.appendChild(previewNote(c));
  list.classList.toggle("is-preview", preview);
  jump.hidden = !b.moreAfter;
}

function land(c, messageId) {
  if (messageId && highlight(list, messageId)) return;
  var line = list.querySelector(".new-divider");
  if (line) line.scrollIntoView({ block: "center" });
  else toBottom(scroller);
}

export function open(convId, messageId) {
  var c = conv(convId);
  current = convId;
  newAfter = c && c.membership && c.unread > 0 ? c.membership.last_read_id : undefined;
  list.replaceChildren();
  var b = bucket(convId);
  var ready = b.loaded && !messageId && !b.moreAfter ? Promise.resolve(b) : firstLoad(c || { id: convId }, messageId);
  return ready.then(function (loaded) {
    if (current !== convId) return;
    draw(loaded);
    land(c, messageId);
    markReadSoon();
  }, toastError);
}

export function close() { current = null; }

function olderIfNeeded() {
  var b = current && bucket(current);
  if (!b || loadingOlder || !b.moreBefore || scroller.scrollTop > 400 || !b.list.length) return;
  loadingOlder = true;
  var id = current, height = scroller.scrollHeight;
  fetchInto(id, "before=" + b.list[0].id + "&limit=50", "before").then(function (nb) {
    if (current !== id) return;
    draw(nb);
    scroller.scrollTop += scroller.scrollHeight - height;
  }, toastError).finally(function () { loadingOlder = false; });
}

// Read when the newest message is on screen and the window has focus.
function markReadSoon() {
  clearTimeout(readTimer);
  readTimer = setTimeout(markRead, 500);
}

function looking() {
  return document.visibilityState === "visible" && document.hasFocus() && atBottom(scroller);
}

function readable() {
  var c = current && conv(current), b = current && bucket(current);
  if (!c || !c.membership || !b.list.length || b.moreAfter) return null;
  return looking() ? c : null;
}

function markRead() {
  var c = readable();
  if (!c) return;
  var b = bucket(c.id), newest = b.list[b.list.length - 1].id;
  if (newest <= c.membership.last_read_id && !c.unread) return;
  c.membership.last_read_id = Math.max(c.membership.last_read_id, newest);
  c.unread = 0;
  c.mentions = 0;
  emit("convs", c);
  api("/api/v1/conversations/" + c.id + "/read", { message_id: newest }).catch(function () {});
}

function onMessage(d) {
  var m = d.message;
  if (m.conversation_id !== current || (m.thread_id && !m.broadcast)) return;
  var b = bucket(current), stick = atBottom(scroller);
  if (d.kind === "new") onNew(b, m, d.local_id);
  else if (m.deleted && !m.reply_count) remove(list, m.id);
  else replace(list, m, prevOf(b, m));
  // A redrawn message may be taller (a reaction, an edit): keep the bottom in view.
  if (stick && d.kind !== "new") toBottom(scroller);
}

function onNew(b, m, localId) {
  if (b.moreAfter) { jump.hidden = false; return; }
  var stick = atBottom(scroller) || m.user_id === state.me.id;
  if (localId) remove(list, localId);
  if (list.querySelector('.msg[data-id="' + m.id + '"]')) return;
  append(list, m, prevOf(b, m));
  if (stick) toBottom(scroller);
  markReadSoon();
}

// A message being sent, drawn at once and replaced when the server has it.
export function showPending(m) {
  if (m.conversation_id !== current) return;
  var b = bucket(current);
  append(list, m, b.list[b.list.length - 1]);
  toBottom(scroller);
}

export function failPending(localId) {
  var node = list.querySelector('.msg[data-id="' + localId + '"]');
  if (node) node.classList.add("msg--failed");
}

export function currentId() { return current; }

if (scroller) {
  scroller.addEventListener("scroll", function () { olderIfNeeded(); if (atBottom(scroller)) markReadSoon(); });
  window.addEventListener("focus", markReadSoon);
  document.addEventListener("visibilitychange", markReadSoon);
  jump.addEventListener("click", function () {
    var id = current;
    state.buckets.delete(id);
    open(id);
  });
  on("message", onMessage);
  on("resync", function () { if (current) open(current); });
  // Joined while previewing: draw it all, each message opening as its key arrives.
  on("convs", function (c) {
    if (c && c.id === current && c.membership && list.classList.contains("is-preview")) draw(bucket(current));
  });
}
