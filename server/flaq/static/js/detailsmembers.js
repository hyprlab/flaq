/* The Members tab of a conversation's details: who is in it, with their
 * presence, a filter for long lists, Add people (anyone in a channel) and
 * Remove (its owner or an admin, with Undo). A group's people are fixed, so
 * there Add people starts a new group with them. */
import { api, del, get } from "./api.js";
import { canManage, isChannel } from "./convactions.js";
import { formError } from "./dom.js";
import { convLabel, el, isMe } from "./names.js";
import { newMessage } from "./newdm.js";
import { peoplePicker, personLine } from "./picker.js";
import { refreshConv } from "./live.js";
import { toast, toastError } from "./toast.js";

function base(c) { return "/api/v1/conversations/" + c.id + "/members"; }

function memberRow(c, m, onRemove) {
  var li = el("li", "member");
  var who = el("button", "member-who");
  who.type = "button";
  who.setAttribute("data-user", m.id);
  who.appendChild(personLine(m, 32));
  li.appendChild(who);
  if (m.role === "owner" && isChannel(c)) li.appendChild(el("span", "chip chip--muted", "Owner"));
  if (canManage(c) && !c.is_default && !isMe(m.id)) {
    var x = el("button", "linkbtn linkbtn--danger", "Remove");
    x.type = "button";
    x.setAttribute("aria-label", "Remove " + m.display_name);
    x.addEventListener("click", function () { onRemove(m); });
    li.appendChild(x);
  }
  return li;
}

function filterBox(list) {
  var box = el("label", "field members-filter"), input = el("input");
  box.appendChild(input);
  input.type = "search";
  input.placeholder = "Find members";
  input.setAttribute("aria-label", "Find members");
  input.addEventListener("input", function () {
    var q = input.value.trim().toLowerCase();
    list.querySelectorAll(".member").forEach(function (li) {
      li.hidden = !!q && li.textContent.toLowerCase().indexOf(q) === -1;
    });
  });
  return box;
}

function canAdd(c) { return !!c.membership && !c.archived; }

function addButton(c, members, root, live) {
  var b = el("button", "btn btn--primary btn--xs", c.kind === "group" ? "New group with more people" : "Add people");
  b.type = "button";
  b.addEventListener("click", function () {
    var ids = members.map(function (m) { return m.id; });
    if (c.kind === "group") newMessage(ids);
    else adding(c, ids, root, live);
  });
  return b;
}

function adding(c, present, root, live) {
  var error = el("p", "form-error"), actions = el("div", "panel-actions");
  var picker = peoplePicker({ label: "Add people to " + convLabel(c), exclude: present, onChange: function (ids) { add.disabled = !ids.length; }, onEnter: submit });
  var cancel = el("button", "btn btn--ghost", "Cancel"), add = el("button", "btn btn--primary", "Add");
  cancel.type = add.type = "button";
  add.disabled = true;
  error.hidden = true;
  function submit() {
    var ids = picker.chosen();
    if (!ids.length) return;
    add.disabled = true;
    api(base(c), { user_ids: ids }).then(function () { refreshConv(c.id); drawMembers(root, c, live); }, function (err) {
      formError(error, err.message);
      add.disabled = false;
    });
  }
  add.addEventListener("click", submit);
  cancel.addEventListener("click", function () { drawMembers(root, c, live); });
  actions.append(cancel, add);
  root.replaceChildren(el("p", "field-label", "Add people to " + convLabel(c)), picker.root, error, actions);
  picker.focus();
}

function remover(c, root, live) {
  return function (m) {
    del(base(c) + "/" + m.id).then(function () {
      drawMembers(root, c, live);
      toast("Removed " + m.display_name + " from " + convLabel(c) + ".", "Undo", function () {
        api(base(c), { user_ids: [m.id] }).then(function () { if (live()) drawMembers(root, c, live); }, toastError);
      });
    }, toastError);
  };
}

function draw(root, c, members, live) {
  var list = el("ul", "member-list"), bar = el("div", "members-bar");
  bar.appendChild(el("span", "members-count", members.length + (members.length === 1 ? " member" : " members")));
  if (members.length > 8) bar.appendChild(filterBox(list));
  if (canAdd(c)) bar.appendChild(addButton(c, members, root, live));
  var onRemove = remover(c, root, live);
  members.forEach(function (m) { list.appendChild(memberRow(c, m, onRemove)); });
  root.replaceChildren(bar, list);
}

export function drawMembers(root, c, live) {
  root.replaceChildren(el("p", "panel-loading", "Loading members…"));
  get(base(c)).then(function (d) {
    if (live()) draw(root, c, d.members, live);
  }, function (err) {
    if (live()) root.replaceChildren(el("p", "panel-empty", err.message));
  });
}
