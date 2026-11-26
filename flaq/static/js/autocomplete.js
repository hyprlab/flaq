/* Completing what is being typed in a composer: @people, #channels,
 * /commands, and :emoji: (registered by the emoji module). A provider is
 * register(trigger, fn): fn(query) returns up to a few dozen items of
 * {label, detail, insert, icon}. Arrow keys move, Tab or Enter picks, Escape
 * closes. The popup sits above the composer it serves. */
import { el } from "./names.js";
import { replaceRange, tokenAtCaret } from "./textedit.js";

var providers = {};
var LIMIT = 8;

export function register(trigger, fn) { providers[trigger] = fn; }

function Popup(composer) {
  this.composer = composer;
  this.box = el("div", "ac-pop");
  this.box.setAttribute("role", "listbox");
  this.box.hidden = true;
  composer.form.appendChild(this.box);
  this.items = [];
  this.at = 0;
  this.token = null;
}

Popup.prototype.update = function () {
  var input = this.composer.input;
  var token = tokenAtCaret(input, Object.keys(providers));
  var items = token ? (providers[token.trigger](token.query.toLowerCase(), this.composer) || []).slice(0, LIMIT) : [];
  if (token && token.trigger === ":" && token.query.length < 2) items = [];
  this.token = token;
  this.items = items;
  this.at = 0;
  this.draw();
};

Popup.prototype.draw = function () {
  var self = this;
  this.box.hidden = !this.items.length;
  this.box.replaceChildren.apply(this.box, this.items.map(function (item, i) {
    var row = el("button", "ac-item" + (i === self.at ? " is-active" : ""));
    row.type = "button";
    row.setAttribute("role", "option");
    if (item.icon) row.appendChild(item.icon);
    row.appendChild(el("span", "ac-label", item.label));
    if (item.detail) row.appendChild(el("span", "ac-detail", item.detail));
    row.addEventListener("mousedown", function (e) { e.preventDefault(); self.pick(i); });
    return row;
  }));
};

Popup.prototype.pick = function (i) {
  var item = this.items[i], token = this.token;
  if (!item || !token) return;
  replaceRange(this.composer.input, token.start, token.end, item.insert);
  this.close();
};

Popup.prototype.close = function () {
  this.items = [];
  this.box.hidden = true;
};

Popup.prototype.onKey = function (e) {
  if (this.box.hidden) return;
  var moves = { ArrowDown: 1, ArrowUp: -1 };
  if (moves[e.key]) {
    e.preventDefault();
    this.at = (this.at + moves[e.key] + this.items.length) % this.items.length;
    this.draw();
  } else if (e.key === "Enter" || e.key === "Tab") {
    e.preventDefault();
    this.pick(this.at);
  } else if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    this.close();
  }
};

export function attach(composer) {
  var popup = new Popup(composer), input = composer.input;
  // Capture: the popup's keys win over the composer's Enter-to-send.
  input.addEventListener("keydown", function (e) { popup.onKey(e); }, true);
  input.addEventListener("input", function () { popup.update(); });
  input.addEventListener("click", function () { popup.update(); });
  input.addEventListener("blur", function () { setTimeout(function () { popup.close(); }, 120); });
  return popup;
}

// Rank by where the query appears: at the start of a word beats inside one.
export function rank(text, query) {
  var t = text.toLowerCase(), at = t.indexOf(query);
  if (at === -1) return -1;
  if (at === 0) return 3;
  return /[\s._-]/.test(t[at - 1]) ? 2 : 1;
}
