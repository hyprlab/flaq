/* Small page helpers more than one module needs. */

// An inline form error: shown with a message, hidden without one.
export function formError(el, message) {
  el.textContent = message || "";
  el.hidden = !message;
}
