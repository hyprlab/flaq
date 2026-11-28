/* What can be done to a message, from the toolbar that appears over it on
 * hover (or a tap on a phone): react (the "message:toolbar" hook adds the
 * quick-reaction drawer), reply in thread, save, and a menu with the rest. */
import { api, del } from "./api.js";
import { confirmDialog } from "./confirm.js";
import { startEdit } from "./editmsg.js";
import { run } from "./hooks.js";
import { icon } from "./icons.js";
import { el } from "./names.js";
import { appUrl, convPath, go } from "./router.js";
import { bucket, emit, findMessage, on, state } from "./store.js";
import { toast, toastError } from "./toast.js";

var bar = null, menu = null, hovered = null;

function button(name, label, onClick) {
  var b = el("button", "msgbar-btn");
  b.type = "button";
  b.setAttribute("aria-label", label);
  b.title = label;
  b.appendChild(icon(name));
  b.addEventListener("click", function (e) { e.stopPropagation(); onClick(e, b); });
  return b;
}

function messageOf(row) {
  var id = row && row.getAttribute("data-id");
  return id && /^\d+$/.test(id) ? findMessage(Number(id)) : null;
}

function copyLink(m) {
  var url = location.origin + appUrl("/c/" + m.conversation_id + (m.thread_id ? "/t/" + m.thread_id : "/m/" + m.id));
  navigator.clipboard.writeText(url).then(function () { toast("Link copied."); }, toastError);
}

function markUnread(m) {
  api("/api/v1/conversations/" + m.conversation_id + "/read", { message_id: m.id - 1 }).then(function () {
    toast("Marked unread from here.");
  }, toastError);
}

function remove(m) {
  confirmDialog("Delete this message?", "It is removed for everyone, with its files. This can't be undone.", "Delete")
    .then(function (yes) { if (yes) del("/api/v1/messages/" + m.id).catch(toastError); });
}

function menuItems(m, inThread, within) {
  var mine = m.user_id === state.me.id;
  return [
    mine && !m.locked && ["edit", "Edit message", function () { startEdit(m, within); }],
    ["link", "Copy link", function () { copyLink(m); }],
    [m.pinned ? "unpin" : "pin", m.pinned ? "Unpin from conversation" : "Pin to conversation", function () {
      (m.pinned ? del : api)("/api/v1/messages/" + m.id + "/pin").catch(toastError);
    }],
    !inThread && !m.thread_id && ["unread", "Mark unread", function () { markUnread(m); }],
    (mine || state.me.is_admin) && ["delete", "Delete message", function () { remove(m); }, true]
  ].filter(Boolean);
}

function openMenu(m, anchor, inThread) {
  closeMenu();
  menu = el("div", "menupop msgmenu");
  menu.setAttribute("role", "menu");
  menuItems(m, inThread, anchor.closest(".msglist")).forEach(function (item) {
    var opt = el("button", "menuopt" + (item[3] ? " menuopt--danger" : ""));
    opt.type = "button";
    opt.appendChild(icon(item[0]));
    opt.appendChild(el("span", null, item[1]));
    opt.addEventListener("click", function () { closeMenu(); item[2](); });
    menu.appendChild(opt);
  });
  anchor.closest(".msgbar").appendChild(menu);
}

function closeMenu() {
  if (menu) menu.remove();
  menu = null;
}

function toggleSave(m) {
  var saved = state.saved.has(m.id);
  (saved ? del : api)("/api/v1/messages/" + m.id + "/save").then(function () {
    if (saved) state.saved.delete(m.id); else state.saved.add(m.id);
    emit("saved", { message_id: m.id, saved: !saved });
    toast(saved ? "Removed from saved." : "Saved for later.");
  }, toastError);
}

function build(m, inThread) {
  var b = el("div", "msgbar");
  run("message:toolbar", b, m);
  if (!inThread && !m.thread_id) b.appendChild(button("thread", "Reply in thread", function () {
    go(convPath(m.conversation_id, m.id));
  }));
  b.appendChild(button(state.saved.has(m.id) ? "bookmark-filled" : "bookmark", "Save for later", function () { toggleSave(m); }));
  b.appendChild(button("more", "More actions", function (e, btn) { openMenu(m, btn, inThread); }));
  return b;
}

function show(row) {
  if (hovered === row) return;
  hide();
  var m = messageOf(row);
  if (!m || m.deleted || m.pending || row.classList.contains("is-editing")) return;
  hovered = row;
  bar = build(m, !!row.closest("#thread-list"));
  row.appendChild(bar);
}

function hide() {
  closeMenu();
  if (bar) bar.remove();
  bar = hovered = null;
}

// The newest message of yours in this conversation or thread, for the up arrow.
export function editLast(convId, threadId) {
  var pool = threadId ? (state.threads.get(threadId) || { replies: [] }).replies : bucket(convId).list;
  var mine = pool.filter(function (m) { return m.user_id === state.me.id && !m.deleted && !m.locked && m.kind !== "system"; });
  if (mine.length) startEdit(mine[mine.length - 1], document.getElementById(threadId ? "thread-list" : "message-list"));
}

document.addEventListener("mouseover", function (e) {
  var row = e.target.closest(".msg:not(.msg--system)");
  if (row && row.closest(".msglist")) show(row);
  else if (bar && !menu && !e.target.closest(".msgbar")) hide();
});
document.addEventListener("mouseleave", hide);
document.addEventListener("click", function (e) {
  if (menu && !menu.contains(e.target)) closeMenu();
  var row = e.target.closest(".msg:not(.msg--system)");
  if (row && row.closest(".msglist") && matchMedia("(hover: none)").matches && !e.target.closest("a,button")) show(row);
});
document.addEventListener("keydown", function (e) { if (e.key === "Escape") closeMenu(); });

// A message redrawn under the pointer (a reaction, an edit) keeps its toolbar.
on("message", function () {
  if (!hovered || hovered.isConnected || menu) return;
  var again = document.querySelector('.msglist .msg[data-id="' + hovered.getAttribute("data-id") + '"]');
  bar = hovered = null;
  if (again && again.matches(":hover")) show(again);
});
