/* How people and conversations are named and pictured, everywhere. */
import { state, user } from "./store.js";

export function el(tag, cls, text) {
  var node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined && text !== null) node.textContent = text;
  return node;
}

var HUES = [262, 200, 160, 24, 330, 290, 120, 45, 185, 0];

function initials(u) {
  var parts = (u.display_name || "?").trim().split(/\s+/);
  return (parts[0][0] + (parts.length > 1 ? parts[parts.length - 1][0] : "")).toUpperCase();
}

// A square avatar with rounded corners; with presence, a dot in its corner.
export function avatar(userId, size, withPresence) {
  var u = user(userId), box = el("span", "av");
  box.style.setProperty("--av", (size || 36) + "px");
  if (u.avatar_url) {
    var img = el("img");
    img.src = u.avatar_url;
    img.alt = "";
    img.loading = "lazy";
    box.appendChild(img);
  } else {
    box.textContent = initials(u);
    box.style.setProperty("--av-hue", HUES[userId % HUES.length]);
  }
  if (withPresence) box.appendChild(presenceDot(userId));
  return box;
}

export function presenceDot(userId) {
  var dot = el("span", "presence");
  dot.setAttribute("data-presence", userId);
  paintPresence(dot, userId);
  return dot;
}

export function paintPresence(dot, userId) {
  var active = state.presence.has(userId), u = user(userId);
  dot.classList.toggle("is-active", active);
  dot.classList.toggle("is-dnd", !!u.dnd_until);
  dot.title = active ? "Active" : "Away";
}

export function isMe(userId) { return state.me && state.me.id === userId; }

function others(c) {
  return (c.member_ids || []).filter(function (id) { return !isMe(id); });
}

// The other person in a direct message; yourself in a note to self.
export function dmPartner(c) {
  var rest = others(c);
  return rest.length ? rest[0] : state.me.id;
}

export function convTitle(c) {
  if (!c) return "";
  if (c.kind === "channel" || c.kind === "private") return c.name;
  var rest = others(c);
  if (!rest.length) return state.me.display_name + " (you)";
  return rest.map(function (id) { return user(id).display_name; }).join(", ");
}

// "#general", "Ana Ruiz": how a conversation is written in running text.
export function convLabel(c) {
  if (!c) return "";
  return (c.kind === "channel" || c.kind === "private" ? "#" : "") + convTitle(c);
}

export function convIcon(c, size) {
  if (c.kind === "dm") return avatar(dmPartner(c), size || 20, true);
  var span = el("span", "conv-icon conv-icon--" + c.kind);
  span.textContent = c.kind === "channel" ? "#" : "";
  if (c.kind === "group") span.textContent = String(others(c).length);
  return span;
}

export function statusEmoji(u) {
  return u.status && u.status.emoji ? u.status.emoji : "";
}
