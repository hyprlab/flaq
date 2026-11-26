/* Everything the client knows, and news of its changing.
 *
 * Loaded from the bootstrap the page embeds, kept current by live.js from
 * the socket, and read by every view. Views subscribe with on(name, fn);
 * whatever changes the state calls emit(name, detail) afterwards.
 */
export var state = {
  me: null,
  users: new Map(),
  convs: new Map(),
  presence: new Set(),
  saved: new Set(),
  threadUnreads: new Map(),
  customEmoji: [],
  commands: [],
  limits: {},
  pushKey: null,
  buckets: new Map(),   // conversation id -> its loaded messages (bucket())
  threads: new Map(),   // thread root id -> {root, replies, loaded}
  route: { view: "home", convId: null, threadId: null, messageId: null }
};

var listeners = {};

export function on(name, fn) {
  (listeners[name] = listeners[name] || []).push(fn);
}

export function emit(name, detail) {
  (listeners[name] || []).forEach(function (fn) { fn(detail); });
}

export function load(boot) {
  state.me = boot.me;
  boot.users.forEach(function (u) { state.users.set(u.id, u); });
  state.users.set(boot.me.id, Object.assign({}, state.users.get(boot.me.id), boot.me));
  boot.conversations.forEach(function (c) { state.convs.set(c.id, c); });
  state.presence = new Set(boot.presence.active);
  state.saved = new Set(boot.saved_ids);
  Object.keys(boot.thread_unreads || {}).forEach(function (k) {
    state.threadUnreads.set(Number(k), boot.thread_unreads[k]);
  });
  state.customEmoji = boot.custom_emoji || [];
  state.commands = boot.commands || [];
  state.limits = boot.limits || {};
  state.pushKey = boot.push_key || null;
}

export function user(id) {
  return state.users.get(id) || { id: id, display_name: "Unknown", handle: "unknown", status: {}, name: "" };
}

export function conv(id) { return state.convs.get(Number(id)) || null; }

export function upsertUser(u) {
  state.users.set(u.id, Object.assign({}, state.users.get(u.id), u));
  if (state.me && u.id === state.me.id) state.me = Object.assign(state.me, u);
  emit("users", u);
}

export function upsertConv(c) {
  var prev = state.convs.get(c.id);
  state.convs.set(c.id, Object.assign({}, prev, c));
  emit("convs", c);
}

export function removeConv(id) {
  state.convs.delete(id);
  state.buckets.delete(id);
  emit("convs", { id: id, removed: true });
}

// A conversation's messages as loaded: oldest first, top-level only (and
// replies also sent to the channel), with whether there is more either side.
export function bucket(convId) {
  var b = state.buckets.get(convId);
  if (!b) {
    b = { list: [], byId: new Map(), moreBefore: true, moreAfter: false, loaded: false };
    state.buckets.set(convId, b);
  }
  return b;
}

export function putMessages(convId, messages, where) {
  var b = bucket(convId);
  messages.forEach(function (m) { b.byId.set(m.id, m); });
  var fresh = messages.filter(function (m) { return !b.list.some(function (x) { return x.id === m.id; }); });
  b.list = where === "before" ? fresh.concat(b.list) : b.list.concat(fresh);
  b.list.sort(function (a, c) { return a.id - c.id; });
  return b;
}

export function findMessage(id) {
  for (var b of state.buckets.values()) {
    if (b.byId.has(id)) return b.byId.get(id);
  }
  for (var t of state.threads.values()) {
    if (t.root && t.root.id === id) return t.root;
    var r = t.replies.find(function (x) { return x.id === id; });
    if (r) return r;
  }
  return null;
}

// Replace a message wherever it is loaded (channel view and thread).
export function replaceMessage(m) {
  var b = state.buckets.get(m.conversation_id);
  if (b && b.byId.has(m.id)) {
    b.byId.set(m.id, m);
    b.list = b.list.map(function (x) { return x.id === m.id ? m : x; });
  }
  var t = state.threads.get(m.thread_id || m.id);
  if (t) {
    if (t.root && t.root.id === m.id) t.root = m;
    t.replies = t.replies.map(function (x) { return x.id === m.id ? m : x; });
  }
}

export function isMember(c) { return !!(c && c.membership); }

export function totalUnread() {
  var n = 0;
  state.convs.forEach(function (c) {
    if (c.membership && !c.membership.muted) n += c.mentions;
  });
  return n;
}
