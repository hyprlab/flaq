/* Talking to the server. Every call goes through here, so the CSRF header and
 * the {"error": "..."} convention live in exactly one place. */
import { first, has } from "./hooks.js";

var CSRF = (document.querySelector('meta[name="csrf"]') || {}).content || "";

// Every answer's messages are opened before anyone reads them (e2e-open.js).
function opened(data) { return has("e2e:open") ? first("e2e:open", data) : Promise.resolve(data); }

function send(method, url, body) {
  return request(url, {
    method: method,
    headers: { "Content-Type": "application/json", "X-CSRF": CSRF, "Accept": "application/json" },
    body: JSON.stringify(body || {})
  });
}

export function api(url, body) { return send("POST", url, body); }
export function patch(url, body) { return send("PATCH", url, body); }
export function put(url, body) { return send("PUT", url, body); }
export function del(url, body) { return send("DELETE", url, body); }

// X-CSRF on a GET too: it is what makes the server answer a signed-out call
// with a JSON 401 rather than the sign-in page.
export function get(url) {
  return request(url, { headers: { "X-CSRF": CSRF, "Accept": "application/json" } });
}

// multipart/form-data with progress, which fetch can't report: onProgress(0..1).
// An AbortSignal cancels it; the promise then rejects with err.name "AbortError".
export function upload(url, form, onProgress, signal) {
  return new Promise(function (resolve, reject) {
    var xhr = new XMLHttpRequest();
    xhr.open("POST", url);
    xhr.setRequestHeader("X-CSRF", CSRF);
    xhr.setRequestHeader("Accept", "application/json");
    xhr.upload.onprogress = function (e) { if (e.lengthComputable && onProgress) onProgress(e.loaded / e.total); };
    xhr.onload = function () {
      var data = {};
      try { data = JSON.parse(xhr.responseText); } catch (_) {}
      if (xhr.status >= 200 && xhr.status < 300) resolve(data);
      else reject(new Error(data.error || "The upload failed."));
    };
    xhr.onerror = function () { reject(new Error("Can't reach the server.")); };
    xhr.onabort = function () { reject(new DOMException("The upload was canceled.", "AbortError")); };
    if (signal) signal.addEventListener("abort", function () { xhr.abort(); });
    xhr.send(form);
  });
}

function request(url, opts) {
  return fetch(url, opts).then(function (resp) {
    return resp.json().catch(function () { return {}; }).then(function (data) {
      if (!resp.ok) {
        var err = new Error(data.error || "Something went wrong.");
        err.status = resp.status;
        throw err;
      }
      return opened(data);
    });
  }, function () {
    throw new Error("Can't reach the server.");
  });
}

export function setBusy(btn, busy) {
  if (!btn) return;
  btn.disabled = busy;
  var label = btn.querySelector(".btn-label"), busyEl = btn.querySelector(".btn-busy");
  if (label) label.hidden = busy;
  if (busyEl) busyEl.hidden = !busy;
}
