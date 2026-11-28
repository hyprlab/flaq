/* Choosing people: a field of chips with a search under it, by name, @handle
 * or title, each with their presence. Used by New message, Create channel's
 * second step and Add people. Keys: up and down move, Enter picks, Backspace
 * in an empty field takes the last chip off.
 *
 *   var p = peoplePicker({label, placeholder, exclude, includeMe, onChange, onEnter})
 *   p.root  p.chosen() -> [ids]  p.set(ids)  p.focus()  p.opts.exclude
 */
import { icon } from "./icons.js";
import { avatar, el, isMe } from "./names.js";
import { state, user } from "./store.js";

var LIMIT = 60, seq = 0;

function haystack(u) {
  return [u.display_name, u.name, u.handle, u.title].join(" ").toLowerCase();
}

// Every word typed must start a word of theirs; a name that starts with it comes first.
function matches(u, words) {
  var hay = haystack(u);
  return words.every(function (w) { return hay.indexOf(w) === 0 || hay.indexOf(" " + w) !== -1 || hay.indexOf("@" + w) !== -1; });
}

function byName(a, b) { return a.display_name.localeCompare(b.display_name); }

export function candidates(query, opts) {
  var words = query.toLowerCase().replace(/^@/, "").split(/\s+/).filter(Boolean);
  var exclude = new Set(opts.exclude || []);
  var people = Array.from(state.users.values()).filter(function (u) {
    if (u.is_active === false || exclude.has(u.id)) return false;
    if (isMe(u.id) && !opts.includeMe) return false;
    return matches(u, words);
  }).sort(byName);
  var me = people.filter(function (u) { return isMe(u.id); });
  return me.concat(people.filter(function (u) { return !isMe(u.id); })).slice(0, LIMIT);
}

export function personLine(u, size) {
  var who = el("span", "pline");
  who.appendChild(avatar(u.id, size || 28, true));
  var text = el("span", "pline-text");
  text.appendChild(el("span", "pline-name", u.display_name + (isMe(u.id) ? " (you)" : "")));
  text.appendChild(el("span", "pline-meta", ["@" + u.handle, u.title].filter(Boolean).join(" · ")));
  who.appendChild(text);
  return who;
}

function chip(id, onRemove) {
  var u = user(id), c = el("span", "pchip");
  c.appendChild(avatar(id, 20));
  c.appendChild(el("span", "pchip-name", isMe(id) ? u.display_name + " (you)" : u.display_name));
  var x = el("button", "pchip-x");
  x.type = "button";
  x.setAttribute("aria-label", "Remove " + u.display_name);
  x.appendChild(icon("close"));
  x.addEventListener("click", function () { onRemove(id); });
  c.appendChild(x);
  return c;
}

function Picker(opts) {
  this.opts = opts || {};
  this.chosenIds = [];
  this.active = 0;
  this.rows = [];
  this.listId = "picker-list-" + (++seq);
  this.root = el("div", "picker");
  this.box = el("div", "picker-box");
  this.input = el("input", "picker-input");
  this.list = el("div", "picker-results");
  this.build();
}

Picker.prototype.build = function () {
  var self = this, input = this.input;
  input.type = "text";
  input.autocomplete = "off";
  input.setAttribute("aria-label", this.opts.label || "Find people");
  input.setAttribute("role", "combobox");
  input.setAttribute("aria-controls", this.listId);
  input.setAttribute("aria-expanded", "true");
  this.list.id = this.listId;
  this.list.setAttribute("role", "listbox");
  this.box.appendChild(input);
  this.root.append(this.box, this.list);
  input.addEventListener("input", function () { self.active = 0; self.drawResults(); });
  input.addEventListener("keydown", function (e) { self.onKey(e); });
  this.box.addEventListener("click", function (e) { if (e.target === self.box) input.focus(); });
  this.drawChips();
  this.drawResults();
};

Picker.prototype.changed = function () {
  this.drawChips();
  this.drawResults();
  if (this.opts.onChange) this.opts.onChange(this.chosen());
};

Picker.prototype.toggle = function (id) {
  var i = this.chosenIds.indexOf(id);
  if (i === -1) this.chosenIds.push(id); else this.chosenIds.splice(i, 1);
  this.input.value = "";
  this.changed();
  this.input.focus();
};

Picker.prototype.drawChips = function () {
  var self = this;
  this.box.querySelectorAll(".pchip").forEach(function (c) { c.remove(); });
  this.chosenIds.forEach(function (id) {
    self.box.insertBefore(chip(id, function (x) { self.toggle(x); }), self.input);
  });
  this.input.placeholder = this.chosenIds.length ? "" : this.opts.placeholder || "Type a name or @handle";
};

Picker.prototype.row = function (u, i) {
  var self = this, r = el("button", "picker-row");
  r.type = "button";
  r.id = this.listId + "-" + u.id;
  r.tabIndex = -1;
  r.setAttribute("role", "option");
  r.setAttribute("aria-selected", this.chosenIds.indexOf(u.id) !== -1 ? "true" : "false");
  r.appendChild(personLine(u));
  r.appendChild(icon("tick", "picker-tick"));
  r.addEventListener("mousedown", function (e) { e.preventDefault(); });   // keep focus in the field
  r.addEventListener("click", function () { self.active = i; self.toggle(u.id); });
  return r;
};

Picker.prototype.drawResults = function () {
  var q = this.input.value.trim();
  this.rows = candidates(q, this.opts).map(this.row, this);
  this.active = Math.min(this.active, Math.max(0, this.rows.length - 1));
  if (this.rows.length) this.list.replaceChildren.apply(this.list, this.rows);
  else this.list.replaceChildren(el("p", "picker-empty", q ? "Nobody matches \u201c" + q + "\u201d." : "There's nobody else to add."));
  this.mark();
};

Picker.prototype.mark = function () {
  var self = this, on = this.rows[this.active];
  this.rows.forEach(function (r, i) { r.classList.toggle("is-active", i === self.active); });
  if (on) { this.input.setAttribute("aria-activedescendant", on.id); on.scrollIntoView({ block: "nearest" }); }
  else this.input.removeAttribute("aria-activedescendant");
};

Picker.prototype.move = function (step) {
  if (!this.rows.length) return;
  this.active = (this.active + step + this.rows.length) % this.rows.length;
  this.mark();
};

Picker.prototype.enter = function () {
  var on = this.rows[this.active];
  if (this.input.value.trim() && on) on.click();
  else if (this.opts.onEnter) this.opts.onEnter();
};

Picker.prototype.onKey = function (e) {
  var keys = { ArrowDown: 1, ArrowUp: -1 };
  if (keys[e.key]) { e.preventDefault(); this.move(keys[e.key]); return; }
  if (e.key === "Enter") { e.preventDefault(); this.enter(); return; }
  if (e.key === "Backspace" && !this.input.value && this.chosenIds.length) {
    this.toggle(this.chosenIds[this.chosenIds.length - 1]);
  }
};

Picker.prototype.chosen = function () { return this.chosenIds.slice(); };
Picker.prototype.focus = function () { this.input.focus(); };
Picker.prototype.set = function (ids) {
  this.chosenIds = ids.slice();
  this.input.value = "";
  this.active = 0;
  this.changed();
};

export function peoplePicker(opts) { return new Picker(opts); }
