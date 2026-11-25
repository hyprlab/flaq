/* The state the page was rendered with, embedded as JSON by main.bootstrap(),
 * loaded into the store before any view draws. Imported first by app.js. */
import { load } from "./store.js";

var el = document.getElementById("boot");
if (el) load(JSON.parse(el.textContent));
