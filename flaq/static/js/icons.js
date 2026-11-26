/* The same icons as the templates' {{ icon() }}, from the sprite the page
 * carries (icons.sprite()). */
var NS = "http://www.w3.org/2000/svg";

export function icon(name, cls) {
  var svg = document.createElementNS(NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  if (cls) svg.setAttribute("class", cls);
  var use = document.createElementNS(NS, "use");
  use.setAttribute("href", "#i-" + name);
  svg.appendChild(use);
  return svg;
}
