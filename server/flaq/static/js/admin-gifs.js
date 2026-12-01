/* Server settings > GIFs (gifs.py): the KLIPY API key, tried by the server
 * before it is kept, and turning GIF search off. */
import { api } from "./api.js";
import { formError } from "./dom.js";
import { working } from "./e2e-form.js";
import { _ } from "./i18n.js";
import { toast } from "./toast.js";

var form = document.getElementById("gifs-form");

async function saveKey(key, btn) {
  var error = document.getElementById("gifs-error");
  if (btn.disabled) return;
  formError(error, null);
  working(btn, _("Saving…"));
  try {
    var data = await api("/admin/gifs", { key: key });
    form.elements.key.value = "";
    form.elements.key.placeholder = data.on ? _("Saved. Enter a new one to replace it.") : "";
    document.getElementById("gifs-off").hidden = !data.on;
    toast(data.on ? _("GIF search is on") : _("GIF search is off"));
  } catch (err) {
    formError(error, err.message);
  } finally {
    working(btn, null);
  }
}

if (form) {
  form.addEventListener("submit", function (e) {
    e.preventDefault();
    var key = form.elements.key.value.trim();
    if (key) saveKey(key, form.querySelector('[type="submit"]'));
  });
  document.getElementById("gifs-off").addEventListener("click", function (e) {
    saveKey("", e.currentTarget);
  });
}
