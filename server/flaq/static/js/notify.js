/* Desktop notifications and their sound, for messages that arrive while you
 * are looking elsewhere. Whether a message deserves one is notifyrules.js's
 * to say. Permission is only ever asked from a click: the sidebar's prompt
 * (notifyprompt.js) or Preferences > Notifications (notifysettings.js).
 * Turning them off is remembered per browser, since the browser's permission
 * can't be taken back from a script.
 *
 * Messages arrive opened (e2e-open.js). One still locked, its key not here
 * yet, notifies at once with a generic line if it would anyway; if only a
 * mention of you would make it notify, it waits until it opens. */
import { chime } from "./chime.js";
import { openAll } from "./e2e-open.js";
import { plain } from "./format.js";
import { provide } from "./hooks.js";
import { convLabel } from "./names.js";
import { wants } from "./notifyrules.js";
import { convPath, go } from "./router.js";
import { conv, emit, on, state, user } from "./store.js";

var PREF = "flaq-desktop-notifications";
var LAST = "flaq-last-notified";
export var supported = "Notification" in window;

export function permission() { return supported ? Notification.permission : "unsupported"; }

function pref() {
  try { return localStorage.getItem(PREF); } catch (_) { return null; }
}

export function desktopOn() { return permission() === "granted" && pref() !== "off"; }

export function setDesktop(on) {
  try { localStorage.setItem(PREF, on ? "on" : "off"); } catch (_) {}
  emit("notify:desktop", on);
}

// Ask the browser, from a click. Resolves with whether notifications are now on.
export function turnOn() {
  if (!supported) return Promise.resolve(false);
  return Promise.resolve(Notification.requestPermission()).then(function (answer) {
    setDesktop(answer === "granted");
    return answer === "granted";
  });
}

// Already on screen: the conversation (or thread) open in a focused, visible window.
function looking(m) {
  var r = state.route;
  if (document.visibilityState !== "visible" || !document.hasFocus()) return false;
  if (r.view !== "conversation" || r.convId !== m.conversation_id) return false;
  return !m.thread_id || m.broadcast || r.threadId === m.thread_id;
}

// With Flaq open in several tabs, only the first to hear of a message speaks.
function claim(id) {
  try {
    if (Number(localStorage.getItem(LAST)) >= id) return false;
    localStorage.setItem(LAST, String(id));
  } catch (_) {}
  return true;
}

function logo() {
  var link = document.querySelector('link[rel="apple-touch-icon"]');
  return link ? link.href : "/favicon.ico";
}

function line(m, name) {
  if (m.locked) return name + ": " + ((m.serverFiles || []).length ? "Shared a file" : "New message");
  var text = plain(m.text) || (m.files && m.files.length ? "shared a file" : "");
  return name + (m.kind === "me" ? " " : ": ") + text;
}

export function describe(m, c) {
  var sender = user(m.user_id);
  return {
    title: (m.thread_id ? "Thread in " : "") + convLabel(c),
    body: line(m, sender.display_name),
    icon: sender.avatar_url || logo(),
    tag: "conversation-" + c.id,
    url: convPath(c.id, m.thread_id)
  };
}

function show(m, c) {
  var d = describe(m, c);
  var options = { body: d.body, icon: d.icon, tag: d.tag, silent: true, data: { url: d.url } };
  try {
    var n = new Notification(d.title, options);
    n.onclick = function () {
      window.focus();
      go(d.url);
      n.close();
    };
  } catch (_) {
    // Phones allow notifications only through the service worker (sw.js).
    if ("serviceWorker" in navigator) {
      navigator.serviceWorker.ready.then(function (reg) { return reg.showNotification(d.title, options); })
        .catch(function () {});
    }
  }
}

function consider(m, c) {
  if (!wants(m, c) || looking(m) || !claim(m.id)) return;
  if (state.me.notify_sound !== false) chime();
  if (desktopOn()) show(m, c);
}

// Locked messages that notify only if they turn out to name you, by id, with
// when they came. When their keys arrive they are opened here, whether or
// not a view holds them. Past LATE, opening one no longer interrupts.
var waiting = new Map(), LATE = 10 * 60 * 1000;

provide("message:new", function (m, c) {
  if (m.locked && !wants(m, c) && wants(m, c, { named: true })) {
    waiting.set(m.id, { m: Object.assign({}, m), at: Date.now() });
  } else consider(m, c);
});

function opened(w) {
  if (w.m.locked || !waiting.delete(w.m.id)) return;
  consider(w.m, conv(w.m.conversation_id));
}

on("keys", function (d) {
  waiting.forEach(function (w, id) {
    if (Date.now() - w.at > LATE) { waiting.delete(id); return; }
    if (d.all || (d.conversation_id === w.m.conversation_id && d.epoch === w.m.cipher.epoch)) {
      openAll(w.m).then(function () { opened(w); }, function () {});
    }
  });
});
