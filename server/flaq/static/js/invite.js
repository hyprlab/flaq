/* An invite link's page (/invite/<code>, invites.py): the Copy button
 * beside the address to paste in the app. Without a script the address can
 * still be selected and copied by hand, so the button shows only here. */
import { _ } from "./i18n.js";

var button = document.querySelector("[data-copy]");
var address = document.querySelector("[data-invite-link]");

function said(text) {
  button.querySelector("span").textContent = text;
  setTimeout(function () { button.querySelector("span").textContent = _("Copy"); }, 2000);
}

if (button && navigator.clipboard) {
  button.hidden = false;
  button.addEventListener("click", function () {
    navigator.clipboard.writeText(address.textContent.trim()).then(function () { said(_("Copied")); },
      function () { said(_("Select it and copy it by hand")); });
  });
}
