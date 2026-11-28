/* A yes-or-no question, for what can't be undone. Everything recoverable
 * gets Undo instead (docs/DESIGN.md). */
var dialog = document.getElementById("confirm-modal");

export function confirmDialog(title, text, actionLabel) {
  return new Promise(function (resolve) {
    if (!dialog) { resolve(window.confirm(title)); return; }
    dialog.querySelector(".confirm-title").textContent = title;
    dialog.querySelector(".confirm-text").textContent = text;
    var yes = dialog.querySelector("[data-confirm]");
    yes.textContent = actionLabel || "OK";
    function done(answer) {
      yes.removeEventListener("click", onYes);
      dialog.removeEventListener("close", onClose);
      if (dialog.open) dialog.close();
      resolve(answer);
    }
    function onYes() { done(true); }
    function onClose() { done(false); }
    yes.addEventListener("click", onYes);
    dialog.addEventListener("close", onClose);
    dialog.showModal();
    yes.focus();
  });
}
