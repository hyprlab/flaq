/* New message: choose one person (a direct message), several (a group of up
 * to nine with you), or yourself (a note to self), and open that
 * conversation. The same people always find the same conversation. */
import { api } from "./api.js";
import { closeDialog, onOpen, openDialog } from "./dialogs.js";
import { formError } from "./dom.js";
import { isMe } from "./names.js";
import { peoplePicker } from "./picker.js";
import { remember } from "./restore.js";
import { convPath, go } from "./router.js";
import { state, upsertConv, user } from "./store.js";
import { toastError } from "./toast.js";

var MAX_OTHERS = 8;
var dialog = document.getElementById("newdm-modal");
var picker, start, hint, error;

function others(ids) { return ids.filter(function (id) { return !isMe(id); }); }

function describe(ids) {
  var rest = others(ids);
  if (!ids.length) return ["Choose one person for a direct message, or several for a group.", "Message"];
  if (!rest.length) return ["A place of your own for drafts, to-dos and links.", "Open note to self"];
  if (rest.length > MAX_OTHERS) return [null, "Message"];
  if (rest.length === 1) return ["Only you and " + user(rest[0]).display_name + " can see this conversation.", "Message"];
  return ["A group of " + (rest.length + 1) + ", with you. People can't be added to it later.", "Start group message"];
}

function changed(ids) {
  var said = describe(ids), tooMany = others(ids).length > MAX_OTHERS;
  hint.textContent = said[0] || "";
  hint.hidden = !said[0];
  formError(error, tooMany ? "Group messages hold up to 9 people, you included. Make a private channel for more." : "");
  start.textContent = said[1];
  start.disabled = !ids.length || tooMany;
}

function submit() {
  var ids = picker.chosen();
  if (!ids.length || start.disabled) return;
  start.disabled = true;
  api("/api/v1/dms", { user_ids: others(ids) }).then(function (d) {
    upsertConv(d.conversation);
    closeDialog(dialog);
    go(convPath(d.conversation.id));
  }, function (err) {
    formError(error, err.message);
    start.disabled = false;
  });
}

// Open the dialog with these people already chosen (a group's members, say).
export function newMessage(ids) {
  openDialog("newdm-modal");
  picker.set(ids || []);
}

// Straight to the conversation with these people, without the dialog.
export function messagePeople(ids) {
  return api("/api/v1/dms", { user_ids: others(ids) }).then(function (d) {
    upsertConv(d.conversation);
    go(convPath(d.conversation.id));
    return d.conversation;
  }, toastError);
}

if (dialog) {
  start = dialog.querySelector("[data-start]");
  hint = dialog.querySelector("[data-dm-hint]");
  error = dialog.querySelector(".form-error");
  picker = peoplePicker({
    label: "To",
    placeholder: "To: a name or @handle",
    includeMe: true,
    onChange: changed,
    onEnter: submit
  });
  dialog.querySelector("[data-picker]").appendChild(picker.root);
  start.addEventListener("click", submit);
  picker.input.autofocus = true;   // showModal puts the cursor in it
  onOpen("newdm-modal", function () { picker.set([]); });
  remember("newdm-modal", {
    save: function () { return { ids: picker.chosen() }; },
    restore: function (d, saved) {
      d.showModal();
      picker.set((saved.ids || []).filter(function (id) { return state.users.has(id); }));
      picker.focus();
    }
  });
}
