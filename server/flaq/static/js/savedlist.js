/* Saved, /saved: the messages you saved for later, newest saved first,
 * each with where it is and Remove (with Undo). Saving or unsaving on any
 * device shows here at once (the "saved" store event). */
import { api, del, get } from "./api.js";
import { provide } from "./hooks.js";
import { icon } from "./icons.js";
import { renderMessage } from "./message.js";
import { convLabel, el } from "./names.js";
import { convPath } from "./router.js";
import { conv, emit, state } from "./store.js";
import { ago } from "./timefmt.js";
import { toast, toastError } from "./toast.js";
import { emptyState, jumpable, loading, showing, viewShell, whileShowing } from "./viewkit.js";

var view = null;   // {shell, list, items}

function setSaved(id, saved) {
  return (saved ? api : del)("/api/v1/messages/" + id + "/save").then(function () {
    if (saved) state.saved.add(id); else state.saved.delete(id);
    emit("saved", { message_id: id, saved: saved });
  });
}

function unsave(item) {
  setSaved(item.message.id, false).then(function () {
    toast("Removed from saved.", "Undo", function () { setSaved(item.message.id, true).catch(toastError); });
  }, toastError);
}

function removeButton(item) {
  var b = el("button", "iconbtn iconbtn--sm saved-remove");
  b.type = "button";
  b.title = "Remove from saved";
  b.setAttribute("aria-label", "Remove from saved");
  b.appendChild(icon("bookmark-filled"));
  b.addEventListener("click", function () { unsave(item); });
  return b;
}

function card(item) {
  var m = item.message, box = el("article", "saved-item");
  box.setAttribute("data-saved", m.id);
  box.setAttribute("data-conv-id", m.conversation_id);
  var head = el("div", "act-label");
  head.appendChild(el("span", null, (m.thread_id ? "Thread in " : "In ") + (convLabel(conv(m.conversation_id)) || "a conversation you left")));
  head.appendChild(el("span", "act-when", "Saved " + ago(item.saved_at)));
  head.appendChild(removeButton(item));
  box.append(head, renderMessage(m, { inThread: true }));
  return jumpable(box, m, m.thread_id ? convPath(m.conversation_id, m.thread_id) : null);
}

function draw() {
  var items = view.items.filter(function (i) { return state.saved.has(i.message.id); });
  view.shell.sub.textContent = items.length ? items.length + (items.length === 1 ? " message" : " messages") : "";
  if (!items.length) {
    view.list.replaceChildren(emptyState("Nothing saved yet.",
      "Save a message from its toolbar to keep it here for later. Only you can see what you've saved."));
    return;
  }
  var list = el("div", "act-list");
  items.forEach(function (i) { list.appendChild(card(i)); });
  view.list.replaceChildren(list);
}

function load() {
  return get("/api/v1/saved").then(function (d) {
    if (!view || !showing("saved")) return;
    view.items = d.items;
    draw();
  }, function (err) {
    if (view) view.list.replaceChildren(emptyState("Saved messages couldn't be loaded.", err.message));
  });
}

function open(root) {
  var shell = viewShell(root, "Saved");
  view = { shell: shell, list: el("div", "panel-list"), items: [] };
  shell.body.appendChild(view.list);
  loading(view.list, "Loading saved messages…");
  load();
}

// Unsaved: drop it at once. Saved (here or elsewhere): fetch, to have the message.
function onSaved(d) {
  if (!view) return;
  if (d && d.saved === false) draw();
  else load();
}

provide("view:saved", open);
whileShowing("saved", ["saved"], onSaved);
whileShowing("saved", ["resync"], load);
