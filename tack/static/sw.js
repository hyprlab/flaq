/* Tack's service worker, at the root so its scope is the whole app.
 *
 * It shows the Web Push notifications the server sends while no Tack tab has
 * a socket open (notify.py), and on a click brings a Tack tab to the front
 * and tells it where to go (webpush.js listens), or opens one. */
self.addEventListener("install", function () { self.skipWaiting(); });
self.addEventListener("activate", function (event) { event.waitUntil(self.clients.claim()); });

function readPush(event) {
  if (!event.data) return {};
  try { return event.data.json(); } catch (_) { return { body: event.data.text() }; }
}

self.addEventListener("push", function (event) {
  var data = readPush(event);
  event.waitUntil(self.registration.showNotification(data.title || "Tack", {
    body: data.body || "",
    icon: data.icon,
    tag: data.tag,
    data: { url: data.url || "/" }
  }));
});

self.addEventListener("notificationclick", function (event) {
  var url = (event.notification.data && event.notification.data.url) || "/";
  event.notification.close();
  event.waitUntil(self.clients.matchAll({ type: "window", includeUncontrolled: true }).then(function (tabs) {
    var tab = tabs.find(function (c) { return new URL(c.url).origin === self.location.origin; });
    if (!tab) return self.clients.openWindow(url);
    tab.postMessage({ type: "navigate", url: url });
    return tab.focus();
  }));
});
