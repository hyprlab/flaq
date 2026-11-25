/* A red dot on the tab's icon while there are unread mentions. The logo is
 * drawn onto a small canvas once per change, not once per message. */
import { on, totalUnread } from "./store.js";

var link = document.querySelector('link[rel="icon"]');
var plainHref = link && link.href, plainType = link && link.type;
var logo = null, shown = false;

function badged(img) {
  var canvas = document.createElement("canvas");
  canvas.width = canvas.height = 64;
  var g = canvas.getContext("2d");
  g.drawImage(img, 0, 0, 64, 64);
  g.beginPath();
  g.arc(48, 16, 15, 0, 2 * Math.PI);
  g.fillStyle = "#E0294A";
  g.fill();
  g.lineWidth = 4;
  g.strokeStyle = "#FFFFFF";
  g.stroke();
  return canvas.toDataURL("image/png");
}

function paint() {
  if (shown) {
    link.type = "image/png";
    link.href = badged(logo);
  } else {
    link.type = plainType;
    link.href = plainHref;
  }
}

function update() {
  var want = totalUnread() > 0;
  if (want === shown) return;
  shown = want;
  if (logo && logo.complete) { paint(); return; }
  logo = new Image();
  logo.onload = paint;
  logo.src = plainHref;
}

if (link && document.getElementById("boot")) {
  update();
  on("convs", update);
}
