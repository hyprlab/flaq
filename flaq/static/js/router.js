/* Every screen has a URL under /app, and switching screens doesn't reload
 * the page. Paths below are relative to /app:
 *
 *   /c/7            a conversation        /c/7/t/42    with thread 42 open
 *   /c/7/m/99       jumped to message 99  /threads /activity /saved /channels /people
 *   /search?q=...   search results (a path may carry a query string)
 *
 * go(path) takes either form, pushes and draws; the back button draws too.
 * appUrl(path) is the full URL, for an href or a copied link. Views listen
 * for "route" and read state.route.
 */
import { emit, state } from "./store.js";

var VIEWS = ["threads", "activity", "saved", "channels", "people", "search"];
export var BASE = "/app";

function inApp(path) {
  return path === BASE || path.indexOf(BASE + "/") === 0 || path.indexOf(BASE + "?") === 0;
}

export function appUrl(path) {
  if (inApp(path)) return path;
  return BASE + (path === "/" ? "" : path);
}

export function parse(path) {
  if (inApp(path)) path = path.slice(BASE.length);
  var parts = path.split("?")[0].replace(/^\/+|\/+$/g, "").split("/");
  var route = { view: "home", convId: null, threadId: null, messageId: null };
  if (parts[0] === "c" && /^\d+$/.test(parts[1])) {
    route.view = "conversation";
    route.convId = Number(parts[1]);
    if (parts[2] === "t") route.threadId = Number(parts[3]) || null;
    if (parts[2] === "m") route.messageId = Number(parts[3]) || null;
  } else if (VIEWS.indexOf(parts[0]) !== -1) {
    route.view = parts[0];
  }
  return route;
}

export function convPath(id, threadId) {
  return appUrl("/c/" + id + (threadId ? "/t/" + threadId : ""));
}

export function go(path, replace) {
  path = appUrl(path);
  if (path !== location.pathname + location.search) history[replace ? "replaceState" : "pushState"]({}, "", path);
  state.route = parse(path);
  emit("route", state.route);
}

window.addEventListener("popstate", function () {
  state.route = parse(location.pathname);
  emit("route", state.route);
});

// Links inside the app (data-nav, or a plain same-site href) switch screens in place.
document.addEventListener("click", function (e) {
  var a = e.target.closest("a[data-nav]");
  if (!a || e.ctrlKey || e.metaKey || e.shiftKey || e.button !== 0) return;
  e.preventDefault();
  go(a.getAttribute("href"));
});

export function start() {
  state.route = parse(location.pathname);
  emit("route", state.route);
}
