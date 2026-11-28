/* A person at a glance: the card that opens by a name or face anywhere
 * ("profile:open"), and the same summary at the top of a direct message's
 * details. Face, name, title, @handle, status, presence, their local time,
 * and Message (or Edit profile, for yourself). */
import { closeDialog, openDialog } from "./dialogs.js";
import { openDialogElement } from "./dom.js";
import { render } from "./format.js";
import { provide, run } from "./hooks.js";
import { icon } from "./icons.js";
import { avatar, el, isMe, presenceDot } from "./names.js";
import { messagePeople } from "./newdm.js";
import { closePopover, isOpen, openPopover } from "./popover.js";
import { on, state, user } from "./store.js";

var card = null, cardUser = null;
var clockFmt = { hour: "numeric", minute: "2-digit" };

// Minutes their clock is ahead of yours (negative: behind).
function offsetMinutes(tz) {
  var now = new Date();
  var there = new Date(now.toLocaleString("en-US", { timeZone: tz }));
  var here = new Date(now.toLocaleString("en-US"));
  return Math.round((there - here) / 60000);
}

function hoursLabel(minutes) {
  var h = Math.abs(minutes) / 60, n = Number.isInteger(h) ? h : h.toFixed(1);
  return n + (h === 1 ? " hour " : " hours ") + (minutes > 0 ? "ahead" : "behind");
}

export function localTime(tz) {
  if (!tz) return "";
  try {
    var time = new Intl.DateTimeFormat(undefined, Object.assign({ timeZone: tz }, clockFmt)).format(new Date());
    var diff = offsetMinutes(tz);
    return time + " local time" + (Math.abs(diff) >= 30 ? " (" + hoursLabel(diff) + ")" : "");
  } catch (_) {
    return "";
  }
}

function presenceText(u) {
  if (u.dnd_until) {
    return "Notifications paused until " + new Intl.DateTimeFormat(undefined, clockFmt).format(new Date(u.dnd_until));
  }
  return state.presence.has(u.id) ? "Active" : "Away";
}

function fact(node, text) {
  var li = el("li", "profile-fact");
  li.appendChild(node);
  li.appendChild(el("span", null, text));
  return li;
}

function statusLine(u) {
  var s = u.status || {};
  if (!s.emoji && !s.text) return null;
  var line = el("p", "profile-status");
  if (s.emoji) { var e = el("span", "profile-status-emoji"); e.innerHTML = render(s.emoji); line.appendChild(e); }
  line.appendChild(el("span", null, s.text || ""));
  return line;
}

function facts(u) {
  var list = el("ul", "profile-facts"), dot = el("span", "profile-dot");
  dot.appendChild(presenceDot(u.id));
  list.appendChild(fact(dot, presenceText(u)));
  var time = localTime(u.timezone);
  if (time) list.appendChild(fact(icon("clock"), time));
  return list;
}

function leaveDialogs() {
  closePopover();
  var open = openDialogElement();
  if (open) closeDialog(open);
}

function button(label, cls, iconName, fn) {
  var b = el("button", "btn " + cls);
  b.type = "button";
  b.appendChild(icon(iconName));
  b.appendChild(el("span", null, label));
  b.addEventListener("click", fn);
  return b;
}

function actions(u) {
  var row = el("div", "profile-actions");
  if (isMe(u.id)) {
    row.appendChild(button("Edit profile", "btn--primary", "edit", function () {
      leaveDialogs();
      openDialog("settings-modal", "profile");
    }));
  }
  row.appendChild(button(isMe(u.id) ? "Note to self" : "Message", isMe(u.id) ? "btn--ghost" : "btn--primary", "message", function () {
    leaveDialogs();
    messagePeople([u.id]);
  }));
  return row;
}

// The summary: used whole by the card, and in a direct message's details.
export function profileBlock(userId, withActions) {
  var u = user(userId), box = el("div", "profile");
  box.setAttribute("data-profile", userId);
  box.appendChild(avatar(userId, 88));
  var who = el("div", "profile-who");
  var name = el("h4", "profile-name", u.display_name);
  if (u.is_admin) name.appendChild(el("span", "chip chip--muted", "Admin"));
  who.appendChild(name);
  if (u.title) who.appendChild(el("p", "profile-title", u.title));
  who.appendChild(el("p", "profile-handle", "@" + u.handle + (u.is_active === false ? " · deactivated" : "")));
  box.appendChild(who);
  var status = statusLine(u);
  if (status) box.appendChild(status);
  box.appendChild(facts(u));
  run("profile:extra", box, u);
  if (withActions && u.is_active !== false) box.appendChild(actions(u));
  return box;
}

function openCard(userId, anchor) {
  if (isOpen(card) && cardUser === userId) { closePopover(); return; }
  card = el("div", "profile-card");
  card.setAttribute("role", "dialog");
  card.setAttribute("aria-label", user(userId).display_name);
  card.appendChild(profileBlock(userId, true));
  cardUser = userId;
  openPopover(card, anchor || { x: window.innerWidth / 2 - 150, y: 80 }, function () { card = cardUser = null; });
}

// Redrawn in place when they change, or their presence does.
function refresh(d) {
  document.querySelectorAll("[data-profile]").forEach(function (box) {
    var id = Number(box.getAttribute("data-profile"));
    if (d && d.id !== undefined && d.id !== id && d.user_id !== id) return;
    box.replaceWith(profileBlock(id, !!box.querySelector(".profile-actions")));
  });
}

provide("profile:open", openCard);
on("users", refresh);
on("presence", refresh);
