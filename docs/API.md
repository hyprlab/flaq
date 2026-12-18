# API

The HTTP and WebSocket API under `/api/v1`, which the desktop and phone apps
are built on. Everything is JSON. Times are ISO 8601 in
UTC with a `Z`; ids are integers.

Messages and files are end-to-end encrypted, so an app does the cryptography
in [ENCRYPTION.md](ENCRYPTION.md): it never sends a password, message text, a
file's name or a search word, and the server never sends them back. This page
says where each piece travels; ENCRYPTION.md says how each is made, and
`tools/flaqcrypto.py` is the reference implementation to test against.

## Finding the server

`GET /.well-known/flaq`, which needs no sign-in, says what an address is
([CONNECT.md](CONNECT.md#the-addresses-people-type)). A Flaq Server
answers `{"kind": "server", "id", "name", "icon_url", "registration"}`:
`registration` is `"open"` when it takes new accounts (then the app offers
Create account beside Sign in) and `"closed"` when it doesn't. A server from
before 2.0 answers 404; `GET /api/v1/server` then has its name and icon.

It also says, for accounts across servers ([IDENTITY.md](IDENTITY.md)),
`home`: `{domain, key, passports}` when the server is a home (it has a
domain for handles; `key` is the server key's SPKI, which signs passports;
`passports` is false when its admin keeps its accounts from joining other
servers), or null. A Connect's `home` also has `server`, the address the
apps sign in at, for handles at a domain other than its own; and `accounts_from`: `{policy, homes}`, which homes it
takes accounts from: `local` (its own only), `list` (and `homes`), or `any`.
`email_resets` is true when the server emails a link for a forgotten
password, so the app offers "Forgot your password?".

## Signing in

An app derives the sign-in secret from the password
([ENCRYPTION.md](ENCRYPTION.md#passwords-and-the-identity)), exchanges it for
a bearer token once, keeps the token and the opened identity in the
platform's secure storage, and sends the token with every request:

```
GET  /api/v1/auth/prelogin?email=ana@example.com   → {"salt": "...", "iterations": 600000}
POST /api/v1/auth/token   {"email": "...", "auth": "<derived>", "device": "Ana's MacBook"}
→ 201 {"token": "flaq_...", "user": {me}, "identity": {identity},
       "device_id": 12, "route_secret": "<32 bytes, base64url>"}

Authorization: Bearer flaq_...
```

`device_id` and `route_secret` are what this app proves to reach the server
through Flaq Connect ([CONNECT.md](CONNECT.md#reaching-a-server-admission));
an app keeps the secret with its token.

**Identity**: `public_key`, `signing_key`, `kem_key` and `kem_sig` (the
ML-KEM key and the identity's signature over it; null for an identity made
before ML-KEM until an app adds it), `key_backup` (null for an account
that has never signed in, or after a reset: then the app makes the identity
with `PUT /api/v1/keys/identity`), `keys_version`.

| Route | |
| --- | --- |
| `GET /api/v1/auth/prelogin?email=` | The salt and iterations to derive with; the same kind of answer for an address with no account |
| `POST /api/v1/auth/token` | Sign in with `auth`; the token is shown only in this answer, with the identity to open |
| `DELETE /api/v1/auth/token` | Sign this app out: the token it sent stops working |
| `GET /api/v1/auth/tokens` | The person's signed-in apps: `id`, `name`, `created_at`, `last_used_at`, and `current`, true for the app asking |
| `DELETE /api/v1/auth/tokens/<id>` | Sign one of them out |
| `POST /api/v1/auth/register` | `{name, handle, email, auth, device, invite}` → 201, the same answer as `/api/v1/auth/token`, for a new account; 403 when the server isn't taking new accounts and no `invite` was sent, 404 or 410 when the invite doesn't work ([Invite links](#invite-links)), 409 when the email or the handle is taken, 400 when the handle breaks the username rules. Without `handle`, one is made from the email address. The first account on a server is its admin. A Connect that is a home answers the same, without invites |
| `POST /api/v1/me/password` | `{current, new, key_backup}`: both secrets derived from the passwords, and the key backup sealed again under the new one ([ENCRYPTION.md](ENCRYPTION.md#passwords-and-the-identity)). The account's other apps are signed out |
| `POST /api/v1/auth/forgot` | `{email}`: emails a link that sets a new password, when the address has an account here; the same answer either way. 409 when the server has no mail server set. The link opens `/account/reset/<token>`, a page that derives the new secret in the browser; it works once, within an hour, and starts a new identity, as an admin's reset does |
| `POST /api/v1/admin/session` | For an admin: `{page}`, optionally `overview` or `security`, → `{"url"}`, a link that signs the browser in to the admin console at that page. It works once, within a minute |

Signing up derives `auth` the same way as signing in, from the salt
`prelogin` gives for the new address, then makes the identity with
`PUT /api/v1/keys/identity`. Bearer requests need no CSRF token. A password
sent as it is, rather than derived, is refused. Repeated wrong passwords and
sign-ups from one address are throttled (429). A deactivated account's tokens
stop working.

### Accounts from other homes

An account from another home ([IDENTITY.md](IDENTITY.md)) signs in with a
passport from its home and a proof that it holds the passport's signing key,
instead of a password:

```
POST /api/v1/me/passport   (at the home, signed in)   → {"passport": {body, sig}, "handle": "@ana@home.example"}
GET  /api/v1/auth/passport (at the member server)     → {"nonce", "ticket", "server_id"}
POST /api/v1/auth/passport {"passport", "nonce", "ticket", "proof", "device"}
→ 201, the answer /api/v1/auth/token gives, with "expires_at"
```

`proof` is the account's signature over `"flaq/join|" ‖ server_id ‖ nonce`,
within five minutes of asking. The server checks the passport against its
home's key, fetched from the home's `/.well-known/flaq` the first time and
pinned after. A token made this way ends with the passport: the app renews
it each day with `POST /api/v1/auth/renew {"passport"}`.

| Route | |
| --- | --- |
| `POST /api/v1/me/passport` | At the home: a passport for this account, valid for a day. 403 for an account from elsewhere, or when the admin keeps accounts from leaving; 409 before the server has a domain for handles, or the account has keys |
| `POST /api/v1/me/confirm` | At a Connect that is a home: emails the link that confirms the address again → `{"confirmed": false, "sent": true}`, or `{"confirmed": true}` once it is. `GET /api/v1/me` there says `confirmed` too |
| `GET /api/v1/me/servers`, `PUT /api/v1/me/servers` | At the home: `{"servers": "<sealed>"}`, the account's list of servers, sealed by the app; the server keeps it whole and can't read it |
| `GET /api/v1/auth/passport` | A challenge for the proof |
| `POST /api/v1/auth/passport` | Join, or sign in again. 403 when the server doesn't take accounts from that home, or isn't taking new accounts, no admin added this one and no `invite` was sent; 404 or 410 when an account new here sends an invite that doesn't work; 401 when the passport or the proof doesn't check out; 409 when the keys aren't the ones known for this account |
| `POST /api/v1/auth/renew` | `{"passport"}`, a fresh one: the token now lasts as long as it |

An account that moved home ([IDENTITY.md](IDENTITY.md#moving-homes)) joins
with `"move"` beside the passport: its signature over its new handle, which
the server checks against the keys it holds before following it. The new
account at its new home took the identity with `PUT /api/v1/keys/identity`
and `"moving": {"account", "keys_version", "proof"}`.

### Invite links

An admin makes invite links on the People page. Each lets people make an
account while sign-up is closed, until it expires, is used up or is revoked;
it does not change which homes the server takes accounts from. A link is the
server's address, `/invite/` and a code of 22 url-safe characters:
`https://chat.example.com/invite/2_OZRvGUYfHa4BAQTIt8Qw`. Opened in a
browser, it is a page that says how to join from the app. An app given one
looks it up, then sends the code as `invite` with
`POST /api/v1/auth/register`, or with `POST /api/v1/auth/passport` for an
account from another home; the whole link is taken there too. Making an
account with it counts one use; signing in again with a passport doesn't.

```
GET /api/v1/invites/2_OZRvGUYfHa4BAQTIt8Qw   → {"name": "Ana's place", "expires_at": "2026-12-07T10:00:00.000Z"}
                                             → 410 {"error": "This invite link has expired."}
```

| Route | |
| --- | --- |
| `GET /api/v1/invites/<code>` | No sign-in. `{name, expires_at}`: the server's name, and when the link stops working, or null for never. 410 when it expired, was used up or was revoked, 404 when there is no such link, each with its reason as `error`; 429 after too many codes that match nothing from one address |
| `GET /invite/<code>` | The page a link opens: the server's name and icon, and how to join with the link from the app. 410 or 404, with the reason, when it doesn't work |

The admin console's People page uses these, signed in as an admin with the
session's `X-CSRF` (a bearer token works too):

| Route | |
| --- | --- |
| `GET /admin/invites` | `{"invites": [invite]}`, every link not revoked, newest first, those that ran out included |
| `POST /admin/invites` | `{label, days, max_uses}` → 201 `{"invite": invite}`. `days` is 1, 7 (when left out) or 30, or null for never; `max_uses` is 1 to 10000, or null or left out for no limit; `label` is cut to 60 characters |
| `POST /admin/invites/<id>/revoke` | `{revoked}`: true, or left out, stops the link at once; false brings it back → `{"invite": invite}` |

**Invite**: `id`, `code`, `link` (the whole link, at `PUBLIC_URL` when it is
set), `label`, `created_by` (a user id) and `created_by_name`, `created_at`,
`expires_at` (null for never), `max_uses` (null for no limit), `uses`, and
`state`: `usable`, `expired`, `used_up` or `revoked`.

The admin console is the only part of a server a browser uses, besides the
page an emailed link opens to set a new password and the page an invite link
opens. The console signs in at `/admin/login` with the same derived secret,
holds a session cookie, and sends the session's token as `X-CSRF`.

### Administration

What the console does, an admin's app does too, with its bearer token
(the desktop app's Server settings > Server admin). Only turning Turnstile on
needs the console, for Cloudflare's widget.

The server's **owner** is the admin who set it up (on a server older than
owners, its first admin), until they hand it to another admin. No other
admin may unmake, deactivate or reset the password of the owner.

| Route | |
| --- | --- |
| `GET /admin/state` | Everything the console shows: `{version, address, server_id, database, shared_events, stats: {people, channels, messages, storage, sockets}, registration_open, worker_minutes, max_upload_mb, gifs, mail: {host, port, security, username, from, has_password, links}, turnstile: {on, source, site_key}, homes: {policy, homes, may_leave, domain}}` |
| `GET /admin/users` | `{users, stats}`: everyone, each with `email` (or `@name@home`), `created_at` and `messages` |
| `POST /admin/users` | `{username, name, auth, is_admin}`: a new account, `auth` derived from the password the admin chose and the salt `prelogin` gives for that address; or `{handle, name}` for someone from another home → `{id, user}` |
| `POST /admin/users/<id>/password` | `{auth}`: a new password, derived the same way; their apps are signed out and their next sign-in makes a new identity |
| `POST /admin/users/<id>/toggle-admin` | → `{is_admin}`; not yourself, nor the owner. Giving or taking the Admin role does the same |
| `POST /admin/users/<id>/active` | `{active}`: deactivating signs them out and rotates their conversations' keys; not yourself, nor the owner |
| `POST /admin/owner` | `{user_id}`: the owner hands the server to another active admin and stays an admin → `{owner_id}` |
| `POST /admin/registration` | `{open}`: whether anyone may create an account |
| `POST /admin/instance` | `{max_upload_mb}` (1 to 4096), `{worker_minutes}` (0 to 1440) |
| `POST /admin/gifs` | `{key}`: a KLIPY key, tried first; empty turns GIFs off |
| `POST /admin/mail`, `POST /admin/mail/test` | `{host, port, security, username, password, from}`, an empty password keeping the saved one; the test goes to your own address |
| `POST /admin/homes` | `{policy}` (`local`, `list` or `any`), `{homes}` (host names, spaced), `{may_leave}` |
| `POST /admin/turnstile/disable` | Turns Turnstile off; its keys stay saved |

## Errors

A refusal is a 4xx with `{"error": "..."}`, written for a person: show it as
it is. 401 means signed out, 403 not allowed, 404 also covers what the person
may not know exists (a private channel they aren't in), 409 a clash (a taken
name), 413 a file too large, 429 too many attempts.

## Starting up

`GET /api/v1/bootstrap` answers everything a client needs to draw its first
screen:

| Key | |
| --- | --- |
| `me` | The person, with their preferences (below) |
| `users` | Everyone on the server, deactivated accounts included |
| `conversations` | The person's conversations with unread counts |
| `presence` | `{"active": [user ids]}` |
| `saved_ids` | Message ids saved for later |
| `thread_unreads` | `{thread id: unread replies}` for followed threads |
| `custom_emoji` | `[{"name", "url"}]` |
| `categories` | `[{"id", "name", "position"}]`: the sidebar's categories, in order |
| `commands` | The slash commands, for autocomplete |
| `limits` | `{"upload_mb": 1024, "voice_kbps": 384, "stream_height": 2160, "stream_fps": 60}`: the largest upload, the highest bitrate a voice channel may have, and the highest resolution (lines) and frame rate Go Live may send, which the admin sets |
| `features` | `{"gifs": true}` when the server offers [GIF search](#gifs); `"calls"`, whether it has [calls](#calls) |
| `calls` | The [calls](#calls) going on in your conversations, each with its people |
| `stickers` | The server's [stickers](#stickers) |
| `soundboard` | The server's [soundboard](#soundboard) sounds |
| `server` | The server's own name, icon and id: `{name, icon_url, id, registration, version}`, `icon_url` null without one; `version` is Flaq's version on the server, which `/healthz` also gives, and an app older than it offers to update. Also at `GET /api/v1/server`, which needs no sign-in, and the icon at `GET /api/v1/server/icon` (WebP); the name and icon are set in the admin console, or by an admin's app with `POST /admin/server/name` `{name}` and `POST`/`DELETE /admin/server/icon` (multipart `file`) |

Then open the socket ([Events](#events)). After a reconnect, fetch
`GET /api/v1/conversations` again and reload whatever is on screen.

## Shapes

**User**: `id`, `handle` (what @mentions use), `name`, `display_name`, `title`,
`is_admin`, `is_owner` (the server's owner), `is_active`, `avatar_url` (or null for initials), `status`
`{emoji, text, expires_at}`, `away`, the profile: `pronouns`, `bio` (About
Me, up to 190 characters), `accent_color` (0xRRGGBB or null), `banner_url`
(or null), `joined_at`; `dnd_until` (notifications paused until),
`timezone`, and the current identity: `public_key`, `signing_key`,
`keys_version` (null keys until the person's first sign-in), `account` (the
permanent id the security code is made from, null until the first identity),
and for an account from another home, `home` and `home_name` (both null for
the server's own). **Me** adds `email`, `presence` (what you chose to show
as: `online`, `idle`, `dnd` or `invisible`; no one else sees it), `theme`, `notify` (`all`, `mentions`,
`none`), `notify_sound`, `enter_sends`, `compact`, `suppress_everyone` and
`suppress_roles` (whether @everyone and @here, and role mentions, notify
you), `allow_dms` (new direct messages from anyone here, or only friends)
and `allow_friend_requests`.

**Conversation**: `id`, `kind` (`channel`, `private`, `dm`, `group`), `name`
(channels), `topic`, `purpose`, `is_default` (everyone is in it), `archived`,
`created_by`, `created_at`, `last_message_id`, `last_message_at`,
`member_count`, `member_ids` (direct and group messages only), `unread`,
`mentions`, and `membership` (null when not a member): `role` (`owner`,
`member`), `last_read_id`, `notify` (`default`, `all`, `mentions`, `none`),
`muted`, `muted_until` (a mute for a while ends then; null until unmuted), `starred`, `hidden`; and `current_epoch` (0 until the first message)
and `needs_rotation` (someone left: the next sender makes a new epoch).

**Message**: `id`, `conversation_id`, `user_id`, `thread_id` (null for a
top-level message), `broadcast` (a reply also shown in the channel), `kind`
(`text` or `system`), `cipher` (the sealed message, null for system lines and
deleted messages), `text` (system lines only, in English: "joined", "renamed
the channel to #x"), `event` (system lines only: what happened, for the app
to word in its reader's language: `{"type": "joined"}`, `left`, `removed`,
`{"type": "renamed", "name": "x"}`, `{"type": "topic", "value": "…"}` and
`description` likewise, an empty `value` when it was cleared, `archived`,
`unarchived`; null for a line from before events, which shows `text`), `mention_all` (`here`, `channel` or null), `mentions` (the ids it calls on,
@channel and @here expanded, so a badge can count it before the text opens),
`created_at`,
`edited_at`, `deleted`, `reply_count`, `last_reply_at`, `reply_user_ids`,
`pinned`, `pinned_by`, `reactions` `[{emoji, count, user_ids}]`, `files`
`[file]`, `reply_to` (the message an inline reply answers, or null),
`embed_cipher` (its link previews, sealed apart after it was sent, or
null), `sealed_by` (for a webhook's message, the member whose app sealed it),
`webhook` and `webhook_key` (see Webhooks),
`thread` (see Conversations) and `poll`: `{answers, multi, ends_at, ended,
votes: [{user_id, answer}]}` or null. A new message carries a poll as
`poll: {answers, multi, hours}` beside its cipher (1 to 10 answers; 1, 4, 8,
24, 72 or 168 hours), its question and answers sealed in the payload's
`poll: {question, answers: [text]}`. The text, its `me` kind, and each file's name, type, key and
preview are inside `cipher`.

**Cipher**: `{v: 1, epoch, kv, iv, ct, sig}`, made and opened as in
[ENCRYPTION.md](ENCRYPTION.md#messages).

**File**: `id`, `size` (of the sealed blob), `kind` (`image`, `video`,
`audio`, `file`, as the sender's app declared), `user_id`, `conversation_id`,
`message_id`, `url`, `created_at`.

### Message text

Text is Slack's markup: `*bold*`, `_italic_`, `~strike~`, `` `code` ``,
triple-backtick blocks, `>` quotes, and bare `https://` links. Mentions are
tokens: `<@7>` a person, `<#3>` a channel, `<!here>` and `<!channel>`. Draw
them with the current names. The app turns what was typed (`@handle`,
`#name`, `@here`, `@channel`) into tokens before sealing, since the server
can't. `:shortcode:` emoji are drawn by the app. Up to 40,000 characters.

## Conversations

| Route | |
| --- | --- |
| `GET /api/v1/conversations` | Yours, with unread counts |
| `GET /api/v1/channels?q=&archived=1` | Public channels, and private ones you're in |
| `POST /api/v1/channels` | `{name, purpose, private, member_ids, channel_type, category_id}` → 201; it goes last in its category |
| `POST /api/v1/dms` | `{user_ids}`: the direct or group message with exactly those people (up to 9 with you), made if new |
| `GET /api/v1/conversations/<id>` | One |
| `PATCH /api/v1/conversations/<id>` | `{topic, purpose}` (members); `{name, archived}` (the owner or an admin) |
| `POST /api/v1/conversations/<id>/join` | Public channels |
| `POST /api/v1/conversations/<id>/leave` | Channels; #general can't be left |
| `GET /api/v1/conversations/<id>/members` | Users, each with `role` |
| `POST /api/v1/conversations/<id>/members` | `{user_ids}` → `{added}` |
| `DELETE /api/v1/conversations/<id>/members/<user_id>` | The owner or an admin |
| `PATCH /api/v1/conversations/<id>/membership` | `{notify, muted, mute_minutes, starred, hidden}`: `mute_minutes` (1 to 43200) mutes for a while; `muted` mutes until unmuted |
| `POST /api/v1/conversations/<id>/read` | `{message_id}`: the read position; an earlier id marks unread |
| `POST /api/v1/conversations/read` | `{conversation_ids}`: each read to its newest message (a category or the whole server) |
| `GET /api/v1/conversations/<id>/pins` | Pinned messages |
| `GET /api/v1/conversations/<id>/files` | `{messages, more}`: the messages with files, newest first, `?before=<id>` |
| `GET /api/v1/conversations/<id>/threads` | `{messages}`: the thread roots, the most recently active first; `?archived=1` for the archived; a forum's posts |
| `PUT /api/v1/conversations/<id>/tags` | `{tags: [{id?, name, emoji}]}` (the owner or an admin): a forum's tags in order; one without an id is new |
| `GET /api/v1/layout` | `{categories: [{id, name, position, overwrites}], channels: [{id, category_id, position}]}`: the channels you may see |
| `PUT /api/v1/layout` | `{categories: [{id, channel_ids}], uncategorized: [ids]}` (admins): the categories in this order, each with its channels in order |
| `POST /api/v1/categories` | `{name}` (admins) → 201 `{category}`, last |
| `PATCH`, `DELETE /api/v1/categories/<id>` | `{name}` (admins); deleting leaves its channels outside any category |

A channel's `channel_type` says what it is for: `text`; `announcement`,
where only its owner or an admin starts a conversation and everyone else
replies in threads; `forum`; `media`; `voice`, a call anyone allowed may
join, with a chat beside it; or `stage` ([Calls](#calls)). Channels carry `category_id` and
`position`, their place in the sidebar; the bootstrap carries the
`categories`. A forum or media channel carries its `forum_tags`
(`[{id, name, emoji}]`), and every message posted in it starts a post: it
needs `thread_name` beside its cipher, the title sealed as a thread's name,
and may have `tag_ids`. A message that can start a thread carries `thread`:
`{name, by, archived, archive_after, tag_ids}`, `name` the sealed name or
null.

## Messages

| Route | |
| --- | --- |
| `GET /api/v1/conversations/<id>/messages` | `?limit=50` and one of `before=<id>`, `after=<id>`, `around=<id>`; oldest first, with `more_before` and `more_after`. Thread replies appear only when also sent to the channel |
| `POST /api/v1/conversations/<id>/messages` | `{cipher, mentions, mention_all, tokens, thread_id, broadcast, reply_to, file_ids, embed_file_ids, local_id}` → 201 `{message}`. 409 when the epoch changed: seal again. `reply_to` names the message an inline reply answers, in the same conversation and thread. `embed_file_ids` are its link previews' pictures, uploaded like files (Embed Links) |
| `POST /api/v1/conversations/<id>/commands` | `{name, args, thread_id}` → `{ok, command, notice}`: every slash command but `/me` and `/shrug`, which the app carries out and seals |
| `GET /api/v1/messages/<id>` | One |
| `PATCH /api/v1/messages/<id>` | `{cipher, mentions, mention_all, tokens, embed_file_ids}`, your own, sealed under the current epoch; `embed_file_ids` only for previews new to it. Clears `embed_cipher` |
| `PUT /api/v1/messages/<id>/embeds` | `{cipher, embed_file_ids}`: your own message's link previews, sealed apart (docs/ENCRYPTION.md#messages); a null `cipher` takes them away. Not an edit: `edited_at` stays |
| `DELETE /api/v1/messages/<id>` | Your own, or any as an admin |
| `GET /api/v1/messages/<id>/replies` | `{root, replies, following, last_read_id}` |
| `POST /api/v1/messages/<id>/thread/read` | `{message_id}` |
| `POST /api/v1/messages/<id>/follow` | `{following}` |
| `POST`, `DELETE /api/v1/messages/<id>/reactions` | `{emoji}`: the character, or `:name:` for a custom one |
| `POST`, `DELETE /api/v1/messages/<id>/pin` | |
| `PUT /api/v1/messages/<id>/votes` | `{answers: [numbers]}`: your vote on its poll, replacing any before; `[]` takes it back; one answer unless the poll takes several |
| `POST /api/v1/messages/<id>/poll/end` | Ends its poll: its author, or Manage Messages |
| `POST /api/v1/messages/<id>/thread` | `{cipher, archive_after}`: names the thread it starts, sealed with `kind: "thread"` ([ENCRYPTION.md](ENCRYPTION.md#messages)); whoever named it, the owner or an admin renames it |
| `PATCH /api/v1/messages/<id>/thread` | `{archived, archive_after, tag_ids}`: `archive_after` is 60, 1440, 4320 or 10080 minutes without a reply; a reply undoes archiving |
| `POST`, `DELETE /api/v1/messages/<id>/save` | |
| `GET /api/v1/commands` | The slash commands |

Beside the cipher the app declares what the server needs and can't read:
`mentions` (ids of members the text names), `mention_all` (`here` or
`channel`), and `tokens` (the message's search hashes,
[ENCRYPTION.md](ENCRYPTION.md#search)). `local_id` is any string up to 64
characters. It comes back on the `message.new` event, so a client can replace
the copy it drew while sending.

## Keys

| Route | |
| --- | --- |
| `GET /api/v1/keys/identity` | Your identity, backup included |
| `PUT /api/v1/keys/identity` | `{public_key, signing_key, kem_key, kem_sig, key_backup}`: the first identity, or the next after a reset; 409 while one is in place |
| `PUT /api/v1/keys/kem` | `{kem_key, kem_sig, key_backup}`: the ML-KEM key of an identity made without one, signed by it, with the backup sealed again to hold it (left out where the server keeps no backup: an account from another home). The same key again is a no-op; another is 409 |
| `POST /api/v1/keys/unlock` | `{auth}` → your identity: for an app signed in that has lost its keys. Throttled like signing in |
| `GET /api/v1/users/<id>/keys` | Every identity a person has had: `[{version, public_key, signing_key, kem_key, kem_sig}]`, to check old signatures and wrap keys |
| `GET /api/v1/keys?after=<id>` | Your envelopes for your current identity: `[{id, conversation_id, epoch, envelope}]`, 1000 a page, with `more` |
| `GET /api/v1/conversations/<id>/keys` | `{current_epoch, needs_rotation, classic, recipients: [{user_id, keys_version}], keys: [{epoch, envelope}]}`: what sending needs. `classic`: someone holds the current epoch in an envelope without ML-KEM though every recipient now has an ML-KEM key, so the next sender makes a new epoch |
| `POST /api/v1/conversations/<id>/epochs` | `{epoch, envelopes: {user id: envelope}}`: the next epoch, with an envelope for exactly the `recipients`; 409 if another app got there first |
| `GET /api/v1/keys/requests` | `[{conversation_id, epoch, user_id, keys_version}]`: keys your app holds that members lack |
| `POST /api/v1/keys/share` | `{envelopes: [{conversation_id, epoch, user_id, envelope}]}`, up to 500 |

An envelope is `{eph, iv, ct, by, kv, rv, sig}`, with `kem`, the ML-KEM
ciphertext, when the recipient has an ML-KEM key (docs/ENCRYPTION.md).

An app answers `keys/requests` when it starts, after a reconnect, and on each
`keys.needed` event, after a short random pause so a busy server isn't asked
by everyone at once.

## Files

Seal the file ([ENCRYPTION.md](ENCRYPTION.md#files)), upload the blob, then
send the message with the file's entry inside the cipher and its id beside it:

```
POST /api/v1/files   multipart/form-data: "file" (the sealed blob), "kind"   → 201 {"file": {...}}
POST /api/v1/conversations/7/messages   {"cipher": {...}, "file_ids": [12], ...}
```

`GET /files/<id>` downloads the sealed blob (it honors `Range`).
`DELETE /api/v1/files/<id>` removes your own upload before it is sent (a sent
file answers 409; delete its message instead). Uploads never sent are removed
after a day.

## People

| Route | |
| --- | --- |
| `GET /api/v1/me`, `PATCH /api/v1/me` | `{name, handle, title, pronouns, bio, accent_color, timezone, theme, notify, notify_sound, enter_sends, compact, suppress_everyone, suppress_roles, allow_dms, allow_friend_requests}` |
| `POST`, `DELETE /api/v1/me/avatar` | multipart `file`; stored as a 256px WebP |
| `POST`, `DELETE /api/v1/me/banner` | multipart `file`; cropped to 680 by 240, as WebP |
| `PUT /api/v1/me/presence` | `{presence}`: `online`, `idle`, `dnd` (also pauses notifications in the apps) or `invisible` (shown offline) |
| `PUT /api/v1/me/status` | `{emoji, text, minutes}`; minutes null keeps it until cleared |
| `PUT /api/v1/me/away` | `{away}`: the same as presence `idle` or `online` |
| `PUT /api/v1/me/dnd` | `{minutes}` pauses notifications; null resumes |
| `GET /api/v1/users`, `GET /api/v1/users/<id>` | `?deactivated=1` includes deactivated accounts |
| `GET /api/v1/users/<id>/avatar`, `.../banner` | The image |
| `GET /api/v1/presence` | `{"active": [ids], "status": {"<id>": "online" \| "idle" \| "dnd"}}`: everyone shown online; `active` is those not idle |
| `GET /api/v1/relationships` | `{relationships: [{user_id, type, since}]}`, `type` `friend`, `outgoing` (you asked), `incoming` (they asked) or `blocked` |
| `POST /api/v1/relationships` | `{handle}`: a friend request by username |
| `PUT /api/v1/relationships/<id>` | `{type}`: `friend` asks, or accepts their request; `blocked` blocks, ending a friendship or request |
| `DELETE /api/v1/relationships/<id>` | Unfriends, cancels or turns down a request, or unblocks |
| `GET /api/v1/users/<id>/mutual` | `{friend_ids}`: the friends you and they share |
| `PUT /api/v1/users/<id>/nickname` | `{nickname}`: shown in place of their name (`nickname` on the user, and `display_name`); your own with Change Nickname, anyone below you with Manage Nicknames |
| `GET /api/v1/notes`, `PUT /api/v1/notes/<id>` | `{notes: {"<id>": sealed}}`; `{note}` sealed by the app ([ENCRYPTION.md](ENCRYPTION.md#notes)), empty removes it |

A block closes the direct message between the two people both ways (403)
and refuses a new one; group messages and channels stay open, and the
blocker's apps fold the other's messages away.

## Lists and search

| Route | |
| --- | --- |
| `GET /api/v1/threads` | Followed threads: `{root, replies (latest 3), unread, last_read_id}` |
| `GET /api/v1/activity` | Mentions of you and reactions to your messages |
| `GET /api/v1/saved` | Saved messages |
| `POST /api/v1/search` | `{q, words, exclude, link, page, tz, sort}` → `{messages, more, page, total, conversations}` |

The app turns each word typed into a group of hashes, one under each epoch it
holds ([ENCRYPTION.md](ENCRYPTION.md#search)): `words` is one group a word,
all required; `exclude` the groups of words after a `-`; `link` the hashes of
"http" and "www", for `has:link`. `q` carries only the modifiers. Results are
newest first (or with `sort: "oldest"`, oldest first), 30 a page, `total`
in all, from the conversations the person is in and every
public channel, whatever hashes are sent. At most 10 groups each of `words`
and `exclude`, 5000 hashes a group and 30000 in all; a word whose group is
empty (no epoch held) matches nothing. Channels and people are matched by
the app from what it already has. Modifiers:
`from:@handle` (or `from:me`), `mentions:@handle` (named, or through @here
and @channel), `in:#channel`, `in:@handle` (the direct message), `in:@a,@b`
(the group message), `has:` `file`, `image`, `video`, `sound`, `link`,
`embed` (a preview with a picture), `poll` or `pin`, `pinned:true` or
`false`, and `before:`, `after:`, `during:` (or `on:`) with a
`2026-11-01` date, `today` or `yesterday`, read as days in `tz` (an IANA
zone name; the person's own time zone if not given). `conversations` are the
ones the messages are in.

## Roles

Permissions are Discord's: a person's are @everyone's and their roles',
together, and in a channel the category's overwrites, then the channel's,
each for @everyone, then the person's roles, then the person. A server admin
(`is_admin`), or anyone with `administrator`, has every permission but one:
overwrites still decide whether they see a channel, so a private channel's
keys never reach an admin outside it without anyone seeing them let in.
Whoever may see a channel is in it: joining is automatic, and leaving one
hides it (`membership.hidden`) until `join`.

The **Admin** role (`admin` true) is the server's admins: an admin's
`role_ids` carry it, it has `administrator`, and it starts above every other
role. Giving it to someone with `PUT /api/v1/users/<id>/roles` makes them an
admin and taking it away unmakes them, which only an admin may do, and not to
themselves, nor from the owner. It can be renamed and recolored, but not
deleted, and its permissions don't change.

The **Owner** role (`owner` true) is the same for the server's owner
([Administration](#administration)), above Admin: it moves only with
`POST /admin/owner`, so a `role_ids` that adds or drops it is refused.

Permissions are bits, in this order from 1: `view_channel`,
`send_messages`, `send_in_threads`, `create_threads`, `attach_files`,
`add_reactions`, `mention_everyone`, `read_history`, `pin_messages`,
`manage_messages`, `manage_threads`, `manage_channels`, `manage_roles`,
`manage_emoji`, `manage_nicknames`, `change_nickname`, `create_invite`,
`kick_members`, `ban_members`, `moderate_members`, `view_audit_log`,
`manage_server`, `administrator`, `embed_links`, `manage_webhooks`,
`connect`, `speak`, `stream` (Video: the camera and screen sharing),
`use_vad` (voice activity; without it, push to talk), `priority_speaker`,
`mute_members`, `deafen_members`, `move_members`, `request_to_speak`,
`use_soundboard`, `set_voice_channel_status`. A permission added later
takes the next bit, and @everyone is given it once where Discord's defaults
have it.

| Route | |
| --- | --- |
| `GET /api/v1/roles` | `{roles}`: `[{id, name, color, position, hoist, mentionable, permissions, everyone, admin}]`, highest first, @everyone last |
| `POST /api/v1/roles` | `{name, color, hoist, mentionable, permissions}` (Manage Roles) → 201, just above @everyone |
| `PATCH`, `DELETE /api/v1/roles/<id>` | Only roles below your highest, granting only permissions you have |
| `PUT /api/v1/roles/order` | `{role_ids}`: every role but @everyone, highest first |
| `PUT /api/v1/users/<id>/roles` | `{role_ids}`: the roles they hold |
| `PUT /api/v1/conversations/<id>/overwrites` | `{overwrites: [{role_id or user_id, allow, deny}]}` (Manage Roles there; Manage Roles on the server reaches a channel hidden from you) |
| `PUT /api/v1/categories/<id>/overwrites` | The same, for a category's channels |

A person carries `role_ids`; a conversation carries `permissions`, what the
person it is sent to may do in it, and its `overwrites`; the bootstrap
carries the `roles` and your server `permissions`.

## Custom emoji

| Route | |
| --- | --- |
| `GET /api/v1/emoji` | Custom emoji |
| `POST /api/v1/emoji` | multipart `name` and `image` |
| `DELETE /api/v1/emoji/<name>` | Who added it, or an admin |

## Stickers

| Route | |
| --- | --- |
| `GET /api/v1/stickers` | `{stickers: [{id, name, url, user_id}]}`, also in the bootstrap as `stickers` |
| `POST /api/v1/stickers` | multipart `name` (2 to 30 characters) and `image`, kept as WebP up to 320 pixels, animated ones animated → 201 `{sticker}` |
| `DELETE /api/v1/stickers/<id>` | Who added it, or Manage Emoji |
| `GET /stickers/<id>` | The picture |

A change reaches everyone as `stickers.changed`. A sticker message seals
which sticker it sends ([ENCRYPTION.md](ENCRYPTION.md#messages)).

## GIFs

Through KLIPY, once an admin saves a KLIPY API key (console Settings, or
`POST /admin/gifs` `{key}`, which tries the key first; an empty key turns it
off). The apps never reach KLIPY: searches and pictures go through the
server. What is searched for is not encrypted; a GIF sent is uploaded sealed
like any picture.

| Route | |
| --- | --- |
| `GET /api/v1/gifs` | `?q=` words (none: trending), `?page=` from 1 → `{gifs: [{id, title, preview, gif}], more}`, each picture `{url, width, height, size}`, its `url` a path on this server |
| `GET /api/v1/gifs/media?u=` | A picture of KLIPY's, fetched by the server; 404 for any other address |

A desktop app notifies from the socket's events while it runs. Phone apps
will use their platforms' push services (APNs, FCM), carrying no message
content; that is not in the API yet.

## Calls

Voice and stage channels, and direct and group messages, have calls, as on
Discord: one at a time per person. The media goes through LiveKit, which
runs inside the server's image, sealed by the apps with a call key the
server never holds (docs/ENCRYPTION.md#calls).

| Route | |
| --- | --- |
| `GET /api/v1/calls` | `{calls}`: the calls going on in your conversations, as the bootstrap has them, for catching up after a reconnect |
| `POST /api/v1/calls/<conv>/join` | `{self_mute, self_deaf}` → `{call, token, identity}`; Connect, and room under the channel's user limit (Move Members goes past it). Leaves any other call first. Connect with a LiveKit SDK to the server's own address with `wss://`, as `wss://<server>`, which relays `/rtc` to LiveKit, and the `token` |
| `POST /api/v1/calls/<conv>/leave` | Out of the call |
| `PATCH /api/v1/calls/<conv>/state` | `{self_mute, self_deaf, self_video, self_stream}`: as the others see you; at most 25 cameras are on in one call (403 past that) |
| `POST /api/v1/calls/<conv>/keys` | `{gen, keys: {user id: envelope}}`: a new call key for exactly the people in the call, `gen` one past the call's `key_gen`; 409 when someone else made it first or the people changed |
| `GET /api/v1/calls/<conv>/key` | `{call_id, gen, envelope}`: the current key, wrapped for you |
| `POST /api/v1/calls/<conv>/ring` | `{user_ids}` (direct and group messages, from someone in the call): ring them again, or everyone not in it |
| `POST /api/v1/calls/<conv>/decline` | Stop ringing you |
| `POST /api/v1/calls/<conv>/hand` | `{raised}` (stage channels, Request to Speak): in the audience, asking to speak (`request_to_speak_at`), or not |
| `PATCH /api/v1/calls/<conv>/speakers/<user_id>` | `{speaker}` (stage channels): up on the stage or down to the audience; anyone may step down, the rest is the stage's moderators' (Manage Channels, Mute Members and Move Members there) |
| `PATCH /api/v1/voice/<user_id>` | `{mute, deaf}`: server mute or deafen, on or off (Mute Members, Deafen Members), which stays until lifted; `{channel_id}`: move them to that voice channel, or null to disconnect them (Move Members). Each goes in the audit log |

A `call` is `{id, conversation_id, started_by, started_at, ringing, rung_at,
key_gen, voice_states}`. Each voice state is `{user_id, keys_version, joined_at, self_mute,
self_deaf, self_video, self_stream, mute, deaf, suppress,
request_to_speak_at}`; `mute` and `deaf` are the server's. In a stage
channel `suppress` marks the audience, who send nothing: joining a stage
puts you there unless you moderate it, and a stage's topic is its
`voice_status`. A call in a direct
or group message rings everyone else in it for a minute (`ringing`, from
`rung_at`) and puts a system message `{"type": "call"}` in its history,
which gains `seconds` and `joined` (who was in it) when the call ends.

What may be sent follows the permissions: Speak for the microphone, Video
for the camera and screen sharing. A voice or stage channel carries
`bitrate` (8 to the admin's highest, 384 by default, kbps), `user_limit` (0
to 99, 0 for anyone), `video_quality` (`auto` or `full`) and `voice_status`,
set with `PATCH /api/v1/conversations/<id>`: the first three by Manage
Channels, the status by anyone in the call with Set Voice Channel Status.

## Soundboard

Short sounds anyone in a call with Use Soundboard plays to everyone in it,
as on Discord. The server keeps them like custom emoji, as uploaded; the
apps keep them to five seconds and ship sounds of their own (`ding`,
`tada`, `boing`, `applause`).

| Route | |
| --- | --- |
| `GET /api/v1/soundboard` | `{sounds: [{id, name, emoji, volume, url, user_id}]}`; `volume` is 0 to 1 |
| `GET /api/v1/soundboard/<id>` | The sound as uploaded |
| `POST /api/v1/soundboard` | multipart: `sound` (MP3, OGG or WAV, at most 512 KB), `name`, `emoji`, `volume` → 201 |
| `DELETE /api/v1/soundboard/<id>` | Its uploader, or Manage Emoji and Stickers |
| `POST /api/v1/calls/<conv>/sound` | `{sound_id}` or `{default}`: plays it to everyone in the call (`call.sound`) |

A change sends `soundboard.changed`; fetch the list again.

## Moderation

Each route needs its permission, and a highest role above the other
person's; each is written to the audit log.

| Route | |
| --- | --- |
| `POST /api/v1/users/<id>/kick` | `{reason}`: deactivated and signed out; signing in again with a working invite (`invite` beside the sign-in) brings them back |
| `POST /api/v1/users/<id>/ban` | `{reason, delete_hours}`: as a kick, and no invite brings them back; 0, 1, 24 or 168 hours of their messages are deleted |
| `GET /api/v1/bans`, `DELETE /api/v1/bans/<id>` | `{bans: [{user_id, reason, by, at}]}`; unbanning lets an invite bring them back |
| `PUT /api/v1/users/<id>/timeout` | `{minutes, reason}`: 1, 5, 10, 60, 1440 or 10080, or null to end it. Until then (`timeout_until` on the user) they read but don't post, react or start threads in channels |
| `POST /api/v1/members/prune` | `{days, dry_run}`: kicks everyone with no role and no message in 7 or 30 days; `{count}` |
| `GET /api/v1/audit` | `?user_id=`, `?action=`, `?before=` an entry id: `{entries: [{id, user_id, action, target_type, target_id, details, created_at}], more}`, View Audit Log |

A conversation's `slowmode` (seconds: 0, 5, 10, 15, 30, 60, 120, 300, 600,
900, 1800, 3600, 7200 or 21600) is set with `PATCH /api/v1/conversations/<id>`
by Manage Channels; a second message sooner is refused with 429, but not for
Manage Messages.

## Community

| Route | |
| --- | --- |
| `GET`, `PUT /api/v1/community` | `{rules: [text], screening, verification_minutes, welcome: {description, channel_ids}, onboarding: [{id, title, options: [{id, label, role_ids}]}]}`; PUT takes any of them, Manage Server |
| `POST /api/v1/me/rules` | Accepts the rules (`rules_accepted` on Me) |
| `POST /api/v1/me/onboarding` | `{option_ids: ["question.option"]}`: the roles those answers give; `onboarded` on Me |

With screening on, a member posts in channels only after accepting the
rules; with a verification wait, only once their account is that many
minutes old. Manage Server is let through. `community.changed` tells apps.

## AutoMod

| Route | |
| --- | --- |
| `GET`, `POST /api/v1/automod` | `{rules: [rule]}`; POST `{name, kind, words, salt, limit, exempt_role_ids, enabled}`, Manage Server |
| `PATCH`, `DELETE /api/v1/automod/<id>` | Any of those fields |

`kind` is `keyword` (`words`, `*` at either end matching more letters),
`links` (none, or only to `words` as domains) or `mentions` (`limit`).
The admin's app hides a keyword rule's words before sending them, so
members' apps can match them but not show them: it picks `salt`, 16 random
bytes as 32 hex digits, and sends each word as `#` and the first 16 bytes,
in hex, of SHA-256 over `flaq-automod`, a zero byte, the salt, a zero byte,
and the word's form. The form is how the word matches, then its letters in
lower case: `=bad` the whole word, `^spam` a beginning (`spam*`), `$ware`
an end (`*ware`), `~oo` anywhere in a word (`*oo*`), and `&free money`
words in a row, split as the app splits a message into words and joined by
single spaces, at most 8. With the salt `0123456789abcdef`, `bad` is
`#d8563bbf00e3d27fbd40695e2cdb62c1`. To check a message, the app hashes
every form its words could match and looks for one among the rule's.
Hidden is not secret: an app can test guesses. Words without `#` are
matched as written, as rules made before hiding are.
Messages are sealed, so the apps enforce keyword and link rules on what
they send and fold away what breaks one; the server refuses a message
mentioning more than a mentions rule's limit (403). The bootstrap carries
the rules (`automod`), and `automod.changed` tells apps of a change.

## Scheduled events

| Route | |
| --- | --- |
| `GET`, `POST /api/v1/events` | Events not over, soonest first: `{id, title, description, starts_at, ends_at, channel_id, location, created_by, interested, me_interested}`; POST with those fields, Manage Server or Create Invite |
| `PATCH`, `DELETE /api/v1/events/<id>` | Its maker or Manage Server |
| `PUT`, `DELETE /api/v1/events/<id>/interested` | |

`event.changed` tells apps of any change, and `event.started` (`event_id`,
`title`) the interested when one starts.

## Invites from the apps

| Route | |
| --- | --- |
| `GET`, `POST /api/v1/invites` | Usable links: everyone's for Manage Server, else your own; POST `{days, max_uses, channel_id}`, Create Invite |
| `DELETE /api/v1/invites/<id>` | Revokes yours, or anyone's for Manage Server |
| `PUT /api/v1/invites/vanity` | `{code}`: the server's own short invite, which never runs out; empty removes it |

An invite carries `channel_id` (where it lands) and `vanity`.

## Bots

| Route | |
| --- | --- |
| `GET`, `POST /api/v1/bots` | `{bots: [user]}`; POST `{name, handle}` answers `{bot, token}`, the token shown only then; Manage Server |
| `POST /api/v1/bots/<id>/token` | `{token}`: a new one, ending the old |
| `DELETE /api/v1/bots/<id>` | Deactivated and signed out |
| `PUT /api/v1/bots/@me/commands` | `{commands: [{name, description, options: [{name, description, type, required}]}]}`, from the bot itself; `type` is string, integer, boolean, user or channel |
| `GET /api/v1/app-commands` | `{commands: [{id, bot_id, name, description, options}]}`; also `app_commands` in the bootstrap, and `commands.changed` |

A user has `is_bot`. A new message may carry `visible_to`, a member's id:
then only that person and its author see it, in history and over the
socket. A bot may send one to anyone (an ephemeral reply); anyone may send
one to a bot (a press on its button). See [BOTS.md](BOTS.md).

## Webhooks

| Route | |
| --- | --- |
| `GET`, `POST /api/v1/conversations/<id>/webhooks` | `{webhooks: [{id, conversation_id, name, url}]}`; POST `{name}`; Manage Webhooks in the channel |
| `DELETE /api/v1/webhooks/<id>` | |
| `POST /api/webhooks/<id>/<token>` | No sign-in: Discord's `{content, username, embeds}` or Slack's `{text}`; 204, or the message with `?wait=true`; at most 30 a minute |

A webhook's message has `kind` `webhook` and no cipher. The server seals it
as it arrives (docs/ENCRYPTION.md#webhooks): `webhook` is
`{webhook: {id, name}, sealed: {iv, ct}}`, and `webhook_key`
`{for, eph, iv, ct, rv}` (with `kem` where the reader has an ML-KEM key)
is the reader's wrapped key to it, given to that
reader alone over HTTP and null in socket events. Sealed is what came:
`{webhook: {id, name}, content, embeds: [{title, description, url, color, fields: [{name, value, inline}], footer}]}`.
Once a member's app seals it again, `webhook` is `{webhook: {id, name}}`,
the message has a cipher, and `sealed_by` says whose. A message from before
sealing on arrival has the plain fields in `webhook` instead of `sealed`;
a server seals those when it upgrades to 1.1, so apps meet them only on
older servers. A deleted webhook message's `webhook` is `{webhook: {id, name}}`.

| Route | |
| --- | --- |
| `POST /api/v1/messages/<id>/seal` | `{cipher, tokens}`: a webhook's message, sealed again by a member's app → `{ok, sealed}`. The first app wins (`sealed: false` for the rest); the server then drops its sealing and the wrapped keys, keeps only `webhook: {webhook: {id, name}}`, and sets `sealed_by` |

## Events

Open a WebSocket to `/api/v1/ws`, with the bearer token as `?token=` (some
platforms can't set headers on a socket) or the `Authorization` header, and
`?client=` naming the app. The server says hello, then sends events as they
happen, and a `{"type": "ping"}` when the line has been quiet; answer it with
a ping of your own or ignore it.

```
→ {"type": "hello", "user_id": 7, "presence": {"active": [1, 7], "status": {"1": "online", "7": "dnd"}}}
← {"type": "typing", "conversation_id": 3, "thread_id": null}     at most every few seconds while typing
← {"type": "idle", "idle": true}                                   after ten idle minutes; false on return
← {"type": "ping"}                                                 → {"type": "pong"}
```

| Event | Carries |
| --- | --- |
| `message.new` | `message`, and `local_id` when the sender gave one |
| `message.updated` | `message`: edited, deleted (`deleted: true`), pinned, or a thread root's reply count |
| `reaction.added`, `reaction.removed` | `conversation_id`, `message_id`, `thread_id`, `emoji`, `user_id` |
| `conversation.added` | `conversation`: you were added, or made it |
| `conversation.updated` | `conversation`: renamed, topic, archived, members, your settings |
| `conversation.removed` | `conversation_id`: you left or were removed |
| `conversation.read` | `conversation_id`, `last_read_id`: from another of your devices |
| `thread.read`, `thread.follow` | `thread_id` and `last_read_id` or `following` |
| `saved` | `message_id`, `saved` |
| `typing` | `conversation_id`, `thread_id`, `user_id` |
| `presence` | `user_id`, `status` (`online`, `idle`, `dnd` or `offline`, which is also how someone invisible shows), and `presence` (`active` or `away`) for older apps |
| `relationship.changed` | `user_id`, `relationship`: how they now stand toward you, or null |
| `note.changed` | `user_id`, `note`: your sealed note about them, from another of your devices, or null |
| `community.changed`, `automod.changed` | Fetch them again |
| `event.changed`, `event.started` | `event_id` (and `title` when it starts) |
| `user.updated` | `user` |
| `emoji.changed` | Custom emoji were added or removed: fetch them again |
| `stickers.changed` | Stickers were added or removed: fetch them again |
| `server.updated` | `server`: the server's new name or icon |
| `roles.changed` | Roles were made, changed, reordered or removed: fetch `GET /api/v1/roles` |
| `layout.changed` | Categories or the order of channels changed: fetch `GET /api/v1/layout` |
| `keys.added` | `conversation_id`, `epoch`, `envelope`: a key for you, from a rotation or another member sharing |
| `keys.needed` | Someone lacks keys your app may hold: ask `GET /api/v1/keys/requests` |
| `conversation.epoch` | `conversation_id`, `epoch`: messages are now sealed under this epoch |
| `conversation.rotate` | `conversation_id`: someone can no longer be trusted with what follows; the next sender makes a new epoch |
| `call.updated` | `conversation_id`, `call`: someone joined or left, muted, rang; null when it ended |
| `call.key` | `conversation_id`, `call_id`, `gen`, `envelope`: a new call key, wrapped for you |
| `call.move` | `conversation_id`: you were moved to this voice channel; join it |
| `call.sound` | `conversation_id`, `user_id`, and `sound_id` or `default`: someone in your call played a sound |
| `soundboard.changed` | Sounds were added or removed: fetch them again |
| `session.ended` | Your account was deactivated: sign out |

A socket refused for want of a sign-in closes with code 4401. A client that
falls too far behind is disconnected; reconnect with a backoff and catch up
over HTTP.
