# Documentation

The README is the front door. Everything else lives here, and every file in
this directory is listed below; `tools/check-docs.py` fails if one is not.

| File | What is in it |
| --- | --- |
| [FEATURES.md](FEATURES.md) | Everything Flaq does, grouped by subject |
| [INSTALL.md](INSTALL.md) | Installing the Flaq Server, a Flaq Relay and a Flaq Connect, step by step, with their compose files |
| [DOCUMENTATION.md](DOCUMENTATION.md) | Running the server: configuration, reverse proxies, backups, commands, troubleshooting |
| [ARCHITECTURE.md](ARCHITECTURE.md) | How the pieces fit together, and why they are the way they are |
| [API.md](API.md) | The HTTP and WebSocket API the apps are built on |
| [DESKTOP.md](DESKTOP.md) | The desktop app: what it does, its layout, building and packaging it |
| [ENCRYPTION.md](ENCRYPTION.md) | What is encrypted, with which keys, and what that protects against |
| [POST-QUANTUM.md](POST-QUANTUM.md) | How Flaq's encryption holds up against quantum computers, and what it doesn't cover yet |
| [CONNECT.md](CONNECT.md) | Flaq Connect, the gate and the relay: finding a server with no domain, and who learns its address |
| [IDENTITY.md](IDENTITY.md) | Planned: accounts with a home and an `@name@home` handle, signed in once for every server |
| [BOTS.md](BOTS.md) | Bots, their slash commands and buttons, the Python bot library, and incoming webhooks |
| [DESIGN.md](DESIGN.md) | The design system: tokens, components, and the interface rules |
| [TRANSLATING.md](TRANSLATING.md) | Translating Flaq, and marking text for translation in the code |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Commits, prose style, code, credit, issue replies |
| [RELEASING.md](RELEASING.md) | SemVer, the beta and stable channels, and the ship procedure |
| [SECURITY.md](SECURITY.md) | What the app defends against, and how to report a problem |
| [CREDITS.md](CREDITS.md) | Who contributed what |

## Where a new piece of documentation goes

| What you have | Where it goes |
| --- | --- |
| A feature | [FEATURES.md](FEATURES.md); the README's short list only if it displaces a bullet already there |
| How to install a part, from an empty machine | [INSTALL.md](INSTALL.md) |
| How to configure or run the server | [DOCUMENTATION.md](DOCUMENTATION.md) |
| A design decision and its reasoning | [ARCHITECTURE.md](ARCHITECTURE.md) |
| A route, a JSON shape or a socket event | [API.md](API.md) |
| Anything about the desktop app | [DESKTOP.md](DESKTOP.md) |
| Anything about keys or what is encrypted | [ENCRYPTION.md](ENCRYPTION.md) |
| Encryption against quantum computers, as an overview | [POST-QUANTUM.md](POST-QUANTUM.md) |
| How apps find and reach a server through Connect | [CONNECT.md](CONNECT.md) |
| Accounts across servers: homes, handles, passports | [IDENTITY.md](IDENTITY.md) |
| Bots, slash commands and webhooks | [BOTS.md](BOTS.md) |
| A new component, token or interface rule | [DESIGN.md](DESIGN.md) |
| Anything about languages and translations | [TRANSLATING.md](TRANSLATING.md) |
| A convention for anyone editing the repository | [CONTRIBUTING.md](CONTRIBUTING.md) |
| A change to how releases are made | [RELEASING.md](RELEASING.md) |
| Credit for somebody's work | `data/CONTRIBUTORS` for the name, [CREDITS.md](CREDITS.md) for the work |
| What changed in a release | [CHANGELOG.md](../CHANGELOG.md), for every part |
| Artwork for the README or the docs | `data/repo/`, never `docs/`, which holds Markdown only |

A new `docs/*.md` must be added to the first table and linked from somewhere
it will be found.
