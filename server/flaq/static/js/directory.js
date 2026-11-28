/* The people directory, /people: everyone active here, searchable by name,
 * @handle or title, with presence, title and status. A card opens the
 * profile card (the "data-user" click every list shares). */
import { render } from "./format.js";
import { provide } from "./hooks.js";
import { avatar, el, isMe } from "./names.js";
import { candidates } from "./picker.js";
import { state } from "./store.js";
import { emptyState, query, searchBox, setQuery, showing, viewShell, whileShowing } from "./viewkit.js";

var view = null;   // {shell, grid, q}

function status(u) {
  var s = u.status || {};
  if (!s.emoji && !s.text) return null;
  var line = el("span", "person-card-status");
  if (s.emoji) { var e = el("span"); e.innerHTML = render(s.emoji); line.appendChild(e); }
  if (s.text) line.appendChild(el("span", null, s.text));
  return line;
}

function card(u) {
  var b = el("button", "person-card");
  b.type = "button";
  b.setAttribute("data-user", u.id);
  b.appendChild(avatar(u.id, 56, true));
  var text = el("span", "person-card-text");
  text.appendChild(el("span", "person-card-name", u.display_name + (isMe(u.id) ? " (you)" : "")));
  text.appendChild(el("span", "person-card-title", u.title || "@" + u.handle));
  var s = status(u);
  if (s) text.appendChild(s);
  b.appendChild(text);
  return b;
}

function draw() {
  if (!view || !showing("people")) return;
  var people = candidates(view.q.trim(), { includeMe: true });
  var everyone = Array.from(state.users.values()).filter(function (u) { return u.is_active !== false; }).length;
  view.shell.sub.textContent = everyone + (everyone === 1 ? " person" : " people");
  if (!people.length) {
    view.grid.replaceChildren(emptyState("Nobody matches “" + view.q.trim() + "”.", "Try part of a name, an @handle or a title."));
    return;
  }
  var grid = el("div", "people-grid");
  people.forEach(function (u) { grid.appendChild(card(u)); });
  view.grid.replaceChildren(grid);
}

function open(root) {
  var shell = viewShell(root, "People");
  view = { shell: shell, grid: el("div", "panel-list"), q: query("q") };
  var tools = el("div", "panel-tools");
  tools.appendChild(searchBox("Search by name, @handle or title", view.q, function (v) {
    view.q = v;
    setQuery({ q: v.trim() });
    draw();
  }));
  shell.body.append(tools, view.grid);
  draw();
}

provide("view:people", open);
whileShowing("people", ["users"], draw);
