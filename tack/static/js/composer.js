/* Writing messages. One Composer per box: the conversation's and the thread
 * pane's. Enter sends (or Shift+Enter, by preference), drafts are kept per
 * conversation and thread, the up arrow edits your last message, and others
 * see you typing. Tools (attach, emoji) come from the "composer:tools" hook.
 */
import { api } from "./api.js";
import { first, run } from "./hooks.js";
import { send as wsSend } from "./socket.js";
import { state } from "./store.js";
import { toast, toastError } from "./toast.js";
import { wrapSelection } from "./textedit.js";

var DRAFTS = "tack-drafts";
var counter = 0;

function drafts() {
  try { return JSON.parse(localStorage.getItem(DRAFTS) || "{}"); } catch (_) { return {}; }
}

function saveDraft(key, text) {
  var all = drafts();
  if (text) all[key] = text; else delete all[key];
  try { localStorage.setItem(DRAFTS, JSON.stringify(all)); } catch (_) {}
}

export function Composer(form, opts) {
  this.form = form;
  this.input = form.querySelector(".composer-input");
  this.broadcast = form.querySelector(".composer-broadcast input");
  this.opts = opts || {};
  this.convId = null;
  this.threadId = null;
  this.lastTyping = 0;
  this.bind();
  run("composer:tools", this);
}

Composer.prototype.key = function () { return this.convId + ":" + (this.threadId || ""); };

Composer.prototype.target = function (convId, threadId, placeholder) {
  if (this.convId) saveDraft(this.key(), this.input.value);
  this.convId = convId;
  this.threadId = threadId || null;
  this.input.value = drafts()[this.key()] || "";
  this.input.placeholder = placeholder || "";
  if (this.broadcast) this.broadcast.checked = false;
  this.resize();
  run("composer:target", this);
};

Composer.prototype.resize = function () {
  this.input.style.height = "auto";
  this.input.style.height = Math.min(this.input.scrollHeight, 320) + "px";
};

Composer.prototype.focus = function () { this.input.focus(); };

Composer.prototype.insert = function (text) {
  var el = this.input, start = el.selectionStart, end = el.selectionEnd;
  el.setRangeText(text, start, end, "end");
  el.focus();
  this.changed();
};

Composer.prototype.changed = function () {
  this.resize();
  saveDraft(this.key(), this.input.value);
  var now = Date.now();
  if (this.input.value && now - this.lastTyping > 3000) {
    this.lastTyping = now;
    wsSend({ type: "typing", conversation_id: this.convId, thread_id: this.threadId });
  }
};

function sendsOnEnter(e) {
  var enterSends = state.me.enter_sends !== false;
  return enterSends ? !e.shiftKey : (e.ctrlKey || e.metaKey);
}

// Ctrl/Cmd+B bold, +I italic, +Shift+X strikethrough.
function formatKey(e) {
  if (!(e.ctrlKey || e.metaKey)) return null;
  var k = e.key.toLowerCase();
  if (e.shiftKey) return k === "x" ? "~" : null;
  return { b: "*", i: "_" }[k] || null;
}

Composer.prototype.onKey = function (e) {
  if (e.defaultPrevented || e.isComposing) return;
  if (e.key === "Enter" && sendsOnEnter(e)) { e.preventDefault(); this.submit(); return; }
  if (e.key === "ArrowUp" && !this.input.value && this.opts.onEditLast) { e.preventDefault(); this.opts.onEditLast(); return; }
  var marker = formatKey(e);
  if (marker) { e.preventDefault(); wrapSelection(this.input, marker, marker); this.changed(); }
};

Composer.prototype.bind = function () {
  var self = this;
  this.input.addEventListener("input", function () { self.changed(); });
  this.input.addEventListener("keydown", function (e) { self.onKey(e); });
  this.form.addEventListener("submit", function (e) { e.preventDefault(); self.submit(); });
  this.form.querySelectorAll("[data-fmt]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      var parts = btn.getAttribute("data-fmt").split("|");
      wrapSelection(self.input, parts[0], parts[1] === undefined ? parts[0] : parts[1]);
      self.changed();
    });
  });
};

Composer.prototype.fileIds = function () {
  return [].concat.apply([], run("composer:files", this).filter(Boolean));
};

Composer.prototype.pending = function (text, localId) {
  return {
    id: localId, conversation_id: this.convId, user_id: state.me.id, thread_id: this.threadId,
    broadcast: false, kind: "text", text: text, created_at: new Date().toISOString(), edited_at: null,
    deleted: false, reply_count: 0, reply_user_ids: [], reactions: [], files: [], pinned: false, pending: true
  };
};

Composer.prototype.submit = function () {
  // Uploads still running: send once they finish, if still on this conversation.
  var self = this, key = this.key(), busy = first("composer:busy", this);
  if (busy) { busy.then(function (ok) { if (ok && self.key() === key) self.submit(); }); return; }
  var text = this.input.value, files = this.fileIds();
  if (!text.trim() && !files.length) return;
  var body = { text: text, thread_id: this.threadId, file_ids: files, local_id: "local-" + Date.now() + "-" + (++counter) };
  if (this.broadcast && this.broadcast.checked) body.broadcast = true;
  var isCommand = /^\/[a-z]+(\s|$)/.test(text);
  if (!isCommand && this.opts.onPending) this.opts.onPending(this.pending(text, body.local_id));
  this.input.value = "";
  saveDraft(this.key(), "");
  this.resize();
  run("composer:sent", this);
  this.post(body, text);
};

Composer.prototype.post = function (body, text) {
  var self = this;
  api("/api/v1/conversations/" + this.convId + "/messages", body).then(function (d) {
    if (d.notice) toast(d.notice);
    if (d.command === "join" && self.opts.onJoined) self.opts.onJoined(d.conversation_id);
  }, function (err) {
    if (self.opts.onFailed) self.opts.onFailed(body.local_id);
    run("composer:unsent", self, body.file_ids);
    if (!self.input.value) { self.input.value = text; self.resize(); }
    toastError(err);
  });
};

export function placeholderFor(c, threadId) {
  if (!c) return "";
  if (threadId) return "Reply…";
  var prefix = c.kind === "channel" || c.kind === "private" ? "#" : "";
  return "Message " + prefix + (c.kind === "channel" || c.kind === "private" ? c.name : "");
}
