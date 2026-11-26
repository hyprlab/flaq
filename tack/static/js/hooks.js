/* Where feature modules plug into the core without the core importing them.
 *
 *   provide("message:attachments", fn)   files.js draws a message's files
 *   run("message:attachments", msg)      the core asks every provider
 *
 * The hooks in use, and who provides them:
 *   message:attachments (msg) -> Element      files
 *   message:reactions (msg) -> Element         reactions
 *   message:toolbar (bar, msg)                 reactions: the quick-reaction drawer
 *   format:text (box)                          emoji: :shortcodes: (rewrites box.html)
 *   composer:tools (composer)                  files, emoji: buttons in the toolbar
 *   composer:files (composer) -> [entries]     files: sealed uploads to send, {id, key, name, ...}
 *   composer:sent (composer)                   files: clear the tray
 *   composer:drop (composer, files)            files: dropped or pasted files
 *   composer:target (composer)                 files: moved to another conversation or thread
 *   composer:busy (composer) -> Promise|null   files: uploads running; send waits for true
 *   composer:unsent (composer, fileIds)        files: the send failed, put the files back
 *   conversation:files (convId, root)          files: the details dialog's list of files
 *   profile:open (userId, anchor)              people: the profile card (profile.js)
 *   profile:extra (box, user)                  e2e-safety: "Security code" on a profile
 *   conversation:details (convId, tab)         channels: the details dialog (details.js)
 *   picker:open (anchor, onPick)               emoji: the emoji picker
 *   message:new (msg, conv)                    notify: a notification, a sound
 *   me:menu (button)                           memenu: status, away, pause notifications
 *   view:<name> (root)                         channels, people, threads, activity, saved, search
 */
var registry = {};

export function provide(name, fn) {
  (registry[name] = registry[name] || []).push(fn);
}

export function run(name) {
  var args = Array.prototype.slice.call(arguments, 1);
  return (registry[name] || []).map(function (fn) { return fn.apply(null, args); });
}

// The first provider's answer, or undefined when nothing provides it.
export function first(name) {
  var fns = registry[name];
  if (!fns || !fns.length) return undefined;
  return fns[0].apply(null, Array.prototype.slice.call(arguments, 1));
}

export function has(name) {
  return !!(registry[name] && registry[name].length);
}
