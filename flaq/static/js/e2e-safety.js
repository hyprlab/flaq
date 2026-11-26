/* The security code two people compare, opened from a person's profile
 * ("Security code"): twelve groups of digits, what to do with them, and
 * "Mark as verified", which this browser remembers until either person's
 * keys change. Wording stays plain: no keys, no fingerprints. */
import { openDialog } from "./dialogs.js";
import { setVerified, trustWith, verifiedSoFar } from "./e2e-trust.js";
import { provide } from "./hooks.js";
import { icon } from "./icons.js";
import { avatar, el, isMe } from "./names.js";
import { closePopover } from "./popover.js";
import { on, state, user } from "./store.js";
import { toastError } from "./toast.js";

var dialog = document.getElementById("safety-modal");
var shownFor = null, shown = null;

function firstName(u) { return (u.name || u.display_name || "").split(" ")[0] || u.display_name; }

function pair(userId) {
  var box = dialog.querySelector(".safety-pair");
  box.replaceChildren(avatar(state.me.id, 40), el("span", "safety-link"), avatar(userId, 40));
  box.children[1].appendChild(icon("lock"));
}

function setText(id, text) {
  var node = document.getElementById(id);
  (node.querySelector("p") || node).textContent = text || "";
  node.hidden = !text;
}

function drawCode(groups) {
  var list = document.getElementById("safety-code");
  list.replaceChildren.apply(list, (groups || []).map(function (g) { return el("li", null, g); }));
  list.hidden = !groups;
}

var WHY = {
  locked: function () { return "Unlock your messages first, then the security code appears here."; },
  waiting: function (name) {
    return name + " hasn't signed in since their account was made or their password was reset. " +
      "The code appears here once they do.";
  },
  forged: function () {
    return "The keys this server lists for you don't match the ones in this browser. " +
      "Tell an admin of this server before you send anything sensitive.";
  }
};

function alertFor(t, name) {
  if (t.state === "forged") return WHY.forged();
  if (!t.mismatch) return null;
  return name + "'s keys aren't the ones this browser saw before. That shouldn't happen, and it can mean " +
    "someone is trying to read your messages. Compare the code with " + name + " before you send anything sensitive.";
}

function noteFor(t, name) {
  if (t.state !== "ready") return WHY[t.state] ? WHY[t.state](name) : null;
  if (t.changed && !t.mismatch) return name + "'s security code changed, usually because their password was reset.";
  return null;
}

function drawState(t) {
  var ready = t.state === "ready";
  document.getElementById("safety-state").hidden = !(ready && t.verified);
  document.getElementById("safety-unverify").hidden = !(ready && t.verified);
  document.getElementById("safety-verify").hidden = !ready || !!t.verified;
}

function draw(userId, t) {
  var name = firstName(user(userId));
  shown = t;
  setText("safety-alert", alertFor(t, name));
  setText("safety-note", noteFor(t, name));
  drawCode(t.state === "ready" ? t.code : null);
  setText("safety-text", t.state === "ready" ? "Compare this with " + name + " in person or on a call. " +
    "If they match, your messages can only be read by the two of you." : "");
  drawState(t);
}

function refresh() {
  var userId = shownFor;
  return trustWith(userId).then(function (t) { if (shownFor === userId) draw(userId, t); }, toastError);
}

export function openSafety(userId) {
  closePopover();
  shownFor = userId;
  document.getElementById("safety-title").textContent = "Security code with " + user(userId).display_name;
  pair(userId);
  draw(userId, { state: "loading" });
  openDialog("safety-modal");
  return refresh();
}

function mark(on) {
  var t = shown;
  if (!t || t.state !== "ready") return;
  setVerified(shownFor, on ? t.code.join(" ") : null, t.keys).then(refresh, function (err) {
    toastError(err);
    refresh();
  });
}

// "Security code" on a person's profile, with "Verified" once it is.
function entry(box, u) {
  if (isMe(u.id) || u.is_active === false) return;
  var b = el("button", "profile-safety");
  b.type = "button";
  b.append(icon("shield"), el("span", null, "Security code"));
  b.addEventListener("click", function () { openSafety(u.id); });
  box.appendChild(b);
  verifiedSoFar(u.id).then(function (yes) {
    if (yes) b.appendChild(el("span", "chip chip--muted", "Verified"));
  }, function () {});
}

if (dialog) {
  document.getElementById("safety-verify").addEventListener("click", function () { mark(true); });
  document.getElementById("safety-unverify").addEventListener("click", function () { mark(false); });
  dialog.addEventListener("close", function () { shownFor = shown = null; });
  on("trust", function (d) { if (dialog.open && d.user_id === shownFor) refresh(); });
  provide("profile:extra", entry);
}
