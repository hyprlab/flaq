/* One floating panel at a time, beside what opened it: the sidebar row
 * menu, the profile card. It closes on Escape, a click outside, a route
 * change, or its anchor scrolling out of sight, and gives focus back.
 *
 *   openPopover(node, anchor)   anchor: an element, or {x, y} for a right-click
 *   menuItems(list)             -> a .menupop of [icon, label, fn, danger] rows
 */
import { openDialogElement } from "./dom.js";
import { icon } from "./icons.js";
import { el } from "./names.js";
import { on } from "./store.js";

var current = null, returnFocus = null, onClose = null, anchorEl = null;
var GAP = 6, EDGE = 8;

function rectOf(anchor) {
  if (anchor.getBoundingClientRect) return anchor.getBoundingClientRect();
  return { left: anchor.x, right: anchor.x, top: anchor.y, bottom: anchor.y, width: 0, height: 0 };
}

// Beside a pointer or a name: below it if it fits, else above; never off screen.
function place(node, anchor) {
  var r = rectOf(anchor), w = node.offsetWidth, h = node.offsetHeight;
  var vw = window.innerWidth, vh = window.innerHeight;
  var left = anchor.getBoundingClientRect && r.width > 160 ? r.left + 12 : r.left;
  var top = r.bottom + GAP;
  if (top + h > vh - EDGE) top = Math.max(EDGE, r.top - GAP - h);
  if (top + h > vh - EDGE) top = Math.max(EDGE, vh - EDGE - h);
  left = Math.min(Math.max(EDGE, left), vw - EDGE - w);
  node.style.left = left + "px";
  node.style.top = top + "px";
}

export function closePopover() {
  if (!current) return;
  var node = current, back = returnFocus, then = onClose;
  current = returnFocus = onClose = anchorEl = null;
  node.remove();
  if (then) then();
  if (back && back.isConnected && document.activeElement === document.body) back.focus({ preventScroll: true });
}

export function isOpen(node) { return !!current && (!node || current === node); }

export function openPopover(node, anchor, closed) {
  closePopover();
  node.classList.add("popover");
  // A modal dialog paints over everything outside it, so live inside the open one.
  (openDialogElement() || document.body).appendChild(node);
  place(node, anchor);
  current = node;
  anchorEl = anchor.getBoundingClientRect ? anchor : null;
  onClose = closed || null;
  returnFocus = anchor.focus ? anchor : document.activeElement;
  var first = node.querySelector("button, input, [tabindex]");
  if (first) first.focus({ preventScroll: true });
  return node;
}

// Up and down move between a menu's options; Home and End jump.
function moveFocus(e) {
  var opts = Array.from(current.querySelectorAll(".menuopt"));
  if (!opts.length || ["ArrowDown", "ArrowUp", "Home", "End"].indexOf(e.key) === -1) return;
  e.preventDefault();
  var i = opts.indexOf(document.activeElement), last = opts.length - 1;
  var next = { ArrowDown: i < last ? i + 1 : 0, ArrowUp: i > 0 ? i - 1 : last, Home: 0, End: last }[e.key];
  opts[next].focus();
}

export function menuItems(items, label) {
  var menu = el("div", "menupop rowmenu");
  menu.setAttribute("role", "menu");
  if (label) menu.appendChild(el("div", "menupop-head", label));
  // A separator only between two groups of options, never at an end.
  var list = items.filter(Boolean).filter(function (item, i, all) {
    return item !== "-" || (i > 0 && i < all.length - 1 && all[i - 1] !== "-");
  });
  list.forEach(function (item) {
    if (item === "-") { menu.appendChild(el("hr", "menusep")); return; }
    var opt = el("button", "menuopt" + (item[3] ? " menuopt--danger" : ""));
    opt.type = "button";
    opt.setAttribute("role", "menuitem");
    opt.appendChild(icon(item[0]));
    opt.appendChild(el("span", null, item[1]));
    opt.addEventListener("click", function () { closePopover(); item[2](); });
    menu.appendChild(opt);
  });
  return menu;
}

document.addEventListener("pointerdown", function (e) {
  if (current && !current.contains(e.target)) closePopover();
}, true);
document.addEventListener("keydown", function (e) {
  if (!current) return;
  if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); closePopover(); return; }
  moveFocus(e);
}, true);
// What it hangs from scrolled: follow it while it's on screen, else close.
function follow(e) {
  if (!current || current.contains(e.target)) return;
  var r = anchorEl && anchorEl.isConnected ? anchorEl.getBoundingClientRect() : null;
  if (r && r.bottom > 0 && r.top < window.innerHeight) place(current, anchorEl);
  else closePopover();
}

document.addEventListener("scroll", follow, true);
window.addEventListener("resize", closePopover);
on("route", closePopover);
