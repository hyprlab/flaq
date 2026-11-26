/* The quick switcher (Ctrl/Cmd+K, or the topbar's search pill): jump to any
 * conversation by typing part of its name. Empty, it lists where you've been
 * lately. Typing ranks the channels and direct messages you're in first,
 * then people (opening a direct message with them) and the public channels
 * you haven't joined; the last row searches messages for what was typed.
 * All of it is matched here, in the browser. */
import { api } from "./api.js";
import { closeDialog, openDialog } from "./dialogs.js";
import { icon } from "./icons.js";
import { isMac } from "./keys.js";
import { fold, marked, score } from "./match.js";
import { avatar, convIcon, convTitle, el } from "./names.js";
import { remember } from "./restore.js";
import { convPath, go } from "./router.js";
import { warm } from "./searchhash.js";
import { publicChannels } from "./searchplaces.js";
import { on, state, upsertConv, user } from "./store.js";
import { toastError } from "./toast.js";

var dialog = document.getElementById("switcher");
var input = document.getElementById("switcher-input");
var list = document.getElementById("switcher-list");
var RECENT_KEY = "tack-recent-conversations";
var SHOWN = 12;
var rows = [], active = 0, browsable = [];

function recentIds() {
  try { return JSON.parse(localStorage.getItem(RECENT_KEY) || "[]"); } catch (_) { return []; }
}

function noteVisit(route) {
  if (route.view !== "conversation") return;
  var ids = [route.convId].concat(recentIds().filter(function (id) { return id !== route.convId; }));
  try { localStorage.setItem(RECENT_KEY, JSON.stringify(ids.slice(0, 20))); } catch (_) {}
}

function mine() {
  return Array.from(state.convs.values()).filter(function (c) { return c.membership; });
}

function directWith(c) {
  return c.kind === "dm" ? (c.member_ids || []).filter(function (id) { return id !== state.me.id; }) : [];
}

// Everything that can be jumped to, as {title, also, tier, open, icon, meta}.
function convItem(c) {
  var partner = directWith(c)[0];
  return {
    title: convTitle(c), also: partner ? user(partner).handle : "", tier: c.archived ? 0 : 15,
    icon: function () { return convIcon(c, 20); }, meta: c.archived ? "Archived" : "", mentions: c.mentions,
    open: function () { go(convPath(c.id)); }
  };
}

function personItem(u) {
  return {
    title: u.display_name, also: u.handle, tier: 6, meta: "@" + u.handle,
    icon: function () { return avatar(u.id, 20, true); },
    open: function () { openDirect(u.id); }
  };
}

// The direct message with this person, made if there is none yet.
export function openDirect(userId) {
  api("/api/v1/dms", { user_ids: [userId] }).then(function (d) {
    upsertConv(d.conversation);
    go(convPath(d.conversation.id));
  }, toastError);
}

function channelItem(c) {
  return {
    title: c.name, also: "", tier: 0, meta: "Not joined",
    icon: function () { return convIcon(c, 20); },
    open: function () { upsertConv(c); go(convPath(c.id)); }
  };
}

function candidates() {
  var convs = mine(), talked = new Set();
  convs.forEach(function (c) { directWith(c).forEach(function (id) { talked.add(id); }); });
  var people = Array.from(state.users.values()).filter(function (u) {
    return u.is_active !== false && u.id !== state.me.id && !talked.has(u.id);
  });
  var joined = new Set(convs.map(function (c) { return c.id; }));
  var others = browsable.filter(function (c) { return !joined.has(c.id) && !c.archived; });
  return convs.map(convItem).concat(people.map(personItem), others.map(channelItem));
}

function ranked(q) {
  return candidates().map(function (item) {
    var s = Math.max(score(q, item.title), item.also ? score(q, item.also) - 5 : 0);
    item.rank = s ? s + item.tier : 0;
    return item;
  }).filter(function (item) { return item.rank > 0; }).sort(function (a, b) {
    return b.rank - a.rank || fold(a.title).localeCompare(fold(b.title));
  }).slice(0, SHOWN);
}

function byActivity(a, b) {
  return (b.last_message_at || b.created_at || "").localeCompare(a.last_message_at || a.created_at || "");
}

// Where you've been, most recent first, then where something happened lately.
function recent() {
  var here = state.route.convId, seen = new Set([here]), out = [];
  recentIds().concat(mine().sort(byActivity).map(function (c) { return c.id; })).forEach(function (id) {
    var c = state.convs.get(id);
    if (seen.has(id) || !c || !c.membership || c.archived) return;
    seen.add(id);
    out.push(convItem(c));
  });
  return out.slice(0, 8);
}

function searchItem(q) {
  return {
    title: "Search messages for “" + q + "”", search: true,
    icon: function () { return icon("search"); }, meta: "",
    open: function () { go("/search?q=" + encodeURIComponent(q)); }
  };
}

function rowFor(item, i, q) {
  var row = el("div", "palette-item" + (item.search ? " switcher-search" : ""));
  row.id = "switcher-" + i;
  row.setAttribute("role", "option");
  var face = el("span", "switcher-icon");
  face.appendChild(item.icon());
  var title = el("span", "palette-item-title");
  title.appendChild(item.search ? document.createTextNode(item.title) : marked(item.title, q));
  row.append(face, title);
  if (item.meta) row.appendChild(el("span", "palette-item-meta", item.meta));
  if (item.mentions > 0) row.appendChild(el("span", "count count--accent", item.mentions > 99 ? "99+" : item.mentions));
  row.addEventListener("mousemove", function () { if (active !== i) select(i); });
  row.addEventListener("click", function () { choose(i); });
  return row;
}

function draw() {
  var q = input.value.trim();
  rows = q ? ranked(q).concat([searchItem(q)]) : recent();
  var nodes = q ? [] : [el("div", "palette-label", "Recent")];
  if (!rows.length) nodes = [el("p", "palette-empty", "Conversations you visit will be listed here.")];
  rows.forEach(function (item, i) { nodes.push(rowFor(item, i, q)); });
  list.replaceChildren.apply(list, nodes);
  select(0);
}

function select(i) {
  active = i;
  list.querySelectorAll(".palette-item").forEach(function (row, n) {
    row.classList.toggle("is-active", n === i);
    row.setAttribute("aria-selected", n === i ? "true" : "false");
    if (n === i) row.scrollIntoView({ block: "nearest" });
  });
  if (rows.length) input.setAttribute("aria-activedescendant", "switcher-" + i);
  else input.removeAttribute("aria-activedescendant");
}

function choose(i) {
  var item = rows[i];
  if (!item) return;
  closeDialog(dialog);
  item.open();
}

// +1 for down (or Ctrl+N), -1 for up (or Ctrl+P), 0 for any other key.
function step(e) {
  var key = e.ctrlKey ? { n: "ArrowDown", p: "ArrowUp" }[e.key] || e.key : e.key;
  return { ArrowDown: 1, ArrowUp: -1 }[key] || 0;
}

function onKey(e) {
  var move = step(e);
  if (move && rows.length) {
    e.preventDefault();
    select((active + move + rows.length) % rows.length);
  } else if (e.key === "Enter" && !e.isComposing) {
    e.preventDefault();
    choose(active);
  }
}

// The public channels, from the list kept for search; typing never reaches
// the server.
function loadChannels() {
  publicChannels().then(function (list) {
    var fresh = list !== browsable;
    browsable = list;
    if (fresh && dialog.open && input.value.trim()) draw();
  });
}

export function openSwitcher(text) {
  if (!dialog) return;
  if (dialog.open) { closeDialog(dialog); return; }
  input.value = text || "";
  draw();
  openDialog("switcher");
  input.focus();
  loadChannels();
  warm();
}

if (dialog) {
  input.addEventListener("input", draw);
  input.addEventListener("keydown", onKey);
  on("route", noteVisit);
  var pill = document.getElementById("search-btn");
  if (pill) pill.addEventListener("click", function () { openSwitcher(); });
  var kbd = document.getElementById("search-kbd");
  if (kbd) kbd.textContent = isMac ? "⌘K" : "Ctrl K";
  remember("switcher", {
    save: function () { return { q: input.value }; },
    restore: function (_d, saved) { openSwitcher(saved.q); }
  });
}
