/* What every form that takes a password shares: sign-in, sign-up, setup,
 * unlocking, changing a password, and an admin choosing one for someone.
 * The server never sees a password, so its rules are checked here. */
import { setBusy } from "./api.js";
import { load } from "./e2e-store.js";

export var MIN_PASSWORD = 8;
export var NO_STORAGE = "This browser won't let Tack keep your keys, which happens in some private windows. " +
  "Open Tack in a normal window instead.";

// A new password's problems, worded for a person; null when it will do.
export function newPasswordProblem(password, confirm) {
  if (password.length < MIN_PASSWORD) return "Passwords need at least " + MIN_PASSWORD + " characters.";
  if (confirm !== undefined && password !== confirm) return "Passwords don't match.";
  return null;
}

// Keys are kept in IndexedDB; a browser that refuses it can't hold them.
export function storageWorks() {
  return load("identity", "me").then(function () { return true; }, function () { return false; });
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
