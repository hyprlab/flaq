/* Channels and people, matched in the browser: the search view's Channels and
 * People sections, the quick switcher, and the conversations an in: modifier
 * names. Nothing typed reaches the server for these; the public channels are
 * fetched once (GET /api/v1/channels, which takes no query) and kept.
 *
 *   publicChannels()        Promise of every channel the person may browse
 *   matchChannels(text, l)  channels (yours, and those of list l) whose names match
 *   matchPeople(text)       people whose names or handles match, best first
 *   inValue(c)              how in: names a conversation: #name, @handle, @a,@b
 *   personByHandle(value)   the person a from: value names, or undefined
 *   conversationNamed(v)    the conversation of yours an in: value names, or null
 */
import { get } from "./api.js";
import { fold, score } from "./match.js";
import { state } from "./store.js";

var FRESH = 5 * 60 * 1000;   // the list is fetched again after this long
var SHOWN = 8;
var CLOSE = 40;              // a score of at least this: the text is in the name
var channels = null, fetchedAt = 0;

export function publicChannels() {
  if (!channels || Date.now() - fetchedAt > FRESH) {
    fetchedAt = Date.now();
    channels = get("/api/v1/channels").then(function (d) { return d.channels || []; }, function () {
      channels = null;
      return [];
    });
  }
  return channels;
}

function best(items, rank) {
  return items.map(function (it) { return [it, rank(it)]; })
    .filter(function (p) { return p[1] >= CLOSE; })
    .sort(function (a, b) { return b[1] - a[1] || fold(a[0].name || a[0].display_name).localeCompare(fold(b[0].name || b[0].display_name)); })
    .slice(0, SHOWN).map(function (p) { return p[0]; });
}

// Channels you're in, then public ones you aren't, by name; archived ones left out.
export function matchChannels(text, browsable) {
  var byId = new Map();
  (browsable || []).concat(Array.from(state.convs.values())).forEach(function (c) {
    if ((c.kind === "channel" || c.kind === "private") && !c.archived) byId.set(c.id, c);
  });
  var q = text.replace(/^#/, "");
  return best(Array.from(byId.values()), function (c) { return score(q, c.name); });
}

export function matchPeople(text) {
  var q = text.replace(/^@/, "");
  var people = Array.from(state.users.values()).filter(function (u) { return u.is_active !== false; });
  return best(people, function (u) { return Math.max(score(q, u.display_name), score(q, u.handle)); });
}

export function personByHandle(value) {
  var handle = value.replace(/^[<@]+|>$/g, "").toLowerCase();
  if (handle === "me") return state.me;
  return Array.from(state.users.values()).find(function (u) { return u.handle === handle; });
}

export function inValue(c) {
  if (c.kind === "channel" || c.kind === "private") return "#" + c.name;
  var others = (c.member_ids || []).filter(function (id) { return id !== state.me.id; });
  if (!others.length) return "@me";
  return others.map(function (id) { return "@" + (state.users.get(id) || {}).handle; }).join(",");
}

// As the server reads it: #name, @handle, @a,@b, or a bare name (a channel
// first, then a person).
export function conversationNamed(value) {
  var v = value.toLowerCase().replace(/,$/, ""), mine = Array.from(state.convs.values()).filter(function (c) {
    return c.membership;
  });
  var names = v[0] === "#" || v[0] === "@" ? [v] : ["#" + v, "@" + v];
  for (var i = 0; i < names.length; i++) {
    var found = mine.find(function (c) { return inValue(c).toLowerCase() === names[i]; });
    if (found) return found;
  }
  return null;
}
