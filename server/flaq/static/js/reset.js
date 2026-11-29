/* Setting a new password from an emailed link: the server's own page
 * (forgot.py) and a Connect's (connect/src/homes/links.rs), which serves
 * this file too. The sign-in secret is derived here, as the apps derive it,
 * and only that is sent. The password never leaves the browser. */
import { api } from "./api.js";
import { formError } from "./dom.js";
import { canDerive, newPasswordProblem, working } from "./e2e-form.js";
import { derive } from "./e2e-identity.js";
import { _ } from "./i18n.js";

var form = document.querySelector("[data-reset]");

async function setPassword(e) {
  e.preventDefault();
  var error = form.querySelector(".form-error"), btn = form.querySelector('[type="submit"]');
  formError(error, newPasswordProblem(form.elements.password.value, form.elements.confirm.value));
  if (!error.hidden || btn.disabled) return;
  working(btn, _("Setting it…"));
  try {
    canDerive();
    var keys = await derive(form.dataset.email, form.elements.password.value);
    await api(location.pathname, { auth: keys.auth });
    form.hidden = true;
    document.querySelector("[data-done]").hidden = false;
  } catch (err) {
    formError(error, err.message);
  } finally {
    working(btn, null);
  }
}

if (form) form.addEventListener("submit", setPassword);
