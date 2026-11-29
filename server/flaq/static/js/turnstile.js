/* Settings > Security: Cloudflare Turnstile.
 *
 * Turning it on (or changing its keys) goes through a real challenge
 * rendered with the new site key; the server saves the keys only if
 * Cloudflare accepts the answer with the new secret. A wrong pair saved
 * blindly would lock everyone out of sign-in. */
import { api, setBusy } from "./api.js";
import { formError } from "./dom.js";
import { _ } from "./i18n.js";
import { toast, toastError } from "./toast.js";

var tsForm = document.getElementById("ts-form");
var tsScript = null;
var tsWidget = null;

function loadTurnstile() {
  if (window.turnstile) return Promise.resolve(window.turnstile);
  if (!tsScript) {
    tsScript = new Promise(function (resolve, reject) {
      var s = document.createElement("script");
      s.src = "https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit";
      s.async = true;
      s.onload = function () { resolve(window.turnstile); };
      s.onerror = function () {
        tsScript = null;
        reject(new Error(_("Could not load Cloudflare's challenge. Check the server's connection.")));
      };
      document.head.appendChild(s);
    });
  }
  return tsScript;
}

// The widget's own failure codes, for the ones an admin can act on.
function turnstileWidgetError(code) {
  code = String(code || "");
  if (code.indexOf("1101") === 0) return _("Cloudflare does not recognize that site key.");
  if (code === "110200") return _("This address is not in the widget's hostname list. Add %(host)s to it in the Cloudflare dashboard.", { host: location.hostname });
  if (code.indexOf("300") === 0 || code.indexOf("600") === 0) return _("The challenge failed in this browser (error %(code)s). Try again.", { code: code });
  return _("The challenge failed to load (error %(code)s).", { code: code });
}

function setTurnstileStatus(status) {
  var chip = document.getElementById("ts-chip");
  // Translators: whether Turnstile is turned on.
  chip.textContent = status.on ? _("On") : _("Off");
  chip.classList.toggle("chip--muted", !status.on);
  document.getElementById("ts-status-text").textContent = status.on
    ? (status.source === "environment"
        ? _("From the TURNSTILE_SITE_KEY and TURNSTILE_SECRET_KEY environment variables. Keys saved here take over from them.")
        : _("The admin console's sign-in shows a challenge."))
    : _("The admin console's sign-in has no challenge.");
  document.getElementById("ts-off").hidden = !status.on;
  tsForm.querySelector("#ts-verify .btn-label").textContent =
    status.on ? _("Verify and save the keys") : _("Verify and turn on");
  var secret = document.getElementById("ts-secret");
  secret.value = "";
  secret.placeholder = status.secret_hint
    ? _("Saved, ends in %(hint)s. Leave empty to keep it.", { hint: status.secret_hint })
    : _("From the same widget");
  tsForm.setAttribute("data-has-secret", status.secret_hint ? "1" : "0");
}

function clearTurnstileWidget() {
  if (tsWidget !== null && window.turnstile) window.turnstile.remove(tsWidget);
  tsWidget = null;
  document.getElementById("ts-challenge").hidden = true;
}

function showTsError(message) { formError(document.getElementById("ts-error"), message); }

function verifyButton() { return document.getElementById("ts-verify"); }

// Remove, not reset: a reset widget passes again by itself and would
// resubmit the same wrong keys in a loop.
function failed(message) {
  showTsError(message);
  clearTurnstileWidget();
  setBusy(verifyButton(), false);
}

function saveKeys(siteKey, secretKey, token) {
  api("/admin/turnstile", { site_key: siteKey, secret_key: secretKey, token: token })
    .then(function (data) {
      clearTurnstileWidget();
      setTurnstileStatus(data.status);
      setBusy(verifyButton(), false);
      toast(_("Turnstile is on"));
    })
    .catch(function (err) { failed(err.message); });
}

function renderChallenge(turnstile, siteKey, secretKey) {
  clearTurnstileWidget();
  document.getElementById("ts-challenge").hidden = false;
  tsWidget = turnstile.render("#ts-widget", {
    sitekey: siteKey,
    theme: document.documentElement.getAttribute("data-theme") === "dark" ? "dark" : "light",
    callback: function (token) { saveKeys(siteKey, secretKey, token); },
    "error-callback": function (code) {
      failed(turnstileWidgetError(code));
      return true;   // handled: don't let the widget retry on its own
    },
    "expired-callback": function () { failed(_("The challenge expired. Press the button again.")); }
  });
}

function onSubmit(e) {
  e.preventDefault();
  showTsError("");
  var siteKey = document.getElementById("ts-site").value.trim();
  var secretKey = document.getElementById("ts-secret").value.trim();
  if (!siteKey) { showTsError(_("Enter the site key.")); return; }
  if (!secretKey && tsForm.getAttribute("data-has-secret") !== "1") {
    showTsError(_("Enter the secret key.")); return;
  }
  setBusy(verifyButton(), true);
  loadTurnstile().then(function (turnstile) {
    renderChallenge(turnstile, siteKey, secretKey);
  }).catch(function (err) {
    showTsError(err.message);
    setBusy(verifyButton(), false);
  });
}

if (tsForm) {
  tsForm.addEventListener("submit", onSubmit);
  document.getElementById("ts-off").addEventListener("click", function () {
    showTsError("");
    clearTurnstileWidget();
    api("/admin/turnstile/disable").then(function (data) {
      setTurnstileStatus(data.status);
      toast(_("Turnstile is off"));
    }).catch(toastError);
  });
}
