/* Telling the server when you've stepped away. After ten minutes with no
 * input in any Tack tab (a hidden tab gets none) the socket says idle, and
 * presence shows you away (realtime.py); the next input says active again.
 * Tabs share the time of the last input, so a tab left in the background
 * doesn't set you idle while you work in another. */
import { send } from "./socket.js";
import { on } from "./store.js";

var LIMIT = 10 * 60 * 1000;
var SHARED = "tack-last-input";
var last = Date.now(), wrote = 0, idle = false;

function lastAnywhere() {
  var shared = 0;
  try { shared = Number(localStorage.getItem(SHARED)) || 0; } catch (_) {}
  return Math.max(last, shared);
}

function setIdle(value) {
  if (value === idle) return;
  idle = value;
  send({ type: "idle", idle: value });
}

function input() {
  last = Date.now();
  if (last - wrote > 15000) {
    wrote = last;
    try { localStorage.setItem(SHARED, String(last)); } catch (_) {}
  }
  setIdle(false);
}

function check() {
  if (Date.now() - lastAnywhere() >= LIMIT) setIdle(true);
}

if (document.getElementById("boot")) {
  ["pointerdown", "pointermove", "keydown", "wheel", "touchstart"].forEach(function (type) {
    document.addEventListener(type, input, { passive: true, capture: true });
  });
  document.addEventListener("visibilitychange", function () {
    if (document.visibilityState === "visible") input();
  });
  setInterval(check, 30000);
  // A new socket starts out active: tell it again if this tab is idle.
  on("ws:hello", function () {
    if (idle) send({ type: "idle", idle: true });
  });
}
