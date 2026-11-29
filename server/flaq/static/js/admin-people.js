/* The admin console's People page (/admin/people): everyone on the server,
 * searchable, with what an admin can do to each account. Loaded when the
 * page opens; every action updates its row in place. */
import { api, get } from "./api.js";
import { formError } from "./dom.js";
import { newPasswordProblem, working } from "./e2e-form.js";
import { derive } from "./e2e-identity.js";
import { _, lang, ngettext, number } from "./i18n.js";
import { icon } from "./icons.js";
import { avatar, el } from "./people.js";
import { toast, toastError } from "./toast.js";

var list = document.getElementById("admin-people");
// The console has no chat state; the list says whose page it is.
var meId = list ? Number(list.getAttribute("data-me")) : 0;
var people = [];
var dateFmt = new Intl.DateTimeFormat(lang, { dateStyle: "medium" });

function title(u, me) {
  var t = el("span", "manage-title");
  t.appendChild(el("span", "manage-name", u.display_name));
  if (me) t.appendChild(el("span", "chip chip--muted", _("you")));
  if (!u.is_active) t.appendChild(el("span", "chip chip--muted chip--off", _("deactivated")));
  return t;
}

function sub(u) {
  var role = u.is_admin ? _("Admin") : _("Member");
  return el("span", "manage-sub", [role, u.email, _("joined %(date)s", { date: dateFmt.format(new Date(u.created_at)) }),
    ngettext("%(n)s\u00a0message", "%(n)s\u00a0messages", u.messages, { n: number(u.messages) })].join(" · "));
}

function iconAction(name, label, fn) {
  var b = el("button", "iconbtn iconbtn--sm");
  b.type = "button";
  b.setAttribute("aria-label", label);
  b.title = label;
  b.appendChild(icon(name));
  b.addEventListener("click", fn);
  return b;
}

function actions(u, li) {
  var box = el("div", "person-actions");
  // Your own password is changed in the Flaq app, which keeps you signed in.
  if (u.id === meId) return box;
  box.appendChild(iconAction("key", _("Reset password"), function () { openReset(u, li); }));
  box.appendChild(iconAction(u.is_admin ? "shield" : "admin", u.is_admin ? _("Remove admin") : _("Make admin"),
    function () { toggleAdmin(u); }));
  var act = el("button", "btn btn--ghost btn--xs", u.is_active ? _("Deactivate") : _("Reactivate"));
  act.type = "button";
  act.addEventListener("click", function () { setActive(u, !u.is_active); });
  box.appendChild(act);
  return box;
}

function row(u) {
  var li = el("li", "manage-item person" + (u.is_active ? "" : " is-deactivated"));
  li.setAttribute("data-person", u.id);
  li.setAttribute("data-username", u.email);
  var meta = el("div", "manage-meta");
  meta.append(title(u, u.id === meId), sub(u));
  li.append(avatar(u, 34), meta, actions(u, li));
  return li;
}

function redraw(u) {
  var old = list.querySelector('[data-person="' + u.id + '"]');
  if (old) old.replaceWith(row(u));
}

function matches(u, q) {
  return !q || [u.display_name, u.email, u.handle].some(function (s) {
    return (s || "").toLowerCase().indexOf(q) !== -1;
  });
}

function draw() {
  var q = document.getElementById("admin-search").value.trim().toLowerCase();
  var shown = people.filter(function (u) { return matches(u, q); });
  list.replaceChildren.apply(list, shown.map(row));
  document.getElementById("admin-people-empty").hidden = shown.length > 0 || !people.length;
}

export function addPerson(u) {
  people.push(u);
  draw();
}

function toggleAdmin(u) {
  api("/admin/users/" + u.id + "/toggle-admin").then(function (data) {
    u.is_admin = data.is_admin;
    redraw(u);
  }).catch(toastError);
}

function setActive(u, active, quiet) {
  api("/admin/users/" + u.id + "/active", { active: active }).then(function (data) {
    u.is_active = data.active;
    redraw(u);
    if (quiet) return;
    var done = active ? _("Reactivated %(name)s", { name: u.display_name }) : _("Deactivated %(name)s", { name: u.display_name });
    toast(done, _("Undo"), function () {
      setActive(u, !active, true);
    });
  }).catch(toastError);
}

function passwordInput(u) {
  var field = el("input");
  field.type = "text";
  field.autocomplete = "off";
  field.spellcheck = false;
  field.setAttribute("aria-label", _("New password for %(who)s", { who: u.email }));
  field.placeholder = _("New password for %(who)s", { who: u.display_name });
  return field;
}

function submitButton() {
  var b = el("button", "btn btn--primary btn--xs");
  b.type = "submit";
  b.append(el("span", "btn-label", _("Set password")), el("span", "btn-busy"));
  b.lastChild.append(el("span", "btn-busy-text", _("Setting…")));
  b.lastChild.hidden = true;
  return b;
}

// The admin's browser derives the sign-in secret for the person's address;
// the password itself is never sent (docs/ENCRYPTION.md).
async function reset(u, form, field, err) {
  var btn = form.querySelector('[type="submit"]');
  formError(err, newPasswordProblem(field.value));
  if (!err.hidden || btn.disabled) return;
  working(btn, _("Setting…"));
  try {
    var keys = await derive(u.email, field.value);
    await api("/admin/users/" + u.id + "/password", { auth: keys.auth });
    form.remove();
    toast(_("Password reset for %(email)s", { email: u.email }));
  } catch (x) {
    formError(err, x.message);
    working(btn, null);
  }
}

function resetForm(u, li) {
  var form = el("form", "person-reset"), field = passwordInput(u);
  var err = el("p", "form-error");
  err.hidden = true;
  var cancel = el("button", "btn btn--ghost btn--xs", _("Cancel"));
  cancel.type = "button";
  cancel.addEventListener("click", function () { form.remove(); });
  var note = el("p", "hint person-reset-note", _("This signs %(name)s out everywhere. " +
    "When they sign in with the new password, their messages unlock again as soon as another member's app is online.",
    { name: u.display_name }));
  form.append(field, cancel, submitButton(), err, note);
  form.addEventListener("submit", function (e) { e.preventDefault(); reset(u, form, field, err); });
  li.appendChild(form);
  return field;
}

function openReset(u, li) {
  var open = li.querySelector(".person-reset");
  if (open) { open.remove(); return; }
  resetForm(u, li).focus();
}

export function loadPeople() {
  return get("/admin/users").then(function (data) {
    people = data.users;
    list.removeAttribute("aria-busy");
    draw();
    return data;
  });
}

if (list) {
  document.getElementById("admin-search").addEventListener("input", draw);
  // Escape in a reset form closes the form.
  list.addEventListener("keydown", function (e) {
    if (e.key === "Escape" && e.target.closest(".person-reset")) {
      e.stopPropagation();
      e.preventDefault();
      e.target.closest(".person-reset").remove();
    }
  });
}
