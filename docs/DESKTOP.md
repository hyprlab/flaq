# The desktop app

Flaq's desktop app draws the web client's interface natively with
[GPUI](https://gpui.rs), the GPU-accelerated UI framework from Zed, instead
of shipping a browser inside it. It talks to any Flaq server over the same
[API](API.md) and does the same [encryption](ENCRYPTION.md), held to the
reference implementation byte for byte. Linux comes first, as an AppImage;
Flatpak, RPM, macOS and Windows follow from the same code.

## What it does so far

- Signs in to any number of Flaq servers with an email and password; the
  password is turned into the sign-in secret on the computer and never sent.
  Each server's token and opened keys are kept between runs, in a file only
  you can read (`~/.config/flaq/accounts.json` on Linux; the `session.json`
  of earlier versions is taken over).
- The server rail at the window's left edge (`servers.rs`, like Discord's):
  each server's icon, or its initials on a color of its own, as its admin
  set them (`GET /api/v1/server`); the one on screen marked; unread dots and
  mention counts on the others, which stay connected; and a plus to sign in
  to one more. Signing out of a server takes it off the rail.
- The sidebar: the server's name and icon, channels, direct messages,
  unread and mention counts, and presence.
- The menu from your name in the sidebar's foot (`me_menu.rs`, like the web
  app's): your presence, setting or clearing a status (`status_dialog.rs`),
  away or active, pausing notifications, your profile, the app's
  preferences, and the admin console for admins.
- Conversations: messages opened end to end, with the web client's
  formatting, mentions, quotes, code, links, day dividers and thread
  summaries; messages whose key hasn't arrived yet open by themselves when it
  does.
- Sending, sealed as the web client seals it, with `@name` and `#channel`
  turned into mentions.
- Live updates over the socket, reconnecting with a backoff; keys shared
  with members who lack them, in the background, as every member's app does.
- The sidebar's views in place of a conversation (`views.rs`): Channels and
  People, and the lists of Threads, Activity and Saved (`lists_view.rs`,
  fetched by flaq-core's `lists`).
- New conversations: a direct or group message (`new_dm.rs`) and a channel,
  public or private (`new_channel.rs`), in the dialog frame of `dialog.rs`.
- Settings in two places, in one frame (`settings_frame.rs`). Flaq's mark,
  always at the top of the rail, opens the app's (`app_settings.rs`): the theme, light,
  dark or the system's, kept on this computer for every server rather than
  on any account; the servers signed in to, each with Sign out, and adding
  one; and About. The gear in a server's sidebar is that server's
  (`settings.rs`): your profile there (name, username, title) and the apps
  signed in to your account (signing one out); Notifications, Account and
  Emoji are listed but not built.

The thread pane, reactions, files, search, the rest of settings,
notifications and the security code are next. Emoji don't draw where the
system's only color emoji font is COLRv1 (Fedora's Noto Color Emoji): GPUI's
text system falls back to it by name and can't paint that format. Controls for them are drawn
in place without a hover or hand cursor, with a tooltip saying they aren't
in the desktop app yet (`ui::unbuilt`); a working control goes through
`ui::clickable`.

## Layout

```
Cargo.toml                the repository's Rust workspace
crates/flaq-core/         no UI: the API client, the socket, the encryption,
                          the keyring, message markup and outgoing mentions
clients/desktop/          the GPUI app; assets/ holds Inter (static weights made
                          from the web client's variable font), the web client's
                          icons as SVG, and the app icon
  packaging/linux/        the build container, the AppImage's layout, the
                          desktop entry and the AppStream metadata
  dev/                    a seeded throwaway server, a script that sends a
                          message as someone else, and headless runners: Xvfb,
                          and GNOME Shell for the window's own frame
```

`flaq-core` mirrors the web client's modules where it does the same work:
`keyring.rs` is `e2e-keyring.js`, `conversation.rs` is `e2e-open.js` and
`outgoing.js`, `markup.rs` is `format.js`. The app's views mirror the web
client's stylesheets: `sidebar.rs` is the sidebar in `layout.css`,
`messages.rs` and `rich.rs` are `chat.css`, `composer.rs` is `composer.css`,
and `palette.rs` holds the tokens from `tokens.css`. `chrome.rs`, the window's
frame, follows GNOME's own apps (libadwaita) instead.

## Building

Rust (stable) and, on Linux, the development packages for xkbcommon, xcb,
Wayland, Vulkan, fontconfig and freetype.

From the repository's root:

```
cargo run -p flaq-desktop             # the app
cargo test -p flaq-core               # the core, interop included
clients/desktop/packaging/linux/build-appimage.sh   # clients/desktop/dist/Flaq-<version>-x86_64.AppImage
```

The AppImage is built in an Ubuntu 22.04 container (podman or docker), so it
runs on any distribution with glibc 2.35 or newer. It links only xcb and
xkbcommon, which every Linux desktop has, and loads Wayland or X11, Vulkan
and the fonts it needs at run time.

The app draws its own window frame, as GNOME's apps do: corners rounded to
12 pixels, square only when the window is maximized or fullscreen; a top bar
that moves the window, maximizes it on a double click and opens the window
menu on a right click; and round minimize, maximize and close buttons where
the desktop's button layout puts them. The round corners are part of the
design on every desktop, so the macOS and Windows builds keep them; macOS
keeps its own window buttons.

## Versions and releases

The desktop app has its own version, the `version` in
`clients/desktop/Cargo.toml` (0.0.0 until the first release), its own
[changelog](../clients/desktop/CHANGELOG.md) and its own `desktop-vX.Y.Z` tags, apart
from the server's. A change to the app adds its line to that changelog.
[RELEASING.md](RELEASING.md#the-desktop-app) has the steps.

`tools/check.sh desktop` runs everything CI checks here: `cargo fmt`, clippy
with warnings as errors, the core's tests, and the encryption both ways
against the reference. CI runs it whenever `clients/desktop/` or `crates/flaq-core/` changes, and skips the
server's jobs when nothing else did.

## Testing against the reference

`tests/vectors.json` in `crates/flaq-core` is sealed by `tools/flaqcrypto.py`
(`tools/crypto-vectors.py write`); the core's tests open all of it and must
derive the same sign-in secret, search hashes and security code. The other
way, `cargo run --example seal-vectors` seals the same inputs with the core,
and `tools/crypto-vectors.py check` opens them with the reference. A change
to any format changes the specification, the reference, the web client and
the core together.

To try the app against a server with data in it:

```
.venv/bin/python clients/desktop/dev/demo_server.py      # prints its address
cargo run -p flaq-desktop                         # sign in as admin@example.com, password1
.venv/bin/python clients/desktop/dev/say.py URL bob@example.com "Hello"   # arrives live
```

Xvfb (`clients/desktop/dev/headless.sh`) has no compositor, so the desktop draws the
frame there and the app's own frame never shows. To see the window as a
GNOME desktop shows it, on a machine with GNOME Shell and no free screen:

```
XDG_CONFIG_HOME=/tmp/flaq-gnome/config cargo run --example sign-in -- URL admin@example.com password1   # once per server for the rail
clients/desktop/dev/gnome.sh start target/debug/flaq     # a headless GNOME Shell with the app
clients/desktop/dev/gnome.sh input move:-9999,-9999 move:600,300 click
clients/desktop/dev/gnome.sh shot /tmp/flaq.png
clients/desktop/dev/gnome.sh stop
```
