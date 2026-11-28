/* One message, drawn. Used by the conversation, the thread pane and every
 * list of messages (saved, search, activity). What the core doesn't draw
 * itself (files, reactions) comes from the "message:*" hooks.
 *
 * opts: continued (same author, moments later: no avatar or name),
 *       inThread (in the thread pane: no thread summary), context (a label
 *       above, for lists drawn out of their conversation).
 */
import { escape, render } from "./format.js";
import { first, run } from "./hooks.js";
import { avatar, el, statusEmoji } from "./names.js";
import { state, user } from "./store.js";
import { ago, clock, full } from "./timefmt.js";

// Whether a message calls on you: by the mentions its sender's app declared
// (known even while its text waits for a key), or by its text.
export function mentionsMe(m) {
  if ((m.mentions || []).indexOf(state.me.id) !== -1 || m.mention_all) return true;
  return (m.text || "").indexOf("<@" + state.me.id + ">") !== -1;
}

function time(m, cls) {
  var t = el("time", cls, clock(m.created_at));
  t.dateTime = m.created_at;
  t.title = full(m.created_at);
  return t;
}

function head(m) {
  var u = user(m.user_id), h = el("div", "msg-head");
  var name = el("button", "msg-author", u.display_name);
  name.type = "button";
  name.setAttribute("data-user", m.user_id);
  h.appendChild(name);
  var status = statusEmoji(u);
  if (status) {
    var s = el("span", "msg-status");
    s.innerHTML = render(status);
    s.title = u.status.text || "";
    h.appendChild(s);
  }
  h.appendChild(time(m, "msg-time"));
  return h;
}

// What stands in for text the app can't show: deleted, still waiting for its
// key (it opens by itself when another member's app shares it), or not verified.
var STAND_INS = [
  ["deleted", "is-deleted", "This message was deleted."],
  ["waiting", "is-locked", "Enter your password to read this message."],
  ["locked", "is-locked", "This message will appear when another member's app is online to share its key."],
  ["broken", "is-deleted", "This message couldn't be verified, so it isn't shown."]
];

function standIn(m) {
  return STAND_INS.find(function (s) { return m[s[0]]; });
}

function body(m) {
  var b = el("div", "msg-body"), stand = standIn(m);
  if (stand) {
    b.classList.add(stand[1]);
    b.textContent = stand[2];
    return b;
  }
  var text = m.kind === "me" ? "_" + m.text + "_" : m.text;
  b.innerHTML = render(text);
  if (m.edited_at) {
    var edited = el("span", "msg-edited", "(edited)");
    edited.title = full(m.edited_at);
    b.appendChild(edited);
  }
  return b;
}

function threadSummary(m) {
  var a = el("button", "msg-thread");
  a.type = "button";
  a.setAttribute("data-open-thread", m.id);
  var faces = el("span", "msg-thread-faces");
  (m.reply_user_ids || []).slice(0, 4).forEach(function (id) { faces.appendChild(avatar(id, 22)); });
  a.appendChild(faces);
  a.appendChild(el("span", "msg-thread-count", m.reply_count + (m.reply_count === 1 ? " reply" : " replies")));
  if (m.last_reply_at) a.appendChild(el("span", "msg-thread-when", "Last reply " + ago(m.last_reply_at)));
  return a;
}

function systemMessage(m) {
  var row = el("div", "msg msg--system");
  row.setAttribute("data-id", m.id);
  var line = el("div", "msg-system");
  line.innerHTML = '<button type="button" class="msg-author" data-user="' + m.user_id + '">' +
    escape(user(m.user_id).display_name) + "</button> " + render(m.text);
  line.appendChild(time(m, "msg-time"));
  row.appendChild(line);
  return row;
}

function gutter(m, continued) {
  var g = el("div", "msg-gutter");
  if (continued) g.appendChild(time(m, "msg-time msg-time--gutter"));
  else {
    var face = avatar(m.user_id, 36);
    face.setAttribute("data-user", m.user_id);
    g.appendChild(face);
  }
  return g;
}

function extras(main, m, opts) {
  if (m.deleted || m.broken) return;
  run("message:attachments", m).forEach(function (node) { if (node) main.appendChild(node); });
  var reactions = first("message:reactions", m);
  if (reactions) main.appendChild(reactions);
  if (m.reply_count > 0 && !opts.inThread && !m.thread_id) main.appendChild(threadSummary(m));
}

function flags(row, m, opts) {
  row.classList.toggle("msg--continued", !!opts.continued);
  row.classList.toggle("msg--mention", !m.deleted && m.user_id !== state.me.id && mentionsMe(m));
  row.classList.toggle("msg--pending", !!m.pending);
  row.classList.toggle("msg--failed", !!m.failed);
  row.classList.toggle("msg--pinned", !!m.pinned);
}

export function renderMessage(m, opts) {
  opts = opts || {};
  if (m.kind === "system") return systemMessage(m);
  var row = el("div", "msg");
  row.setAttribute("data-id", m.id);
  flags(row, m, opts);
  if (opts.context) row.appendChild(el("div", "msg-context", opts.context));
  if (m.pinned) row.appendChild(el("div", "msg-flag", "Pinned"));
  if (m.thread_id && m.broadcast && !opts.inThread) row.appendChild(el("div", "msg-flag", "Replied to a thread"));
  row.appendChild(gutter(m, opts.continued));
  var main = el("div", "msg-main");
  if (!opts.continued) main.appendChild(head(m));
  main.appendChild(body(m));
  extras(main, m, opts);
  row.appendChild(main);
  return row;
}

// Whether b reads as a continuation of a: same author, within five
// minutes, nothing between them that needs its own header.
export function continues(a, b) {
  if (!a || !b || a.user_id !== b.user_id) return false;
  if (a.kind === "system" || b.kind === "system" || a.deleted) return false;
  if (b.broadcast || a.broadcast || b.pinned) return false;
  return Math.abs(new Date(b.created_at) - new Date(a.created_at)) < 5 * 60000;
}
