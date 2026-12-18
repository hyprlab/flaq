# Architecture

The Flaq Server is a Flask app that keeps a WebSocket open to every
app, stores its data in PostgreSQL (or SQLite for a small install), and fans
events out between web workers through Redis. Messages and files are
end-to-end encrypted: the apps seal and open them, and the server stores and
relays ciphertext it can't read. Its only browser pages are the first-run
setup, the public page and the admin console. How apps reach a server with no
domain of its own is [CONNECT.md](CONNECT.md). This page is how the pieces
fit and why.

## Layout

The repository holds each part of Flaq in its own directory, released on its
own version line:

```
server/            the Flaq Server (this page): the Python package, its
                   tests, the Dockerfile and the compose files
clients/desktop/   the desktop app in Rust and GPUI; see DESKTOP.md
crates/flaq-core/  the desktop app's core (API, socket, encryption, reaching
                   servers through Flaq Connect), for every native client
crates/flaq-proto/ Flaq Connect's protocol and the crypto building blocks,
                   shared by every Rust program
crates/flaq-i18n/  translations for the Rust parts: tr!, trn!, their catalogs
                   built in (TRANSLATING.md)
locale/            the translation templates, one per part, and each
                   language's catalogs (TRANSLATING.md); tools/i18n.py
gate/              the server's side of Flaq Connect, shipped in its image
connect/           Flaq Connect, the directory (CONNECT.md), its own image
relay/             Flaq Relay, for Hide my home address, its own image
Cargo.toml         the Rust workspace: the crates above
tools/             release and repository tooling for every part, the checks,
                   the load test, the NAT lab (nat-lab.sh), and the reference
                   implementations: flaqcrypto.py of the encryption,
                   flaqproto.py of Connect's protocol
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
  tokens.py, emoji.py, instance.py, bootstrap.py
                   the /api/v1 routes, by concern; tokens.py signs apps in and up
  serverkey.py     the server's own key, and the id the apps know it by
  connect.py       listing on Flaq Connect: the console's settings, the invite secret
  gate_api.py      what the gate asks on loopback (/internal/gate), behind the gate token
  site.py          the public page at /
  admin_pages.py   the admin console's pages under /admin; admin.py has its JSON routes
  auth.py          who is signed in: apps by token, the console by cookie, its sign-in
  mail.py          the mail server the admin sets, and sending through it
  forgot.py        a forgotten password, set again by emailed link
  account.py, admin.py, setup.py, turnstile.py, health.py, cli.py
  worker.py        periodic work: expiring statuses, pruning unsent uploads
  i18n.py          translations: _() in the asker's language (TRANSLATING.md)
  static/js/       the browser pages' modules: admin*.js, wizard.js, e2e-auth.js (the
                   console's sign-in), and e2e-identity.js, which derives from a password
  static/css/      tokens, base, pages, console, admin
  templates/       site (the public page), admin (the console), auth (its sign-in,
                   and the page that sets a new password), setup, error
server/gunicorn.conf.py   gevent workers; how many depends on Redis
server/tests/      pytest; server/tests/browser drives the browser pages in Chromium
```

## The shape of a running instance

```
desktop / phone app ──HTTPS──▶ reverse proxy ──▶ gunicorn (gevent)
        ▲                                               worker 1 ─┐
        └──────────── WebSocket /api/v1/ws ─────────────worker 2 ─┤── PostgreSQL (data)
                                                         ...      └── Redis (events, presence)
                                                         /data volume (files, keys)
        └──── calls' media, UDP 7882 / TCP 7881 ────▶ LiveKit (in the same container)
```

Every request that changes something goes over HTTP and is answered with the
result. What happens next, to everyone it concerns, travels down the
WebSockets: a message posted, edited, reacted to, a channel renamed, someone
typing or going away. A client that reconnects catches up over HTTP.

### Calls

Voice, video and screen sharing go through [LiveKit](https://livekit.io),
an open-source media server (Apache 2.0) that `start.sh` runs beside the web
workers, so an install is still one image. Joining a call (`calls.py`)
answers with a LiveKit token whose rights follow the person's permissions;
the app connects through `/rtc` on the server's own address, which
`rtc_proxy.py` relays to LiveKit, then sends its media to LiveKit's UDP or
TCP port. LiveKit forwards frames the apps sealed (ENCRYPTION.md#calls).
Who is in which call lives in the database (`call_state.py`); LiveKit's
signed webhooks have the last word on who is connected, and the server asks
LiveKit to drop or limit someone (`livekit_api.py`) for moderation.
`livekit_supervisor.py` runs LiveKit, at the public address it looks up
over STUN, and starts it again at the new one when that address moves.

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

**The app reads plaintext; one module opens it.** In the apps' core
(`crates/flaq-core`), every answer and socket event is opened before a view
sees it (`conversation.rs`), so views read text as if nothing were
encrypted, and a message whose key arrives later opens and redraws itself.
Sending goes the other way (`outgoing.rs`), which also does what the server
used to do with text it could read: turning `@name` into a mention token,
and declaring who is mentioned so the server can badge and notify them.

**A reference implementation in Python.** `tools/flaqcrypto.py` follows the
specification line by line. The tests use it to act as real apps, the apps'
core is held to it byte for byte in both directions
(`tools/crypto-vectors.py`), and a browser test holds the admin console's
password derivation to it.

**Mentions are tokens.** A message holds `<@7>`, `<#3>`, `<!here>`, as
Slack does, so renaming a person or a channel never breaks an old message.
Apps draw the tokens with today's names, and turn what was typed into tokens
before sealing.

**Apps only, no web client.** Chat happens only in native apps. Their code
doesn't come from the server they talk to, so a compromised server can't
hand anyone a client that leaks keys, which a web client can never promise;
and with no browser to serve, a server needs no public certificate to be
reached ([CONNECT.md](CONNECT.md)). The desktop app draws the interface with
GPUI, Zed's GPU-accelerated framework, rather than Electron: one Rust binary
of a few tens of megabytes that starts at once and idles in little memory.
Everything without a screen lives in `crates/flaq-core`, so the Linux, macOS
and Windows builds, and later the phone apps, share it; its network calls run
on a Tokio runtime of their own that the views await.

**One API for every app.** The apps use the `/api/v1` routes
([API.md](API.md)) with a bearer token, which needs no CSRF token because a
browser never attaches it to a forged request. Only the admin console signs in
with a session cookie and sends a CSRF header, and only an admin can.

**One answer to start from.** `GET /api/v1/bootstrap` (the people, your
conversations with their unread counts, presence, saves, the server's name
and icon) draws an app's first screen in one round trip; after that the
socket keeps it current.

**No migration framework.** Schema changes are steps in `migrate()`, each
guarded by an inspection of the schema, run at every boot and safe to run
twice. New steps go at the end and old ones are never edited.

**Server-rendered pages, native JavaScript modules.** The browser pages are
few and compiled from nothing, so what is in the repository is what runs.
Each page names its entry module; `base.html` renders an import map that
versions every module and preloads the entry's, so a redeploy is never
served from a stale cache.

**The first account is the admin.** No seeded account and no default
password; while there are no users every request goes to `/setup`, which also
makes #general and #random.

## Where code goes

| A change | Goes in |
| --- | --- |
| An API route | The blueprint for its concern (`conversations.py`, `messages.py`, `people.py`, `files.py`, `search.py`, `lists.py`, `tokens.py`, `emoji.py`, `instance.py`, `bootstrap.py`); a new blueprint joins `BLUEPRINTS` in `__init__.py`; a new route, `server/tests/snapshots/routes.txt`; the route, [API.md](API.md) |
| What a change sets off (events, mentions, counts) | The service module: `messaging.py`, `actions.py`, `channels.py`, `people_status.py` |
| A socket event | Published with `events.py` after the commit; handled in the desktop app's `live.rs`; listed in [API.md](API.md#events) |
| A permission rule | `access.py`; who may receive or share a key, `epochs.py` |
| Anything about the encryption | [ENCRYPTION.md](ENCRYPTION.md) first, then `tools/flaqcrypto.py` and `crates/flaq-core` together, with `crates/flaq-core/tests/vectors.json` (`tools/crypto-vectors.py`) holding them to each other |
| Anything about reaching a server | [CONNECT.md](CONNECT.md) first |
| A JSON shape | `serialize.py` |
| A model or a column | `models/<concern>.py`; a column on an existing table also needs a migration step |
| A migration step | The end of `migrate()` in `migrations.py`, inside its `fmt: off` fence |
| A validation rule or refusal | `validation.py` when more than one route checks it; the route's module otherwise |
| A per-user preference | A `User` column, a migration step, `account.apply_settings`, `serialize.me_json`, [API.md](API.md), and its control in the apps' settings |
| An admin setting | `INSTANCE_SETTINGS` in `admin.py`, its field in `templates/admin/settings.html` and its id in `static/js/admin.js` |
| A page of the admin console | A row in `SECTIONS` and a view in `admin_pages.py`, and `templates/admin/<name>.html` extending `admin/base.html` |
| A browser page's script | Its own entry module in `static/js/`, set as `entry` in its template |
| An icon | `icons.py`: `{{ icon("name") }}` in templates, `icon("name")` from `static/js/icons.js`; the desktop app's in `clients/desktop/assets/icons/` |
| A style | The stylesheet for its part, linked in order by `base.html` |
| Periodic work | `_work()` in `worker.py`; every few seconds, the presence heartbeat in `realtime.py` |
| Anything about calls | `calls.py` (joining, keys), `call_state.py` (who is in them, webhooks), `call_ring.py`, `voice_moderation.py`, `voice_channels.py`; LiveKit itself through `livekit_api.py`, kept running by `livekit_supervisor.py` |
| A request to an address someone outside the server chose | `outbound.get`: public addresses only, checked on the connection, no redirects |
| A command | `cli.py` |
| A test | `server/tests/test_<concern>.py`; the browser pages in `server/tests/browser/` |
| A desktop feature | Its network and encryption side in `crates/flaq-core`, its view in `clients/desktop` ([DESKTOP.md](DESKTOP.md#layout)) |
| Anything about Flaq Connect | [CONNECT.md](CONNECT.md) first; a format change goes into `crates/flaq-proto` and `tools/flaqproto.py` together, with `crates/flaq-proto/tests/vectors.json` (`tools/proto-vectors.py`); `tools/nat-lab.sh` before calling it done |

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
   it to the sockets it holds; the sender's app swaps its drawn copy for
   the real one by `local_id`.
   Each app opens it with its own copy of the epoch's key, and notifies by its
   person's settings.

## Where state lives

| | |
| --- | --- |
| PostgreSQL (or `flaq.db` in `DATA_DIR`) | Everything durable; messages as ciphertext, keys only as envelopes and password-sealed backups |
| `DATA_DIR/files/` | Uploaded files, sealed by the apps |
| `DATA_DIR/.secret_key`, `DATA_DIR/server-key.pem` | Generated on first start; the secret key unless set in the environment. The server key is the server's id: keep it in backups |
| Each app's own storage | That person's token and private keys, readable only by them (`~/.config/flaq/accounts.json` for the desktop app); emptied at sign-out |
| Redis | Events in flight and presence; nothing durable |
| The admin console's session cookie | The signed-in admin and the CSRF token |

Backing up an instance is backing up the database and the data volume
([DOCUMENTATION.md](DOCUMENTATION.md#backups)).
