/* Flaq's web client: native ES modules, no dependencies, no build step.
 *
 * boot loads the embedded state; live keeps it current from the socket;
 * the rest draw it. Feature modules plug into the core through hooks.js
 * rather than being imported by it, so each is removed by deleting its
 * file and its line here. router.start() runs last, once every module has
 * subscribed, and draws the first screen; restoreDialogs() then brings back
 * a dialog that was open before a reload.
 */
import "./boot.js";
import "./e2e-store.js";
import "./e2e-open.js";
import "./e2e-unlock.js";
import "./e2e-trust.js";
import "./e2e-safety.js";
import "./e2e-notice.js";
import "./e2e-auth.js";
import "./theme.js";
import "./sidebar.js";
import "./dialogs.js";
import "./settings.js";
import "./settings-profile.js";
import "./settings-account.js";
import "./settings-devices.js";
import "./admin.js";
import "./turnstile.js";
import "./menus.js";
import "./about.js";
import "./socket.js";
import "./live.js";
import "./convlist.js";
import "./me.js";
import "./completions.js";
import "./header.js";
import "./typing.js";
import "./screens.js";
import "./files.js";
import "./emoji.js";
import "./emojipicker.js";
import "./reactions.js";
import "./reactbar.js";
import "./emojisettings.js";
import "./chat.js";
import "./thread.js";
import "./msgactions.js";
import "./notify.js";
import "./notifyprompt.js";
import "./favicon.js";
import "./webpush.js";
import "./idle.js";
import "./memenu.js";
import "./statusdialog.js";
import "./notifysettings.js";
import "./switcher.js";
import "./searchview.js";
import "./panels.js";
import "./shortcuts.js";
import { start } from "./router.js";
import { restoreDialogs } from "./restore.js";

if (document.getElementById("boot")) start();
restoreDialogs();
