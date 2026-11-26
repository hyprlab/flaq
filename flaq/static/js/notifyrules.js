/* Whether a new message should notify, by Slack's rules: the same as
 * wanted() in notify.py, which decides for Web Push.
 *
 *   never your own, nor anything while notifications are paused
 *   the conversation's level ("default" falls back to yours): all, mentions, none
 *   a muted conversation only for a mention of you by name
 *   direct and group messages, @channel and @here count as mentions
 *   replies in threads you follow notify; other replies don't
 */
import { findMessage, state } from "./store.js";

export function pausedUntil(me) {
  var until = me && me.dnd_until ? new Date(me.dnd_until) : null;
  return until && until > new Date() ? until : null;
}

function level(c) {
  var own = c.membership && c.membership.notify;
  return own && own !== "default" ? own : state.me.notify || "mentions";
}

function follows(threadId) {
  var t = state.threads.get(threadId);
  if (t && typeof t.following === "boolean") return t.following;
  if (state.threadUnreads.has(threadId)) return true;
  var root = findMessage(threadId), me = state.me.id;
  return !!root && (root.user_id === me || (root.reply_user_ids || []).indexOf(me) !== -1);
}

// What the message is to me: named, called (@channel, @here while active),
// direct, a reply in its thread only, a reply in a thread I follow. A
// message still locked has no text yet; @channel and @here travel beside it.
export function relation(m, c) {
  var text = m.text || "", me = state.me.id;
  var all = m.mention_all || (/<!(channel|here)>/.exec(text) || [])[1];
  return {
    named: text.indexOf("<@" + me + ">") !== -1,
    called: all === "channel" || (all === "here" && state.presence.has(me)),
    direct: c.kind === "dm" || c.kind === "group",
    reply: !!m.thread_id && !m.broadcast,
    following: !!m.thread_id && follows(m.thread_id)
  };
}

export function decide(lvl, muted, r) {
  if (lvl === "none") return false;
  if (muted) return r.named;
  if (r.named || r.called || r.direct || r.following) return true;
  return lvl === "all" && !r.reply;
}

function relevant(m, c) {
  if (!c || !c.membership || !state.me) return false;
  if (m.user_id === state.me.id || m.kind === "system" || m.deleted || m.broken) return false;
  return !pausedUntil(state.me);
}

// assume: what to take as given about the message, such as {named: true}
// for one that can't be read yet.
export function wants(m, c, assume) {
  return relevant(m, c) && decide(level(c), !!c.membership.muted, Object.assign(relation(m, c), assume));
}
