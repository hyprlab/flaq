/* Flaq's service worker, at the root so its scope is the whole app.
 *
 * It shows the Web Push notifications the server sends while no Flaq tab has
 * a socket open (notify.py), and on a click brings a Flaq tab to the front
 * and tells it where to go (webpush.js listens), or opens one.
 *
 * The message itself is end-to-end encrypted. The push carries its cipher
 * when it is small enough, and the worker opens it with the epoch's message
 * key that the page keeps in IndexedDB (e2e-store.js, e2e-keyring.js), to show
 * "Sender: text". Without the key, or if anything goes wrong, it shows the
 * server's generic body ("Ada: New message"): a notification always shows.
 * The signature isn't checked here; the key and the sender's id in the
 * associated data already tie the text to a member of the conversation, and
 * the page checks the signature when it opens the message. */
self.addEventListener("install", function () { self.skipWaiting(); });
self.addEventListener("activate", function (event) { event.waitUntil(self.clients.claim()); });

function readPush(event) {
  if (!event.data) return {};
  try { return event.data.json(); } catch (_) { return { body: event.data.text() }; }
}

function b64d(text) {
  var bin = atob(text.replace(/-/g, "+").replace(/_/g, "/"));
  return Uint8Array.from(bin, function (ch) { return ch.charCodeAt(0); });
}

// The epoch's {msg, search} keys, or null. Opening the database without a
// version never makes it: a browser that never held keys has none to find.
function epochKeys(convId, epoch) {
  return new Promise(function (resolve, reject) {
    var req = indexedDB.open("flaq-e2e");
    req.onupgradeneeded = function () { req.transaction.abort(); };
    req.onerror = function () { reject(req.error); };
    req.onsuccess = function () {
      var db = req.result;
      try {
        var get = db.transaction("epochs").objectStore("epochs").get(convId + ":" + epoch);
        get.onsuccess = function () { db.close(); resolve(get.result || null); };
        get.onerror = function () { db.close(); reject(get.error); };
      } catch (err) { db.close(); reject(err); }
    };
  });
}

// The payload {text, kind, files} of a pushed message (docs/ENCRYPTION.md).
async function openPushed(data) {
  var c = data.cipher;
  var keys = await epochKeys(data.conversation_id, c.epoch);
  if (!keys) return null;
  var aad = new TextEncoder().encode(["flaq/msg", data.conversation_id, c.epoch, data.sender_id, c.kv].join("|"));
  var plain = await crypto.subtle.decrypt({ name: "AES-GCM", iv: b64d(c.iv), additionalData: aad }, keys.msg, b64d(c.ct));
  return JSON.parse(new TextDecoder().decode(plain));
}

// Mention tokens with the names the push brought, on one line.
function readable(text, names) {
  var s = String(text || "")
    .replace(/<@(\d+)>/g, function (_, id) { return "@" + (names[id] || "someone"); })
    .replace(/<#\d+>/g, "#channel")
    .replace(/<!(here|channel|everyone)>/g, "@$1")
    .replace(/```|`/g, "").replace(/\s+/g, " ").trim();
  return s.length > 200 ? s.slice(0, 199) + "…" : s;
}

// "Ada: text" ("Ada waves" for /me), or "" when there's nothing to say.
function bodyOf(payload, data) {
  var names = data.names || {}, sender = names[data.sender_id];
  var files = Array.isArray(payload.files) ? payload.files : [];
  var text = readable(payload.text, names) || (files.length ? "Shared a file" : "");
  if (!sender || !text) return "";
  return sender + (payload.kind === "me" ? " " : ": ") + text;
}

function generic(data) { return { title: data.title || "Flaq", body: data.body || "" }; }

// What to show for a push: its title and body, opened when this browser can.
async function notice(data) {
  var shown = generic(data);
  if (!data.cipher || !data.conversation_id) return shown;
  var payload = await openPushed(data);
  shown.body = (payload && bodyOf(payload, data)) || shown.body;
  return shown;
}

function withTimeout(promise, ms, fallback) {
  return Promise.race([promise, new Promise(function (resolve) { setTimeout(resolve, ms, fallback); })]);
}

self.addEventListener("push", function (event) {
  var data = readPush(event), fallback = generic(data);
  event.waitUntil(withTimeout(notice(data), 4000, fallback).catch(function () { return fallback; }).then(function (n) {
    return self.registration.showNotification(n.title, {
      body: n.body,
      icon: data.icon,
      tag: data.tag,
      data: { url: data.url || "/app" }
    });
  }));
});

self.addEventListener("notificationclick", function (event) {
  var url = (event.notification.data && event.notification.data.url) || "/app";
  event.notification.close();
  event.waitUntil(self.clients.matchAll({ type: "window", includeUncontrolled: true }).then(function (tabs) {
    var tab = tabs.find(function (c) { return new URL(c.url).origin === self.location.origin; });
    if (!tab) return self.clients.openWindow(url);
    tab.postMessage({ type: "navigate", url: url });
    return tab.focus();
  }));
});
