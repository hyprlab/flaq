/* Keeping the store current from the socket. Each handler changes the state
 * and then emits a plain event the views redraw on:
 *   "message" {message, local_id, kind: "new"|"updated"}   "convs"   "users"
 *   "presence" {user_id}   "typing" {...}   "saved"   "threads"
 */
import { get } from "./api.js";
import { run } from "./hooks.js";
import { mentionsMe } from "./message.js";
import {
  bucket, conv, emit, findMessage, on, putMessages, removeConv, replaceMessage, state, upsertConv, upsertUser
} from "./store.js";

function inChannelView(m) { return !m.thread_id || m.broadcast; }

function countUnread(m, c) {
  if (!c.membership || m.user_id === state.me.id || m.kind === "system") return;
  if (!inChannelView(m) || m.id <= c.membership.last_read_id) return;
  c.unread += 1;
  var named = mentionsMe(m);
  if (c.kind === "dm" || c.kind === "group" || named) c.mentions += 1;
}

function addToThread(m) {
  var t = state.threads.get(m.thread_id);
  if (t && t.loaded && !t.replies.some(function (x) { return x.id === m.id; })) t.replies.push(m);
  if (m.user_id !== state.me.id && t && t.following !== false) countThreadUnread(t, m);
}

function countThreadUnread(t, m) {
  var named = (m.mentions || []).indexOf(state.me.id) !== -1;
  if (t.following || named) state.threadUnreads.set(m.thread_id, (state.threadUnreads.get(m.thread_id) || 0) + 1);
  emit("threads", {});
}

function intoChannel(m, c) {
  var b = bucket(m.conversation_id);
  if (b.loaded && !b.moreAfter) putMessages(m.conversation_id, [m], "after");
  c.last_message_id = m.id;
  c.last_message_at = m.created_at;
  if (c.membership) c.membership.hidden = false;
}

function onNew(data) {
  var m = data.message, c = conv(m.conversation_id);
  if (!c) { refreshConv(m.conversation_id); return; }
  if (m.thread_id) addToThread(m);
  if (inChannelView(m)) intoChannel(m, c);
  countUnread(m, c);
  if (m.user_id === state.me.id && inChannelView(m) && c.membership) c.membership.last_read_id = m.id;
  emit("message", { message: m, local_id: data.local_id, kind: "new" });
  emit("convs", c);
  run("message:new", m, c);
}

function onUpdated(data) {
  replaceMessage(data.message);
  emit("message", { message: data.message, kind: "updated" });
}

function onReaction(data) {
  var m = findMessage(data.message_id);
  if (!m) return;
  var adding = data.type === "reaction.added";
  var group = m.reactions.find(function (r) { return r.emoji === data.emoji; });
  if (adding && !group) m.reactions.push(group = { emoji: data.emoji, user_ids: [], count: 0 });
  if (!group) return;
  group.user_ids = group.user_ids.filter(function (id) { return id !== data.user_id; });
  if (adding) group.user_ids.push(data.user_id);
  group.count = group.user_ids.length;
  m.reactions = m.reactions.filter(function (r) { return r.count > 0; });
  emit("message", { message: m, kind: "updated" });
}

export function refreshConv(id) {
  return get("/api/v1/conversations/" + id).then(function (d) { upsertConv(d.conversation); }, function () {});
}

function onRead(data) {
  var c = conv(data.conversation_id);
  if (!c || !c.membership) return;
  c.membership.last_read_id = data.last_read_id;
  refreshConv(c.id);
}

on("ws:message.new", onNew);
on("ws:message.updated", onUpdated);
on("ws:reaction.added", onReaction);
on("ws:reaction.removed", onReaction);
on("ws:conversation.added", function (d) { upsertConv(d.conversation); });
on("ws:conversation.updated", function (d) { upsertConv(d.conversation); });
on("ws:conversation.removed", function (d) { removeConv(d.conversation_id); });
on("ws:conversation.read", onRead);
on("ws:user.updated", function (d) { upsertUser(d.user); });
// The account was deactivated: the reload lands on the sign-in page.
on("ws:session.ended", function () { location.reload(); });
on("ws:typing", function (d) { emit("typing", d); });
on("ws:presence", function (d) {
  if (d.presence === "active") state.presence.add(d.user_id);
  else state.presence.delete(d.user_id);
  emit("presence", d);
});
on("ws:hello", function (d) {
  state.presence = new Set(d.presence.active);
  emit("presence", {});
});
on("ws:saved", function (d) {
  if (d.saved) state.saved.add(d.message_id);
  else state.saved.delete(d.message_id);
  emit("saved", d);
});
on("ws:thread.read", function (d) {
  state.threadUnreads.delete(d.thread_id);
  emit("threads", {});
});

// After an outage: every conversation's counts afresh, and every loaded
// list is dropped, so views reload what they show.
on("ws:reconnected", function () {
  get("/api/v1/conversations").then(function (d) {
    d.conversations.forEach(upsertConv);
    state.buckets.clear();
    state.threads.clear();
    emit("resync", {});
  }, function () {});
});
