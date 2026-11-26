/* Settings > Admin: the instance's numbers and settings, and adding a
 * person. The people list itself is admin-people.js. */
import { addPerson, loadPeople } from "./admin-people.js";
import { api } from "./api.js";
import { formError } from "./dom.js";
import { newPasswordProblem, working } from "./e2e-form.js";
import { derive } from "./e2e-identity.js";
import { toast, toastError } from "./toast.js";

var regOpen = document.getElementById("reg-open");
if (regOpen) {
  regOpen.addEventListener("change", function () {
    var open = regOpen.checked;
    api("/admin/registration", { open: open }).then(function (data) {
      toast(data.open ? "Registration is open" : "Registration is closed");
    }).catch(function (err) {
      regOpen.checked = !open;
      toastError(err);
    });
  });
}

[["inst-worker", "worker_minutes", "Background interval saved"],
 ["inst-upload", "max_upload_mb", "Largest upload saved"]].forEach(function (spec) {
  var input = document.getElementById(spec[0]);
  if (!input) return;
  input.addEventListener("change", function () {
    var body = {};
    body[spec[1]] = parseInt(input.value, 10);
    api("/admin/instance", body).then(function () { toast(spec[2]); }).catch(toastError);
  });
});

function drawStats(stats) {
  Object.keys(stats).forEach(function (key) {
    var cell = document.querySelector('#admin-stats [data-stat="' + key + '"]');
    if (cell) cell.textContent = stats[key];
  });
}

var addForm = document.getElementById("admin-adduser");
var addToggle = document.getElementById("admin-add-toggle");

function showAddForm(show) {
  addForm.hidden = !show;
  addToggle.setAttribute("aria-expanded", show ? "true" : "false");
  formError(document.getElementById("au-error"), null);
  if (show) document.getElementById("au-name").focus();
  else addForm.reset();
}

// The admin's browser turns the password they chose into the new account's
// sign-in secret (docs/ENCRYPTION.md): the password itself is never sent.
async function createAccount(e) {
  e.preventDefault();
  var email = document.getElementById("au-email").value.trim();
  var password = document.getElementById("au-password").value;
  var error = document.getElementById("au-error"), btn = addForm.querySelector('[type="submit"]');
  formError(error, newPasswordProblem(password));
  if (!error.hidden || btn.disabled) return;
  working(btn, "Creating…");
  try {
    var keys = await derive(email, password);
    var data = await api("/admin/users", {
      name: document.getElementById("au-name").value.trim(),
      username: email,
      auth: keys.auth,
      is_admin: document.getElementById("au-admin").checked
    });
    addPerson(data.user);
    toast("Account created for " + data.user.email);
    showAddForm(false);
  } catch (err) {
    formError(error, err.message);
  } finally {
    working(btn, null);
  }
}

if (addForm) {
  addToggle.addEventListener("click", function () { showAddForm(addForm.hidden); });
  document.getElementById("au-cancel").addEventListener("click", function () { showAddForm(false); });
  addForm.addEventListener("submit", createAccount);
  document.getElementById("settings-modal").addEventListener("settings:section", function (e) {
    if (e.detail !== "admin") return;
    loadPeople().then(function (data) { drawStats(data.stats); }).catch(toastError);
  });
}
