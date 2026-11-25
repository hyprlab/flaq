/* The signed-in person in the sidebar's foot: face, presence and status.
 * What the button opens is the "me:menu" hook's (status, away, pause). */
import { first } from "./hooks.js";
import { avatar } from "./names.js";
import { on, state } from "./store.js";

var face = document.getElementById("me-face");
var name = document.getElementById("user-name");
var status = document.getElementById("me-status");

function draw() {
  var me = state.me;
  face.replaceChildren(avatar(me.id, 30, true));
  name.textContent = me.display_name;
  var text = [me.status && me.status.emoji, me.status && me.status.text].filter(Boolean).join(" ");
  status.textContent = text || "@" + me.handle;
}

if (face) {
  draw();
  on("users", function (u) { if (u.id === state.me.id) draw(); });
  document.getElementById("me-button").addEventListener("click", function (e) {
    first("me:menu", e.currentTarget);
  });
}
