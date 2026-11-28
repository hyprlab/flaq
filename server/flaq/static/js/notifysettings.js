/* Preferences > Notifications (partials/settings/notifications.html):
 * desktop notifications in this browser, what you're notified about, and
 * the sound. The level and the sound are the account's; desktop
 * notifications are each browser's own. */
import { patch } from "./api.js";
import { chime } from "./chime.js";
import { desktopOn, permission, setDesktop, turnOn } from "./notify.js";
import { pushStatus } from "./webpush.js";
import { on, state, upsertUser } from "./store.js";
import { toastError } from "./toast.js";

var box = document.getElementById("notify-desktop");

function hint() {
  var p = permission();
  if (p === "unsupported") return "This browser can't show notifications.";
  if (p === "denied") return "Your browser blocks notifications from Flaq. Allow them in this site's settings, then turn them on here.";
  if (!desktopOn()) return p === "default" ? "Your browser will ask for permission." : "Off in this browser.";
  if (pushStatus === "on") return "On in this browser, also while Flaq is closed.";
  return "On in this browser while Flaq is open in a tab.";
}

function draw() {
  var p = permission();
  box.checked = desktopOn();
  box.disabled = p === "unsupported" || p === "denied";
  document.getElementById("notify-desktop-hint").textContent = hint();
  var level = document.querySelector('input[name="notify-level"][value="' + state.me.notify + '"]');
  if (level) level.checked = true;
  document.getElementById("notify-sound").checked = state.me.notify_sound !== false;
}

// Optimistic: the control shows the choice at once, and goes back if the server refuses.
function savePref(body) {
  return patch("/api/v1/me", body).then(function (d) { upsertUser(d.user); }, function (err) {
    toastError(err);
    draw();
  });
}

if (box) {
  draw();
  box.addEventListener("change", function () {
    if (!box.checked) { setDesktop(false); return; }
    if (permission() === "granted") { setDesktop(true); return; }
    turnOn().then(draw);
  });
  document.querySelectorAll('input[name="notify-level"]').forEach(function (radio) {
    radio.addEventListener("change", function () { savePref({ notify: radio.value }); });
  });
  document.getElementById("notify-sound").addEventListener("change", function (e) {
    savePref({ notify_sound: e.target.checked });
  });
  document.getElementById("notify-sound-try").addEventListener("click", chime);
  window.addEventListener("focus", draw);   // permission changed in the browser's own settings
  on("notify:desktop", draw);
  on("notify:push", draw);
  on("users", function (u) { if (u.id === state.me.id) draw(); });
}
