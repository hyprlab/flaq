/* The keys a browser keeps between visits, in IndexedDB: the person's
 * identity (non-extractable private keys) and each epoch's derived message
 * and search keys. The service worker reads the same store to open push
 * notifications. Signing out empties it. */
var NAME = "tack-e2e";
var STORES = ["identity", "epochs", "pins"];
var dbPromise = null;

function db() {
  if (!dbPromise) {
    dbPromise = new Promise(function (resolve, reject) {
      var req = indexedDB.open(NAME, 1);
      req.onupgradeneeded = function () {
        STORES.forEach(function (s) { if (!req.result.objectStoreNames.contains(s)) req.result.createObjectStore(s); });
      };
      req.onsuccess = function () { resolve(req.result); };
      req.onerror = function () { reject(req.error); };
    });
  }
  return dbPromise;
}

function run(store, mode, fn) {
  return db().then(function (d) {
    return new Promise(function (resolve, reject) {
      var tx = d.transaction(store, mode), req = fn(tx.objectStore(store));
      tx.oncomplete = function () { resolve(req && req.result); };
      tx.onerror = function () { reject(tx.error); };
    });
  });
}

export function load(store, key) { return run(store, "readonly", function (s) { return s.get(key); }); }
export function save(store, key, value) { return run(store, "readwrite", function (s) { return s.put(value, key); }); }

export function clearAll() {
  return Promise.all(STORES.map(function (s) { return run(s, "readwrite", function (st) { return st.clear(); }); }));
}

// Signing out forgets the keys too, before the form leaves the page.
document.addEventListener("submit", function (e) {
  var form = e.target;
  if (!form.matches || !form.matches('form[action$="/logout"]') || form.dataset.keysCleared) return;
  e.preventDefault();
  clearAll().catch(function () {}).then(function () {
    form.dataset.keysCleared = "1";
    form.requestSubmit ? form.requestSubmit() : form.submit();
  });
}, true);
