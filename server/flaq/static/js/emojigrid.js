/* What the emoji picker shows: category tabs, the sections of emoji (or the
 * search results), moving through them with the arrow keys, and a preview
 * of the emoji under the pointer or the keyboard. emojipicker.js puts it
 * in a popover. */
import { escape } from "./format.js";
import { customEntries, emojiHtml, entryFor, frequent, search, standardGroups } from "./emojidata.js";
import { el } from "./names.js";

var TABS = {
  frequent: "🕘", custom: "✨", people: "😀", nature: "🐻", food: "🍔", activity: "⚽",
  travel: "🚗", objects: "💡", symbols: "🔣", flags: "🏁"
};

function sections() {
  var list = [];
  var used = frequent(27);
  if (used.length) list.push({ id: "frequent", label: "Frequently used", values: used });
  var mine = customEntries();
  if (mine.length) list.push({ id: "custom", label: "Custom", values: mine.map(function (e) { return e.char; }) });
  standardGroups().forEach(function (g) {
    list.push({ id: g.id, label: g.label, values: g.items.map(function (e) { return e.char; }) });
  });
  return list;
}

function cells(values) {
  return values.map(function (v) {
    var e = entryFor(v), label = e ? e.name : v;
    return '<button type="button" class="emojipick-cell" tabindex="-1" data-value="' + escape(v) +
      '" aria-label="' + escape(label) + '">' + emojiHtml(v) + "</button>";
  }).join("");
}

function sectionHtml(s) {
  return '<section class="emojipick-section" data-section="' + s.id + '">' +
    '<h4 class="emojipick-label">' + escape(s.label) + "</h4>" +
    '<div class="emojipick-grid">' + cells(s.values) + "</div></section>";
}

export function Grid(parts) {
  this.tabs = parts.tabs;
  this.body = parts.body;
  this.foot = parts.foot;
  this.active = null;
  this.query = null;
  var self = this;
  this.body.addEventListener("mouseover", function (e) {
    var cell = e.target.closest(".emojipick-cell");
    if (cell) self.preview(cell.getAttribute("data-value"));
  });
  this.body.addEventListener("scroll", function () { self.spy(); });
}

Grid.prototype.show = function (query) {
  query = query.trim();
  if (query === this.query) return;
  this.query = query;
  this.active = null;
  this.body.scrollTop = 0;
  this.preview(null);
  if (query) this.showResults(query);
  else this.showAll();
};

Grid.prototype.showAll = function () {
  var list = sections(), self = this;
  this.body.innerHTML = list.map(sectionHtml).join("");
  this.tabs.hidden = false;
  this.tabs.replaceChildren.apply(this.tabs, list.map(function (s) {
    var b = el("button", "emojipick-tab", TABS[s.id] || "•");
    b.type = "button";
    b.title = s.label;
    b.setAttribute("aria-label", s.label);
    b.setAttribute("data-tab", s.id);
    b.addEventListener("click", function () { self.jump(s.id); });
    return b;
  }));
  this.spy();
};

Grid.prototype.showResults = function (query) {
  var found = search(query, 180);
  this.tabs.hidden = true;
  if (!found.length) {
    this.body.innerHTML = '<p class="emojipick-empty">No emoji match “' + escape(query) + "”.</p>";
    return;
  }
  this.body.innerHTML = sectionHtml({ id: "results", label: "Search results", values: found.map(function (e) { return e.char; }) });
  this.setActive(this.body.querySelector(".emojipick-cell"));
};

Grid.prototype.jump = function (id) {
  var sec = this.body.querySelector('[data-section="' + id + '"]');
  if (sec) this.body.scrollTop = sec.offsetTop;
};

// The tab of the section at the top of the scroll.
Grid.prototype.spy = function () {
  var top = this.body.scrollTop + 8, current = null;
  this.body.querySelectorAll(".emojipick-section").forEach(function (sec) {
    if (sec.offsetTop <= top) current = sec.getAttribute("data-section");
  });
  this.tabs.querySelectorAll(".emojipick-tab").forEach(function (t) {
    t.classList.toggle("is-active", t.getAttribute("data-tab") === current);
  });
};

Grid.prototype.preview = function (value) {
  var e = value && entryFor(value);
  this.foot.replaceChildren();
  if (!e) {
    this.foot.appendChild(el("span", "emojipick-hint", "Pick an emoji"));
    return;
  }
  var glyph = el("span", "emojipick-glyph");
  glyph.innerHTML = emojiHtml(value);
  var text = el("span", "emojipick-text");
  text.appendChild(el("span", "emojipick-name", e.custom ? ":" + e.name + ":" : e.name));
  text.appendChild(el("span", "emojipick-code", e.custom ? "Custom emoji" : ":" + e.codes[0] + ":"));
  this.foot.appendChild(glyph);
  this.foot.appendChild(text);
};

Grid.prototype.setActive = function (cell) {
  if (this.active) this.active.classList.remove("is-active");
  this.active = cell || null;
  if (!cell) return;
  cell.classList.add("is-active");
  cell.scrollIntoView({ block: "nearest" });
  this.preview(cell.getAttribute("data-value"));
};

// The nearest cell in the next row up or down, across sections.
function vertical(list, i, dir) {
  var top = list[i].offsetTop, left = list[i].offsetLeft, row = null, best = null;
  for (var j = i + dir; j >= 0 && j < list.length; j += dir) {
    var t = list[j].offsetTop;
    if (t === top) continue;
    if (row === null) row = t;
    if (t !== row) break;
    if (!best || Math.abs(list[j].offsetLeft - left) < Math.abs(best.offsetLeft - left)) best = list[j];
  }
  return best;
}

// Arrow keys: returns whether the key was used.
Grid.prototype.move = function (key) {
  var list = Array.prototype.slice.call(this.body.querySelectorAll(".emojipick-cell"));
  var i = list.indexOf(this.active), n = list.length;
  if (!n || (i === -1 && (key === "ArrowLeft" || key === "ArrowRight"))) return false;
  if (i === -1) this.setActive(list[0]);
  else if (key === "ArrowRight") this.setActive(list[Math.min(i + 1, n - 1)]);
  else if (key === "ArrowLeft") this.setActive(list[Math.max(i - 1, 0)]);
  else this.setActive(vertical(list, i, key === "ArrowDown" ? 1 : -1) || this.active);
  return true;
};

Grid.prototype.activeValue = function () {
  return this.active ? this.active.getAttribute("data-value") : null;
};
