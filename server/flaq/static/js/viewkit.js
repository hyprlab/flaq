/* What the list views share (Channels, People, Threads, Activity, Saved):
 * a topbar with the title, the phone's menu button and actions; a scrolling
 * body; plain empty states; and redrawing only while the view is showing. */
import { closeDialog } from "./dialogs.js";
import { icon } from "./icons.js";
import { el } from "./names.js";
import { go } from "./router.js";
import { setSidebar } from "./sidebar.js";
import { on, state } from "./store.js";

export function viewShell(root, title, subtitle) {
  var bar = el("header", "topbar panel-top");
  var menu = el("button", "iconbtn topbar-menu");
  menu.type = "button";
  menu.setAttribute("aria-label", "Open menu");
  menu.appendChild(icon("menu"));
  menu.addEventListener("click", function () { setSidebar(true); });
  var heading = el("div", "panel-heading");
  heading.appendChild(el("h1", "context-title", title));
  var sub = el("span", "panel-sub", subtitle || "");
  heading.appendChild(sub);
  var actions = el("div", "topbar-actions");
  bar.append(menu, heading, actions);
  var scroll = el("div", "panel-scroll");
  var body = el("div", "panel-body");
  scroll.appendChild(body);
  root.replaceChildren(bar, scroll);
  return { bar: bar, actions: actions, sub: sub, scroll: scroll, body: body };
}

export function emptyState(title, text, action) {
  var box = el("div", "panel-empty");
  box.appendChild(el("p", "panel-empty-title", title));
  if (text) box.appendChild(el("p", null, text));
  if (action) box.appendChild(action);
  return box;
}

export function loading(body, text) {
  body.replaceChildren(el("p", "panel-loading", text || "Loading…"));
}

export function button(label, cls, fn, iconName) {
  var b = el("button", "btn " + cls);
  b.type = "button";
  if (iconName) b.appendChild(icon(iconName));
  b.appendChild(el("span", null, label));
  if (fn) b.addEventListener("click", fn);
  return b;
}

export function searchBox(label, value, onInput) {
  var wrap = el("label", "panel-search");
  var input = el("input");
  input.type = "search";
  input.placeholder = label;
  input.value = value || "";
  input.autocomplete = "off";
  input.setAttribute("aria-label", label);
  input.addEventListener("input", function () { onInput(input.value); });
  wrap.append(icon("search"), input);
  return wrap;
}

// fn runs on any of these store events (those when(detail) accepts, if
// given), but only while this view is the one showing; with wait, once
// after a burst.
export function whileShowing(name, events, fn, wait, when) {
  var timer = null;
  events.forEach(function (event) {
    on(event, function (detail) {
      if (state.route.view !== name || (when && !when(detail))) return;
      if (!wait) { fn(detail); return; }
      clearTimeout(timer);
      timer = setTimeout(function () { if (state.route.view === name) fn(detail); }, wait);
    });
  });
}

export function showing(name) { return state.route.view === name; }

// The view's choices in the address, so a reload or a shared link keeps them.
export function setQuery(params) {
  var q = new URLSearchParams(location.search);
  Object.keys(params).forEach(function (k) {
    if (params[k]) q.set(k, params[k]); else q.delete(k);
  });
  var s = q.toString();
  history.replaceState(history.state, "", location.pathname + (s ? "?" + s : ""));
}

export function query(name) { return new URLSearchParams(location.search).get(name) || ""; }

// A message drawn out of its list: a click on it (not on a name or link inside) jumps to it.
export function jumpable(node, m, path) {
  node.classList.add("jumpable");
  node.tabIndex = 0;
  node.setAttribute("role", "link");
  function jump() {
    var open = node.closest("dialog");
    if (open) closeDialog(open);
    go(path || "/c/" + m.conversation_id + "/m/" + m.id);
  }
  node.addEventListener("click", function (e) { if (!e.target.closest("a, button, [data-user], .av")) jump(); });
  node.addEventListener("keydown", function (e) { if (e.key === "Enter" && e.target === node) jump(); });
  return node;
}
