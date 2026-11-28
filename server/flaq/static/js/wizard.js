/* The first-run wizard on /setup: four steps, the admin account, #general
 * and #random created on the third. Loaded only by setup.html. */
import { api } from "./api.js";
import { formError } from "./dom.js";
import { NOT_SECURE, canHoldKeys, newPasswordProblem, secure, working } from "./e2e-form.js";
import { derive, establish } from "./e2e-identity.js";

var steps = Array.prototype.slice.call(document.querySelectorAll(".wiz-step"));
var dots = Array.prototype.slice.call(document.querySelectorAll(".wiz-dot"));
var current = 0;
var made = null;  // the server's answer once the server is set up

function show(n) {
  current = n;
  steps.forEach(function (s, i) { s.classList.toggle("is-active", i === n); });
  dots.forEach(function (d, i) { d.classList.toggle("is-active", i <= n); });
  var focus = steps[n].querySelector("input");
  if (focus) focus.focus();
}

function err(step, message) {
  formError(document.getElementById("wiz-error-" + step), message);
}

document.querySelectorAll("[data-back]").forEach(function (btn) {
  btn.addEventListener("click", function () { show(current - 1); });
});

document.querySelectorAll("[data-next]").forEach(function (btn) {
  btn.addEventListener("click", function () {
    if (current === 0) { show(1); return; }
    if (current === 1) { accountStep(); return; }
    if (current === 2 && !btn.disabled) createServer(btn);
  });
});

// Over plain HTTP the account can't be made, so say so before it is typed.
if (!secure()) {
  err(0, NOT_SECURE);
  document.querySelector('[data-step="0"] [data-next]').disabled = true;
}

function value(id) { return document.getElementById(id).value; }

function accountProblem() {
  if (!value("wiz-name").trim()) return "Enter your full name.";
  if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(value("wiz-email").trim())) return "Enter a valid email address.";
  return newPasswordProblem(value("wiz-password"), value("wiz-confirm"));
}

function accountStep() {
  var problem = accountProblem();
  err(1, problem);
  if (!problem) show(2);
}

// The password never leaves the page: it becomes the sign-in secret, and the
// admin's keys are made and sealed with it (docs/ENCRYPTION.md).
async function createAdmin(open, btn) {
  await canHoldKeys();
  var keys = await derive(value("wiz-email").trim(), value("wiz-password"));
  made = await api("/setup", {
    name: value("wiz-name").trim(),
    username: value("wiz-email").trim(),
    auth: keys.auth,
    registration_open: open,
    max_upload_mb: parseInt(value("wiz-upload"), 10),
    worker_minutes: parseInt(value("wiz-worker"), 10)
  });
  working(btn, "Securing your account…");
  // Should this fail, the server is set up all the same, and the app asks
  // for the password once to finish.
  await establish(made.user_id, made.identity, keys.backupKey).catch(function () {});
}

function finish(open) {
  document.getElementById("wiz-invite").hidden = !open;
  document.getElementById("wiz-invite-open").hidden = !open;
  document.getElementById("wiz-invite-closed").hidden = open;
  show(3);
}

function createServer(btn) {
  var open = document.getElementById("wiz-registration").checked;
  err(2, null);
  if (made) { finish(open); return; }
  working(btn, "Setting up…");
  createAdmin(open, btn).then(function () { finish(open); }, function (e) {
    err(2, e.message);
  }).finally(function () { working(btn, null); });
}

document.getElementById("wiz-copy").addEventListener("click", function () {
  var btn = this;
  navigator.clipboard.writeText(document.getElementById("wiz-invite-url").textContent).then(function () {
    btn.textContent = "Copied";
  }, function () {
    btn.textContent = "Select and copy it";
  });
});

document.getElementById("wiz-finish").addEventListener("click", function () {
  location.href = "/app";
});
