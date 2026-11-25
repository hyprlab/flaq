/* The filter chips over search results. Each writes its modifier into the
 * query (from:@ana, in:#general, has:file, after:2026-11-01) and the search
 * runs again, so what the chips show and what the box says never differ. */
import { icon } from "./icons.js";
import { fold, score } from "./match.js";
import { avatar, convIcon, convLabel, el } from "./names.js";
import { closePopover, openPopover } from "./popover.js";
import { hasOn, mods, toggleHas, withMod } from "./searchmods.js";
import { state } from "./store.js";

var HAS = [["file", "Files"], ["image", "Images"], ["link", "Links"], ["pin", "Pinned"]];
var shortDay = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", timeZone: "UTC" });

function chip(label, on, onClick) {
  var b = el("button", "sf-chip" + (on ? " is-on" : ""));
  b.type = "button";
  b.setAttribute("aria-pressed", on ? "true" : "false");
  b.appendChild(el("span", null, label));
  b.addEventListener("click", function () { onClick(b); });
  return b;
}

function menuChip(label, on, onClick) {
  var b = chip(label, on, onClick);
  b.setAttribute("aria-haspopup", "true");
  b.appendChild(icon("chevron-down", "sf-chev"));
  return b;
}

function personByHandle(value) {
  var handle = value.replace(/^[<@]+|>$/g, "").toLowerCase();
  if (handle === "me") return state.me;
  return Array.from(state.users.values()).find(function (u) { return u.handle === handle; });
}

// The conversation as the in: modifier names it: #name, @handle, or @a,@b.
function inValue(c) {
  if (c.kind === "channel" || c.kind === "private") return "#" + c.name;
  var others = (c.member_ids || []).filter(function (id) { return id !== state.me.id; });
  if (!others.length) return "@me";
  return others.map(function (id) { return "@" + (state.users.get(id) || {}).handle; }).join(",");
}

function option(face, label, onPick) {
  var b = el("button", "menuopt sf-opt");
  b.type = "button";
  if (face) b.appendChild(face);
  b.appendChild(el("span", "sf-opt-label", label));
  b.addEventListener("click", function () { closePopover(); onPick(); });
  return b;
}

// A popover with a box to narrow a list: items are [face, label, value].
function picker(anchor, placeholder, clearLabel, items, onPick) {
  var pop = el("div", "menupop sf-pop"), field = el("input", "sf-pop-input"), opts = el("div", "sf-pop-list");
  field.type = "text";
  field.placeholder = placeholder;
  field.setAttribute("aria-label", placeholder);
  function draw() {
    var q = field.value.trim();
    var shown = items.map(function (it) { return [it, score(q, it[1])]; })
      .filter(function (p) { return p[1] > 0; })
      .sort(function (a, b) { return b[1] - a[1] || fold(a[0][1]).localeCompare(fold(b[0][1])); })
      .slice(0, 30);
    var nodes = q ? [] : [option(null, clearLabel, function () { onPick(null); })];
    shown.forEach(function (p) { nodes.push(option(p[0][0](), p[0][1], function () { onPick(p[0][2]); })); });
    if (!nodes.length) nodes.push(el("p", "sf-pop-empty", "No matches."));
    opts.replaceChildren.apply(opts, nodes);
  }
  field.addEventListener("input", draw);
  field.addEventListener("keydown", function (e) {
    var first = opts.querySelector(".menuopt");
    if (e.key === "Enter" && first) { e.preventDefault(); first.click(); }
  });
  draw();
  pop.append(field, opts);
  openPopover(pop, anchor);
}

function people() {
  return Array.from(state.users.values()).filter(function (u) { return u.is_active !== false; }).map(function (u) {
    var label = u.display_name + (u.id === state.me.id ? " (you)" : "");
    return [function () { return avatar(u.id, 20); }, label, "@" + (u.id === state.me.id ? "me" : u.handle)];
  });
}

function conversations() {
  return Array.from(state.convs.values()).filter(function (c) { return c.membership; }).map(function (c) {
    return [function () { return convIcon(c, 20); }, convLabel(c), inValue(c)];
  });
}

function fromChip(q, change) {
  var value = (mods(q).from || [])[0], who = value && personByHandle(value);
  var label = value ? "From: " + (who ? who.display_name : value) : "From";
  return menuChip(label, !!value, function (b) {
    picker(b, "Find a person", "Anyone", people(), function (v) { change(withMod(q, "from", v ? [v] : [])); });
  });
}

function inChip(q, change) {
  var value = (mods(q).in || [])[0], c = value && Array.from(state.convs.values()).find(function (x) {
    return x.membership && inValue(x).toLowerCase() === value.toLowerCase();
  });
  var label = value ? "In: " + (c ? convLabel(c) : value) : "In";
  return menuChip(label, !!value, function (b) {
    picker(b, "Find a conversation", "Anywhere", conversations(), function (v) { change(withMod(q, "in", v ? [v] : [])); });
  });
}

function day(value) {
  return /^\d{4}-\d{2}-\d{2}$/.test(value || "") ? shortDay.format(new Date(value + "T00:00:00Z")) : value;
}

function dateLabel(m) {
  var after = (m.after || []).slice(-1)[0], before = (m.before || []).slice(-1)[0], on = (m.on || []).slice(-1)[0];
  if (on) return "On " + day(on);
  if (after && before) return day(after) + " – " + day(before);
  if (after) return "After " + day(after);
  return before ? "Before " + day(before) : "";
}

function dateField(label, value) {
  var wrap = el("label", "field sf-date"), input = el("input");
  wrap.appendChild(el("span", "field-label", label));
  input.type = "date";
  input.value = /^\d{4}-\d{2}-\d{2}$/.test(value || "") ? value : "";
  wrap.appendChild(input);
  return wrap;
}

function datePop(anchor, q, change) {
  var m = mods(q), pop = el("div", "menupop sf-pop sf-pop--dates");
  var after = dateField("After", (m.after || []).slice(-1)[0]), before = dateField("Before", (m.before || []).slice(-1)[0]);
  var row = el("div", "sf-pop-actions"), clear = el("button", "btn btn--ghost btn--xs", "Any time");
  var apply = el("button", "btn btn--primary btn--xs", "Apply");
  clear.type = apply.type = "button";
  function set(a, b) {
    closePopover();
    change(withMod(withMod(withMod(q, "on", []), "after", a ? [a] : []), "before", b ? [b] : []));
  }
  clear.addEventListener("click", function () { set("", ""); });
  apply.addEventListener("click", function () { set(after.querySelector("input").value, before.querySelector("input").value); });
  row.append(clear, apply);
  pop.append(after, before, row);
  openPopover(pop, anchor);
}

export function drawFilters(box, q, change) {
  var label = dateLabel(mods(q));
  var chips = [fromChip(q, change), inChip(q, change)];
  HAS.forEach(function (h) {
    chips.push(chip(h[1], hasOn(q, h[0]), function () { change(toggleHas(q, h[0])); }));
  });
  chips.push(menuChip(label || "Date", !!label, function (b) { datePop(b, q, change); }));
  box.replaceChildren.apply(box, chips);
}
