/* The Moderation page (/admin/moderation, moderation.py): unbanning. The
 * lists are drawn on the server; an unban takes its row away. */
import { del } from "./api.js";
import { _ } from "./i18n.js";
import { toast, toastError } from "./toast.js";

var bans = document.getElementById("ban-list");
if (bans) {
  bans.addEventListener("click", function (event) {
    var button = event.target.closest("[data-unban]");
    if (!button) return;
    button.disabled = true;
    del("/api/v1/bans/" + button.dataset.unban).then(function () {
      button.closest("li").remove();
      toast(_("Unbanned. An invite lets them back in."));
    }).catch(function (err) {
      button.disabled = false;
      toastError(err);
    });
  });
}
