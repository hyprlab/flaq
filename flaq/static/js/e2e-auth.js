/* The sign-in and sign-up pages, end-to-end: the password is turned into the
 * sign-in secret here, in the page, and only that secret is sent; the key
 * backup the server answers with is opened with the same password, or a
 * first identity made, before the app opens (docs/ENCRYPTION.md).
 *
 * Deriving takes a moment by design (it is what makes a password slow to
 * guess), so the button says what is happening and spins meanwhile. */
import { api } from "./api.js";
import { formError } from "./dom.js";
import { NO_STORAGE, newPasswordProblem, storageWorks, working } from "./e2e-form.js";
import { derive, establish } from "./e2e-identity.js";

function field(form, name) {
  var el = form.querySelector('[name="' + name + '"]');
  return el ? el.value : "";
}

function challenge(form) {
  if (!form.querySelector(".cf-turnstile") || field(form, "cf-turnstile-response")) return null;
  return "Wait for the check above to finish, then try again.";
}

function problem(form, register) {
  if (register && !field(form, "name").trim()) return "Enter your full name.";
  if (register) return newPasswordProblem(field(form, "password"), field(form, "confirm")) || challenge(form);
  return challenge(form);
}

function body(form, register, auth) {
  var out = { username: field(form, "username").trim(), auth: auth,
              "cf-turnstile-response": field(form, "cf-turnstile-response") };
  if (register) out.name = field(form, "name").trim();
  else out.remember = !!(form.querySelector('[name="remember"]') || {}).checked;
  return out;
}

// A challenge answer is good for one try: a refused sign-in needs a new one.
function resetChallenge(form) {
  var widget = form.querySelector(".cf-turnstile");
  if (widget && window.turnstile) window.turnstile.reset(widget);
}

async function signIn(form, register, btn) {
  if (!(await storageWorks())) throw new Error(NO_STORAGE);
  var keys = await derive(field(form, "username"), field(form, "password"));
  var signed = await api((register ? "/register" : "/login") + location.search, body(form, register, keys.auth));
  working(btn, register ? "Setting up your account…" : "Opening your messages…");
  try {
    await establish(signed.user_id, signed.identity, keys.backupKey);
  } catch (_) {
    // Signed in with the keys not yet open: the app asks for the password once more.
  }
  return signed.redirect || "/app";
}

function failed(form, register, error, err) {
  formError(error, err.message);
  resetChallenge(form);
  var password = form.querySelector('[name="password"]');
  if (err.status === 401 && !register) { password.focus(); password.select(); }
}

async function submit(form, register, error) {
  var btn = form.querySelector('[type="submit"]');
  if (btn.disabled) return;
  var why = problem(form, register);
  formError(error, why);
  if (why) return;
  working(btn, register ? "Creating your account…" : "Signing in…");
  try {
    location.assign(await signIn(form, register, btn));
  } catch (err) {
    working(btn, null);
    failed(form, register, error, err);
  }
}

function bind(form) {
  var error = form.querySelector(".form-error"), register = form.dataset.e2e === "register";
  form.addEventListener("submit", function (e) {
    e.preventDefault();
    submit(form, register, error);
  });
  form.addEventListener("input", function () { if (!error.hidden) formError(error, null); });
  // Sent here with the address filled in (?email=): straight to the password.
  if (!register && field(form, "username")) form.querySelector('[name="password"]').focus();
}

var form = document.querySelector(".auth-form[data-e2e]");
if (form && !form.dataset.ready) {
  form.dataset.ready = "1";
  bind(form);
  if (form.dataset.pending) { delete form.dataset.pending; form.requestSubmit(); }
}
