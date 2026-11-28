/* The channel browser, /channels: every public channel and your private
 * ones, searchable and sortable, with member counts and whether you're in
 * each; Join, Leave and Open on every row; archived ones on request; and
 * Create channel. The search, sort and archived choice live in the URL. */
import { get } from "./api.js";
import { join, leave } from "./convactions.js";
import { openDialog } from "./dialogs.js";
import { provide } from "./hooks.js";
import { icon } from "./icons.js";
import { el } from "./names.js";
import { channelName } from "./newchannel.js";
import { convPath, go } from "./router.js";
import { conv } from "./store.js";
import { toastError } from "./toast.js";
import { button, emptyState, loading, query, searchBox, setQuery, showing, viewShell, whileShowing } from "./viewkit.js";

var SORTS = [["name", "Name"], ["members", "Most members"], ["newest", "Newest"]];
var view = null;   // {shell, list, channels, q, sort, archived}

var compare = {
  name: function (a, b) { return a.name.localeCompare(b.name); },
  members: function (a, b) { return b.member_count - a.member_count || a.name.localeCompare(b.name); },
  newest: function (a, b) { return b.created_at.localeCompare(a.created_at); }
};

function shown() {
  var q = channelName(view.q).replace(/-/g, " ");
  return view.channels.filter(function (c) {
    if (c.archived && !view.archived) return false;
    return !q || (c.name.replace(/[-_]/g, " ") + " " + c.purpose + " " + c.topic).toLowerCase().indexOf(q) !== -1;
  }).sort(compare[view.sort] || compare.name);
}

function rowButtons(c) {
  var box = el("div", "chan-actions");
  if (c.membership && !c.is_default) box.appendChild(button("Leave", "btn--ghost btn--xs chan-leave", function () {
    leave(c).then(function (left) { if (left) { c.membership = null; c.member_count -= 1; draw(); } });
  }));
  if (!c.membership && !c.archived && c.kind === "channel") box.appendChild(button("Join", "btn--primary btn--xs", function (e) {
    e.currentTarget.disabled = true;
    join(c).then(function (now) { Object.assign(c, now); draw(); }, toastError);
  }));
  box.appendChild(button(c.membership ? "Open" : "View", "btn--ghost btn--xs", function () { go(convPath(c.id)); }));
  return box;
}

function meta(c) {
  var line = el("p", "chan-meta");
  if (c.membership) line.appendChild(el("span", "chan-joined", "Joined"));
  line.appendChild(el("span", null, c.member_count + (c.member_count === 1 ? " member" : " members")));
  if (c.archived) line.appendChild(el("span", null, "Archived"));
  if (c.purpose) line.appendChild(el("span", "chan-purpose", c.purpose));
  return line;
}

function row(c) {
  var li = el("li", "chan" + (c.archived ? " is-archived" : ""));
  var main = el("a", "chan-main");
  main.href = convPath(c.id);
  main.setAttribute("data-nav", "");
  var name = el("span", "chan-name");
  name.appendChild(icon(c.kind === "private" ? "lock" : "hash"));
  name.appendChild(el("span", null, c.name));
  main.append(name, meta(c));
  li.append(main, rowButtons(c));
  return li;
}

function nothing() {
  if (!view.q) return emptyState("There are no channels yet.", "Make the first one for a group, an interest or any topic.");
  var name = channelName(view.q);
  return emptyState("No channels match “" + view.q + "”.", view.archived ? "" : "Archived channels are hidden. Show them to search those too.",
    button("Create #" + name, "btn--primary", function () { openDialog("channel-modal", name); }));
}

function draw() {
  if (!view || !showing("channels")) return;
  var list = shown();
  view.shell.sub.textContent = view.channels.length ? list.length + (list.length === 1 ? " channel" : " channels") : "";
  if (!list.length) { view.list.replaceChildren(nothing()); return; }
  var ul = el("ul", "chan-list");
  list.forEach(function (c) { ul.appendChild(row(c)); });
  view.list.replaceChildren(ul);
}

function sortMenu() {
  var label = el("label", "panel-select");
  var select = el("select");
  select.setAttribute("aria-label", "Sort");
  SORTS.forEach(function (s) {
    var o = el("option", null, s[1]);
    o.value = s[0];
    select.appendChild(o);
  });
  select.value = view.sort;
  select.addEventListener("change", function () { view.sort = select.value; setQuery({ sort: view.sort === "name" ? "" : view.sort }); draw(); });
  label.append(icon("sort"), select);
  return label;
}

function archivedToggle() {
  var label = el("label", "check"), box = el("input");
  box.type = "checkbox";
  box.checked = view.archived;
  box.addEventListener("change", function () { view.archived = box.checked; setQuery({ archived: box.checked ? "1" : "" }); draw(); });
  label.append(box, el("span", null, "Show archived"));
  return label;
}

function toolbar() {
  var bar = el("div", "panel-tools");
  bar.appendChild(searchBox("Search channels", view.q, function (v) { view.q = v; setQuery({ q: v.trim() }); draw(); }));
  bar.append(sortMenu(), archivedToggle());
  return bar;
}

function load() {
  return get("/api/v1/channels?archived=1").then(function (d) {
    if (!view) return;
    view.channels = d.channels;
    draw();
  }, function (err) {
    if (view) view.list.replaceChildren(emptyState("The channels couldn't be loaded.", err.message));
  });
}

function open(root) {
  var shell = viewShell(root, "Channels");
  view = { shell: shell, list: el("div", "panel-list"), channels: [], q: query("q"), sort: query("sort") || "name", archived: query("archived") === "1" };
  shell.actions.appendChild(button("Create channel", "btn--primary btn--xs", null, "plus"));
  shell.actions.lastChild.setAttribute("data-open", "channel-modal");
  shell.body.append(toolbar(), view.list);
  loading(view.list, "Loading channels…");
  load();
}

provide("view:channels", open);
// Joined, left, renamed or archived anywhere: the list follows the store.
function follow(d) {
  if (!view || !d) return;
  var c = view.channels.find(function (x) { return x.id === d.id; });
  if (!c) return;
  var now = conv(d.id);
  if (d.removed) c.membership = null;
  else if (now) ["name", "topic", "purpose", "archived", "membership", "member_count"].forEach(function (k) { c[k] = now[k]; });
  draw();
}

whileShowing("channels", ["convs"], follow);
