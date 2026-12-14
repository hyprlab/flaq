# Features

Everything Flaq does. The [README](../README.md) has the short version,
[DOCUMENTATION.md](DOCUMENTATION.md) covers running the server, and
[DESKTOP.md](DESKTOP.md#what-it-does-so-far) describes the desktop app's
side of each feature in detail.

- [Conversations](#conversations)
- [Messages and files](#messages-and-files)
- [Calls](#calls)
- [People and presence](#people-and-presence)
- [Communities and moderation](#communities-and-moderation)
- [Encryption](#encryption)
- [Servers and accounts](#servers-and-accounts)
- [Bots and webhooks](#bots-and-webhooks)
- [The admin console](#the-admin-console)
- [The desktop app](#the-desktop-app)
- [Running the server](#running-the-server)

## Conversations

- Channels, public and private, with topics, descriptions, pins, member
  management and archiving. A new channel is text, announcement, forum or
  media; in an announcement channel only its owner and admins post.
- Direct messages, group messages, and a note to self.
- Channels in categories, which fold away and which admins drag into order.
- Threads in a pane beside the conversation, with names, following and
  archiving.
- Per-channel and per-role permissions, each set to allow, deny or follow
  the roles.
- Unread and mention counts, a "New" line at the first unread message, saved
  items, an Activity list, and an Inbox of mentions, reactions and friend
  requests.
- Muting a conversation or a category, a notification level per server or
  conversation, and Do Not Disturb.
- Search with `from:`, `in:`, `has:`, `before:`, `after:` and `on:`, over
  messages the server can't read.

## Messages and files

- Formatting as Discord has it (headings, lists, quotes, spoilers, masked
  links, timestamps, code blocks with highlighting), @mentions, role
  mentions, @everyone and @here, #channel links and slash commands.
- Reactions and custom emoji, stickers, and GIF search through the server
  when it has a KLIPY key.
- Inline replies, editing, deleting, pinning, forwarding to up to five
  conversations, and links to a single message.
- Polls with up to ten answers, a duration and multiple answers.
- Files of every kind: pictures with a viewer, spoilers and descriptions
  (alt text), animated GIF and WebP pictures, sound files and voice messages
  that play in place, and videos (H.264, VP8, VP9, AV1) that play in place.
- Link previews, made by the sender's app when they are turned on and the
  channel allows them.
- Drafts that stay with their conversation, and "is typing" under the
  composer.

## Calls

- Voice channels, and calls in direct and group messages that ring the
  others and leave a line in the history.
- Cameras at up to 720p, with blurred or picture backgrounds made on the
  computer.
- Go Live: sharing a screen or a window, with its sound, at a chosen
  resolution and frame rate.
- Stage channels with speakers, an audience and raised hands.
- A soundboard of Flaq's own sounds and the server's.
- Voice activity or push to talk, per-person volume, mute and deafen, and
  echo cancellation and noise suppression.
- Calls are end-to-end encrypted, through the LiveKit server inside the
  server's image.

## People and presence

- Presence and status: online, idle, do not disturb or invisible, with a
  custom status.
- Profiles with a picture, banner, accent color, pronouns, About Me, roles,
  mutual friends and a private note.
- Friends, friend requests and blocking, across every server where the same
  account is.
- Desktop notifications by Slack's rules, which can be paused.

## Communities and moderation

- Roles with colors and permissions, an Admin role and an Owner role, and
  View Server As Role.
- Timeout, kick and ban, each with a reason, an audit log, and member
  pruning.
- Rules to accept, membership screening, a verification wait, onboarding
  questions that give roles, and slowmode.
- AutoMod keyword and link rules.
- Server events that people mark Interested in, with a notification when one
  starts.
- Invite links with an expiry and a limit on uses, which let people in even
  when sign-up is closed.

## Encryption

- End-to-end encryption of messages, files, thread names, calls and search,
  without keys or codes for anyone to manage
  ([ENCRYPTION.md](ENCRYPTION.md)).
- A password unlocks everything on any device, and other members' apps share
  what a newcomer needs to read the history.
- History stays readable after a password reset.
- Keys are pinned, a change is shown, and a security code can be compared
  when it matters.
- The keys to conversations and calls reach each person through both P-256
  and ML-KEM-768, against future quantum computers ([POST-QUANTUM.md](POST-QUANTUM.md)).

## Servers and accounts

- Several servers in one app, like Discord's server list, with folders and
  unread dots on the rail and a Home page across all of them.
- An app signs in to any number of servers, and creates an account on a
  server that takes new ones.
- One account on many servers: a server can accept accounts from other
  servers, which join with their handle and no new password.

## Bots and webhooks

- Bots are members with their own keys, slash commands, embeds and buttons,
  and a Python library to write them in ([BOTS.md](BOTS.md)).
- Incoming webhooks post into a channel from a service elsewhere.

## The admin console

- An admin console in the browser at `/admin`: people, deactivation,
  password resets, sign-up, upload limits, the server's name and icon,
  email, bans and the audit log, and Turnstile.
- A first-run setup wizard, with no default account or password.
- Most of the same administration from the desktop app's Server settings,
  for admins.

## The desktop app

- A native app for Linux and Windows, drawn with GPUI rather than a browser
  ([DESKTOP.md](DESKTOP.md)).
- Updates download in the background and are checked before they install.
- Light and dark themes, zoom from 80% to 150%, a separate text size, reduced
  motion, Streamer Mode and changeable keybinds.
- A tray icon that shows a waiting mention, and keyboard shortcuts such as
  Ctrl+K, the quick switcher.
- Translatable throughout ([TRANSLATING.md](TRANSLATING.md)).

## Running the server

- Runs in Docker with PostgreSQL and Redis, or as a single container on
  SQLite for a small group.
- Holds hundreds of people connected at once, with more web workers for
  more.
- A health check at `/healthz`, and `flask` commands to create accounts,
  reset passwords and back up an SQLite database
  ([DOCUMENTATION.md](DOCUMENTATION.md#commands)).
