/* The quick-reaction drawer at the start of a message's hover toolbar (the
 * "message:toolbar" hook): the three reactions this person uses most, which
 * slide open on hover into a drawer of more, and a button for the full
 * picker. The drawer is right-aligned, so the three stay where they are
 * while the rest come in from the left. */
import { codeFor, emojiNode, quickReactions } from "./emojidata.js";
import { provide } from "./hooks.js";
import { icon } from "./icons.js";
import { el } from "./names.js";
import { openPickerFor, toggle } from "./reactions.js";

var SHOWN = 3, OFFERED = 8;

function quick(m, value, extra) {
  var b = el("button", "reactdrawer-btn" + (extra ? " is-extra" : ""));
  b.type = "button";
  b.setAttribute("aria-label", "React with " + codeFor(value));
  b.title = codeFor(value);
  b.appendChild(emojiNode(value));
  b.addEventListener("click", function (e) { e.stopPropagation(); toggle(m, value); });
  return b;
}

provide("message:toolbar", function (bar, m) {
  var values = quickReactions(OFFERED);
  var drawer = el("div", "reactdrawer");
  drawer.style.setProperty("--shown", SHOWN);
  drawer.style.setProperty("--all", values.length);
  // The extras first: overflow is clipped on the left, the side they open to.
  values.slice(SHOWN).reverse().forEach(function (v) { drawer.appendChild(quick(m, v, true)); });
  values.slice(0, SHOWN).forEach(function (v) { drawer.appendChild(quick(m, v, false)); });
  bar.appendChild(drawer);

  var add = el("button", "msgbar-btn reactdrawer-add");
  add.type = "button";
  add.setAttribute("aria-label", "Add reaction");
  add.title = "Add reaction";
  add.appendChild(icon("emoji-add"));
  add.addEventListener("click", function (e) { e.stopPropagation(); openPickerFor(m, add); });
  bar.appendChild(add);
  bar.appendChild(el("span", "msgbar-sep"));
});
