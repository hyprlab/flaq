/* Editing a message where it stands: its text becomes a box, Enter saves,
 * Escape puts it back. */
import { toEditable } from "./format.js";
import { edit } from "./outgoing.js";
import { el } from "./names.js";
import { toastError } from "./toast.js";

// within: the list it's edited in (a reply sent to the channel too is drawn
// in both the channel and the thread pane).
export function startEdit(m, within) {
  var row = (within || document).querySelector('.msg[data-id="' + m.id + '"]');
  var body = row && row.querySelector(".msg-body");
  if (!body || row.classList.contains("is-editing")) return;
  row.classList.add("is-editing");
  var box = el("div", "msg-editor");
  var input = el("textarea", "msg-editor-input");
  input.value = toEditable(m.text);
  var hint = el("p", "msg-editor-hint", "Enter to save · Escape to cancel");
  box.append(input, hint);
  body.hidden = true;
  body.after(box);
  input.style.height = Math.min(input.scrollHeight + 2, 320) + "px";
  input.focus();
  input.setSelectionRange(input.value.length, input.value.length);

  function finish() {
    box.remove();
    body.hidden = false;
    row.classList.remove("is-editing");
  }
  input.addEventListener("keydown", function (e) {
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); finish(); }
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      if (input.value.trim() === toEditable(m.text).trim()) { finish(); return; }
      edit(m, input.value).then(finish, toastError);
    }
  });
  input.addEventListener("input", function () {
    input.style.height = "auto";
    input.style.height = Math.min(input.scrollHeight + 2, 320) + "px";
  });
}
