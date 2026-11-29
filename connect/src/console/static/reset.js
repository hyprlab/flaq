/* Setting a new password from an emailed link (connect/src/homes/links.rs):
 * the sign-in secret is derived here, as the apps derive it, and only that
 * is sent. The password never leaves the browser. */
import { api } from "/admin/static/js/api.js";
import { derive } from "/admin/static/js/e2e-identity.js";
import { _, ngettext } from "/admin/static/js/i18n.js";

var SHORTEST = 8;
var form = document.querySelector("[data-reset]");

function problem(password, again) {
  if (password.length < SHORTEST) {
    return ngettext("Passwords need at least %(n)s character.", "Passwords need at least %(n)s characters.", SHORTEST);
  }
  return password === again ? null : _("Passwords do not match.");
}

form.addEventListener("submit", async function (e) {
  e.preventDefault();
  var error = form.querySelector(".form-error");
  var said = problem(form.elements.password.value, form.elements.confirm.value);
  error.hidden = !said;
  error.textContent = said || "";
  if (said) return;
  try {
    var keys = await derive(form.dataset.email, form.elements.password.value);
    await api(location.pathname, { auth: keys.auth });
    form.hidden = true;
    document.querySelector("[data-done]").hidden = false;
  } catch (err) {
    error.textContent = err.message;
    error.hidden = false;
  }
});
