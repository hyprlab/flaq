/* Files attached in the composer: the attach button, the tray above the
 * text, and the uploads behind it. Each file uploads the moment it is
 * added, with its progress in the tray; it can be cancelled or removed, and
 * a failure shows the server's reason. The tray belongs to the
 * conversation or thread it was filled in, like the draft. Sending waits for
 * uploads still running ("composer:busy"), and a send that fails puts its
 * files back ("composer:unsent"). Dropped and pasted files arrive through
 * "composer:drop" (dropzone.js). */
import { del, upload } from "./api.js";
import { describe, formatSize, swatch } from "./filekind.js";
import { provide } from "./hooks.js";
import { icon } from "./icons.js";
import { el } from "./names.js";
import { state } from "./store.js";
import { toastError } from "./toast.js";

var MAX_FILES = 10;   // messaging.MAX_FILES
var trays = new WeakMap();   // composer -> {items, stash}

function trayOf(c) {
  if (!trays.has(c)) trays.set(c, { items: [], stash: [] });
  return trays.get(c);
}

function current(c) {
  var key = c.key();
  return trayOf(c).items.filter(function (it) { return it.key === key; });
}

function limitBytes() { return (state.limits.upload_mb || 1024) * 1024 * 1024; }

function refusal(c, files) {
  var room = MAX_FILES - current(c).length;
  if (files.length > room) toastError(new Error("A message can carry up to " + MAX_FILES + " files."));
  return files.slice(0, Math.max(room, 0)).filter(function (f) {
    if (f.size <= limitBytes()) return true;
    toastError(new Error(f.name + " is " + formatSize(f.size) + ". Files are limited to " +
      state.limits.upload_mb + " MB on this server."));
    return false;
  });
}

function add(c, files) {
  refusal(c, Array.prototype.slice.call(files || [])).forEach(function (file) {
    var it = { key: c.key(), file: file, status: "uploading", progress: 0, composer: c };
    if (/^image\//.test(file.type)) it.preview = URL.createObjectURL(file);
    trayOf(c).items.push(it);
    start(it);
  });
  draw(c);
}

function start(it) {
  var form = new FormData();
  form.append("file", it.file, it.file.name);
  it.ctrl = new AbortController();
  it.status = "uploading";
  it.progress = 0;
  it.done = upload("/api/v1/files", form, function (p) { it.progress = p; paint(it); }, it.ctrl.signal)
    .then(function (d) { it.data = d.file; it.status = "done"; }, function (err) {
      if (err.name === "AbortError") return;
      it.status = "failed";
      it.error = err.message;
    })
    .then(function () { paint(it); });
}

function forget(it) {
  if (it.preview) URL.revokeObjectURL(it.preview);
}

function remove(it) {
  var t = trayOf(it.composer);
  t.items = t.items.filter(function (x) { return x !== it; });
  if (it.status === "uploading") it.ctrl.abort();
  if (it.status === "done") del("/api/v1/files/" + it.data.id).catch(function () {});
  forget(it);
  draw(it.composer);
  it.composer.focus();
}

function meta(it) {
  if (it.status === "failed") return it.error;
  if (it.status === "uploading") return "Uploading… " + Math.round(it.progress * 100) + "%";
  return describe({ name: it.file.name, size: it.file.size, kind: "" });
}

function build(it) {
  var node = el("div", "upl");
  node.title = it.file.name;
  if (it.preview) {
    var img = el("img", "upl-thumb");
    img.src = it.preview;
    img.alt = "";
    node.appendChild(img);
  } else {
    node.appendChild(swatch({ name: it.file.name, kind: (it.file.type || "").split("/")[0] }, "upl-swatch"));
  }
  var text = el("div", "upl-text");
  text.appendChild(el("span", "upl-name", it.file.name));
  text.appendChild(el("span", "upl-meta"));
  node.appendChild(text);
  var bar = el("div", "upl-bar");
  bar.appendChild(el("i"));
  node.appendChild(bar);
  var x = el("button", "upl-remove");
  x.type = "button";
  x.appendChild(icon("close"));
  x.addEventListener("click", function () { remove(it); });
  node.appendChild(x);
  return node;
}

function paint(it) {
  var node = it.node || (it.node = build(it));
  node.classList.toggle("upl--tile", !!it.preview && it.status !== "failed");
  node.classList.toggle("is-uploading", it.status === "uploading");
  node.classList.toggle("is-failed", it.status === "failed");
  node.querySelector(".upl-meta").textContent = meta(it);
  node.querySelector(".upl-bar i").style.width = Math.round(it.progress * 100) + "%";
  var x = node.querySelector(".upl-remove");
  var label = (it.status === "uploading" ? "Cancel upload of " : "Remove ") + it.file.name;
  x.setAttribute("aria-label", label);
  x.title = it.status === "uploading" ? "Cancel" : "Remove";
}

function draw(c) {
  var tray = c.form.querySelector(".composer-tray"), items = current(c);
  items.forEach(paint);
  tray.replaceChildren.apply(tray, items.map(function (it) { return it.node; }));
  tray.hidden = !items.length;
  c.form.classList.toggle("has-files", items.length > 0);
}

// Send only once every file is up; a failed one has to be removed first.
function busy(c) {
  var items = current(c);
  var failed = items.some(function (it) { return it.status === "failed"; });
  if (failed) {
    toastError(new Error("A file didn't upload. Remove it, then send again."));
    return Promise.resolve(false);
  }
  var running = items.filter(function (it) { return it.status === "uploading"; });
  if (!running.length) return null;
  c.form.classList.add("is-waiting");
  return Promise.all(running.map(function (it) { return it.done; })).then(function () {
    c.form.classList.remove("is-waiting");
    return true;
  });
}

function sent(c) {
  var t = trayOf(c), key = c.key();
  var going = t.items.filter(function (it) { return it.key === key; });
  t.items = t.items.filter(function (it) { return it.key !== key; });
  var stash = t.stash.concat(going), keep = MAX_FILES * 2;
  stash.slice(0, -keep).forEach(forget);
  t.stash = stash.slice(-keep);
  draw(c);
}

function unsent(c, ids) {
  var t = trayOf(c);
  var back = t.stash.filter(function (it) { return it.data && ids.indexOf(it.data.id) !== -1; });
  t.stash = t.stash.filter(function (it) { return back.indexOf(it) === -1; });
  t.items = t.items.concat(back);
  draw(c);
}

function tools(c) {
  var input = el("input");
  input.type = "file";
  input.multiple = true;
  input.hidden = true;
  input.className = "composer-file";
  var btn = el("button", "iconbtn iconbtn--sm composer-attach");
  btn.type = "button";
  btn.setAttribute("aria-label", "Attach files");
  btn.title = "Attach files";
  btn.appendChild(icon("attach"));
  btn.addEventListener("click", function () { input.click(); });
  input.addEventListener("change", function () { add(c, input.files); input.value = ""; c.focus(); });
  c.form.querySelector(".composer-tools").append(btn, input);
}

provide("composer:tools", tools);
provide("composer:drop", add);
provide("composer:target", draw);
provide("composer:busy", busy);
provide("composer:files", function (c) {
  return current(c).filter(function (it) { return it.status === "done"; }).map(function (it) { return it.data.id; });
});
provide("composer:sent", sent);
provide("composer:unsent", unsent);
