/* The thread pane beside the conversation: the first message, its replies,
 * and a composer that can also send the reply to the channel. Open while the
 * URL ends in /t/<id>. */
import { api, get } from "./api.js";
import { attach } from "./autocomplete.js";
import { Composer } from "./composer.js";
import { editLast } from "./msgactions.js";
import { append, atBottom, drawAll, remove, replace, toBottom } from "./messagelist.js";
import { convLabel } from "./names.js";
import { convPath, go } from "./router.js";
import { conv, on, state } from "./store.js";
import { toastError } from "./toast.js";

var pane = document.getElementById("thread-pane");
var scroller = document.getElementById("thread-scroll");
var list = document.getElementById("thread-list");
var composer = null, rootId = null;

function draw(t) {
  var all = [t.root].concat(t.replies);
  drawAll(list, all, { inThread: true, me: state.me.id });
  var first = list.querySelector(".msg");
  if (first && t.replies.length) {
    var count = document.createElement("div");
    count.className = "thread-count";
    count.textContent = t.replies.length + (t.replies.length === 1 ? " reply" : " replies");
    first.after(count);
  }
}

function markRead(t) {
  var last = t.replies.length ? t.replies[t.replies.length - 1].id : t.root.id;
  if (!state.threadUnreads.get(t.root.id) && t.lastRead >= last) return;
  t.lastRead = last;
  state.threadUnreads.delete(t.root.id);
  api("/api/v1/messages/" + t.root.id + "/thread/read", { message_id: last }).catch(function () {});
}

function load(id) {
  return get("/api/v1/messages/" + id + "/replies").then(function (d) {
    var t = { root: d.root, replies: d.replies, loaded: true, following: d.following, lastRead: d.last_read_id };
    state.threads.set(id, t);
    return t;
  });
}

function open(convId, id) {
  rootId = id;
  pane.hidden = false;
  document.body.classList.add("has-thread");
  var c = conv(convId);
  pane.querySelector(".thread-where").textContent = convLabel(c);
  composer.target(convId, id, "Reply…");
  composer.form.querySelector(".composer-broadcast span").textContent = "Also send to " + convLabel(c);
  list.replaceChildren();
  load(id).then(function (t) {
    if (rootId !== id) return;
    draw(t);
    toBottom(scroller);
    markRead(t);
    composer.focus();
  }, function (err) { toastError(err); close(); });
}

function close() {
  rootId = null;
  pane.hidden = true;
  document.body.classList.remove("has-thread");
}

function onReply(t, m, localId) {
  var stick = atBottom(scroller) || m.user_id === state.me.id;
  if (localId) remove(list, localId);
  if (!list.querySelector('.msg[data-id="' + m.id + '"]')) {
    append(list, m, t.replies[t.replies.length - 2] || t.root, { inThread: true });
  }
  if (stick) toBottom(scroller);
  markRead(t);
}

function onMessage(d) {
  var m = d.message, t = rootId && state.threads.get(rootId);
  if (!t || (m.thread_id !== rootId && m.id !== rootId)) return;
  if (d.kind === "new") onReply(t, m, d.local_id);
  else if (m.deleted && m.id !== rootId) remove(list, m.id);
  else replace(list, m, null, { inThread: true });
}

function onRoute(route) {
  if (route.view === "conversation" && route.threadId) {
    if (route.threadId !== rootId) open(route.convId, route.threadId);
  } else if (rootId) close();
}

if (pane) {
  composer = new Composer(pane.querySelector(".composer"), {
    onPending: function (m) { append(list, m, null, { inThread: true }); toBottom(scroller); },
    onFailed: function (id) { var n = list.querySelector('[data-id="' + id + '"]'); if (n) n.classList.add("msg--failed"); },
    onEditLast: function () { editLast(state.route.convId, rootId); }
  });
  attach(composer);
  pane.querySelector("[data-close-thread]").addEventListener("click", function () {
    go(convPath(state.route.convId));
  });
  on("route", onRoute);
  on("message", onMessage);
  on("resync", function () { if (rootId) open(state.route.convId, rootId); });
}
