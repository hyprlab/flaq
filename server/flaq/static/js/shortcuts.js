/* Keyboard shortcuts that work anywhere in the app, and the dialog that
 * lists them (Ctrl/Cmd+/). Keys that mean something where focus is (Alt+Up
 * moving the caret in a Mac text box, Escape clearing a search field) are
 * left to it. The composer's own keys are in composer.js; they are listed
 * here so the dialog has everything. */
import { api } from "./api.js";
import { onOpen, openDialog } from "./dialogs.js";
import { openDialogElement } from "./dom.js";
import { inField, isMac, keyParts, modKey } from "./keys.js";
import { el } from "./names.js";
import { go } from "./router.js";
import { conv, emit, state } from "./store.js";
import { openSwitcher } from "./switcher.js";

var list = document.getElementById("shortcuts-list");

// Previous or next conversation in the sidebar's order, optionally only unread ones.
function moveConversation(dir, unreadOnly) {
  var rows = Array.from(document.querySelectorAll("#sidebar .sideitem[data-conv]")).filter(function (a) {
    return a.getClientRects().length > 0;
  });
  var at = rows.findIndex(function (a) { return a.classList.contains("is-active"); });
  if (at === -1) at = dir > 0 ? -1 : rows.length;
  for (var n = 1; n <= rows.length; n++) {
    var row = rows[(at + dir * n + rows.length * 2) % rows.length];
    if (!unreadOnly || row.classList.contains("is-unread") || row.querySelector(".count")) {
      go(row.getAttribute("href"));
      return;
    }
  }
}

// Escape: everything in the open conversation counts as read.
function markRead() {
  var c = state.route.view === "conversation" && conv(state.route.convId);
  if (!c || !c.membership) return;
  if (!c.unread && !c.mentions && c.membership.last_read_id >= c.last_message_id) return;
  c.membership.last_read_id = Math.max(c.membership.last_read_id, c.last_message_id);
  c.unread = c.mentions = 0;
  emit("convs", c);
  api("/api/v1/conversations/" + c.id + "/read", { message_id: c.last_message_id }).catch(function () {});
}

var BINDINGS = {
  "Mod+K": function () { openSwitcher(); },
  "Mod+Shift+K": function () { openDialog("newdm-modal"); },
  "Mod+Shift+L": function () { go("/channels"); },
  "Mod+Shift+A": function () { go("/activity"); },
  "Mod+Shift+T": function () { go("/threads"); },
  "Mod+/": function () { openDialog("shortcuts-modal"); },
  "Alt+ArrowUp": function () { moveConversation(-1, false); },
  "Alt+ArrowDown": function () { moveConversation(1, false); },
  "Alt+Shift+ArrowUp": function () { moveConversation(-1, true); },
  "Alt+Shift+ArrowDown": function () { moveConversation(1, true); }
};

// "Mod+Shift+K" for the key pressed. Letters by their place on the keyboard,
// so Option on a Mac (which types other characters) still names them.
function combo(e) {
  var key = /^Key[A-Z]$/.test(e.code) ? e.code.slice(3) : e.code === "Slash" ? "/" : e.key;
  var mod = modKey(e) ? "Mod+" : "";
  return mod + (e.altKey ? "Alt+" : "") + (e.shiftKey ? "Shift+" : "") + key;
}

// Alt+Up and Alt+Down move the caret in a Mac text box that has text in it.
function fieldWants(e, keys) {
  if (!inField(e.target) || keys.indexOf("Alt+") !== 0) return false;
  return isMac && !!e.target.value;
}

function onKey(e) {
  if (e.defaultPrevented || e.isComposing) return;
  var keys = combo(e), fn = BINDINGS[keys];
  if (!fn || fieldWants(e, keys)) return;
  var open = openDialogElement();
  if (open && !(keys === "Mod+K" && open.id === "switcher")) return;
  e.preventDefault();
  fn();
}

// Escape is the conversation's only when nothing else took it: a dialog,
// a menu, a popover, the autocomplete, an edit in progress, a search field.
var escapeFree = false;
function beforeEscape(e) {
  if (e.key !== "Escape") return;
  escapeFree = !openDialogElement() && !document.querySelector(".menu.is-open, .msgmenu, .popover");
}
function onEscape(e) {
  if (e.key !== "Escape" || !escapeFree || e.defaultPrevented) return;
  if (inField(e.target) && !e.target.classList.contains("composer-input")) return;
  markRead();
}

function enterKeys() {
  var enterSends = state.me.enter_sends !== false;
  return [[enterSends ? "Enter" : "Mod+Enter", "Send the message"],
          [enterSends ? "Shift+Enter" : "Enter", "Start a new line"]];
}

function groups() {
  return [
    ["Moving around", [
      ["Mod+K", "Jump to a conversation, or search"],
      ["Alt+↑", "Previous conversation"], ["Alt+↓", "Next conversation"],
      ["Alt+Shift+↑", "Previous unread conversation"], ["Alt+Shift+↓", "Next unread conversation"],
      ["Mod+Shift+K", "New message"], ["Mod+Shift+L", "Browse channels"],
      ["Mod+Shift+A", "Activity"], ["Mod+Shift+T", "Threads"], ["Mod+/", "This list of shortcuts"]
    ]],
    ["Writing", enterKeys().concat([
      ["↑", "Edit your last message, from an empty box"],
      ["Mod+B", "Bold"], ["Mod+I", "Italic"], ["Mod+Shift+X", "Strikethrough"],
      ["Escape", "Cancel editing a message"]
    ])],
    ["Reading", [["Escape", "Mark the open conversation read"]]]
  ];
}

function keysCell(shortcut) {
  var dt = el("dt", "shortcut-keys");
  keyParts(shortcut).forEach(function (part) { dt.appendChild(el("kbd", null, part)); });
  return dt;
}

function drawList() {
  list.replaceChildren.apply(list, groups().map(function (g) {
    var section = el("section", "shortcut-group");
    section.appendChild(el("h4", "shortcut-label", g[0]));
    var dl = el("dl", "shortcut-list");
    g[1].forEach(function (s) {
      var row = el("div", "shortcut-row");
      row.append(keysCell(s[0]), el("dd", null, s[1]));
      dl.appendChild(row);
    });
    section.appendChild(dl);
    return section;
  }));
}

if (list) {
  drawList();   // now as well as on opening: a reload brings the dialog back without onOpen
  onOpen("shortcuts-modal", drawList);
  document.addEventListener("keydown", onKey);
  window.addEventListener("keydown", beforeEscape, true);
  window.addEventListener("keydown", onEscape);
}
