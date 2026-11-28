/* Toasts: a confirmation or an error at the top of the page, with an
 * optional action such as Undo. */

var toastTimer, toastLeaveTimer;

function dismissToast(el) {
  if (el.hidden) return;
  el.classList.add("is-leaving");
  clearTimeout(toastLeaveTimer);
  toastLeaveTimer = setTimeout(function () {
    el.hidden = true;
    el.classList.remove("is-leaving");
  }, 260);
}

// toast("Saved") · toast("Deleted", "Undo", fn) · toast(err.message, null, null, true)
export function toast(message, actionLabel, actionFn, isError) {
  var el = document.getElementById("toast");
  if (!el) return;
  clearTimeout(toastTimer);
  clearTimeout(toastLeaveTimer);
  el.classList.remove("is-leaving");
  el.classList.toggle("toast--error", !!isError);
  el.textContent = message;
  if (actionLabel) {
    var action = document.createElement("button");
    action.className = "toast-action";
    action.textContent = actionLabel;
    action.addEventListener("click", function () {
      clearTimeout(toastTimer);
      dismissToast(el);
      actionFn();
    });
    el.appendChild(action);
  }
  el.hidden = false;
  toastTimer = setTimeout(function () { dismissToast(el); }, actionLabel ? 3500 : 2600);
}

export function toastError(err) { toast(err.message || String(err), null, null, true); }
