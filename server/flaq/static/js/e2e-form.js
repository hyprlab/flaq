/* What every form that takes a password shares: sign-in, sign-up, setup,
 * unlocking, changing a password, and an admin choosing one for someone.
 * The server never sees a password, so its rules are checked here. */
import { setBusy } from "./api.js";
import { load } from "./e2e-store.js";

export var MIN_PASSWORD = 8;
export var NO_STORAGE = "This browser won't let Flaq keep your keys, which happens in some private windows. " +
  "Open Flaq in a normal window instead.";
export var NOT_SECURE = "Flaq can only encrypt on a page opened over HTTPS, and this one was opened over plain HTTP. " +
  "Open Flaq at its https:// address. If the server doesn't have one yet, its admin needs to set up HTTPS first.";

// Browsers offer encryption only to secure pages: HTTPS, or localhost.
export function secure() {
  return window.isSecureContext && !!(window.crypto && crypto.subtle);
}

// A new password's problems, worded for a person; null when it will do.
export function newPasswordProblem(password, confirm) {
  if (password.length < MIN_PASSWORD) return "Passwords need at least " + MIN_PASSWORD + " characters.";
  if (confirm !== undefined && password !== confirm) return "Passwords don't match.";
  return null;
}

// Before anything is derived or sealed: a page that can encrypt, and a
// browser that will keep the keys (IndexedDB). Throws, worded for a person.
export async function canHoldKeys() {
  if (!secure()) throw new Error(NOT_SECURE);
  var stores = await load("identity", "me").then(function () { return true; }, function () { return false; });
  if (!stores) throw new Error(NO_STORAGE);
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
