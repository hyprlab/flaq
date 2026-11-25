/* Settings > Devices: the desktop and phone apps signed in to this account,
 * each with a way to sign it out. Loaded whenever the section comes into
 * view, so a device that signed in a moment ago is there. */
import { del, get } from "./api.js";
import { formError } from "./dom.js";
import { icon } from "./icons.js";
import { el } from "./names.js";
import { parse } from "./timefmt.js";
import { toastError } from "./toast.js";

var list = document.getElementById("device-list");

var dateFmt = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });

// "just now", "12 minutes ago", "3 hours ago", "on Nov 3, 2026". The server
// notes a device's use at most every five minutes.
function when(iso) {
  var minutes = Math.floor((Date.now() - parse(iso).getTime()) / 60000);
  if (minutes < 5) return "just now";
  if (minutes < 60) return minutes + " minutes ago";
  if (minutes < 1440) return Math.floor(minutes / 60) + (minutes < 120 ? " hour ago" : " hours ago");
  return "on " + dateFmt.format(parse(iso));
}

function describe(t) {
  var used = t.last_used_at ? "last active " + when(t.last_used_at) : "not used since then";
  return "Signed in " + dateFmt.format(parse(t.created_at)) + " · " + used;
}

function row(t) {
  var li = el("li", "device");
  li.setAttribute("data-token", t.id);
  var meta = el("div", "device-meta");
  meta.appendChild(el("span", "device-name", t.name || "An unnamed device"));
  meta.appendChild(el("span", "device-sub", describe(t)));
  var out = el("button", "btn btn--ghost btn--xs", "Sign out");
  out.type = "button";
  out.setAttribute("aria-label", "Sign out " + (t.name || "this device"));
  out.addEventListener("click", function () { signOut(t, li, out); });
  li.append(el("span", "device-icon"), meta, out);
  li.firstChild.appendChild(icon("devices"));
  return li;
}

function showEmpty() {
  document.getElementById("devices-empty").hidden = list.children.length > 0;
}

function signOut(t, li, btn) {
  btn.disabled = true;
  del("/api/v1/auth/tokens/" + t.id).then(function () {
    li.remove();
    showEmpty();
  }).catch(function (err) {
    btn.disabled = false;
    toastError(err);
  });
}

function load() {
  var err = document.getElementById("devices-error");
  list.setAttribute("aria-busy", "true");
  get("/api/v1/auth/tokens").then(function (data) {
    formError(err, null);
    list.replaceChildren.apply(list, data.tokens.map(row));
    showEmpty();
  }).catch(function (x) {
    formError(err, x.message);
  }).finally(function () { list.removeAttribute("aria-busy"); });
}

if (list) {
  document.getElementById("settings-modal").addEventListener("settings:section", function (e) {
    if (e.detail === "devices") load();
  });
}
