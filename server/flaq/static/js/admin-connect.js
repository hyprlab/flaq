/* The admin console's Connect page (/admin/connect, connect.py): listing
 * this server on Flaq Connect, the invite link, who can find it, and the
 * Connects it is listed on. Each change saves at once. */
import { api } from "./api.js";
import { toast, toastError } from "./toast.js";

var on = document.getElementById("connect-on");
var invite = document.getElementById("connect-invite");
var hosts = document.getElementById("connect-hosts");

function shown(state) {
  on.checked = state.on;
  invite.value = state.invite_link;
  hosts.value = state.hosts.join("\n");
}

function save(body, done) {
  return api("/admin/connect", body).then(function (d) { shown(d.connect); toast(done); });
}

if (on) {
  on.addEventListener("change", function () {
    var listing = on.checked;
    save({ on: listing }, listing ? "Listed on Flaq Connect" : "No longer listed").catch(function (err) {
      on.checked = !listing;
      toastError(err);
    });
  });
  hosts.addEventListener("change", function () { save({ hosts: hosts.value }, "Connects saved").catch(toastError); });
  document.querySelectorAll('input[name="connect-access"]').forEach(function (radio) {
    radio.addEventListener("change", function () { save({ access: radio.value }, "Saved").catch(toastError); });
  });
  document.getElementById("connect-copy").addEventListener("click", function () {
    navigator.clipboard.writeText(invite.value).then(function () { toast("Invite link copied"); }, toastError);
  });
  document.getElementById("connect-reset").addEventListener("click", function () {
    api("/admin/connect/invite/reset", {}).then(function (d) {
      shown(d.connect);
      toast("Invite link reset. Earlier links no longer work.");
    }).catch(toastError);
  });
}
