/* The notice above the composer in a direct message when the other person's
 * keys changed: a quiet line after a password reset, which is normal, and a
 * warning when keys this browser already knew come back different, which
 * isn't. Both lead to the security code (e2e-safety.js). */
import { openSafety } from "./e2e-safety.js";
import { check, dismissChange, record } from "./e2e-trust.js";
import { icon } from "./icons.js";
import { dmPartner, el, isMe } from "./names.js";
import { conv, on, state, user } from "./store.js";
import { toastError } from "./toast.js";

var wrap = document.querySelector("#conv-pane .composer-wrap");
var box = null, showing = null;

function partner() {
  var c = state.route.convId && conv(state.route.convId);
  if (!c || c.kind !== "dm") return null;
  var id = dmPartner(c);
  return isMe(id) ? null : id;
}

function button(text, cls, fn) {
  var b = el("button", cls, text);
  b.type = "button";
  b.addEventListener("click", fn);
  return b;
}

function closer(userId) {
  var b = button("", "iconbtn iconbtn--sm trust-notice-close", function () {
    dismissChange(userId).catch(toastError);
  });
  b.setAttribute("aria-label", "Dismiss");
  b.appendChild(icon("close"));
  return b;
}

function notice(userId, rec) {
  var name = (user(userId).name || user(userId).display_name).split(" ")[0], warn = rec.mismatch.length > 0;
  var node = el("div", "trust-notice" + (warn ? " trust-notice--warn" : ""));
  node.setAttribute("role", warn ? "alert" : "status");
  node.appendChild(icon(warn ? "alert" : "shield"));
  node.appendChild(el("p", "trust-notice-text", warn
    ? name + "'s keys aren't the ones this browser saw before. Compare security codes with " + name +
      " before you send anything sensitive."
    : name + "'s security code changed, usually because their password was reset."));
  node.appendChild(button(warn ? "Compare codes" : "View code", "btn btn--ghost btn--xs", function () {
    openSafety(userId);
  }));
  if (!warn) node.appendChild(closer(userId));
  return node;
}

function draw(userId, rec) {
  var wanted = rec && (rec.mismatch.length || rec.changed) ? notice(userId, rec) : null;
  if (box) box.remove();
  box = wanted;
  if (box) wrap.insertBefore(box, wrap.firstChild);
}

// fetch: ask the server again (on opening the conversation); otherwise
// redraw from what this browser already knows.
function show(fetch) {
  var id = partner();
  showing = id;
  if (!id || !user(id).public_key) { draw(null, null); return; }
  (fetch ? check(id) : record(id)).then(function (rec) {
    if (showing === id) draw(id, rec);
  }, function () {});
}

if (wrap) {
  on("route", function () { show(true); });
  on("trust", function (d) { if (d.user_id === showing) show(false); });
}
