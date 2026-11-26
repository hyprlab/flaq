/* Keyboard shortcuts as each platform writes them: Cmd on a Mac, Ctrl
 * elsewhere. "Mod" in a shortcut means whichever of the two it is. */
export var isMac = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);

var MAC = { Mod: "⌘", Shift: "⇧", Alt: "⌥", Ctrl: "⌃" };

// The keys of "Mod+Shift+K", one label each: ["⌘", "⇧", "K"] or ["Ctrl", "Shift", "K"].
export function keyParts(shortcut) {
  return shortcut.split("+").map(function (k) {
    if (isMac && MAC[k]) return MAC[k];
    return k === "Mod" ? "Ctrl" : k;
  });
}

// The command key of a shortcut was held: Cmd on a Mac, Ctrl elsewhere.
export function modKey(e) {
  return isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
}

// Focus is in a place that takes typing.
export function inField(target) {
  return /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName) || !!target.isContentEditable;
}
