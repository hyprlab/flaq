/* Starting the keyring when the app opens, and asking for the password when
 * this browser has no keys for the person: storage was cleared, or the keys
 * never reached this browser. Nothing else asks for keys, ever; signing in
 * does the rest. */
import { api } from "./api.js";
import { formError } from "./dom.js";
import { NO_STORAGE, storageWorks, working } from "./e2e-form.js";
import { derive, establish } from "./e2e-identity.js";
import { start } from "./e2e-keyring.js";
import { on, state } from "./store.js";

var dialog = document.getElementById("unlock-modal");

async function unlock(password) {
  if (!(await storageWorks())) throw new Error(NO_STORAGE);
  var keys = await derive(state.me.email, password);
  var identity = await api("/api/v1/keys/unlock", { auth: keys.auth });
  await establish(state.me.id, identity, keys.backupKey);
  if (!identity.key_backup) location.reload();  // a new identity: start from it cleanly
  else await start();
}

function submit(form, input, error) {
  var btn = form.querySelector('[type="submit"]');
  if (btn.disabled) return;
  formError(error, null);
  working(btn, "Unlocking…");
  unlock(input.value).then(function () {
    form.reset();
    dialog.close();
  }, function (err) {
    formError(error, err.message);
    input.focus();
    input.select();
  }).finally(function () { working(btn, null); });
}

function signOut() {
  var out = document.querySelector('form[action$="/logout"]');
  if (out) out.requestSubmit();
}

function bind() {
  var form = document.getElementById("unlock-form"), error = document.getElementById("unlock-error");
  var input = document.getElementById("unlock-password");
  form.addEventListener("submit", function (e) { e.preventDefault(); submit(form, input, error); });
  input.addEventListener("input", function () { if (!error.hidden) formError(error, null); });
  dialog.addEventListener("cancel", function (e) { e.preventDefault(); });  // Escape doesn't skip it
  dialog.querySelector("[data-unlock-signout]").addEventListener("click", signOut);
}

if (dialog && document.getElementById("boot")) {
  bind();
  on("e2e:locked", function () {
    if (dialog.open) return;
    dialog.showModal();
    document.getElementById("unlock-password").focus();
  });
  start().catch(function () {});
}
