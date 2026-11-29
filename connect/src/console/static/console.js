/* Flaq Connect's console. Forms and buttons say what they post in data
 * attributes, so no page needs a script of its own:
 *
 *   <form data-post="/admin/login" data-then="/admin">  posts its fields as JSON
 *   data-hash="token"     also sends the page's #fragment, as that field
 *   data-done="Saved"     the toast after it worked (shown after a reload)
 *   <button data-post="/admin/names/ana/suspend">       posts, then reloads
 *   data-confirm="Release?"  needs a second press, for what can't be undone
 *   <input data-filter="servers">  hides the rows of #servers it doesn't match
 *
 * The templates translate what they put in these; this file's own text goes
 * through _() from i18n.js, which reads the page's catalog.
 */
import { api, setBusy } from "/admin/static/js/api.js";
import { _ } from "/admin/static/js/i18n.js";
import { toast, toastError } from "/admin/static/js/toast.js";

var NOTE = "flaq-connect-toast";

function later(message) {
  try { sessionStorage.setItem(NOTE, message); } catch (_) { /* shown now instead */ toast(message); }
}

function afterwards(el, data) {
  if (data && data.link) return showLink(el, data.link);
  if (el.dataset.then) { location.href = el.dataset.then; return; }
  later(el.dataset.done || _("Saved"));
  location.reload();
}

function showLink(form, link) {
  var row = form.querySelector("[data-link]");
  row.querySelector("input").value = link;
  row.hidden = false;
  setBusy(form.querySelector("button[type=submit]"), false);
}

function fields(form) {
  var body = {};
  new FormData(form).forEach(function (value, key) { body[key] = value; });
  if (form.dataset.hash) body[form.dataset.hash] = location.hash.slice(1);
  return body;
}

function submit(form, e) {
  e.preventDefault();
  var error = form.querySelector(".form-error");
  var button = form.querySelector("button[type=submit]");
  var body = fields(form);
  function fail(message) {
    setBusy(button, false);
    if (error) { error.textContent = message; error.hidden = false; } else toastError(new Error(message));
  }
  if (error) error.hidden = true;
  if ("confirm" in body && body.confirm !== body.password) return fail(_("The two passwords aren't the same."));
  delete body.confirm;
  setBusy(button, true);
  api(form.dataset.post, body).then(function (data) { afterwards(form, data); }, function (err) { fail(err.message); });
}

function press(button) {
  if (button.dataset.confirm && !button.dataset.armed) {
    var label = button.textContent;
    button.dataset.armed = "1";
    button.textContent = button.dataset.confirm;
    setTimeout(function () { delete button.dataset.armed; button.textContent = label; }, 3000);
    return;
  }
  button.disabled = true;
  api(button.dataset.post).then(function (data) { afterwards(button, data); }, function (err) {
    button.disabled = false;
    toastError(err);
  });
}

function filter(input) {
  var query = input.value.trim().toLowerCase();
  document.querySelectorAll("#" + input.dataset.filter + " > li").forEach(function (row) {
    row.hidden = query !== "" && row.textContent.toLowerCase().indexOf(query) < 0;
  });
}

function copy(button) {
  var input = button.parentNode.querySelector("input");
  navigator.clipboard.writeText(input.value).then(function () { toast(_("Copied")); }, function () {
    input.select();
  });
}

document.querySelectorAll("form[data-post]").forEach(function (form) {
  form.addEventListener("submit", function (e) { submit(form, e); });
});
document.querySelectorAll("button[data-post]").forEach(function (button) {
  button.addEventListener("click", function () { press(button); });
});
document.querySelectorAll("input[data-filter]").forEach(function (input) {
  input.addEventListener("input", function () { filter(input); });
});
document.querySelectorAll("button[data-copy]").forEach(function (button) {
  button.addEventListener("click", function () { copy(button); });
});

try {
  var note = sessionStorage.getItem(NOTE);
  if (note) { sessionStorage.removeItem(NOTE); toast(note); }
} catch (_) { /* no storage: no note */ }
