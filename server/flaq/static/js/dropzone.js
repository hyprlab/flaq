/* Files dragged onto the conversation or the thread pane, or pasted into a
 * composer, go to that composer's tray ("composer:drop", uploads.js). While
 * files are dragged over a pane, an overlay names where they will go.
 * Files dropped anywhere else are ignored rather than opened by the
 * browser in place of the app. */
import { provide, run } from "./hooks.js";
import { icon } from "./icons.js";
import { convLabel, el } from "./names.js";
import { conv } from "./store.js";
import { toastError } from "./toast.js";

function carriesFiles(e) {
  return !!e.dataTransfer && Array.prototype.indexOf.call(e.dataTransfer.types, "Files") !== -1;
}

function usable(c) {
  return !!c.convId && !c.form.hidden && c.form.offsetParent !== null;
}

function overlay(pane) {
  var box = el("div", "dropzone");
  box.hidden = true;
  box.setAttribute("aria-hidden", "true");
  var card = el("div", "dropzone-card");
  var mark = el("span", "dropzone-icon");
  mark.appendChild(icon("upload"));
  card.append(mark, el("strong", "dropzone-title"), el("span", "dropzone-hint", "Drop files to add them to your message."));
  box.appendChild(card);
  pane.appendChild(box);
  return box;
}

function where(c) {
  var label = convLabel(conv(c.convId));
  return c.threadId ? "Upload to the thread in " + label : "Upload to " + label;
}

// Folders arrive as entries a browser can't read as one file: skip them.
function droppedFiles(dt) {
  var items = Array.prototype.slice.call(dt.items || []);
  var folders = items.filter(function (it) {
    var entry = it.webkitGetAsEntry && it.webkitGetAsEntry();
    return entry && entry.isDirectory;
  });
  if (folders.length) toastError(new Error("Folders can't be uploaded. Compress the folder into a .zip file first."));
  var names = new Set(folders.map(function (it) { return it.getAsFile() && it.getAsFile().name; }));
  return Array.prototype.filter.call(dt.files, function (f) { return !names.has(f.name); });
}

function watchDrops(c) {
  var pane = c.form.closest(".conv-pane, .thread-pane");
  if (!pane) return;
  var box = overlay(pane), depth = 0;
  function hide() { depth = 0; box.hidden = true; pane.classList.remove("is-dropping"); }
  pane.addEventListener("dragenter", function (e) {
    if (!carriesFiles(e) || !usable(c)) return;
    e.preventDefault();
    if (depth++ === 0) {
      box.querySelector(".dropzone-title").textContent = where(c);
      box.hidden = false;
      pane.classList.add("is-dropping");
    }
  });
  pane.addEventListener("dragover", function (e) {
    if (!carriesFiles(e) || !usable(c)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "copy";
  });
  pane.addEventListener("dragleave", function () { if (depth > 0 && --depth === 0) hide(); });
  pane.addEventListener("drop", function (e) {
    if (!carriesFiles(e) || !usable(c)) return;
    e.preventDefault();
    e.stopPropagation();
    hide();
    run("composer:drop", c, droppedFiles(e.dataTransfer));
    c.focus();
  });
  window.addEventListener("dragend", hide);
  window.addEventListener("drop", hide);
}

function stamp() {
  var d = new Date(), pad = function (n) { return String(n).padStart(2, "0"); };
  return d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate()) +
    " at " + pad(d.getHours()) + "." + pad(d.getMinutes()) + "." + pad(d.getSeconds());
}

// A screenshot pasted as "image.png" gets a name that says what it is.
function named(file) {
  if (!/^image\.\w+$/.test(file.name)) return file;
  var ext = file.name.split(".").pop();
  return new File([file], "Pasted image " + stamp() + "." + ext, { type: file.type, lastModified: file.lastModified });
}

// Text wins when there is any, so cells copied from a spreadsheet paste as
// text and not as a picture of them.
function watchPaste(c) {
  c.input.addEventListener("paste", function (e) {
    var data = e.clipboardData;
    if (!data || !data.files || !data.files.length) return;
    if (data.getData("text/plain").trim()) return;
    e.preventDefault();
    run("composer:drop", c, Array.prototype.map.call(data.files, named));
  });
}

provide("composer:tools", function (c) { watchDrops(c); watchPaste(c); });

// A file dropped outside a drop target would replace the app with itself.
["dragover", "drop"].forEach(function (type) {
  window.addEventListener(type, function (e) { if (carriesFiles(e)) e.preventDefault(); });
});
