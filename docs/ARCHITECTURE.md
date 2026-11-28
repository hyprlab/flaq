# Architecture

Flaq is a Flask app that keeps a WebSocket open to every client, stores its
data in PostgreSQL (or SQLite for a small install), and fans events out
between web workers through Redis. Messages and files are end-to-end
encrypted: the apps seal and open them, and the server stores and relays
ciphertext it can't read. The web client is native JavaScript modules with no
build step. This page is how the pieces fit and why.

## Layout

The repository holds each part of Flaq in its own directory, released on its
own version line:

```
server/            the Messaging Server (this page): the Python package, its
                   tests, the Dockerfile and the compose files
clients/desktop/   the desktop app in Rust and GPUI; see DESKTOP.md
crates/flaq-core/  the desktop app's core (API, socket, encryption), for every
                   native client
Cargo.toml         the Rust workspace: the crates above
tools/             release and repository tooling for every part, the checks,
                   the load test, and flaqcrypto.py, the reference
                   implementation of the encryption
docs/              the documentation, for every part
```

The server's package:

```
server/flaq/
  __init__.py      __version__ and create_app(), which wires the modules below
  config.py        every environment variable, each with a working default
  models/          the tables, one module per concern: users, conversations, messages, files
  database.py      how every SQLite connection is set up
  migrations.py    migrate(): the guarded schema steps
  passwords.py     the server's side of password-derived sign-in: salts, cost, checking
  epochs.py        conversation keys: envelopes, rotation, who may receive and share what
  keys.py          the /api/v1 key routes: identities, envelopes, epochs, sharing
  storage.py       files on disk, as the apps sealed them
  realtime.py      the WebSocket, presence, publishing to it
  hub.py           this process's open sockets, by user
  broker.py        events between workers (Redis, or in process) and who is online
  events.py        publish(user_ids, event), after a commit
  access.py        who may see and do what in a conversation
  serialize.py     the JSON shape of everything
  messaging.py     posting, editing, deleting, and what each sets off
  actions.py       reactions, pins, saves, read positions
  channels.py      making conversations and changing who is in them
  unreads.py       unread and mention counts
  commands.py      slash commands
  conversations.py, messages.py, people.py, files.py, search.py, lists.py,
  tokens.py, emoji.py, push.py,
  instance.py                     the /api/v1 routes, by concern
  notify.py        who to notify of a message, and Web Push
  site.py          the public page at /
  main.py          the web client's pages under /app and the bootstrap they embed
  admin_pages.py   the admin console's pages under /admin; admin.py has its JSON routes
  account.py, admin.py, auth.py, setup.py, turnstile.py, health.py, cli.py
  worker.py        periodic work: expiring statuses, pruning unsent uploads
  static/js/       one module per feature; app.js imports them; e2e-*.js and
                   outgoing.js are the end-to-end encryption
  static/css/      tokens, base, layout, chat, composer, overlays, settings, pages, panels, emoji, media, search,
                   notify, admin
  templates/       the app shell and its partials, site (the public page), admin (the
                   console), auth, setup, error
server/gunicorn.conf.py   gevent workers; how many depends on Redis
server/tests/      pytest; server/tests/browser drives the app in Chromium
```

## The shape of a running instance

```
browser / desktop / phone ──HTTPS──▶ reverse proxy ──▶ gunicorn (gevent)
        ▲                                               worker 1 ─┐
        └──────────── WebSocket /api/v1/ws ─────────────worker 2 ─┤── PostgreSQL (data)
                                                         ...      └── Redis (events, presence)
                                                         /data volume (files, keys)
```

Every request that changes something goes over HTTP and is answered with the
result. What happens next, to everyone it concerns, travels down the
WebSockets: a message posted, edited, reacted to, a channel renamed, someone
typing or going away. A client that reconnects catches up over HTTP.

## Decisions

**gevent workers, not threads.** A chat server spends its life holding
sockets that are idle. A gevent worker holds thousands of them in one
process, where a threaded worker would need a thread for each.
`psycogreen` makes the PostgreSQL driver yield while it waits, so one slow
query doesn't stall every socket in the worker. A socket gives its database
connection back as soon as it has authenticated, since it may live for hours.

**Redis between workers.** Each worker knows only its own sockets
(`hub.py`). An event is published once on a Redis channel that every worker
subscribes to, and each worker delivers it to the sockets it holds for the
users the event is addressed to. Without `REDIS_URL` the broker keeps
everything in one process, and `gunicorn.conf.py` then runs exactly one
worker, since a second would never hear the first one's events. Redis holds
nothing that must survive a restart.

**Presence per worker.** A sorted set holds a member `user:worker` per user
per socket-holding worker, with the time it was last confirmed. A user is
online while any worker holds them; a worker that dies stops confirming, and
its members age out. The worker that removes a stale member is the one that
announces the user as away, so the announcement happens once.

**PostgreSQL, with SQLite still working.** Many workers write at once, which
is what PostgreSQL is for. The models use nothing dialect-specific, so the
tests and a small single-worker install run on SQLite.

**End-to-end encryption, with nothing for people to manage.** The apps hold
the keys and the server holds ciphertext ([ENCRYPTION.md](ENCRYPTION.md)).
What made that usable without keys, codes or recovery phrases: the password
derives both the sign-in secret and the key that seals the person's private
keys, so any device opens with the password alone; and each conversation's
keys are wrapped for every member and shared with newcomers by whichever
member's app is online, so history follows people in, as Slack's does, and
survives a password reset. The server's part is bookkeeping it can check
without reading: who must receive an epoch, who may share one, what is
waiting to be shared.

**The client reads plaintext; one module opens it.** Every API answer and
every socket event passes through `e2e-open.js` before any view sees it, so
the message list, threads, search results and notifications read `m.text` as
if nothing were encrypted, and a message whose key arrives later opens and
redraws itself. Sending goes the other way through `outgoing.js`, which also
does what the server used to do with text it could read: turning `@name` into
a mention token, and declaring who is mentioned so the server can badge and
notify them.

**A reference implementation in Python.** `tools/flaqcrypto.py` follows the
specification line by line. The tests use it to act as real clients, a
browser test holds the web client's WebCrypto code to it byte for byte, and
the desktop app's core is held to it the same way, in both directions
(`tools/crypto-vectors.py`), and the phone apps will be.

**Mentions are tokens.** A message holds `<@7>`, `<#3>`, `<!here>`, as
Slack does, so renaming a person or a channel never breaks an old message.
Apps draw the tokens with today's names, and turn what was typed into tokens
before sealing.

**A native desktop app, not a browser in a box.** The desktop app draws
the web client's interface with GPUI, Zed's GPU-accelerated framework, rather
than Electron: one Rust binary of a few tens of megabytes that starts at once
and idles in little memory. Everything without a screen lives in
`flaq-core`, so the Linux, macOS and Windows builds share it, and its network
calls run on a Tokio runtime of their own that the views await. A native app
also closes the gap a web client can't: its code doesn't come from the
server it talks to.

**One API for every client.** The web client uses exactly the `/api/v1`
routes the desktop and phone apps will use ([API.md](API.md)). The web client
signs in with the session cookie and sends a CSRF header; the native apps send
a bearer token, which needs no CSRF token because a browser never attaches it
to a forged request.

**The page embeds its starting state.** `main.bootstrap()` (the people, your
conversations with their unread counts, presence, saves) is rendered into the
page as JSON, so the first screen draws without a round trip. After that the
client switches screens itself and every screen has a URL.

**Feature modules plug into the core through hooks.** The client's core
(the message list, the composer, threads) doesn't import reactions, files,
the emoji picker or notifications; they register with `hooks.js` (`provide`)
and the core asks (`run`, `first`). Removing a feature is removing its module
and its line in `app.js`.

**No migration framework.** Schema changes are steps in `migrate()`, each
guarded by an inspection of the schema, run at every boot and safe to run
twice. New steps go at the end and old ones are never edited.

**Server-rendered pages, native JavaScript modules.** Nothing is compiled,
so what is in the repository is what runs. `base.html` renders an import map
that versions every module, so a redeploy is never served from a stale cache.

**The first account is the admin.** No seeded account and no default
password; while there are no users every request goes to `/setup`, which also
makes #general and #random.

## Where code goes

| A change | Goes in |
| --- | --- |
| An API route | The blueprint for its concern (`conversations.py`, `messages.py`, `people.py`, `files.py`, `search.py`, `lists.py`, `tokens.py`, `emoji.py`, `push.py`, `instance.py`); a new blueprint joins `BLUEPRINTS` in `__init__.py`; a new route, `server/tests/snapshots/routes.txt`; the route, [API.md](API.md) |
| What a change sets off (events, mentions, counts) | The service module: `messaging.py`, `actions.py`, `channels.py`, `people_status.py` |
| A socket event | Published with `events.py` after the commit; handled in `static/js/live.js`; listed in [API.md](API.md#events) |
| A permission rule | `access.py`; who may receive or share a key, `epochs.py` |
| Anything about the encryption | [ENCRYPTION.md](ENCRYPTION.md) first, then `tools/flaqcrypto.py` and the `e2e-*.js` modules together, with `server/tests/browser/test_e2e_interop.py` holding them to each other |
| A JSON shape | `serialize.py` |
| A model or a column | `models/<concern>.py`; a column on an existing table also needs a migration step |
| A migration step | The end of `migrate()` in `migrations.py`, inside its `fmt: off` fence |
| A validation rule or refusal | `validation.py` when more than one route checks it; the route's module otherwise |
| A per-user preference | A `User` column, a migration step, `account.apply_settings`, `serialize.me_json`, a control in its settings pane |
| An admin setting | `INSTANCE_SETTINGS` in `admin.py`, its field in `templates/admin/settings.html` and its id in `static/js/admin.js` |
| A page of the admin console | A row in `SECTIONS` and a view in `admin_pages.py`, and `templates/admin/<name>.html` extending `admin/base.html` |
| A settings section | A row in `settings_sections` in `partials/settings.html`, and `partials/settings/<id>.html` |
| A dialog | A partial in `templates/partials/`, included by `partials/dialogs.html`; its behavior in its JavaScript module |
| A client feature | One module in `static/js/` that registers its hooks, imported by `app.js` |
| An icon | `icons.py`: `{{ icon("name") }}` in templates, `icon("name")` from `static/js/icons.js` |
| A style | The stylesheet for its part, linked in order by `base.html` |
| Periodic work | `_work()` in `worker.py` |
| A command | `cli.py` |
| A test | `server/tests/test_<concern>.py`; behavior in the browser in `server/tests/browser/` |
| A desktop feature | Its network and encryption side in `crates/flaq-core`, its view in `clients/desktop`, named after the web client's module or stylesheet it mirrors ([DESKTOP.md](DESKTOP.md#layout)) |

The sizes are enforced, not hoped for: no file over 300 lines of Python,
JavaScript or CSS or 200 of a template, no function over 50 lines or
complexity 10, no block repeated in two places. `tools/check-code.py` checks
them on every commit and in CI ([CONTRIBUTING.md](CONTRIBUTING.md#checks)).

## A message, from send to screen

1. The composer draws the message at once, marked as sending, and POSTs it
   with a `local_id`.
2. The route checks membership (`access.py`) and, if the text is a slash
   command, runs it instead (`commands.py`).
3. Before that, the app turned mentions into tokens, sealed the text and
   its files' entries under the conversation's current epoch (making a new
   one first if needed), and hashed its words for search.
4. `messaging.post` checks the cipher's shape and epoch, attaches the
   uploaded files, records the mentions the app declared, updates the thread
   root and follows, moves the author's read position, stores the search
   hashes, and commits.
5. `message.new` is published to every member. Each worker's broker delivers
   it to the sockets it holds; the sender's client swaps its drawn copy for
   the real one by `local_id`.
   Each app opens it with its own copy of the epoch's key.
6. `notify.message_posted` sends Web Push to members who have no open socket
   and want to hear about it, with the cipher for their browser to open.

## Where state lives

| | |
| --- | --- |
| PostgreSQL (or `flaq.db` in `DATA_DIR`) | Everything durable; messages as ciphertext, keys only as envelopes and password-sealed backups |
| `DATA_DIR/files/` | Uploaded files, sealed by the apps |
| `DATA_DIR/.secret_key`, the VAPID key | Generated on first start unless set in the environment |
| Each browser's IndexedDB | That person's private keys, which can't be exported, and the conversation keys opened so far; emptied at sign-out |
| Redis | Events in flight and presence; nothing durable |
| The session cookie | The signed-in user and the CSRF token |

Backing up an instance is backing up the database and the data volume
([DOCUMENTATION.md](DOCUMENTATION.md#backups)).
