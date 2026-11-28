# The desktop app

Flaq's desktop app is where people read and write on a computer: chat
happens only in the apps, never in a browser. It draws its interface
natively with [GPUI](https://gpui.rs), the GPU-accelerated UI framework from
Zed, instead of shipping a browser inside it. It talks to any Flaq server over the same
[API](API.md) and does the same [encryption](ENCRYPTION.md), held to the
reference implementation byte for byte. Linux comes first, as an AppImage;
Flatpak, RPM, macOS and Windows follow from the same code.

## What it does so far

- Adds a server by its address, which it asks what it is
  (`/.well-known/flaq`): a server's own address, or a Flaq Connect invite
  link ([CONNECT.md](CONNECT.md)), which flaq-core follows to the server
  (`reach::find`). Then Create account and Sign in, or Sign in alone where
  the server takes no one new (`sign_in.rs`, drawn by `sign_in_view.rs`).
  The password is turned into the sign-in secret on the computer and never
  sent.
- A server added through Flaq Connect is known by its Connect address and
  reached through a bridge on loopback (flaq-core's `reach`): each
  connection the API client and the socket open there is one QUIC stream to
  the server, pinned to its key, over a connection made after admission
  with the invite secret, and after sign-in with the app's own route
  secret, which is saved in place of the invite's. When the server can't be
  reached, the bridge answers with the reason, which the app shows as the
  server's own errors.
- Signs in to any number of Flaq servers.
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
  away or active, pausing notifications, your account's settings on that
  server, and the admin console for admins.
- Conversations: messages opened end to end, with Flaq's
  formatting, mentions, quotes, code, links, day dividers and thread
  summaries; messages whose key hasn't arrived yet open by themselves when it
  does.
- Threads (`thread.rs`): a pane beside the conversation with the first
  message and every reply, opened from a message's reply count or its
  toolbar; replying, with "Also send to the conversation"; following.
- The toolbar over a message under the pointer (`msgbar.rs`): reply in a
  thread, react, and on your own, edit or delete (`message_dialogs.rs`; an
  admin may delete anyone's). Editing gives back the text as typed, with
  `@name` and `#channel` for the mentions (flaq-core's `outgoing::editable`).
- Reactions (`reactions.rs`): chips under a message, yours outlined, a click
  adding or taking back yours; the emoji picker (`emoji_picker.rs`) with a
  search, the usual few, and every emoji from the server's
  `static/emoji/emoji.json`.
- Files (`composer_files.rs`, `message_files.rs`): attached from the
  composer's paperclip with the system's file chooser, each sealed and
  uploaded at once with a preview for a picture (flaq-core's `uploads`), and
  sent with the message; under a message, a picture's preview, opened in
  the system's viewer, or a card that saves the file to Downloads.
- The composer's emoji button opens the picker and puts the emoji at the
  cursor.
- Search (the conversation bar's magnifier, `views.rs` and `lists_view.rs`):
  each word sent as its hashes under every key this app holds
  (flaq-core's `conversation::search` and `search::parse_query`), with
  `from:`, `in:`, `has:`, `before:`, `after:` and `on:` passed as they are;
  a result opens its conversation.
- Desktop notifications for new messages (`notifications.rs`), by Slack's
  rules as flaq-core's `notify` holds them: the person's level for the
  server, chosen in Settings > Notifications (all, mentions and direct
  messages, or nothing), or a conversation's own; muted conversations only
  for a mention by name; nothing while paused, for your own messages, or
  for what is on screen with the window in front. A thread reply notifies
  only who started or replied in the thread, as far as the app knows. GNOME
  itself drops a notification while the app is focused.
- Sending, sealed as every app seals it, with `@name` and `#channel`
  turned into mentions.
- Live updates over the socket, reconnecting with a backoff; keys shared
  with members who lack them, in the background, as every member's app does.
- The sidebar's views in place of a conversation (`views.rs`): Channels and
  People, and the lists of Threads, Activity and Saved (`lists_view.rs`,
  fetched by flaq-core's `lists`).
- New conversations: a direct or group message (`new_dm.rs`) and a channel,
  public or private (`new_channel.rs`), in the dialog frame of `dialog.rs`.
- Settings in two places, in one frame (`settings_frame.rs`). The gear at
  the foot of the rail opens the app's (`app_settings.rs`): the theme, light,
  dark or the system's, kept on this computer for every server rather than
  on any account; the servers signed in to, each with Sign out, and adding
  one; and About. Account settings, in the menu from your name, are that
  server's (`settings.rs`): your profile there (name, username, title), your password
  (Account: the keys stay the same, their backup sealed again under the new
  one, and your other apps are signed out), and the apps signed in to your
  account (signing one out); Notifications and Emoji are listed but not
  built.
- For an admin, Server admin opens the admin console in the browser, already
  signed in (`POST /api/v1/admin/session`).
- Trusting keys (docs/ENCRYPTION.md#trusting-keys): flaq-core's `trust`
  pins every identity version of each person the first time the app sees
  it, in a file per server and account beside `accounts.json`, forgotten at
  sign-out. A direct message asks for the other person's keys when it
  opens; a version seen before with other keys puts a warning over the
  conversation and in its bar until the two compare codes, and a newer one
  (a password reset) a quiet notice that can be dismissed. The security code
  dialog (`security_dialog.rs`) shows the twelve groups and marks the pair
  verified, which lapses by itself when either identity changes.
- The members dialog (`members.rs`), from the count in a channel's or group's
  bar: everyone with their part, each one's security code, someone whose
  keys changed marked, adding people to a channel, and removing someone for
  the channel's owner or an admin.

Emoji settings and pins are next. Controls for them are drawn in place without a hover or hand
cursor, with a tooltip saying they aren't in the desktop app yet
(`ui::unbuilt`); a working control goes through `ui::clickable`.

**Emoji** come from the app's own font, `assets/fonts/FlaqEmoji.ttf`: Noto
Color Emoji in its color-bitmap form, renamed "Flaq Emoji" by
`dev/emoji-font.py`. `emoji.rs` gives that family to every emoji in text
(flaq-core's `emoji::ranges` finds them), so a system emoji font GPUI can't
paint, such as Fedora's COLRv1 Noto Color Emoji, never stands in. Two quirks
of GPUI's text system shape the font: it won't make a font a run's primary
font without an "m" glyph (the script maps "m" to the space), and it paints
in color only a font whose PostScript name is "NotoColorEmoji" (kept).

## Layout

```
Cargo.toml                the repository's Rust workspace
crates/flaq-core/         no UI: the API client, the socket, the encryption,
                          the keyring, message markup and outgoing mentions
clients/desktop/          the GPUI app; assets/ holds Inter (static weights made
                          from Inter's variable font), Flaq's icons as SVG, and
                          the app icon
  packaging/linux/        the build container, the AppImage's layout, the
                          desktop entry and the AppStream metadata
  dev/                    a seeded throwaway server, a script that sends a
                          message as someone else, and headless runners: Xvfb,
                          and GNOME Shell for the window's own frame
```

`flaq-core` is everything without a screen, for every app: `keyring.rs` holds
the keys, `conversation.rs` opens what arrives and `outgoing.rs` seals what
is sent, `markup.rs` reads Flaq's formatting, `session.rs` signs in and up.
The views follow [DESIGN.md](DESIGN.md): `sidebar.rs` is the sidebar,
`messages.rs` and `rich.rs` the conversation, `composer.rs` the composer, and
`palette.rs` holds the tokens. `chrome.rs`, the window's frame, follows
GNOME's own apps (libadwaita).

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

The desktop app is released with the rest of Flaq, on the same version
(the Cargo workspace's, kept equal to the server's by `tools/version.py`),
and its AppImage is attached to each release. A change to the app adds its
line to [CHANGELOG.md](../CHANGELOG.md), starting "Desktop app:".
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
to any format changes the specification, the reference and the core
together.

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
