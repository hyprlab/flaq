/* The admin console's Connect page (/admin/connect, connect.py): listing
 * this server on Flaq Connect, the invite link, who can find it, and the
 * Connects it is listed on. Each change saves at once. */
import { api } from "./api.js";
import { _ } from "./i18n.js";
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
    save({ on: listing }, listing ? _("Listed on Flaq Connect") : _("No longer listed")).catch(function (err) {
      on.checked = !listing;
      toastError(err);
    });
  });
  hosts.addEventListener("change", function () { save({ hosts: hosts.value }, _("Connects saved")).catch(toastError); });
  document.getElementById("connect-name").addEventListener("change", function (e) {
    save({ name: e.target.value }, e.target.value ? _("Name saved") : _("Name removed")).catch(toastError);
  });
  document.getElementById("connect-contact").addEventListener("change", function (e) {
    save({ contact: e.target.value }, _("Contact saved")).catch(toastError);
  });
  document.querySelectorAll('input[name="connect-access"]').forEach(function (radio) {
    radio.addEventListener("change", function () { save({ access: radio.value }, _("Saved")).catch(toastError); });
  });
  document.getElementById("connect-copy").addEventListener("click", function () {
    navigator.clipboard.writeText(invite.value).then(function () { toast(_("Invite link copied")); }, toastError);
  });
  var relayOn = document.getElementById("relay-on");
  var relayKey = document.getElementById("relay-key");
  function relay(body, done) {
    return api("/admin/connect/relay", body).then(function (d) {
      relayOn.checked = d.relay.on;
      if (d.relay.key_hint) relayKey.placeholder = _("Saved, ends in %(hint)s", { hint: d.relay.key_hint });
      toast(done);
    });
  }
  relayOn.addEventListener("change", function () {
    var on = relayOn.checked;
    relay({ on: on }, on ? _("Sending everything through the relay") : _("No longer using the relay")).catch(function (err) {
      relayOn.checked = !on;
      toastError(err);
    });
  });
  document.getElementById("relay-addr").addEventListener("change", function (e) {
    relay({ addr: e.target.value }, _("Relay address saved")).catch(toastError);
  });
  relayKey.addEventListener("change", function () {
    relay({ key: relayKey.value }, _("Access key saved")).then(function () { relayKey.value = ""; }).catch(toastError);
  });
  document.getElementById("connect-reset").addEventListener("click", function () {
    api("/admin/connect/invite/reset", {}).then(function (d) {
      shown(d.connect);
      toast(_("Invite link reset. Earlier links no longer work."));
    }).catch(toastError);
  });
}
