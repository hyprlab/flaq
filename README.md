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
other members' apps quietly share what a newcomer needs to read the history. It runs in Docker with PostgreSQL and
Redis beside it, and holds hundreds of people connected at once. The web app
works in any modern browser; a native desktop app for Linux is under way
([DESKTOP.md](docs/DESKTOP.md)), with phone apps planned on the same
[API](docs/API.md).

## Features

- **Channels**, public and private, with topics, descriptions, pins, member
  management, archiving, and a channel browser
- **Direct and group messages**, and a note to self
- **Threads**, with replies that can also go to the channel, and a Threads
  view of everything you follow
- **Reactions** from a hover drawer of your favorites or the full emoji
  picker, and custom emoji
- **Files of every kind**: drag and drop, paste, progress, image previews, a
  viewer, video and audio that play in place
- **Formatting** (bold, italic, strike, code, quotes), @mentions, @here,
  @channel, #channel links, emoji shortcodes, and slash commands
- **Notifications** in the browser, also when Flaq is closed (Web Push), per
  conversation, with Do Not Disturb, sounds and unread badges
- **Presence and status**: active and away, a status with an emoji that
  clears itself
- **Search** with `from:`, `in:`, `has:` and dates, a quick switcher (Ctrl K)
  and keyboard shortcuts for moving around
- **Saved items**, **Activity** (mentions and reactions), edit and delete,
  mark unread, typing indicators, drafts kept per conversation
- **End-to-end encryption** of messages, files and search, without keys or
  codes for anyone to manage; history stays readable after a password reset,
  and a safety code to compare when it matters
  ([ENCRYPTION.md](docs/ENCRYPTION.md))
- **An admin console** at `/admin`: people, deactivation, password resets,
  registration, upload limits, Turnstile; a first-run wizard; light and dark
  themes
- **A public page** at `/` for the server, with the web app at `/app`

## Install with Docker Compose

```sh
curl -O https://raw.githubusercontent.com/hyprlab/flaq/main/server/docker-compose.yml
docker compose up -d
```

Then open http://localhost:8105. The first visit opens the setup wizard;
after it, `/` is the server's public page, `/app` the web app and `/admin`
the admin console.
Serve Flaq over HTTPS before anyone uses it, as
[docs/DOCUMENTATION.md](docs/DOCUMENTATION.md) describes.

## Documentation

| | |
| --- | --- |
| [Documentation](docs/DOCUMENTATION.md) | Configuration, deployment, backups |
| [Architecture](docs/ARCHITECTURE.md) | How the pieces fit, and why |
| [API](docs/API.md) | HTTP and WebSocket, for the native apps |
| [Encryption](docs/ENCRYPTION.md) | What is encrypted, and what that protects against |
| [Contributing](docs/CONTRIBUTING.md) | Commits, prose style, tests |
| [Releasing](docs/RELEASING.md) | Versions, the beta and stable channels |
| [Changelog](CHANGELOG.md) | What changed in each release |
| [Desktop changelog](clients/desktop/CHANGELOG.md) | What changed in each release of the desktop app |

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
