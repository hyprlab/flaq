/* Settings > Preferences and Account: compact messages, which key sends,
 * and the password. The theme is theme.js's. A preference applies at once
 * and rolls back with an error if the server refuses it. */
import { api, patch } from "./api.js";
import { formError } from "./dom.js";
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

var passwordForm = document.getElementById("password-form");
if (passwordForm) {
  passwordForm.addEventListener("submit", function (e) {
    e.preventDefault();
    var errEl = document.getElementById("pw-error");
    errEl.hidden = true;
    api("/account/password", {
      current: document.getElementById("pw-current").value,
      new: document.getElementById("pw-new").value
    }).then(function () {
      passwordForm.reset();
      toast("Password updated");
    }).catch(function (err) { formError(errEl, err.message); });
  });
}
