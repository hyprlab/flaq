/* Files as the app holds them: fetched sealed from the server, opened with
 * the key their message carries (docs/ENCRYPTION.md#files), and kept for a
 * while as object URLs so a second look costs nothing. The least recently
 * used are let go, their URLs revoked, past a total size. Saving, opening
 * in a tab and the download button all start here. */
import { openFile } from "./e2e-seal.js";
import { safeType } from "./filekind.js";
import { icon } from "./icons.js";
import { el } from "./names.js";
import { toastError } from "./toast.js";

var CAP = 256 * 1024 * 1024;   // bytes of opened files kept at once
var cache = new Map();         // file id -> {promise, url, bytes}
var held = 0;

// The newest stays, however large: whoever asked for it is about to use it.
function evict(newest) {
  for (var id of cache.keys()) {
    if (held <= CAP) return;
    var entry = cache.get(id);
    if (!entry.url || id === newest) continue;  // still arriving, or just kept
    cache.delete(id);
    held -= entry.bytes;
    URL.revokeObjectURL(entry.url);
  }
}

async function body(resp, onProgress) {
  var total = Number(resp.headers.get("Content-Length")) || 0;
  if (!onProgress || !resp.body || !total) return resp.arrayBuffer();
  var reader = resp.body.getReader(), parts = [], got = 0;
  for (;;) {
    var step = await reader.read();
    if (step.done) break;
    parts.push(step.value);
    got += step.value.length;
    onProgress(Math.min(got / total, 1));
  }
  return new Blob(parts).arrayBuffer();
}

async function fetchOpened(f, onProgress) {
  var resp = await fetch(f.url, { credentials: "same-origin" });
  if (!resp.ok) {
    throw new Error(resp.status === 404 ? "This file is no longer available." : "The file couldn't be downloaded. Try again.");
  }
  var sealed = await body(resp, onProgress);
  try {
    return new Blob([await openFile(sealed, f.key)], { type: safeType(f) });
  } catch (_) {
    throw new Error("This file couldn't be opened. It may have been damaged on the way.");
  }
}

function keep(id, blob) {
  var entry = cache.get(id) || {};
  entry.url = URL.createObjectURL(blob);
  entry.bytes = blob.size;
  entry.promise = Promise.resolve({ blob: blob, url: entry.url });
  cache.set(id, entry);
  held += blob.size;
  evict(id);
  return entry.promise;
}

// {blob, url} for a file entry (id, url, key, mime), opened once and kept.
export function opened(f, onProgress) {
  var entry = cache.get(f.id);
  if (entry) {
    cache.delete(f.id);   // most recently used goes last
    cache.set(f.id, entry);
    return entry.promise;
  }
  entry = { promise: fetchOpened(f, onProgress).then(function (blob) { return keep(f.id, blob); }) };
  cache.set(f.id, entry);
  entry.promise.catch(function () { if (cache.get(f.id) === entry) cache.delete(f.id); });
  return entry.promise;
}

// The object URL of a file already opened, or null.
export function openedUrl(f) { return (cache.get(f.id) || {}).url || null; }

// The sender has the file already: keep it, so their own message needs no download.
export function remember(f, file) {
  if (!cache.has(f.id) && file.size <= CAP / 4) keep(f.id, new Blob([file], { type: safeType(f) }));
}

// Run a fetch on behalf of a button: a spinner in place of its icon while
// it runs, its progress in the tooltip and in data-progress, and any
// failure said in a toast.
export function busyWhile(btn, label, work) {
  if (btn.classList.contains("is-busy")) return Promise.resolve();
  var title = btn.title, mark = btn.querySelector("svg");
  btn.classList.add("is-busy");
  btn.setAttribute("aria-busy", "true");
  btn.title = label + "…";
  if (mark) mark.replaceWith(icon("loading"));
  return work(function (p) {
    btn.dataset.progress = Math.round(p * 100) + "%";
    btn.title = label + "… " + btn.dataset.progress;
  }).catch(toastError).finally(function () {
    btn.classList.remove("is-busy");
    btn.removeAttribute("aria-busy");
    delete btn.dataset.progress;
    btn.title = title;
    if (mark) btn.querySelector("svg").replaceWith(mark);
  });
}

// Save a file under its real name.
export function save(f, onProgress) {
  return opened(f, onProgress).then(function (got) {
    var a = el("a");
    a.href = got.url;
    a.download = f.name || "file";
    document.body.appendChild(a);
    a.click();
    a.remove();
  });
}

// Open a PDF or text file in a tab of its own. The tab is opened at once,
// while the click still counts, and pointed at the file when it is ready.
export function openInTab(f, onProgress) {
  var tab = window.open("", "_blank");
  if (!tab) return save(f, onProgress);
  return opened(f, onProgress).then(function (got) {
    tab.opener = null;
    tab.location.href = got.url;
  }, function (err) { tab.close(); throw err; });
}

// An icon button that saves the file.
export function downloadButton(f, cls) {
  var btn = el("button", "iconbtn iconbtn--sm " + (cls || ""));
  btn.type = "button";
  btn.setAttribute("aria-label", "Download " + f.name);
  btn.title = "Download";
  btn.appendChild(icon("download"));
  btn.addEventListener("click", function () { busyWhile(btn, "Downloading", function (p) { return save(f, p); }); });
  return btn;
}
