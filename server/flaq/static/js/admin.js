/* The admin console's Server settings and People pages (/admin/settings,
 * /admin/people): the instance's settings, and adding a person. The people
 * list itself is admin-people.js, the invite links admin-invites.js. */
import { addPerson, loadPeople } from "./admin-people.js";
import "./admin-connect.js";
import "./admin-gifs.js";
import "./admin-homes.js";
import "./admin-invites.js";
import "./admin-mail.js";
import "./admin-moderation.js";
import "./admin-server.js";
import "./turnstile.js";
import { api } from "./api.js";
import { formError } from "./dom.js";
import { newPasswordProblem, working } from "./e2e-form.js";
import { derive } from "./e2e-identity.js";
import { _ } from "./i18n.js";
import { toast, toastError } from "./toast.js";

var regOpen = document.getElementById("reg-open");
if (regOpen) {
  regOpen.addEventListener("change", function () {
    var open = regOpen.checked;
    api("/admin/registration", { open: open }).then(function (data) {
      toast(data.open ? _("Sign-up is open") : _("Sign-up is closed"));
    }).catch(function (err) {
      regOpen.checked = !open;
      toastError(err);
    });
  });
}

[["inst-worker", "worker_minutes", _("Background interval saved")],
 ["inst-upload", "max_upload_mb", _("Largest upload saved")],
 ["inst-voice", "max_voice_kbps", _("Highest voice bitrate saved")],
 ["inst-stream-height", "max_stream_height", _("Highest stream resolution saved")],
 ["inst-stream-fps", "max_stream_fps", _("Highest stream frame rate saved")]].forEach(function (spec) {
  var input = document.getElementById(spec[0]);
  if (!input) return;
  input.addEventListener("change", function () {
    var body = {};
    body[spec[1]] = parseInt(input.value, 10);
    api("/admin/instance", body).then(function () { toast(spec[2]); }).catch(toastError);
  });
});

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
// Someone from another home is added by handle alone (docs/IDENTITY.md).
var HANDLE = /^@[^@\s]+@[^@\s]+$/;

async function accountBody(email, password) {
  var name = document.getElementById("au-name").value.trim();
  if (HANDLE.test(email)) return { name: name, handle: email };
  var keys = await derive(email, password);
  return { name: name, username: email, auth: keys.auth, is_admin: document.getElementById("au-admin").checked };
}

async function createAccount(e) {
  e.preventDefault();
  var email = document.getElementById("au-email").value.trim();
  var password = document.getElementById("au-password").value;
  var error = document.getElementById("au-error"), btn = addForm.querySelector('[type="submit"]');
  formError(error, HANDLE.test(email) ? null : newPasswordProblem(password));
  if (!error.hidden || btn.disabled) return;
  working(btn, _("Creating…"));
  try {
    var data = await api("/admin/users", await accountBody(email, password));
    addPerson(data.user);
    toast(_("Account created for %(email)s", { email: data.user.email }));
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
  loadPeople().catch(toastError);
}
