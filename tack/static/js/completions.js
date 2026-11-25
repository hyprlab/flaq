/* What the composer completes: @people (and @here, @channel), #channels,
 * and /commands at the start of a message. */
import { rank, register } from "./autocomplete.js";
import { avatar, el } from "./names.js";
import { state } from "./store.js";

function byRank(items) {
  return items.filter(function (x) { return x.score >= 0; }).sort(function (a, b) {
    return b.score - a.score || a.label.localeCompare(b.label);
  });
}

register("@", function (q) {
  var people = Array.from(state.users.values()).filter(function (u) { return u.is_active !== false; }).map(function (u) {
    var score = Math.max(rank(u.handle, q), rank(u.display_name, q));
    return { score: score, label: u.display_name, detail: "@" + u.handle, insert: "@" + u.handle + " ", icon: avatar(u.id, 20, true) };
  });
  var specials = [["here", "Notify everyone active here"], ["channel", "Notify everyone in this channel"]].map(function (s) {
    return { score: rank(s[0], q), label: "@" + s[0], detail: s[1], insert: "@" + s[0] + " " };
  });
  return byRank(people).concat(byRank(specials));
});

register("#", function (q) {
  return byRank(Array.from(state.convs.values()).filter(function (c) {
    return c.kind === "channel" || (c.kind === "private" && c.membership);
  }).map(function (c) {
    return { score: rank(c.name, q), label: "#" + c.name, detail: c.purpose || "", insert: "#" + c.name + " ", icon: el("span", "conv-icon conv-icon--" + c.kind, c.kind === "channel" ? "#" : "") };
  }));
});

register("/", function (q) {
  return byRank(state.commands.map(function (c) {
    return { score: rank(c.name, q), label: "/" + c.name + (c.usage ? " " + c.usage : ""), detail: c.description, insert: "/" + c.name + " " };
  }));
});
