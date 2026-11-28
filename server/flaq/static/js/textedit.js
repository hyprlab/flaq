/* Small edits to a textarea that keep the undo history: wrapping the
 * selection in markers (*bold*), or a token being completed. */

export function wrapSelection(input, before, after) {
  var start = input.selectionStart, end = input.selectionEnd, chosen = input.value.slice(start, end);
  input.focus();
  input.setRangeText(before + chosen + after, start, end, "select");
  if (!chosen) input.setSelectionRange(start + before.length, start + before.length);
  else input.setSelectionRange(start + before.length, start + before.length + chosen.length);
}

// The word being typed just before the caret, if it starts with one of the
// trigger characters at a word boundary: {trigger, query, start}.
export function tokenAtCaret(input, triggers) {
  var caret = input.selectionStart, upto = input.value.slice(0, caret);
  var m = /(^|[\s(])([@#:/][^\s@#:]*)$/.exec(upto);
  if (!m || triggers.indexOf(m[2][0]) === -1) return null;
  var start = caret - m[2].length;
  if (m[2][0] === "/" && start !== 0) return null;
  return { trigger: m[2][0], query: m[2].slice(1), start: start, end: caret };
}

export function replaceRange(input, start, end, text) {
  input.focus();
  input.setRangeText(text, start, end, "end");
  input.dispatchEvent(new Event("input", { bubbles: true }));
}
