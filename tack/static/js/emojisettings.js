/* Settings > Emoji: adding a custom emoji (an image and a name) and removing
 * one you added, or any as an admin. Removing offers Undo, which adds the
 * same image back under the same name. */
import { del, setBusy, upload } from "./api.js";
import { setCustom } from "./emojidata.js";
import { formError } from "./dom.js";
import { icon } from "./icons.js";
import { el } from "./names.js";
import { emit, on, state, user } from "./store.js";
import { toast, toastError } from "./toast.js";

var form = document.getElementById("emoji-form");

function $(id) { return document.getElementById(id); }

function stored(list) {
  setCustom(list.slice().sort(function (a, b) { return a.name.localeCompare(b.name); }));
  emit("emoji", {});
}

function send(name, file, filename) {
  var data = new FormData();
  data.append("name", name);
  data.append("image", file, filename);
  return upload("/api/v1/emoji", data).then(function (d) {
    stored(state.customEmoji.filter(function (e) { return e.name !== d.emoji.name; }).concat([d.emoji]));
    return d.emoji;
  });
}

function remove(e) {
  fetch(e.url).then(function (resp) { return resp.blob(); }).then(function (blob) {
    return del("/api/v1/emoji/" + encodeURIComponent(e.name)).then(function () {
      stored(state.customEmoji.filter(function (x) { return x.name !== e.name; }));
      toast("Removed :" + e.name + ":.", "Undo", function () {
        send(e.name, blob, e.name + ".webp").catch(toastError);
      });
    });
  }).catch(toastError);
}

function row(e) {
  var r = el("div", "emoji-row");
  var img = el("img");
  img.src = e.url;
  img.alt = "";
  r.appendChild(img);
  var text = el("div", "emoji-row-text");
  text.appendChild(el("span", "emoji-row-name", ":" + e.name + ":"));
  var mine = e.user_id === state.me.id;
  text.appendChild(el("span", "emoji-row-who", e.user_id ? "Added by " + (mine ? "you" : user(e.user_id).display_name) : ""));
  r.appendChild(text);
  if (mine || state.me.is_admin) {
    var b = el("button", "iconbtn iconbtn--sm iconbtn--danger");
    b.type = "button";
    b.setAttribute("aria-label", "Remove :" + e.name + ":");
    b.title = "Remove";
    b.appendChild(icon("delete"));
    b.addEventListener("click", function () { remove(e); });
    r.appendChild(b);
  }
  return r;
}

function draw() {
  var list = $("emoji-list");
  if (!state.customEmoji.length) {
    list.replaceChildren(el("p", "emoji-none", "No custom emoji yet."));
    return;
  }
  list.replaceChildren.apply(list, state.customEmoji.map(row));
}

// A name from the file's: "Party Parrot.gif" -> "party-parrot".
function nameFrom(filename) {
  return filename.replace(/\.[^.]+$/, "").toLowerCase().replace(/[^a-z0-9_+-]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 64);
}

function onFile() {
  var file = $("emoji-image").files[0], preview = $("emoji-preview");
  preview.replaceChildren();
  if (!file) return;
  var img = el("img");
  img.src = URL.createObjectURL(file);
  img.onload = function () { URL.revokeObjectURL(img.src); };
  preview.appendChild(img);
  $("emoji-file-name").textContent = file.name;
  if (!$("emoji-name").value) $("emoji-name").value = nameFrom(file.name);
}

function reset() {
  form.reset();
  $("emoji-preview").replaceChildren();
  $("emoji-file-name").textContent = "PNG, GIF, JPEG or WebP; square works best.";
}

function onSubmit(ev) {
  ev.preventDefault();
  var file = $("emoji-image").files[0], name = $("emoji-name").value.trim(), btn = $("emoji-submit");
  if (!file) { formError($("emoji-error"), "Choose an image for the emoji."); return; }
  formError($("emoji-error"), null);
  setBusy(btn, true);
  send(name, file, file.name).then(reset, function (err) {
    formError($("emoji-error"), err.message);
  }).finally(function () { setBusy(btn, false); });
}

if (form) {
  form.addEventListener("submit", onSubmit);
  $("emoji-image").addEventListener("change", onFile);
  on("emoji", draw);
  on("users", function () { if ($("emoji-list").childElementCount) draw(); });
  draw();
}
