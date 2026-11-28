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
var lastConv = "flaq-last-conversation";

// Where someone new to this browser lands: the conversation of theirs with
// the latest message, #general when nothing has been said yet.
function liveliest() {
  var mine = Array.from(state.convs.values()).filter(function (c) { return c.membership && !c.archived; });
  mine.sort(function (a, b) {
    return (b.last_message_id || 0) - (a.last_message_id || 0) || (a.name === "general" ? -1 : 1);
  });
  return mine.length ? mine[0].id : null;
}

function home() {
  var saved = null;
  try { saved = Number(localStorage.getItem(lastConv)); } catch (_) {}
  var target = conv(saved) && conv(saved).membership ? saved : null;
  if (!target) target = liveliest();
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
