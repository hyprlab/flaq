/* "Turn on desktop notifications": a small prompt over the sidebar's foot
 * while the browser hasn't been asked yet. The click is the gesture the
 * browser's permission question needs. Dismissed, it stays away in this
 * browser; Preferences > Notifications can still turn them on. */
import { icon } from "./icons.js";
import { el } from "./names.js";
import { permission, turnOn } from "./notify.js";
import { on } from "./store.js";
import { toast } from "./toast.js";

var DISMISSED = "flaq-notify-prompt";
var foot = document.querySelector("#sidebar .sidebar-foot");
var box = null;

function dismissed() {
  try { return localStorage.getItem(DISMISSED) === "1"; } catch (_) { return false; }
}

function dismiss() {
  try { localStorage.setItem(DISMISSED, "1"); } catch (_) {}
  draw();
}

function build() {
  var b = el("div", "notify-prompt");
  b.setAttribute("role", "region");
  b.setAttribute("aria-label", "Desktop notifications");
  var ask = el("button", "notify-prompt-ask");
  ask.type = "button";
  ask.appendChild(icon("bell"));
  ask.appendChild(el("span", null, "Turn on desktop notifications"));
  ask.addEventListener("click", function () {
    turnOn().then(function (granted) {
      if (!granted) toast("Desktop notifications stay off. You can turn them on later in Preferences.");
    });
  });
  var close = el("button", "iconbtn iconbtn--sm notify-prompt-close");
  close.type = "button";
  close.setAttribute("aria-label", "Dismiss");
  close.title = "Dismiss";
  close.appendChild(icon("close"));
  close.addEventListener("click", dismiss);
  b.appendChild(ask);
  b.appendChild(close);
  return b;
}

function draw() {
  var wanted = permission() === "default" && !dismissed();
  if (wanted && !box) foot.parentNode.insertBefore(box = build(), foot);
  if (!wanted && box) { box.remove(); box = null; }
}

if (foot) {
  draw();
  on("notify:desktop", draw);
}
