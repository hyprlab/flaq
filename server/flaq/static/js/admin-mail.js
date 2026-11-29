/* Server settings > Email (mail.py): the mail server, saved with its
 * button, and a test message to the admin through it. */
import { api } from "./api.js";
import { formError } from "./dom.js";
import { working } from "./e2e-form.js";
import { _ } from "./i18n.js";
import { toast } from "./toast.js";

var form = document.getElementById("mail-form");

function shown(mail) {
  form.elements.password.value = "";
  form.elements.password.placeholder = mail.has_password ? _("Saved. Leave it empty to keep it.") : "";
  document.getElementById("mail-links-address").textContent = mail.links;
  document.getElementById("mail-links").hidden = !mail.links;
  document.getElementById("mail-test").hidden = !mail.host;
}

async function busy(btn, text, step) {
  var error = document.getElementById("mail-error");
  if (btn.disabled) return;
  formError(error, null);
  working(btn, text);
  try {
    await step();
  } catch (err) {
    formError(error, err.message);
  } finally {
    working(btn, null);
  }
}

function save(e) {
  e.preventDefault();
  var body = {};
  ["host", "port", "security", "username", "password", "from"].forEach(function (name) {
    body[name] = form.elements[name].value;
  });
  return busy(form.querySelector('[type="submit"]'), _("Saving…"), async function () {
    shown((await api("/admin/mail", body)).mail);
    toast(_("Mail server saved"));
  });
}

function test() {
  return busy(document.getElementById("mail-test"), _("Sending…"), async function () {
    await api("/admin/mail/test");
    toast(_("Test message sent"));
  });
}

if (form) {
  form.addEventListener("submit", save);
  document.getElementById("mail-test").addEventListener("click", test);
}
