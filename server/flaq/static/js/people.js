/* How the console draws a person: an element helper, and their picture or
 * initials on a color of their own (the apps use the same hues). */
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

// A square avatar with rounded corners.
export function avatar(u, size) {
  var box = el("span", "av");
  box.style.setProperty("--av", (size || 36) + "px");
  if (u.avatar_url) {
    var img = el("img");
    img.src = u.avatar_url;
    img.alt = "";
    img.loading = "lazy";
    box.appendChild(img);
  } else {
    box.textContent = initials(u);
    box.style.setProperty("--av-hue", HUES[u.id % HUES.length]);
  }
  return box;
}
