/* Which screen the main pane shows, by route: the open conversation, or a
 * view (threads, activity, saved, channels, people, search) drawn by the
 * "view:<name>" hook into #view. Also the sidebar's view links. */
import { open as openConv, close as closeConv } from "./convview.js";
import { first, has } from "./hooks.js";
import { refreshConv } from "./live.js";
import { go, convPath } from "./router.js";
import { setSidebar } from "./sidebar.js";
import { conv, on, state } from "./store.js";

var convPane = document.getElementById("conv-pane");
var viewPane = document.getElementById("view");
var lastConv = "tack-last-conversation";

function home() {
  var saved = null;
  try { saved = Number(localStorage.getItem(lastConv)); } catch (_) {}
  var target = conv(saved) && conv(saved).membership ? saved : null;
  if (!target) {
    var general = Array.from(state.convs.values()).find(function (c) { return c.is_default && c.membership; });
    target = general ? general.id : (state.convs.size ? state.convs.keys().next().value : null);
  }
  if (target) go(convPath(target), true);
  else go("/channels", true);
}

function showConversation(route) {
  viewPane.hidden = true;
  convPane.hidden = false;
  // A channel you haven't joined (from search or the browser): learn of it
  // first, so its header and the Join banner can draw.
  if (!conv(route.convId)) refreshConv(route.convId);
  try { localStorage.setItem(lastConv, route.convId); } catch (_) {}
  if (state.lastOpened !== route.convId || route.messageId) openConv(route.convId, route.messageId);
  state.lastOpened = route.convId;
}

function showView(route) {
  closeConv();
  state.lastOpened = null;
  convPane.hidden = true;
  viewPane.hidden = false;
  viewPane.replaceChildren();
  viewPane.setAttribute("data-view", route.view);
  if (has("view:" + route.view)) first("view:" + route.view, viewPane);
}

function markNav(route) {
  document.querySelectorAll(".nav-primary .navitem").forEach(function (a) {
    a.classList.toggle("is-active", a.getAttribute("data-view") === route.view);
  });
}

function onRoute(route) {
  setSidebar(false);
  markNav(route);
  if (route.view === "home") { home(); return; }
  if (route.view === "conversation") showConversation(route);
  else showView(route);
}

if (convPane) on("route", onRoute);
