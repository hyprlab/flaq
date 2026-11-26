/* The rest of a conversation's details: Pins (each opens at the message),
 * Files (the "conversation:files" hook draws them) and Notifications (how
 * loudly it notifies you, mute, star), which change at once. */
import { get } from "./api.js";
import { setMembership } from "./convactions.js";
import { first } from "./hooks.js";
import { renderMessage } from "./message.js";
import { el } from "./names.js";
import { emptyState, jumpable } from "./viewkit.js";

export function drawPins(root, c, live) {
  root.replaceChildren(el("p", "panel-loading", "Loading pinned messages…"));
  get("/api/v1/conversations/" + c.id + "/pins").then(function (d) {
    if (!live()) return;
    if (!d.messages.length) {
      root.replaceChildren(emptyState("Nothing is pinned yet.", "Pin a message from its menu and it shows up here, for everyone in the conversation."));
      return;
    }
    var list = el("div", "pin-list");
    d.messages.forEach(function (m) { list.appendChild(pinItem(m)); });
    root.replaceChildren(list);
  }, function (err) {
    if (live()) root.replaceChildren(emptyState(err.message));
  });
}

function pinItem(m) {
  return jumpable(renderMessage(m, {}), m);
}

export function drawFiles(root, c) {
  first("conversation:files", c.id, root);
}

var LEVELS = [
  ["default", "Your default", "As set in your preferences."],
  ["all", "Every new message", ""],
  ["mentions", "Mentions only", "When someone mentions you, or everyone."],
  ["none", "Nothing", "Unread messages still show in the sidebar."]
];

function level(c, spec) {
  var label = el("label", "notify-opt"), input = el("input");
  input.type = "radio";
  input.name = "notify-level";
  input.value = spec[0];
  input.checked = c.membership.notify === spec[0];
  input.addEventListener("change", function () { setMembership(c, { notify: spec[0] }).catch(function () {}); });
  var text = el("span", "notify-text");
  text.appendChild(el("strong", null, spec[1]));
  if (spec[2]) text.appendChild(el("small", null, spec[2]));
  label.append(input, text);
  return label;
}

function toggle(c, key, title, hint) {
  var label = el("label", "notify-opt notify-opt--check"), input = el("input");
  input.type = "checkbox";
  input.checked = !!c.membership[key];
  input.addEventListener("change", function () {
    var change = {};
    change[key] = input.checked;
    setMembership(c, change).catch(function () { input.checked = !input.checked; });
  });
  var text = el("span", "notify-text");
  text.appendChild(el("strong", null, title));
  text.appendChild(el("small", null, hint));
  label.append(input, text);
  return label;
}

export function drawNotify(root, c) {
  var group = el("fieldset", "notify-group");
  group.appendChild(el("legend", "field-label", "Notify me about"));
  LEVELS.forEach(function (spec) { group.appendChild(level(c, spec)); });
  var more = el("div", "notify-group");
  more.appendChild(toggle(c, "muted", "Mute", "It won't turn bold or notify you, though mentions still count."));
  more.appendChild(toggle(c, "starred", "Star", "Keep it in Starred, at the top of the sidebar."));
  root.replaceChildren(group, more);
}
