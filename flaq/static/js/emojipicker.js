/* The emoji picker, offered as the "picker:open" hook:
 *
 *   first("picker:open", anchor, function (value) { ... })
 *
 * value is the emoji's character, or ":name:" for a custom one. The picker
 * opens beside its anchor and stays on screen; on a phone it is a sheet
 * along the bottom. It is a popover, so it sits above an open dialog too.
 * Type to search; arrow keys move, Enter picks, Escape closes. Opening it
 * again from the same anchor closes it. */
import { noteUse, ready } from "./emojidata.js";
import { Grid } from "./emojigrid.js";
import { provide } from "./hooks.js";
import { icon } from "./icons.js";
import { el } from "./names.js";

var current = null;
var phone = matchMedia("(max-width: 700px)");
var GAP = 6, EDGE = 8;

function parts() {
  var root = el("div", "emojipick");
  root.setAttribute("role", "dialog");
  root.setAttribute("aria-label", "Emoji picker");
  var head = el("div", "emojipick-head");
  head.appendChild(icon("search"));
  var input = el("input", "emojipick-search");
  input.type = "search";
  input.placeholder = "Search emoji";
  input.setAttribute("aria-label", "Search emoji");
  head.appendChild(input);
  var tabs = el("nav", "emojipick-tabs");
  tabs.setAttribute("aria-label", "Categories");
  var body = el("div", "emojipick-body");
  var foot = el("div", "emojipick-foot");
  [head, tabs, body, foot].forEach(function (p) { root.appendChild(p); });
  return { root: root, input: input, tabs: tabs, body: body, foot: foot };
}

function mount(root) {
  if (typeof root.showPopover === "function") {
    root.setAttribute("popover", "manual");
    // Inside an open modal dialog, or the dialog makes it inert.
    (document.querySelector("dialog[open]") || document.body).appendChild(root);
    root.showPopover();
  } else {
    (document.querySelector("dialog[open]") || document.body).appendChild(root);
  }
}

// Below the anchor if it fits, above if not; inside the window either way.
function place(root, anchor) {
  if (phone.matches) { root.classList.add("is-sheet"); return; }
  var a = anchor.getBoundingClientRect(), w = root.offsetWidth, h = root.offsetHeight;
  var below = a.bottom + GAP, above = a.top - GAP - h;
  var top = below + h <= innerHeight - EDGE ? below : above >= EDGE ? above : innerHeight - EDGE - h;
  var left = Math.min(Math.max(EDGE, a.right - w), innerWidth - w - EDGE);
  root.style.top = Math.max(EDGE, top) + "px";
  root.style.left = Math.max(EDGE, left) + "px";
}

function pick(value) {
  if (!current || !value) return;
  var onPick = current.onPick;
  noteUse(value);
  close(true);
  onPick(value);
}

function onKey(e) {
  var p = current;
  if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    close(true);
  } else if (/^Arrow(Up|Down|Left|Right)$/.test(e.key)) {
    if (p.grid.move(e.key)) e.preventDefault();
  } else if (e.key === "Enter") {
    e.preventDefault();
    pick(p.grid.activeValue());
  }
}

function open(anchor, onPick) {
  var again = current && current.anchor === anchor;
  close(false);
  if (again) return;
  var p = parts();
  current = { root: p.root, anchor: anchor, onPick: onPick, grid: new Grid(p) };
  mount(p.root);
  p.root.addEventListener("keydown", onKey);
  p.body.addEventListener("click", function (e) {
    var cell = e.target.closest(".emojipick-cell");
    if (cell) pick(cell.getAttribute("data-value"));
  });
  p.input.addEventListener("input", function () { current.grid.show(p.input.value); });
  var grid = current.grid;
  ready.then(function () { grid.show(p.input.value); });
  place(p.root, anchor);
  if (!matchMedia("(hover: none)").matches) p.input.focus();
}

// refocus: give focus back to what opened the picker.
function close(refocus) {
  if (!current) return;
  var p = current;
  current = null;
  p.root.remove();
  if (refocus && p.anchor.isConnected) p.anchor.focus();
}

function outside(e) {
  if (current && !current.root.contains(e.target) && !current.anchor.contains(e.target)) close(false);
}

document.addEventListener("pointerdown", outside, true);
window.addEventListener("resize", function () { if (current) place(current.root, current.anchor); });

provide("picker:open", open);
