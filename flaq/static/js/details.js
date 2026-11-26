/* A conversation's details ("conversation:details"): a dialog of tabs.
 * Channels: About, Members, Pins, Files, Notifications. A direct message:
 * About (the person), Pins, Files, Notifications. A group: the same with
 * Members. The star sits by the title. Each tab is drawn by its own module
 * (detailsabout, detailsmembers, detailsmore) into the body. */
import { get } from "./api.js";
import { setMembership } from "./convactions.js";
import { drawAbout } from "./detailsabout.js";
import { drawMembers } from "./detailsmembers.js";
import { drawFiles, drawNotify, drawPins } from "./detailsmore.js";
import { closeDialog } from "./dialogs.js";
import { has, provide } from "./hooks.js";
import { convIcon, convLabel, el } from "./names.js";
import { remember } from "./restore.js";
import { conv, on, upsertConv } from "./store.js";
import { toastError } from "./toast.js";

var dialog = document.getElementById("details-modal");
var TABS = {
  about: ["About", drawAbout],
  members: ["Members", drawMembers],
  pins: ["Pins", drawPins],
  files: ["Files", drawFiles],
  notifications: ["Notifications", drawNotify]
};
var shown = { convId: null, tab: "about" };
var title, tabbar, body, star;

function tabsFor(c) {
  var list = c.kind === "dm" ? ["about"] : ["about", "members"];
  list.push("pins");
  if (has("conversation:files")) list.push("files");
  if (c.membership) list.push("notifications");
  return list;
}

function tabButton(c, name) {
  var b = el("button", "details-tab");
  b.type = "button";
  b.id = "details-tab-" + name;
  b.setAttribute("role", "tab");
  b.setAttribute("data-tab", name);
  b.appendChild(el("span", null, TABS[name][0]));
  if (name === "members" && c.member_count) b.appendChild(el("span", "count", c.member_count));
  b.addEventListener("click", function () { showTab(name); });
  return b;
}

function drawHead(c) {
  title.replaceChildren(convIcon(c, 22), el("span", "details-title-text", convLabel(c)));
  if (c.archived) title.appendChild(el("span", "chip chip--muted", "Archived"));
  star.hidden = !c.membership;
  var on = !!(c.membership && c.membership.starred);
  star.classList.toggle("is-on", on);
  star.setAttribute("aria-pressed", on ? "true" : "false");
  star.title = on ? "Unstar" : "Star";
  star.setAttribute("aria-label", star.title);
  var tabs = tabsFor(c);
  tabbar.replaceChildren.apply(tabbar, tabs.map(function (name) { return tabButton(c, name); }));
  markTabs();
}

function markTabs() {
  tabbar.querySelectorAll(".details-tab").forEach(function (b) {
    var on = b.getAttribute("data-tab") === shown.tab;
    b.classList.toggle("is-active", on);
    b.setAttribute("aria-selected", on ? "true" : "false");
    b.tabIndex = on ? 0 : -1;
  });
  body.setAttribute("aria-labelledby", "details-tab-" + shown.tab);
}

function showTab(name) {
  var c = conv(shown.convId);
  if (!c) return;
  if (tabsFor(c).indexOf(name) === -1) name = "about";
  shown.tab = name;
  markTabs();
  body.replaceChildren();
  body.scrollTop = 0;
  body.setAttribute("data-tab", name);
  TABS[name][1](body, c, function () { return dialog.open && shown.convId === c.id && shown.tab === name; });
}

function show(c, tab) {
  shown.convId = c.id;
  shown.tab = tab || "about";
  drawHead(c);
  if (!dialog.open) dialog.showModal();
  showTab(shown.tab);
}

export function openDetails(convId, tab) {
  var c = conv(convId);
  if (c) { show(c, tab); return; }
  get("/api/v1/conversations/" + convId).then(function (d) {
    upsertConv(d.conversation);
    show(conv(convId), tab);
  }, toastError);
}

// Arrow keys move along the tabs, as in any tab list.
function onTabKey(e) {
  var tabs = Array.from(tabbar.querySelectorAll(".details-tab"));
  var i = tabs.indexOf(document.activeElement), step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
  if (i === -1 || !step) return;
  e.preventDefault();
  var next = tabs[(i + step + tabs.length) % tabs.length];
  next.focus();
  showTab(next.getAttribute("data-tab"));
}

// Kept current while open; a tab being edited isn't redrawn under the cursor.
function onConvs(c) {
  if (!dialog.open || !c || c.id !== shown.convId) return;
  var now = conv(c.id);
  if (!now) { closeDialog(dialog); return; }
  drawHead(now);
  var quiet = !body.querySelector(".is-editing, .picker");
  if (quiet && ["about", "notifications"].indexOf(shown.tab) !== -1) showTab(shown.tab);
}

if (dialog) {
  title = dialog.querySelector(".details-title");
  tabbar = dialog.querySelector(".details-tabs");
  body = dialog.querySelector(".details-body");
  star = dialog.querySelector("[data-star]");
  star.addEventListener("click", function () {
    var c = conv(shown.convId);
    if (c && c.membership) setMembership(c, { starred: !c.membership.starred }).catch(function () {});
  });
  tabbar.addEventListener("keydown", onTabKey);
  provide("conversation:details", openDetails);
  on("convs", onConvs);
  remember("details-modal", {
    save: function () { return { convId: shown.convId, tab: shown.tab }; },
    restore: function (d, saved) { if (saved.convId) openDetails(saved.convId, saved.tab); }
  });
}
