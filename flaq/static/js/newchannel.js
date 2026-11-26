/* Create a channel: a name (shown as it will be saved: lower case, dashes
 * for spaces), a description, public or private; then, once it exists, an
 * optional step to add people. Either way it ends in the new channel. */
import { api } from "./api.js";
import { closeDialog, onOpen } from "./dialogs.js";
import { formError } from "./dom.js";
import { peoplePicker } from "./picker.js";
import { remember } from "./restore.js";
import { convPath, go } from "./router.js";
import { upsertConv } from "./store.js";

var dialog = document.getElementById("channel-modal");
var VALID = /^[a-z0-9][a-z0-9_-]{0,79}$/;
var named, form, people, picker, created = null;

// As the server saves it (channels.clean_name).
export function channelName(raw) {
  return raw.trim().toLowerCase().replace(/^#+/, "").replace(/\s+/g, "-");
}

function nameProblem(name) {
  if (!name) return "";
  if (/^[-_]/.test(name)) return "Start the name with a letter or a number.";
  if (!VALID.test(name)) return "Use lower-case letters, numbers, dashes and underscores only.";
  return "";
}

function preview() {
  var raw = form.elements.name.value, name = channelName(raw), problem = nameProblem(name);
  var hint = form.querySelector("[data-name-hint]");
  hint.classList.toggle("is-error", !!problem);
  if (problem) hint.textContent = problem;
  else if (name && name !== raw) hint.textContent = "It will be #" + name + ".";
  else hint.textContent = "Names are lower case, with dashes for spaces.";
  form.querySelector("[data-create]").disabled = !name || !!problem;
}

function step(which) {
  named.hidden = which !== "name";
  people.hidden = which !== "people";
}

function finish() {
  var id = created && created.id;
  created = null;
  closeDialog(dialog);
  if (id) go(convPath(id));
}

function create(e) {
  e.preventDefault();
  var btn = form.querySelector("[data-create]"), error = form.querySelector(".form-error");
  if (btn.disabled) return;
  btn.disabled = true;
  api("/api/v1/channels", {
    name: channelName(form.elements.name.value),
    purpose: form.elements.purpose.value,
    private: form.elements.visibility.value === "private"
  }).then(function (d) {
    created = d.conversation;
    upsertConv(created);
    people.querySelector("[data-people-title]").textContent = "Add people to #" + created.name;
    step("people");
    picker.set([]);
    picker.focus();
  }, function (err) {
    formError(error, err.message);
    form.elements.name.focus();
  }).finally(preview);
}

function addPeople() {
  var ids = picker.chosen(), btn = people.querySelector("[data-add]");
  if (!ids.length) return;
  btn.disabled = true;
  api("/api/v1/conversations/" + created.id + "/members", { user_ids: ids }).then(finish, function (err) {
    formError(people.querySelector(".form-error"), err.message);
    btn.disabled = false;
  });
}

function reset(name) {
  created = null;
  form.reset();
  form.elements.name.value = name || "";
  formError(form.querySelector(".form-error"), "");
  formError(people.querySelector(".form-error"), "");
  step("name");
  preview();
}

if (dialog) {
  named = dialog.querySelector('[data-step="name"]');
  form = named.querySelector("form");
  people = dialog.querySelector('[data-step="people"]');
  picker = peoplePicker({
    label: "Add people",
    placeholder: "A name or @handle",
    onChange: function (ids) { people.querySelector("[data-add]").disabled = !ids.length; },
    onEnter: addPeople
  });
  people.querySelector("[data-picker]").appendChild(picker.root);
  form.elements.name.addEventListener("input", function () {
    formError(form.querySelector(".form-error"), "");
    preview();
  });
  form.addEventListener("submit", create);
  people.querySelector("[data-add]").addEventListener("click", addPeople);
  people.querySelector("[data-skip]").addEventListener("click", finish);
  // A channel made, closed without adding anyone, still opens.
  dialog.addEventListener("close", function () { if (created) { var id = created.id; created = null; go(convPath(id)); } });
  onOpen("channel-modal", function (d, name) { reset(name); });
  remember("channel-modal", {
    save: function () {
      return created ? null : { name: form.elements.name.value, purpose: form.elements.purpose.value, visibility: form.elements.visibility.value };
    },
    restore: function (d, saved) {
      if (!saved || saved.name === undefined) return;
      reset(saved.name);
      form.elements.purpose.value = saved.purpose || "";
      form.elements.visibility.value = saved.visibility || "public";
      d.showModal();
    }
  });
}
