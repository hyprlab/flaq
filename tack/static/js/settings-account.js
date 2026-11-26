/* Settings > Preferences and Account: compact messages, which key sends,
 * and the password. The theme is theme.js's. A preference applies at once
 * and rolls back with an error if the server refuses it. */
import { api, get, patch } from "./api.js";
import { formError } from "./dom.js";
import { newPasswordProblem, working } from "./e2e-form.js";
import { derive, reseal } from "./e2e-identity.js";
import { state, upsertUser } from "./store.js";
import { toast, toastError } from "./toast.js";

function applyCompact(on) { document.body.classList.toggle("is-compact", on); }

function savePref(body, undo) {
  Object.assign(state.me, body);
  return patch("/api/v1/me", body).then(function (data) {
    upsertUser(data.user);
    toast("Preference saved");
  }).catch(function (err) {
    undo();
    toastError(err);
  });
}

var compact = document.querySelector('input[data-pref="compact"]');
if (compact) {
  compact.addEventListener("change", function () {
    var on = compact.checked;
    applyCompact(on);
    savePref({ compact: on }, function () {
      compact.checked = !on;
      state.me.compact = !on;
      applyCompact(!on);
    });
  });
}

document.querySelectorAll('input[name="enter_sends"]').forEach(function (radio) {
  radio.addEventListener("change", function () {
    var sends = radio.value === "1";
    savePref({ enter_sends: sends }, function () {
      state.me.enter_sends = !sends;
      var back = document.querySelector('input[name="enter_sends"][value="' + (sends ? "0" : "1") + '"]');
      if (back) back.checked = true;
    });
  });
});

var WRONG_CURRENT = "Your current password isn't right.";

// The same keys under the new password: the backup is opened with the
// current one and sealed with the new one here, and the server only ever
// sees both sign-in secrets and the sealed backup (docs/ENCRYPTION.md).
async function changePassword(current, next) {
  var email = state.me.email, old = await derive(email, current), fresh = await derive(email, next);
  var backup = (await get("/api/v1/keys/identity")).key_backup, sealed = null;
  if (backup) {
    try { sealed = await reseal(backup, old.backupKey, fresh.backupKey, state.me.id); } catch (_) {
      throw new Error(WRONG_CURRENT);
    }
  }
  await api("/account/password", { current: old.auth, new: fresh.auth, key_backup: sealed });
}

function passwordProblem() {
  return newPasswordProblem(document.getElementById("pw-new").value, document.getElementById("pw-confirm").value);
}

var passwordForm = document.getElementById("password-form");
if (passwordForm) {
  passwordForm.addEventListener("submit", function (e) {
    e.preventDefault();
    var errEl = document.getElementById("pw-error"), btn = passwordForm.querySelector('[type="submit"]');
    formError(errEl, passwordProblem());
    if (!errEl.hidden || btn.disabled) return;
    working(btn, "Updating…");
    changePassword(document.getElementById("pw-current").value, document.getElementById("pw-new").value)
      .then(function () {
        passwordForm.reset();
        toast("Password updated");
      }, function (err) { formError(errEl, err.message); })
      .finally(function () { working(btn, null); });
  });
}
