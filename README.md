<p align="center">
  <img src="server/flaq/static/img/icon-128.png" width="120" alt="Flaq logo">
</p>

<h1 align="center">Flaq</h1>

<p align="center">
  Private messaging on your own server, end-to-end encrypted.
</p>

<p align="center">
  <a href="https://flaq.dev">Website</a> ·
  <a href="docs/FEATURES.md">Features</a> ·
  <a href="docs/DOCUMENTATION.md">Documentation</a> ·
  <a href="https://github.com/hyprlab/flaq/releases">Releases</a> ·
  <a href="https://hub.docker.com/r/hyprlab/flaq">Docker Hub</a>
  <br>
  <img alt="License: AGPL-3.0" src="https://img.shields.io/badge/license-AGPL--3.0-blue">
</p>

---

Flaq is private messaging you run yourself, for friends, family, a club or
any group: channels, direct messages, threads, calls and files, delivered
live and end-to-end encrypted, so not even the server it runs on can read
them. The Flaq Server keeps a group's encrypted messages and files and has an
admin console in the browser; people read and write in the Flaq apps, the
desktop app first. Nobody handles keys: a password unlocks everything on any
device.

## Features

- Channels, public and private, with topics, pins, categories and
  permissions, and direct and group messages.
- Threads, reactions, custom emoji, stickers, polls, formatting, @mentions
  and slash commands.
- Files of every kind, with pictures, sound, voice messages and video that
  play in place.
- Voice and video calls, screen sharing, and stage channels.
- Search with `from:`, `in:`, `has:` and dates, over messages the server
  can't read.
- End-to-end encryption of messages, files, calls and search, without keys
  or codes for anyone to manage, and a security code to compare when it
  matters.
- Roles, moderation, rules and onboarding, AutoMod and server events.
- Several servers in one app, like Discord's server list, and one account
  that can join other servers without a new password.
- Invite links with an expiry and a limit on uses, which let people in even
  when sign-up is closed.
- An admin console at `/admin` and a first-run setup wizard, on a server
  that runs in Docker and holds hundreds of people connected at once.

**[All features →](docs/FEATURES.md)**

## Installing

The server runs with Docker Compose:

```sh
curl -O https://raw.githubusercontent.com/hyprlab/flaq/main/server/docker-compose.yml
docker compose up -d
```

Then open http://localhost:8105. The first visit opens the setup wizard;
after it, `/` is the server's public page and `/admin` the admin console.
Serve it over HTTPS at its own domain before anyone uses it:
[docs/INSTALL.md](docs/INSTALL.md) walks through it.

People join with the Flaq app, from [flaq.dev](https://flaq.dev) or the
[releases page](https://github.com/hyprlab/flaq/releases), by adding the
server's address or an invite link from the People page. Building the app is
in [docs/DESKTOP.md](docs/DESKTOP.md#building).

## Documentation

| | |
| --- | --- |
| [Features](docs/FEATURES.md) | The full feature list |
| [Installing](docs/INSTALL.md) · [Documentation](docs/DOCUMENTATION.md) | Installing the server step by step, then configuration, proxies, backups and commands |
| [Desktop app](docs/DESKTOP.md) | What it does, building and packaging it |
| [Encryption](docs/ENCRYPTION.md) · [Post-quantum](docs/POST-QUANTUM.md) | What is encrypted, and how it holds up against quantum computers |
| [API](docs/API.md) · [Bots](docs/BOTS.md) | HTTP and WebSocket for the apps, and bots and webhooks |
| [Architecture](docs/ARCHITECTURE.md) · [Design](docs/DESIGN.md) | How the pieces fit, and the design system |
| [Connect](docs/CONNECT.md) · [Identity](docs/IDENTITY.md) | Flaq Connect and the relay (paused), and accounts across servers |
| [Contributing](docs/CONTRIBUTING.md) · [Translating](docs/TRANSLATING.md) · [Credits](docs/CREDITS.md) | How to help, and who has |
| [Releasing](docs/RELEASING.md) · [Changelog](CHANGELOG.md) | How a release is made, and what changed in each |

## Privacy

The server never sees a password, message text, a file name or a search
word: it holds only ciphertext, so a backup can't be read without a member's
password. It does see who talks to whom, when, and channel names. Neither the
server nor the app sends telemetry or analytics. The desktop app asks
flaq.dev for updates every few hours, unless that is turned off in About, and
downloads Cisco's OpenH264 the first time it plays an H.264 video.
There is more in [ENCRYPTION.md](docs/ENCRYPTION.md#what-is-and-isnt-encrypted)
and [SECURITY.md](docs/SECURITY.md).

## AI notice

Flaq is built by a human maintainer who uses generative AI as a development
tool. The maintainer decides what gets built, reviews the results, tests every
release and signs off on everything that ships. The app itself contains no
generative AI and makes no requests to AI services. Camera backgrounds use a
small image segmentation model that runs on your computer
([CREDITS.md](docs/CREDITS.md#third-party-work)).

Bug reports and pull requests are welcome whether or not AI tools were
involved, and everything merged is reviewed by a person.

## Contributing

Flaq is maintained by Hyprlab with the help of the open source community. Bug
reports, ideas, translations and code are all welcome, and a clear bug report
is often as useful as a patch.
**[How to contribute →](docs/CONTRIBUTING.md)**

## Contact & support

- Website: [flaq.dev](https://flaq.dev)
- Issues: [github.com/hyprlab/flaq/issues](https://github.com/hyprlab/flaq/issues)
- Email: [hyprlab@proton.me](mailto:hyprlab@proton.me)
- Security issues: see [SECURITY.md](docs/SECURITY.md)
- [Buy me a coffee](https://buymeacoffee.com/hyprlab)

## License

Flaq is free software, licensed under the **GNU Affero General Public License
v3.0 or later** ([AGPL-3.0-or-later](LICENSE)). The fonts, codecs and model
it bundles are listed in [docs/CREDITS.md](docs/CREDITS.md#third-party-work).

© 2026 Hyprlab
