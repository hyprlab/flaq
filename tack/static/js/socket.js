/* The one WebSocket to the server, kept open: reconnects with backoff,
 * answers pings, and hands every event to whoever listens with
 * on("ws:<type>", fn). After a reconnect, "ws:reconnected" lets views catch up
 * over HTTP on whatever they missed. */
import { first, has } from "./hooks.js";
import { emit } from "./store.js";

var arrivals = Promise.resolve();

var ws = null, attempts = 0, everOpened = false, closedOnPurpose = false, retry = null;

function url() {
  return (location.protocol === "https:" ? "wss://" : "ws://") + location.host + "/api/v1/ws?client=web";
}

function onMessage(e) {
  var data;
  try { data = JSON.parse(e.data); } catch (_) { return; }
  if (data.type === "ping") { send({ type: "ping" }); return; }
  // In order, each opened before it is told (e2e-open.js): a message must
  // never overtake the edit that follows it while one waits for its key.
  arrivals = arrivals.then(function () {
    return has("e2e:open") ? first("e2e:open", data) : data;
  }).then(function () { emit("ws:" + data.type, data); }, function () { emit("ws:" + data.type, data); });
}

function connect() {
  clearTimeout(retry);
  retry = null;
  ws = new WebSocket(url());
  ws.addEventListener("open", function () {
    attempts = 0;
    document.documentElement.classList.remove("is-offline");
    if (everOpened) emit("ws:reconnected", {});
    everOpened = true;
  });
  ws.addEventListener("message", onMessage);
  ws.addEventListener("close", function (e) {
    if (closedOnPurpose) return;
    if (e.code === 4401) { location.reload(); return; }
    document.documentElement.classList.add("is-offline");
    attempts += 1;
    var wait = Math.min(30000, 500 * Math.pow(2, Math.min(attempts, 6))) * (0.75 + Math.random() / 2);
    retry = setTimeout(connect, wait);
  });
}

export function send(obj) {
  if (ws && ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify(obj));
}

// A tab that wakes from sleep may hold a socket that died silently.
document.addEventListener("visibilitychange", function () {
  if (document.visibilityState === "visible" && retry) connect();
});
window.addEventListener("beforeunload", function () { closedOnPurpose = true; });

if (document.getElementById("boot")) connect();
