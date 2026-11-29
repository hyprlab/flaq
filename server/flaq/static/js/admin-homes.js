/* Settings > Security: which homes this server takes accounts from, and
 * whether its own accounts may join other servers (docs/IDENTITY.md). Each
 * change saves at once. */
import { api } from "./api.js";
import { _ } from "./i18n.js";
import { toast, toastError } from "./toast.js";

var leave = document.getElementById("homes-leave");
var list = document.getElementById("homes-list");
var listField = document.getElementById("homes-list-field");

function save(body, done) {
  return api("/admin/homes", body).then(function (d) {
    listField.hidden = d.homes.policy !== "list";
    list.value = d.homes.homes.join("\n");
    leave.checked = d.homes.may_leave;
    toast(done);
  });
}

if (leave) {
  document.querySelectorAll('input[name="homes-policy"]').forEach(function (radio) {
    radio.addEventListener("change", function () { save({ policy: radio.value }, _("Saved")).catch(toastError); });
  });
  list.addEventListener("change", function () { save({ homes: list.value }, _("Homes saved")).catch(toastError); });
  leave.addEventListener("change", function () {
    var on = leave.checked;
    save({ may_leave: on }, on ? _("Accounts can join other servers") : _("Accounts stay on this server")).catch(function (err) {
      leave.checked = !on;
      toastError(err);
    });
  });
}
