# Security

## Reporting a problem

Report security problems privately, through GitHub's
[private vulnerability reporting](https://github.com/hyprlab/flaq/security/advisories/new)
(Security, then "Report a vulnerability"), or by email to
hyprlab@proton.me. Please don't open a public issue.

Expect a reply within a week. A fix ships as an urgent patch release
([RELEASING.md](RELEASING.md#urgent-patches)), the reporter is credited in the
changelog unless they ask not to be, and an embargo the reporter proposes is
respected, ending when the fixed release ships. Serious issues get a GitHub
Security Advisory, and a CVE where one is warranted.

Only the latest stable release receives security fixes.

## What the app defends against

| Threat | Defense |
| --- | --- |
| Cross-site request forgery | A per-session token on every POST, PUT, PATCH and DELETE a browser sends, compared in constant time; the apps send a bearer token instead |
| Cross-site scripting | Jinja autoescaping; message text escaped before any formatting is applied, so the only markup is the formatter's own; uploads served with a sandboxing Content-Security-Policy, and inline only for types a browser can't run as a page |
| Clickjacking | `X-Frame-Options: DENY` |
| Password guessing | The password never reaches the server: apps send a secret derived with PBKDF2 (600,000 rounds), which the server hashes again (Werkzeug's scrypt); a throttle of eight failures per account and address per fifteen minutes, and of eight sign-ups per address; optional Cloudflare Turnstile on the admin console's sign-in, turned on (`/admin/security`) only after a challenge passes with the new keys |
| Open redirects | The post-sign-in `next` must be a same-site path |
| Session theft | Only admins sign in in a browser, to the admin console. `HttpOnly` and `SameSite=Lax` cookies; `Secure` with `SESSION_COOKIE_SECURE=1`; sign-in ids carry a stamp of the password, so changing or resetting it ends every other session and remember-me cookie of the account, and a change signs the account's other apps out |
| Reading other people's conversations | Every route that takes a conversation, message or file goes through `access.py`, and answers 404, not 403, for what the person may not know exists |
| Anyone with the server, its database or its backups | Messages and files are end-to-end encrypted: the server holds ciphertext and keys wrapped for each person, and never a password ([ENCRYPTION.md](ENCRYPTION.md)) |
| A server handing out its own keys | Apps pin each person's keys, show when they change, and offer a safety code to compare |
| Cross-site WebSocket hijacking | A socket signed in by cookie must come from Flaq's own origin |
| A stolen app token | Only its hash is stored; it can be signed out from an app's Settings > Devices, and it stops with a deactivated account or a password reset |
| A default password | There is none: the first account is created in the setup wizard |
| Stale pages | HTML is served `no-store` |
| Running as root | The container runs as an unprivileged user |

## Out of scope

- A forgotten password is set again by emailed link only when the admin has
  set a mail server; otherwise an admin resets it in the admin console, or
  with `flask reset-password`. The link is good once, for an hour, and points
  at the address the admin saved the mail server from, never at one a request
  names. Either way a reset makes the person new keys, and their history
  reopens once another member's app shares it.
- There is no two-factor authentication yet.
- TLS is the reverse proxy's job.
- The in-memory sign-in throttle resets when the container restarts, and is
  counted per web worker.
- The admin console is code the server sends, so a server that is itself
  compromised could capture an admin's password as it is typed there. Keys
  and messages are only ever in the apps, whose code doesn't come from the
  server ([ENCRYPTION.md](ENCRYPTION.md#what-this-does-not-protect-against)).
- Metadata (who talks to whom, when, channel names) is visible to the server.
- The Turnstile secret is stored in the database unencrypted, like every other
  setting; whoever can read the volume can read it. It is never sent to a
  browser.
