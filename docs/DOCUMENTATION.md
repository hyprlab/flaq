# Documentation

Installing, configuring and running Flaq. [INSTALL.md](INSTALL.md) walks
through installing every part step by step: the server with its own domain or
at home through Flaq Connect, a Flaq Relay, and a Flaq Connect.

## Installing

Flaq runs as three containers: the app, PostgreSQL for its data, and Redis
for carrying events between the app's workers.

```sh
mkdir flaq && cd flaq
curl -O https://raw.githubusercontent.com/hyprlab/flaq/main/server/docker-compose.yml
docker compose up -d
```

Put it behind HTTPS first ([Behind a reverse proxy](#behind-a-reverse-proxy)),
then open its `https://` address. Browsers only let a page derive from a
password on a secure origin, HTTPS or `localhost`, so opened over plain HTTP
from another machine not even the setup wizard can create the admin account.
The first visit opens the setup wizard, which creates the admin account and
the #general and #random channels. There is no default account or password.

People then use the Flaq app: they add the server by its address and sign
in, or create an account there while sign-up is open. The admin signs in to
the app once too, which makes their keys. The browser is only for setup and
the admin console at `/admin`.

Before the first start, set your own database password in a `.env` file next
to `docker-compose.yml`:

```sh
echo "POSTGRES_PASSWORD=$(python3 -c 'import secrets;print(secrets.token_urlsafe(24))')" >> .env
```

There are no encryption keys to set or keep: messages are end-to-end
encrypted, and each person's keys are sealed by their own password
([ENCRYPTION.md](ENCRYPTION.md)).

From a clone of the repository, `docker compose up -d --build` builds the
image from source instead: `docker-compose.override.yml` is picked up
automatically.

## Configuration

Everything is optional. Put values in `.env` (`.env.example` lists them
all), then `docker compose up -d` to apply.

| Variable | Default | What it does |
| --- | --- | --- |
| `IMAGE_TAG` | `beta` until 1.0.0, then `latest` | The image to run: `latest` for stable, `beta`, or a version to pin |
| `APP_NAME` | `Flaq` | What the app calls itself |
| `APP_TAGLINE` | `Private messaging on your own server, end-to-end encrypted.` | The line under the name on the sign-in page and in About |
| `POSTGRES_PASSWORD` | `flaq` | The database password, used by both containers |
| `SECRET_KEY` | generated | Signs sessions. If unset, one is generated and kept in the volume. The sign-in cookies are named after it so that other apps at the same address don't sign this one out |
| `KDF_ITERATIONS` | `600000` | PBKDF2 rounds for accounts made from now on ([ENCRYPTION.md](ENCRYPTION.md)) |
| `WEB_WORKERS` | `2` | Web processes. Each holds thousands of open connections; add one per CPU core you want to use |
| `SESSION_COOKIE_SECURE` | `0` | Set to `1` when the app is served over HTTPS |
| `TRUST_PROXY` | `0` | How many reverse proxies are in front; see below |
| `PUBLIC_URL` | empty | The server's address, such as `https://chat.example.com`. When it is `https://`, plain-HTTP visits are sent there; see below |
| `TURNSTILE_SITE_KEY`, `TURNSTILE_SECRET_KEY` | empty | Cloudflare Turnstile keys; see [Turnstile](#turnstile). Usually set in the app instead |
| `KLIPY_API` | KLIPY's | Where GIF search asks; another address only to try the picker against a stand-in. The KLIPY API key is set in the console |
| `ALLOW_REGISTRATION` | `1` | Whether anyone can create an account from an app |
| `SIGN_UPS_PER_HOUR` | `10` | New accounts the apps may make from one address in an hour |
| `APP_DOWNLOAD_URL` | `https://flaq.dev/#install` | Where an invite link's page sends people who don't have the app yet |
| `FLAQ_CONNECT` | `0` | `1` shows the console's Flaq Connect page, to list the server on a Connect. Flaq Connect is paused ([CONNECT.md](CONNECT.md)) |
| `MAX_UPLOAD_MB` | `1024` | The largest file anyone can send |
| `DATABASE_URL` | set by compose | `postgresql://...`; without it, SQLite in the data volume |
| `REDIS_URL` | set by compose | Without it, the app runs one worker and keeps events in process |
| `DATA_DIR` | `/data` | Where files and keys live inside the container |

`ALLOW_REGISTRATION`, `MAX_UPLOAD_MB` and the Turnstile keys are only defaults
for a fresh install. Once they are changed in the admin console (Server
settings or Security, at `/admin`), what is saved there wins.

Server settings also give the server its own name, `APP_NAME` until one is
set, and an icon. The apps show them to tell servers apart: the desktop app
lists every server it is signed in to by its icon.

### A small install without PostgreSQL

For a handful of people, Flaq also runs as a single container on SQLite: drop
the `flaq-db` and `flaq-redis` services and the `DATABASE_URL`, `REDIS_URL`
and `depends_on` lines from the compose file. It then runs one web process,
which still holds hundreds of connections.

## Turnstile

[Cloudflare Turnstile](https://www.cloudflare.com/products/turnstile/) puts a
challenge on the admin console's sign-in page, which stops most automated
password guessing. It is off until an admin turns it on. The apps can't show
it, so their sign-in and sign-up are limited by attempts instead: eight
failed sign-ins per account and address, and `SIGN_UPS_PER_HOUR` new accounts
per address.

1. In the [Cloudflare dashboard](https://dash.cloudflare.com/?to=/:account/turnstile),
   add a widget and list the hostname the app is reached on (for example
   `app.example.com`, or the server's address on a LAN).
2. In the admin console, open Security (`/admin/security`), paste the site key and the secret key,
   and press **Verify and turn on**.
3. Complete the challenge that appears. The keys are saved only if Cloudflare
   accepts the answer, which proves they belong together and work on this
   hostname, so a wrong key can't lock anyone out.

To change keys, do the same again; leave the secret empty to keep the saved
one. **Turn off** removes the challenge at once and keeps the keys. The secret
is stored in the database and never sent to the browser.

If sign-in becomes impossible anyway (the widget's hostname list was changed,
or Cloudflare is unreachable), turn it off from the server:

```sh
docker exec flaq flask turnstile off
```

The `TURNSTILE_*` variables still work, as a fresh-install default: with both
set and nothing saved in the app, Turnstile is on with those keys. Turning it
off in Settings overrides them.

For testing, Cloudflare publishes
[dummy keys](https://developers.cloudflare.com/turnstile/troubleshooting/testing/)
that always pass: site key `1x00000000000000000000AA`, secret
`1x0000000000000000000000000000000AA`.

## Moderation

Kicking, banning and timeouts are done in the desktop app, with a right click
on someone, by people whose roles allow it; so are slowmode, AutoMod, the
rules and onboarding, bots and webhooks (Server settings, docs/BOTS.md). The
console's Moderation page (`/admin/moderation`) lists who is banned, with
**Unban**, and the audit log's latest hundred entries: who did what to whom.

## Invite links

An invite link lets someone create an account in the app even while sign-up
is closed. Make one on the People page in the console, under Invite links,
with **New link**: an optional label to tell links apart, when it expires
(after a day, 7 days, 30 days or never) and, optionally, how many accounts it
may make. The list shows each link that is not revoked, how many times it has
been used, and when it expires; **Copy** copies it, and **Revoke** stops it at
once, with Undo for a moment after. A link that expired or was used up stays
in the list, marked, until it is revoked.

The link is the server's address (`PUBLIC_URL` when it is set) followed by
`/invite/` and the link's code. Opened in a browser, it shows the server's
name and icon and how to join: get the app (`APP_DOWNLOAD_URL`), choose "I have
an invite link" on its welcome, or the plus at the top of the server rail for
someone who uses Flaq already, and paste the link. A link that no longer works
says why. An invite also lets in an account from another home, but only from
the homes the server takes accounts from (Security in the console). Accounts
already made stay when a link is revoked.

## Channels

`IMAGE_TAG=beta` follows the beta channel: previews of the next minor
release, published whenever the maintainer asks. Betas can break things;
back up first. `IMAGE_TAG=1.4.0` pins a version. Switching back from beta to
`latest` works as long as the beta did not run a migration the stable can't
read, which the changelog says.

## Behind a reverse proxy

Behind Cloudflare Tunnel, Caddy, Traefik or nginx, set `TRUST_PROXY` to the
number of proxies in front, usually `1`, so the app takes the client's address
and scheme from the `X-Forwarded-*` headers. Setting it higher than the real
number lets a client forge its address. With HTTPS at the proxy, also set
`SESSION_COOKIE_SECURE=1`, and set `PUBLIC_URL` to the HTTPS address: anyone
who opens Flaq over plain HTTP, at its LAN address or port included, is then
sent there with the same path, and the browser stays on HTTPS from then on.
A `.env` next to `docker-compose.yml` for this:

```
TRUST_PROXY=1
SESSION_COOKIE_SECURE=1
PUBLIC_URL=https://chat.example.com
```

The proxy must pass WebSockets through (`/api/v1/ws`) and allow large uploads
and long-lived connections. Caddy and Cloudflare Tunnel do both by default:

```
chat.example.com {
    reverse_proxy 127.0.0.1:8105
}
```

nginx needs to be told:

```
location / {
    proxy_pass http://127.0.0.1:8105;
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection $connection_upgrade;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_read_timeout 1h;
    client_max_body_size 1100m;
}
```

with `map $http_upgrade $connection_upgrade { default upgrade; '' close; }` in
the `http` block.

## Updating

```sh
docker compose pull && docker compose up -d
```

Migrations run by themselves at startup. A MAJOR version (`2.0.0`) means an
existing install needs something done by hand; the changelog says what.

## Backups

An instance is two things, and a backup needs both:

1. **The database.** `docker exec flaq-db pg_dump -U flaq -Fc flaq > flaq-$(date +%F).dump`
   while it runs. Restore into an empty database with `pg_restore`.
2. **The data volume** (`flaq-data`): the uploaded files, sealed by the
   apps, the generated session key, and `server-key.pem`, the server's own
   key: the apps know the server by the id it makes, so a server restored
   without it looks like a different one to them. Copy it with the app
   stopped, or with any tool that snapshots volumes.

Both hold only ciphertext for messages and files, so a backup is as safe to
store as the server itself. Nobody, the admin included, can read messages
from a backup without a member's password.

On SQLite, `docker exec flaq flask backup /data/backup-$(date +%F).db` writes
a consistent copy of the database while the app runs.

## Commands

Run inside the container:

| Command | What it does |
| --- | --- |
| `flask create-user EMAIL [--admin] [--name NAME]` | Create an account; asks for the password |
| `flask reset-password EMAIL` | Set a new password; the way back in for a locked-out admin |
| `flask backup PATH` | Write a consistent copy of an SQLite database (PostgreSQL: `pg_dump`, above) |
| `flask turnstile status`, `flask turnstile off` | Show whether Turnstile is on; turn it off when nobody can sign in |

```sh
docker exec -it flaq flask reset-password you@example.com
```

## Health

`GET /healthz` answers `{"ok": true, "version": "..."}` once the app can reach
its database, without signing in. The image's `HEALTHCHECK` uses it, so
`docker ps` shows the container as healthy or not.

## Keyboard

| Key | What it does |
| --- | --- |
| Ctrl K, ⌘K | Jump to a conversation or person, or search messages |
| Alt ↑, Alt ↓ | Previous, next conversation |
| Alt Shift ↑, Alt Shift ↓ | Previous, next unread conversation |
| Ctrl Shift K | New message |
| Ctrl Shift L | Browse channels |
| Ctrl Shift T, Ctrl Shift A | Threads, Activity |
| Esc | Mark the conversation read; close a dialog |
| Enter, Shift Enter | Send, new line (swapped by a preference) |
| ↑ in an empty message box | Edit your last message |
| Ctrl B, Ctrl I, Ctrl Shift X | Bold, italic, strikethrough |
| Ctrl / | All shortcuts |

On a Mac, ⌘ stands in for Ctrl.

## Scaling

One gevent worker holds thousands of idle connections; what limits an
instance is how many messages it delivers per second, which grows with the
number of people in the busiest channels. `tools/loadtest.py` measures it
against a running instance. Add workers with `WEB_WORKERS` (Redis keeps them
in step), and give PostgreSQL a larger `shared_buffers` once the database is
measured in gigabytes.

## Troubleshooting

**"Your session expired. Reload the page and try again."** In the admin
console: the CSRF token no longer matches, usually because the secret key changed (a new `SECRET_KEY`, or
a lost volume) or the session cookie was cleared. Reload.

**Signed out on every restart.** `SECRET_KEY` is unset and the volume is not
persistent, so a new key is generated each time. Keep the volume, or set
`SECRET_KEY`.

**"Too many attempts."** Eight failed sign-ins for one account from one
address lock that pair out for fifteen minutes, per web worker; more than
`SIGN_UPS_PER_HOUR` new accounts from one address wait an hour. Restarting
the container clears it. Behind a proxy without `TRUST_PROXY`, every client
shares the proxy's address.

**The app keeps saying it's reconnecting.** The reverse proxy isn't passing
WebSockets through; see [Behind a reverse proxy](#behind-a-reverse-proxy).

**Messages appear for some people only after a reload.** Several web workers
without Redis: each only hears its own events. Set `REDIS_URL`, or
`WEB_WORKERS=1`.

**"Flaq can only encrypt on a page opened over HTTPS."** Setup or the admin
console was opened at an `http://` address other than `localhost`, where
browsers turn encryption off. Serve it over HTTPS ([Behind a reverse proxy](#behind-a-reverse-proxy))
and open that address; with `PUBLIC_URL` set, plain-HTTP visits go there by
themselves.

**"This message will appear when another member's app is online."** The person is
new to the conversation, or their password was reset, and no member's app
has been open since to share the keys. It opens by itself once one is. If
every member of a conversation has lost their keys (all reset), its history
can't be recovered: that is what end-to-end encryption means.

**The challenge on the console's sign-in page fails for everyone.** The
Turnstile widget no longer lists the hostname the server is reached on. Run
`docker exec flaq flask turnstile off`, fix the hostname list in the
Cloudflare dashboard, then turn it back on in the admin console, under Security.

**The container stays unhealthy.** `docker compose logs flaq` shows why. The
usual causes are a volume the container user (uid 1000) can't write to, or a
`POSTGRES_PASSWORD` changed after the database was created.
