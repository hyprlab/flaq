/* The sidebar's conversation menu: right-click a row, or its "…" button
 * (shown on hover, and always on touch screens). Star, mute, mark as read,
 * copy the link, details, and leave or close. convlist.js redraws the rows
 * whole, so the buttons are added after each redraw. */
import {
  canLeave, closeConversation, copyLink, isChannel, leave, markRead, toggleMute, toggleStar
} from "./convactions.js";
import { first } from "./hooks.js";
import { icon } from "./icons.js";
import { convLabel, el } from "./names.js";
import { menuItems, openPopover } from "./popover.js";
import { conv } from "./store.js";

var sidebar = document.getElementById("sidebar");

function items(c) {
  var m = c.membership;
  return [
    [m.starred ? "star-filled" : "star", m.starred ? "Unstar" : "Star", function () { toggleStar(c).catch(function () {}); }],
    [m.muted ? "bell" : "bell-off", m.muted ? "Unmute" : "Mute", function () { toggleMute(c); }],
    c.unread > 0 && ["tick", "Mark as read", function () { markRead(c); }],
    ["link", "Copy link", function () { copyLink(c); }],
    ["info", isChannel(c) ? "Channel details" : "Conversation details", function () { first("conversation:details", c.id, "about"); }],
    "-",
    canLeave(c) && ["sign-out", "Leave channel", function () { leave(c); }, true],
    !isChannel(c) && ["close", "Close conversation", function () { closeConversation(c); }, true]
  ];
}

function openFor(row, anchor) {
  var c = conv(row.getAttribute("data-conv"));
  if (!c || !c.membership) return;
  var menu = menuItems(items(c), convLabel(c));
  menu.setAttribute("aria-label", "Actions for " + convLabel(c));
  var li = row.closest("li");
  li.classList.add("has-menu");
  openPopover(menu, anchor, function () { li.classList.remove("has-menu"); });
}

function moreButton(row) {
  var b = el("button", "sideitem-more iconbtn iconbtn--sm"), c = conv(row.getAttribute("data-conv"));
  b.type = "button";
  b.setAttribute("aria-label", "More actions for " + convLabel(c));
  b.title = "More actions";
  b.setAttribute("aria-haspopup", "menu");
  b.appendChild(icon("more"));
  b.addEventListener("click", function (e) {
    e.preventDefault();
    e.stopPropagation();
    openFor(row, b);
  });
  return b;
}

function decorate() {
  sidebar.querySelectorAll(".sidelist > li").forEach(function (li) {
    var row = li.querySelector(".sideitem[data-conv]");
    if (row && !li.querySelector(".sideitem-more")) li.appendChild(moreButton(row));
  });
}

if (sidebar) {
  sidebar.addEventListener("contextmenu", function (e) {
    var row = e.target.closest(".sideitem[data-conv]");
    if (!row) return;
    e.preventDefault();
    openFor(row, { x: e.clientX, y: e.clientY });
  });
  new MutationObserver(decorate).observe(sidebar.querySelector(".sidebar-scroll"), { childList: true, subtree: true });
  decorate();
}
