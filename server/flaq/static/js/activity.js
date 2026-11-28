/* Activity, /activity: mentions of you and reactions to your messages,
 * newest first, filtered to either with the switch at the top. A click
 * jumps to the message (in its thread, for a reply). */
import { get } from "./api.js";
import { render } from "./format.js";
import { provide } from "./hooks.js";
import { mentionsMe, renderMessage } from "./message.js";
import { conv, state, user } from "./store.js";
import { convLabel, el } from "./names.js";
import { convPath } from "./router.js";
import { ago } from "./timefmt.js";
import { emptyState, jumpable, loading, query, setQuery, showing, viewShell, whileShowing } from "./viewkit.js";

var KINDS = [["", "All"], ["mention", "Mentions"], ["reaction", "Reactions"]];
var view = null;   // {shell, list, items, kind}

function pathTo(m) {
  return m.thread_id ? convPath(m.conversation_id, m.thread_id) : "/c/" + m.conversation_id + "/m/" + m.id;
}

function label(item) {
  var where = convLabel(conv(item.message.conversation_id));
  var line = el("p", "act-label");
  if (item.kind === "reaction") {
    line.appendChild(el("strong", null, user(item.user_id).display_name));
    line.appendChild(document.createTextNode(" reacted "));
    var e = el("span", "act-emoji");
    e.innerHTML = render(item.emoji);
    line.appendChild(e);
    line.appendChild(document.createTextNode(" to your message in " + where));
  } else {
    line.textContent = (item.message.thread_id ? "Mentioned you in a thread in " : "Mentioned you in ") + where;
  }
  line.appendChild(el("span", "act-when", ago(item.at)));
  return line;
}

function card(item) {
  var box = el("article", "act act--" + item.kind);
  box.setAttribute("data-conv-id", item.message.conversation_id);
  box.appendChild(label(item));
  box.appendChild(renderMessage(item.message, { inThread: true }));
  return jumpable(box, item.message, pathTo(item.message));
}

function draw() {
  var items = view.items.filter(function (i) { return !view.kind || i.kind === view.kind; });
  if (!items.length) {
    var what = { mention: "mentions", reaction: "reactions" }[view.kind];
    view.list.replaceChildren(emptyState(what ? "No " + what + " yet." : "Nothing here yet.",
      "When someone mentions you or reacts to one of your messages, it shows up here."));
    return;
  }
  var list = el("div", "act-list");
  items.forEach(function (i) { list.appendChild(card(i)); });
  view.list.replaceChildren(list);
}

function switcher() {
  var seg = el("div", "seg panel-seg");
  seg.setAttribute("role", "radiogroup");
  seg.setAttribute("aria-label", "Show");
  KINDS.forEach(function (k) {
    var label = el("label"), input = el("input");
    input.type = "radio";
    input.name = "activity-kind";
    input.value = k[0];
    input.checked = view.kind === k[0];
    input.addEventListener("change", function () { view.kind = k[0]; setQuery({ show: k[0] }); draw(); });
    label.append(input, el("span", null, k[1]));
    seg.appendChild(label);
  });
  return seg;
}

function load() {
  return get("/api/v1/activity").then(function (d) {
    if (!view || !showing("activity")) return;
    view.items = d.items;
    draw();
  }, function (err) {
    if (view) view.list.replaceChildren(emptyState("Activity couldn't be loaded.", err.message));
  });
}

function open(root) {
  var shell = viewShell(root, "Activity");
  view = { shell: shell, list: el("div", "panel-list"), items: [], kind: query("show") };
  var tools = el("div", "panel-tools");
  tools.appendChild(switcher());
  shell.body.append(tools, view.list);
  loading(view.list, "Loading activity…");
  load();
}

// About you: a new message naming you, or a reaction to one of yours.
function concernsMe(d) {
  var m = d && d.message;
  return !!m && (mentionsMe(m) || m.user_id === state.me.id);
}

provide("view:activity", open);
whileShowing("activity", ["message"], load, 600, concernsMe);
whileShowing("activity", ["resync"], load);
