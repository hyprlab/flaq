/* The server's own name and icon on the admin console's Server settings
 * page (instance.py): the apps show them to tell servers apart. */
import { api, del, upload } from "./api.js";
import { _ } from "./i18n.js";
import { toast, toastError } from "./toast.js";

var nameInput = document.getElementById("server-name");
var face = document.getElementById("server-icon");

// The icon, or the name's first letter where there is none.
function draw(server) {
  face.textContent = "";
  if (server.icon_url) {
    var img = document.createElement("img");
    img.src = server.icon_url;
    img.alt = "";
    face.appendChild(img);
  } else {
    face.textContent = server.name.charAt(0).toUpperCase();
  }
  document.getElementById("server-icon-remove").hidden = !server.icon_url;
}

function rename() {
  api("/admin/server/name", { name: nameInput.value }).then(function (d) {
    nameInput.value = d.server.name;
    draw(d.server);
    toast(_("Server name saved"));
  }).catch(toastError);
}

function onIcon(e) {
  var picker = e.target, file = picker.files[0], label = document.getElementById("server-icon-label");
  if (!file) return;
  var data = new FormData();
  data.append("file", file);
  label.textContent = _("Uploading…");
  upload("/admin/server/icon", data).then(function (d) { draw(d.server); }).catch(toastError).finally(function () {
    picker.value = "";
    label.textContent = _("Upload an icon");
  });
}

if (nameInput) {
  nameInput.addEventListener("change", rename);
  document.getElementById("server-icon-file").addEventListener("change", onIcon);
  document.getElementById("server-icon-remove").addEventListener("click", function () {
    del("/admin/server/icon").then(function (d) { draw(d.server); toast(_("Icon removed")); }).catch(toastError);
  });
}
