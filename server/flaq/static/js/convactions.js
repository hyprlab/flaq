/* What a person can do to a conversation they are in, wherever it is
 * offered (the sidebar's row menu, the details dialog): star, mute, notify
 * level, mark read, copy its link, leave or close it. Toggles change at once
 * and roll back with an error if the server refuses. */
import { api, patch } from "./api.js";
import { confirmDialog } from "./confirm.js";
import { convLabel } from "./names.js";
import { convPath, go } from "./router.js";
import { conv, emit, removeConv, state, upsertConv } from "./store.js";
import { toast, toastError } from "./toast.js";

function base(id) { return "/api/v1/conversations/" + id; }

export function isChannel(c) { return c.kind === "channel" || c.kind === "private"; }

// Change your own settings for a conversation: {starred}, {muted}, {notify}, {hidden}.
export function setMembership(c, change) {
  var before = Object.assign({}, c.membership);
  Object.assign(c.membership, change);
  emit("convs", c);
  return patch(base(c.id) + "/membership", change).then(function (d) {
    upsertConv(d.conversation);
    return d.conversation;
  }, function (err) {
    var now = conv(c.id);
    if (now && now.membership) Object.assign(now.membership, before);
    emit("convs", now || c);
    toastError(err);
    throw err;
  });
}

export function toggleStar(c) { return setMembership(c, { starred: !c.membership.starred }); }

export function toggleMute(c) {
  var muted = !c.membership.muted;
  return setMembership(c, { muted: muted }).then(function () {
    toast(muted ? convLabel(c) + " is muted." : convLabel(c) + " is no longer muted.");
  }, function () {});
}

export function markRead(c) {
  var newest = c.last_message_id || 0;
  c.unread = 0;
  c.mentions = 0;
  c.membership.last_read_id = Math.max(c.membership.last_read_id, newest);
  emit("convs", c);
  return api(base(c.id) + "/read", { message_id: newest }).catch(toastError);
}

export function linkTo(c) { return location.origin + convPath(c.id); }

export function copyLink(c) {
  navigator.clipboard.writeText(linkTo(c)).then(function () { toast("Link copied."); }, function () {
    toastError(new Error("The link couldn't be copied. Your browser may not allow it here."));
  });
}

function away(c) {
  if (state.route.convId === c.id) go("/", true);
}

export function join(c) {
  return api(base(c.id) + "/join").then(function (d) {
    upsertConv(d.conversation);
    return d.conversation;
  });
}

// A public channel can be joined again, so leaving it offers Undo; a
// private one can't, so it asks first.
export function leave(c) {
  var ask = c.kind === "private"
    ? confirmDialog("Leave " + convLabel(c) + "?", "It's private, so someone in it will have to add you back.", "Leave")
    : Promise.resolve(true);
  return ask.then(function (yes) {
    if (!yes) return false;
    return api(base(c.id) + "/leave").then(function () {
      removeConv(c.id);
      away(c);
      if (c.kind === "private") { toast("You left " + convLabel(c) + "."); return true; }
      toast("You left " + convLabel(c) + ".", "Undo", function () {
        join(c).then(function () { go(convPath(c.id)); }, toastError);
      });
      return true;
    }, function (err) { toastError(err); return false; });
  });
}

// A direct message isn't left, only closed: it comes back with the next message.
export function closeConversation(c) {
  return setMembership(c, { hidden: true }).then(function () {
    away(c);
    toast("Closed " + convLabel(c) + ".", "Undo", function () { setMembership(c, { hidden: false }).catch(function () {}); });
    return true;
  }, function () { return false; });
}

export function canLeave(c) { return isChannel(c) && !!c.membership && !c.is_default; }

export function canManage(c) {
  return isChannel(c) && (state.me.is_admin || (!!c.membership && c.membership.role === "owner"));
}
