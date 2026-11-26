/* The About tab of a conversation's details. A channel: its name (renamed
 * by its owner or an admin), topic and description (edited by anyone in
 * it), who made it and when, and Join, Leave, Archive or Unarchive. A direct
 * message: the person. A group: who is in it. Both: Close conversation. */
import { patch } from "./api.js";
import {
  canLeave, canManage, closeConversation, isChannel, join, leave
} from "./convactions.js";
import { closeDialog } from "./dialogs.js";
import { formError } from "./dom.js";
import { convLabel, dmPartner, el, isMe } from "./names.js";
import { channelName } from "./newchannel.js";
import { profileBlock } from "./profile.js";
import { upsertConv, user } from "./store.js";
import { toast, toastError } from "./toast.js";

var dateFmt = new Intl.DateTimeFormat(undefined, { year: "numeric", month: "long", day: "numeric" });

function save(c, change) {
  return patch("/api/v1/conversations/" + c.id, change).then(function (d) { upsertConv(d.conversation); });
}

function linkButton(label, fn) {
  var b = el("button", "linkbtn", label);
  b.type = "button";
  b.addEventListener("click", fn);
  return b;
}

// One line of the card: a label, its value, and Edit if it may be changed.
function field(spec) {
  var row = el("div", "about-row"), head = el("div", "about-row-head");
  head.appendChild(el("span", "field-label", spec.label));
  row.appendChild(head);
  var value = el("p", "about-value" + (spec.value ? "" : " is-empty"), spec.value ? spec.prefix + spec.value : spec.empty);
  row.appendChild(value);
  if (spec.save) head.appendChild(linkButton("Edit", function () { editor(row, spec); }));
  return row;
}

function editorKeys(e, done, cancel) {
  if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); cancel(); }
  else if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); done(); }
}

function editor(row, spec) {
  var form = el("div", "about-edit field"), input = el(spec.long ? "textarea" : "input");
  var error = el("p", "form-error");
  input.value = spec.value || "";
  input.maxLength = spec.max || 250;
  input.setAttribute("aria-label", spec.label);
  error.hidden = true;
  var hint = spec.normalize ? el("p", "hint") : null;
  var actions = el("div", "panel-actions");
  var cancel = linkButton("Cancel", function () { row.replaceWith(field(spec)); });
  var ok = el("button", "btn btn--primary btn--xs", "Save");
  ok.type = "button";
  function done() {
    var v = spec.normalize ? spec.normalize(input.value) : input.value.trim();
    ok.disabled = true;
    spec.save(v).then(function () { row.replaceWith(field(Object.assign({}, spec, { value: v }))); }, function (err) {
      formError(error, err.message);
      ok.disabled = false;
    });
  }
  ok.addEventListener("click", done);
  input.addEventListener("keydown", function (e) { editorKeys(e, done, function () { cancel.click(); }); });
  if (hint) input.addEventListener("input", function () { hint.textContent = "It will be #" + spec.normalize(input.value) + "."; });
  actions.append(cancel, ok);
  form.append(input, error);
  if (hint) form.appendChild(hint);
  form.appendChild(actions);
  row.classList.add("is-editing");
  row.querySelector(".about-value").replaceWith(form);
  row.querySelector(".linkbtn").remove();
  input.focus();
  input.select();
}

function card(rows) {
  var box = el("div", "about-card");
  rows.filter(Boolean).forEach(function (r) { box.appendChild(r); });
  return box;
}

function actionButton(label, cls, fn) {
  var b = el("button", "btn btn--xs " + cls, label);
  b.type = "button";
  b.addEventListener("click", function () { b.disabled = true; Promise.resolve(fn()).finally(function () { b.disabled = false; }); });
  return b;
}

function archive(c, archived) {
  return save(c, { archived: archived }).then(function () {
    if (!archived) return;
    toast("Archived " + convLabel(c) + ".", "Undo", function () { save(c, { archived: false }).catch(toastError); });
  }, toastError);
}

function channelActions(c) {
  var row = el("div", "about-actions");
  if (!c.membership && !c.archived) row.appendChild(actionButton("Join channel", "btn--primary", function () { return join(c).catch(toastError); }));
  if (canLeave(c)) row.appendChild(actionButton("Leave channel", "btn--ghost", function () { return leave(c); }));
  if (canManage(c) && !c.is_default) {
    row.appendChild(c.archived
      ? actionButton("Unarchive channel", "btn--ghost", function () { return archive(c, false); })
      : actionButton("Archive channel", "btn--danger", function () { return archive(c, true); }));
  }
  return row.childNodes.length ? row : null;
}

function created(c) {
  if (!c.created_at) return null;
  var who = c.created_by ? user(c.created_by).display_name : "";
  var when = dateFmt.format(new Date(c.created_at));
  return el("p", "about-meta", who ? "Created by " + who + " on " + when + "." : "Created on " + when + ".");
}

function channelAbout(root, c) {
  var editable = !!c.membership && !c.archived;
  root.appendChild(card([
    field({ label: "Channel name", value: c.name, prefix: "#", max: 80, normalize: channelName,
      save: canManage(c) && function (v) { return save(c, { name: v }); } }),
    field({ label: "Topic", value: c.topic, prefix: "", empty: editable ? "Add a topic" : "No topic",
      save: editable && function (v) { return save(c, { topic: v }); } }),
    field({ label: "Description", value: c.purpose, prefix: "", long: true, empty: editable ? "Add a description" : "No description",
      save: editable && function (v) { return save(c, { purpose: v }); } }),
    created(c)
  ]));
  var actions = channelActions(c);
  if (actions) root.appendChild(actions);
}

function groupLine(c) {
  var names = (c.member_ids || []).filter(function (id) { return !isMe(id); })
    .map(function (id) { return user(id).display_name; });
  return el("p", "about-value", "You, " + names.join(", ") + ".");
}

function directAbout(root, c) {
  if (c.kind === "dm") root.appendChild(profileBlock(dmPartner(c), false));
  else root.appendChild(card([el("span", "field-label", "In this group"), groupLine(c)]));
  if (!c.membership) return;
  var row = el("div", "about-actions");
  row.appendChild(actionButton("Close conversation", "btn--ghost", function () {
    return closeConversation(c).then(function (closed) { if (closed) closeDialog(root.closest("dialog")); });
  }));
  root.appendChild(row);
  root.appendChild(el("p", "hint", "Closing hides it from the sidebar until someone writes in it again."));
}

export function drawAbout(root, c) {
  if (isChannel(c)) channelAbout(root, c);
  else directAbout(root, c);
}
