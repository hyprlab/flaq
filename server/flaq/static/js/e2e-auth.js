/* The admin console's sign-in (/admin/login): the password is turned into
 * the sign-in secret here, in the page, and only that secret is sent
 * (docs/ENCRYPTION.md). Deriving takes a moment by design (it is what makes
 * a password slow to guess), so the button says so and spins meanwhile. */
import { api } from "./api.js";
import { formError } from "./dom.js";
import { canDerive, working } from "./e2e-form.js";
import { derive } from "./e2e-identity.js";
import { _ } from "./i18n.js";

function field(form, name) {
  var el = form.querySelector('[name="' + name + '"]');
  return el ? el.value : "";
}

function challenge(form) {
  if (!form.querySelector(".cf-turnstile") || field(form, "cf-turnstile-response")) return null;
  return _("Wait for the check above to finish, then try again.");
}

// A challenge answer is good for one try: a refused sign-in needs a new one.
function resetChallenge(form) {
  var widget = form.querySelector(".cf-turnstile");
  if (widget && window.turnstile) window.turnstile.reset(widget);
}

async function signIn(form) {
  canDerive();
  var keys = await derive(field(form, "username"), field(form, "password"));
  var signed = await api("/admin/login" + location.search, {
    username: field(form, "username").trim(),
    auth: keys.auth,
    remember: !!(form.querySelector('[name="remember"]') || {}).checked,
    "cf-turnstile-response": field(form, "cf-turnstile-response")
  });
  return signed.redirect || "/admin";
}

async function submit(form, error) {
  var btn = form.querySelector('[type="submit"]');
  if (btn.disabled) return;
  var why = challenge(form);
  formError(error, why);
  if (why) return;
  working(btn, _("Signing in…"));
  try {
    location.assign(await signIn(form));
  } catch (err) {
    working(btn, null);
    formError(error, err.message);
    resetChallenge(form);
    var password = form.querySelector('[name="password"]');
    if (err.status === 401) { password.focus(); password.select(); }
  }
}

var form = document.querySelector(".auth-form[data-e2e]");
if (form && !form.dataset.ready) {
  var error = form.querySelector(".form-error");
  form.dataset.ready = "1";
  form.addEventListener("submit", function (e) {
    e.preventDefault();
    submit(form, error);
  });
  form.addEventListener("input", function () { if (!error.hidden) formError(error, null); });
  if (form.dataset.pending) { delete form.dataset.pending; form.requestSubmit(); }
}
