/* The People page's invite links (/admin/people, invites.py): making one,
 * the links not revoked with their uses and expiry, copying a link, and
 * revoking one, with Undo. */
import { api, get } from "./api.js";
import { formError } from "./dom.js";
import { working } from "./e2e-form.js";
import { _, lang, ngettext, number } from "./i18n.js";
import { el } from "./people.js";
import { toast, toastError } from "./toast.js";

var list = document.getElementById("invite-list");
var form = document.getElementById("invite-new");
var toggle = document.getElementById("invite-toggle");
var invites = [];
var whenFmt = new Intl.DateTimeFormat(lang, { dateStyle: "medium", timeStyle: "short" });
var STATE = { expired: _("expired"), used_up: _("used up") };

function uses(inv) {
  if (inv.max_uses === null) return ngettext("%(n)s use", "%(n)s uses", inv.uses, { n: number(inv.uses) });
  return ngettext("%(n)s of %(max)s use", "%(n)s of %(max)s uses", inv.max_uses,
    { n: number(inv.uses), max: number(inv.max_uses) });
}

function expiry(inv) {
  if (!inv.expires_at) return _("never expires");
  var when = whenFmt.format(new Date(inv.expires_at));
  return inv.state === "expired" ? _("expired %(when)s", { when: when }) : _("expires %(when)s", { when: when });
}

function sub(inv) {
  var parts = [uses(inv), expiry(inv)];
  if (inv.created_by_name) parts.push(_("made by %(name)s", { name: inv.created_by_name }));
  return el("span", "manage-sub", parts.join(" · "));
}

function button(label, fn) {
  var b = el("button", "btn btn--ghost btn--xs", label);
  b.type = "button";
  b.addEventListener("click", fn);
  return b;
}

function linkRow(inv) {
  var box = el("div", "invite-row invite-link"), field = el("input");
  field.readOnly = true;
  field.value = inv.link;
  field.spellcheck = false;
  field.setAttribute("aria-label", _("Invite link"));
  field.addEventListener("focus", function () { field.select(); });
  box.append(field, button(_("Copy"), function () {
    navigator.clipboard.writeText(inv.link).then(function () { toast(_("Invite link copied")); }, toastError);
  }), button(_("Revoke"), function () { revoke(inv, true); }));
  return box;
}

function row(inv) {
  var li = el("li", "manage-item invite" + (inv.state === "usable" ? "" : " is-spent"));
  li.setAttribute("data-invite", inv.id);
  var meta = el("div", "manage-meta"), title = el("span", "manage-title");
  title.appendChild(el("span", "manage-name", inv.label || _("Invite link")));
  if (STATE[inv.state]) title.appendChild(el("span", "chip chip--muted chip--off", STATE[inv.state]));
  meta.append(title, sub(inv));
  li.append(meta, linkRow(inv));
  return li;
}

function draw() {
  list.replaceChildren.apply(list, invites.map(row));
  list.removeAttribute("aria-busy");
  document.getElementById("invite-empty").hidden = invites.length > 0;
}

function revoke(inv, revoked) {
  api("/admin/invites/" + inv.id + "/revoke", { revoked: revoked }).then(function (data) {
    invites = invites.filter(function (i) { return i.id !== inv.id; });
    if (!revoked) invites = [data.invite].concat(invites).sort(function (a, b) { return b.id - a.id; });
    draw();
    if (revoked) toast(_("Invite link revoked"), _("Undo"), function () { revoke(inv, false); });
  }).catch(toastError);
}

function open(show) {
  form.hidden = !show;
  toggle.setAttribute("aria-expanded", String(show));
  formError(document.getElementById("in-error"), null);
  if (show) document.getElementById("in-label").focus();
  else form.reset();
}

function body() {
  var days = document.getElementById("in-days").value, max = document.getElementById("in-uses").value;
  return { label: document.getElementById("in-label").value, days: days ? Number(days) : null,
    max_uses: max ? Number(max) : null };
}

async function create(e) {
  e.preventDefault();
  var btn = form.querySelector('[type="submit"]');
  if (btn.disabled) return;
  working(btn, _("Creating…"));
  try {
    var data = await api("/admin/invites", body());
    invites.unshift(data.invite);
    draw();
    open(false);
  } catch (err) {
    formError(document.getElementById("in-error"), err.message);
  } finally {
    working(btn, null);
  }
}

if (list) {
  toggle.addEventListener("click", function () { open(form.hidden); });
  document.getElementById("in-cancel").addEventListener("click", function () { open(false); });
  form.addEventListener("submit", create);
  get("/admin/invites").then(function (data) { invites = data.invites; draw(); }).catch(toastError);
}
