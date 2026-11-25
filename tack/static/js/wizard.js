/* The first-run wizard on /setup: four steps, the admin account, #general
 * and #random created on the third. Loaded only by setup.html. */
import { setBusy } from "./api.js";
import { formError } from "./dom.js";

var CSRF = document.querySelector('meta[name="csrf"]').content;
var steps = Array.prototype.slice.call(document.querySelectorAll(".wiz-step"));
var dots = Array.prototype.slice.call(document.querySelectorAll(".wiz-dot"));
var current = 0;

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

// Not api.js's request(): that one words a lost connection and a reply
// that isn't JSON differently, which would change what the wizard says.
function post(url, body) {
  return fetch(url, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-CSRF": CSRF },
    body: JSON.stringify(body)
  }).then(function (resp) {
    return resp.json().then(function (data) {
      if (!resp.ok) throw new Error(data.error || "Something went wrong.");
      return data;
    });
  });
}

document.querySelectorAll("[data-back]").forEach(function (btn) {
  btn.addEventListener("click", function () { show(current - 1); });
});

document.querySelectorAll("[data-next]").forEach(function (btn) {
  btn.addEventListener("click", function () {
    if (current === 0) { show(1); return; }
    if (current === 1) { accountStep(); return; }
    if (current === 2) createWorkspace(btn);
  });
});

function value(id) { return document.getElementById(id).value; }

function accountProblem() {
  if (!value("wiz-name").trim()) return "Enter your full name.";
  if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(value("wiz-email").trim())) return "Enter a valid email address.";
  if (value("wiz-password").length < 8) return "Passwords need at least 8 characters.";
  if (value("wiz-password") !== value("wiz-confirm")) return "Passwords don't match.";
  return null;
}

function accountStep() {
  var problem = accountProblem();
  err(1, problem);
  if (!problem) show(2);
}

function createWorkspace(btn) {
  var open = document.getElementById("wiz-registration").checked;
  err(2, null);
  setBusy(btn, true);
  post("/setup", {
    name: value("wiz-name").trim(),
    username: value("wiz-email").trim(),
    password: value("wiz-password"),
    registration_open: open,
    max_upload_mb: parseInt(value("wiz-upload"), 10),
    worker_minutes: parseInt(value("wiz-worker"), 10)
  }).then(function () {
    document.getElementById("wiz-invite").hidden = !open;
    document.getElementById("wiz-invite-open").hidden = !open;
    document.getElementById("wiz-invite-closed").hidden = open;
    show(3);
  }).catch(function (e) {
    err(2, e.message);
  }).finally(function () { setBusy(btn, false); });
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
  location.href = "/";
});
