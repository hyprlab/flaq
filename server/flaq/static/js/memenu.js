/* The menu from your name in the sidebar's foot (the "me:menu" hook): your
 * face, name and status; setting or clearing the status; away or active;
 * pausing notifications; and the way to your profile and preferences. */
import { put } from "./api.js";
import { openDialog } from "./dialogs.js";
import { provide } from "./hooks.js";
import { icon } from "./icons.js";
import { avatar, el } from "./names.js";
import { pausedUntil } from "./notifyrules.js";
import { closePopover, isOpen, openPopover } from "./popover.js";
import { state, upsertUser } from "./store.js";
import { clock } from "./timefmt.js";
import { toast, toastError } from "./toast.js";

var menu = null, closedAt = 0;

function save(url, body) {
  return put(url, body).then(function (d) { upsertUser(d.user); return d.user; }, toastError);
}

function option(iconName, label, fn, cls) {
  var b = el("button", "menuopt" + (cls ? " " + cls : ""));
  b.type = "button";
  b.setAttribute("role", "menuitem");
  if (iconName) b.appendChild(icon(iconName));
  b.appendChild(el("span", null, label));
  b.addEventListener("click", function (e) { e.stopPropagation(); fn(b); });
  return b;
}

function act(fn) { return function () { closePopover(); fn(); }; }

function statusLine(me) {
  var s = me.status || {};
  return [s.emoji, s.text].filter(Boolean).join(" ");
}

function head(me) {
  var box = el("div", "memenu-head");
  box.appendChild(avatar(me.id, 40, true));
  var meta = el("div", "memenu-meta");
  meta.appendChild(el("strong", "memenu-name", me.display_name));
  var away = me.away || !state.presence.has(me.id);
  meta.appendChild(el("span", "memenu-presence", away ? "Away" : "Active"));
  box.appendChild(meta);
  return box;
}

function statusButton(me) {
  var line = statusLine(me);
  var b = el("button", "memenu-status" + (line ? " is-set" : ""));
  b.type = "button";
  b.setAttribute("role", "menuitem");
  b.appendChild(me.status && me.status.emoji ? el("span", "memenu-status-emoji", me.status.emoji) : icon("emoji"));
  b.appendChild(el("span", "memenu-status-text", (me.status && me.status.text) || (line ? "" : "Set a status…")));
  b.addEventListener("click", act(function () { openDialog("status-modal"); }));
  return b;
}

// Tomorrow at 9:00 in your own time.
function tomorrowMorning() {
  var t = new Date();
  t.setDate(t.getDate() + 1);
  t.setHours(9, 0, 0, 0);
  return t;
}

function pause(minutes) {
  save("/api/v1/me/dnd", { minutes: minutes }).then(function (u) {
    if (u && u.dnd_until) toast("Notifications paused until " + clock(u.dnd_until) + ".");
    else if (u) toast("Notifications resumed.");
  });
}

function pauseSection(me) {
  var until = pausedUntil(me);
  var sub = el("div", "memenu-sub");
  sub.hidden = true;
  if (until) sub.appendChild(option(null, "Resume notifications", act(function () { pause(null); })));
  var morning = tomorrowMorning();
  [[30, "30 minutes"], [60, "1 hour"], [120, "2 hours"], [0, "Until tomorrow, " + clock(morning.toISOString())]].forEach(function (p) {
    sub.appendChild(option(null, p[1], act(function () {
      pause(p[0] || Math.ceil((tomorrowMorning() - Date.now()) / 60000));
    })));
  });
  var label = until ? "Paused until " + clock(me.dnd_until) : "Pause notifications";
  var toggle = option(until ? "bell-off" : "bell", label, function (b) {
    sub.hidden = !sub.hidden;
    b.setAttribute("aria-expanded", sub.hidden ? "false" : "true");
  }, "memenu-toggle");
  toggle.setAttribute("aria-expanded", "false");
  toggle.appendChild(icon("chevron-down", "memenu-chev"));
  return [toggle, sub];
}

function build() {
  var me = state.me;
  var box = el("div", "menupop memenu");
  box.setAttribute("role", "menu");
  box.setAttribute("aria-label", "You");
  box.appendChild(head(me));
  box.appendChild(statusButton(me));
  if (statusLine(me)) {
    box.appendChild(option("close", "Clear status", act(function () {
      save("/api/v1/me/status", { emoji: "", text: "" });
    })));
  }
  box.appendChild(el("hr", "menusep"));
  box.appendChild(option(me.away ? "tick" : "moon", me.away ? "Set yourself active" : "Set yourself away", act(function () {
    save("/api/v1/me/away", { away: !me.away });
  })));
  pauseSection(me).forEach(function (n) { box.appendChild(n); });
  box.appendChild(el("hr", "menusep"));
  box.appendChild(option("account", "Profile", act(function () { openDialog("settings-modal", "profile"); })));
  box.appendChild(option("settings", "Preferences", act(function () { openDialog("settings-modal", "notifications"); })));
  if (me.is_admin) box.appendChild(option("admin", "Server admin", act(function () { location.assign("/admin"); })));
  return box;
}

// A press on the button while the menu is open closes it (popover.js),
// and the click that follows must not open it again.
provide("me:menu", function (anchor) {
  if (menu && isOpen(menu)) { closePopover(); return; }
  if (Date.now() - closedAt < 400) return;
  menu = openPopover(build(), anchor, function () {
    anchor.setAttribute("aria-expanded", "false");
    menu = null;
    closedAt = Date.now();
  });
  anchor.setAttribute("aria-expanded", "true");
  // Hang from the top of the foot, so pausing's choices open upward.
  menu.style.top = "auto";
  menu.style.bottom = Math.max(8, window.innerHeight - anchor.getBoundingClientRect().top + 8) + "px";
});
