/* Web Push: notifications while no Flaq tab is open. With desktop
 * notifications on and the server's key in hand, this browser subscribes
 * through the service worker (sw.js) and hands the subscription to the
 * server; turned off, or on signing out, it unsubscribes. A click on a
 * notification the worker shows comes back here to open the conversation. */
import { api, del } from "./api.js";
import { desktopOn } from "./notify.js";
import { go } from "./router.js";
import { emit, on, state } from "./store.js";

var hasWorker = "serviceWorker" in navigator && window.isSecureContext;
export var pushStatus = "off";   // off | on | unavailable | failed

function available() { return hasWorker && "PushManager" in window && !!state.pushKey; }

function serverKey() {
  var b64 = state.pushKey.replace(/-/g, "+").replace(/_/g, "/");
  var raw = atob(b64 + "===".slice((b64.length + 3) % 4));
  return Uint8Array.from(raw, function (ch) { return ch.charCodeAt(0); });
}

function setStatus(value) {
  pushStatus = value;
  emit("notify:push", value);
}

function current() {
  return navigator.serviceWorker.getRegistration("/").then(function (reg) {
    return reg ? reg.pushManager.getSubscription() : null;
  });
}

function subscribe() {
  return navigator.serviceWorker.ready.then(function (reg) {
    return reg.pushManager.getSubscription().then(function (sub) {
      return sub || reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: serverKey() });
    });
  }).then(function (sub) {
    return api("/api/v1/push/subscription", sub.toJSON());
  }).then(function () { setStatus("on"); }, function () { setStatus("failed"); });
}

export function unsubscribe() {
  if (!available()) return Promise.resolve();
  return current().then(function (sub) {
    if (!sub) return null;
    return del("/api/v1/push/subscription", { endpoint: sub.endpoint }).catch(function () {})
      .then(function () { return sub.unsubscribe(); });
  }).catch(function () {}).then(function () { setStatus("off"); });
}

export function sync() {
  if (!available()) { setStatus("unavailable"); return Promise.resolve(); }
  return desktopOn() ? subscribe() : unsubscribe();
}

// A signed-out browser stops receiving the account's notifications.
// e2e-store.js holds the same form back to clear the keys. This listener, on
// the window, runs before it and keeps the first submit to itself; once the
// subscription is gone it submits again, the keys are cleared, and the form
// leaves once. A slow network doesn't keep anyone from signing out.
function onSignOut(e) {
  var form = e.target;
  if (!form.matches || !form.matches('form[action$="/logout"]') || form.dataset.unsubscribed === "done") return;
  if (!available()) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  if (form.dataset.unsubscribed) return;  // a second click while it runs
  form.dataset.unsubscribed = "pending";
  var gone = Promise.race([unsubscribe(), new Promise(function (r) { setTimeout(r, 3000); })]);
  gone.then(function () {
    form.dataset.unsubscribed = "done";
    form.requestSubmit ? form.requestSubmit() : form.submit();
  });
}

if (hasWorker && document.getElementById("boot")) {
  navigator.serviceWorker.register("/sw.js", { scope: "/" }).catch(function () {});
  navigator.serviceWorker.addEventListener("message", function (e) {
    if (e.data && e.data.type === "navigate" && typeof e.data.url === "string") go(e.data.url);
  });
  sync();
  on("notify:desktop", sync);
  window.addEventListener("submit", onSignOut, true);
}
