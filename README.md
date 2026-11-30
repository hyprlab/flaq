<p align="center">
  <img src="server/flaq/static/img/icon-128.png" width="80" alt="Flaq logo">
</p>

<h1 align="center">Flaq</h1>

<p align="center"><strong>Private messaging on your own server, end-to-end encrypted.</strong></p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-blue" alt="AGPL-3.0 license"></a>
</p>

Flaq is private messaging you run yourself, for friends, family, a club or
any group: channels, direct messages, threads, reactions and files, delivered
live, and end-to-end encrypted, so not even the server it runs on can read
them. Nobody handles keys: a password unlocks everything on any device, and
other members' apps quietly share what a newcomer needs to read the history.

Flaq has two parts:

- **The Messaging Server** (`server/`) keeps a group's encrypted messages
  and files and passes them on live. It runs in Docker with PostgreSQL and
  Redis, holds hundreds of people connected at once, and has an admin
  console in the browser. It never sees a message, a file or a password.
- **The apps** are where people read and write. The desktop app for Linux
  (`clients/desktop/`, [DESKTOP.md](docs/DESKTOP.md)) comes first; phone apps
  follow on the same [API](docs/API.md). An app signs in to any number of
  servers, and creates an account on a server that takes new ones.

Flaq Connect, a directory for servers without a domain, and Flaq Relay are
paused: their code stays in `connect/`, `gate/` and `relay/`, built and
tested, but they are not released ([CONNECT.md](docs/CONNECT.md)).

## Features

- **Channels**, public and private, with topics, descriptions, pins, member
  management and archiving; **direct and group messages**, and a note to self
- **Threads**, **reactions** and custom emoji, **files of every kind**,
  formatting, @mentions, #channel links and slash commands
- **Presence and status**, Do Not Disturb, unread and mention counts, saved
  items and an Activity list
- **Search** with `from:`, `in:`, `has:` and dates, over messages the server
  can't read
- **End-to-end encryption** of messages, files and search, without keys or
  codes for anyone to manage; history stays readable after a password reset,
  and a security code to compare when it matters
  ([ENCRYPTION.md](docs/ENCRYPTION.md))
- **An admin console** at `/admin`: people, deactivation, password resets,
  sign-up, upload limits, the server's name and icon, Turnstile; a first-run
  wizard
- **Several servers in one app**, like Discord's server list
- **Invite links** the admin console makes, with an expiry and a limit on
  uses, which let people in even when sign-up is closed
- **One account on many servers**: a server can accept accounts from other
  servers, which join with their handle and no new password

The server and its API have all of these. The desktop app has them too, but
for pins, formatting buttons and emoji settings
([DESKTOP.md](docs/DESKTOP.md#what-it-does-so-far)).

## Install the server with Docker Compose

```sh
curl -O https://raw.githubusercontent.com/hyprlab/flaq/main/server/docker-compose.yml
docker compose up -d
```

Then open http://localhost:8105. The first visit opens the setup wizard;
after it, `/` is the server's public page and `/admin` the admin console.
People join by adding the server's address in the Flaq app, or with an
invite link from the People page. Serve it over HTTPS at its own domain
before anyone uses it: [docs/INSTALL.md](docs/INSTALL.md) walks through it.

## Documentation

| | |
| --- | --- |
| [Documentation](docs/DOCUMENTATION.md) | Configuration, deployment, backups |
| [Architecture](docs/ARCHITECTURE.md) | How the pieces fit, and why |
| [API](docs/API.md) | HTTP and WebSocket, for the native apps |
| [Encryption](docs/ENCRYPTION.md) | What is encrypted, and what that protects against |
| [Connect](docs/CONNECT.md) | Flaq Connect and the relay, paused: reaching a server with no domain |
| [Desktop app](docs/DESKTOP.md) | What it does, building and packaging it |
| [Contributing](docs/CONTRIBUTING.md) | Commits, prose style, tests |
| [Releasing](docs/RELEASING.md) | Versions, the beta and stable channels |
| [Changelog](CHANGELOG.md) | What changed in each release, of every part |

## AI notice

Flaq is built by a human maintainer who uses generative AI as a development
tool. The maintainer decides what gets built, reviews the results, tests every
release and signs off on everything that ships. Commits are made under the
maintainer's name; the tool is declared here once, for the whole repository,
instead of in a trailer on every commit. The app itself contains no AI and
makes no requests to AI services.

## License

Flaq is free software, licensed under the **GNU Affero General Public License
v3.0 or later** ([AGPL-3.0-or-later](LICENSE)).

© 2026 Hyprlab
