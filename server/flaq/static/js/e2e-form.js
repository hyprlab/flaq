/* What every form that takes a password shares: the console's sign-in,
 * setup, and an admin choosing one for someone. The server never sees a
 * password, so its rules are checked here, as the apps check them. */
import { setBusy } from "./api.js";
import { _, ngettext } from "./i18n.js";

var MIN_PASSWORD = 8;
export var NOT_SECURE = _("Flaq can only encrypt on a page opened over HTTPS, and this one was " +
  "opened over plain HTTP. Open Flaq at its https:// address. If the " +
  "server does not have one yet, its admin needs to set up HTTPS first.");

// Browsers offer encryption only to secure pages: HTTPS, or localhost.
export function secure() {
  return window.isSecureContext && !!(window.crypto && crypto.subtle);
}

// A new password's problems, worded for a person; null when it will do.
export function newPasswordProblem(password, confirm) {
  if (password.length < MIN_PASSWORD) {
    return ngettext("Passwords need at least %(n)s character.", "Passwords need at least %(n)s characters.", MIN_PASSWORD);
  }
  if (confirm !== undefined && password !== confirm) return _("Passwords do not match.");
  return null;
}

// Before anything is derived: a page that can. Throws, worded for a person.
export function canDerive() {
  if (!secure()) throw new Error(NOT_SECURE);
}

// A button busy with a step that takes a moment (deriving from a password
// is slow on purpose): a spinner and what is happening. Without a text,
// back to its label.
export function working(btn, text) {
  if (!btn) return;
  setBusy(btn, !!text);
  var label = btn.querySelector(".btn-busy-text");
  if (label && text) label.textContent = text;
}
