# API

The HTTP and WebSocket API under `/api/v1`, which the web client uses and the
desktop and phone apps are built on. Everything is JSON. Times are ISO 8601 in
UTC with a `Z`; ids are integers.

## Signing in

A native app exchanges an email and password for a bearer token once, keeps
it in the platform's secure storage, and sends it with every request:

```
POST /api/v1/auth/token   {"email": "...", "password": "...", "device": "Jason's MacBook"}
→ 201 {"token": "tack_...", "user": {me}}

Authorization: Bearer tack_...
```

| Route | |
| --- | --- |
| `POST /api/v1/auth/token` | Sign in; the token is shown only in this answer |
| `DELETE /api/v1/auth/token` | Sign this app out: the token it sent stops working |
| `GET /api/v1/auth/tokens` | The person's signed-in apps: `id`, `name`, `created_at`, `last_used_at` |
| `DELETE /api/v1/auth/tokens/<id>` | Sign one of them out |

Bearer requests need no CSRF token. The web client instead uses the session
cookie and sends the session's token as `X-CSRF` on every request. Repeated
wrong passwords are throttled (429). A deactivated account's tokens stop
working.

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
| `commands` | The slash commands, for autocomplete |
| `limits` | `{"upload_mb": 1024}` |
| `push_key` | The VAPID public key for Web Push, or null |

Then open the socket ([Events](#events)). After a reconnect, fetch
`GET /api/v1/conversations` again and reload whatever is on screen.

## Shapes

**User**: `id`, `handle` (what @mentions use), `name`, `display_name`, `title`,
`is_admin`, `is_active`, `avatar_url` (or null for initials), `status`
`{emoji, text, expires_at}`, `away`, `dnd_until` (notifications paused until),
`timezone`. **Me** adds `email`, `theme`, `notify` (`all`, `mentions`,
`none`), `notify_sound`, `enter_sends`, `compact`.

**Conversation**: `id`, `kind` (`channel`, `private`, `dm`, `group`), `name`
(channels), `topic`, `purpose`, `is_default` (everyone is in it), `archived`,
`created_by`, `created_at`, `last_message_id`, `last_message_at`,
`member_count`, `member_ids` (direct and group messages only), `unread`,
`mentions`, and `membership` (null when not a member): `role` (`owner`,
`member`), `last_read_id`, `notify` (`default`, `all`, `mentions`, `none`),
`muted`, `starred`, `hidden`.

**Message**: `id`, `conversation_id`, `user_id`, `thread_id` (null for a
top-level message), `broadcast` (a reply also shown in the channel), `kind`
(`text`, `me`, `system`), `text`, `created_at`, `edited_at`, `deleted`,
`reply_count`, `last_reply_at`, `reply_user_ids`, `pinned`, `pinned_by`,
`reactions` `[{emoji, count, user_ids}]`, `files` `[file]`.

**File**: `id`, `name`, `mime`, `size`, `kind` (`image`, `video`, `audio`,
`file`), `width`, `height`, `user_id`, `conversation_id`, `message_id`, `url`,
`thumb_url` (a WebP preview, images only), `created_at`.

### Message text

Text is Slack's markup: `*bold*`, `_italic_`, `~strike~`, `` `code` ``,
triple-backtick blocks, `>` quotes, and bare `https://` links. Mentions are
tokens: `<@7>` a person, `<#3>` a channel, `<!here>` and `<!channel>`. Draw
them with the current names. A client may send plain `@handle`, `#name`,
`@here` and `@channel`; the server turns them into tokens. `:shortcode:` emoji
are drawn by the client. Up to 40,000 characters.

## Conversations

| Route | |
| --- | --- |
| `GET /api/v1/conversations` | Yours, with unread counts |
| `GET /api/v1/channels?q=&archived=1` | Public channels, and private ones you're in |
| `POST /api/v1/channels` | `{name, purpose, private, member_ids}` → 201 |
| `POST /api/v1/dms` | `{user_ids}`: the direct or group message with exactly those people (up to 9 with you), made if new |
| `GET /api/v1/conversations/<id>` | One |
| `PATCH /api/v1/conversations/<id>` | `{topic, purpose}` (members); `{name, archived}` (the owner or an admin) |
| `POST /api/v1/conversations/<id>/join` | Public channels |
| `POST /api/v1/conversations/<id>/leave` | Channels; #general can't be left |
| `GET /api/v1/conversations/<id>/members` | Users, each with `role` |
| `POST /api/v1/conversations/<id>/members` | `{user_ids}` → `{added}` |
| `DELETE /api/v1/conversations/<id>/members/<user_id>` | The owner or an admin |
| `PATCH /api/v1/conversations/<id>/membership` | `{notify, muted, starred, hidden}` |
| `POST /api/v1/conversations/<id>/read` | `{message_id}`: the read position; an earlier id marks unread |
| `GET /api/v1/conversations/<id>/pins` | Pinned messages |
| `GET /api/v1/conversations/<id>/files` | Files sent there |

## Messages

| Route | |
| --- | --- |
| `GET /api/v1/conversations/<id>/messages` | `?limit=50` and one of `before=<id>`, `after=<id>`, `around=<id>`; oldest first, with `more_before` and `more_after`. Thread replies appear only when also sent to the channel |
| `POST /api/v1/conversations/<id>/messages` | `{text, thread_id, broadcast, file_ids, local_id}` → 201 `{message}`. A slash command answers `{message}` or `{ok, command, notice}` |
| `GET /api/v1/messages/<id>` | One |
| `PATCH /api/v1/messages/<id>` | `{text}`, your own |
| `DELETE /api/v1/messages/<id>` | Your own, or any as an admin |
| `GET /api/v1/messages/<id>/replies` | `{root, replies, following, last_read_id}` |
| `POST /api/v1/messages/<id>/thread/read` | `{message_id}` |
| `POST /api/v1/messages/<id>/follow` | `{following}` |
| `POST`, `DELETE /api/v1/messages/<id>/reactions` | `{emoji}`: the character, or `:name:` for a custom one |
| `POST`, `DELETE /api/v1/messages/<id>/pin` | |
| `POST`, `DELETE /api/v1/messages/<id>/save` | |
| `GET /api/v1/commands` | The slash commands |

`local_id` is any string up to 64 characters. It comes back on the
`message.new` event, so a client can replace the copy it drew while sending.

## Files

Upload first, then send the message with the file ids:

```
POST /api/v1/files   multipart/form-data, one "file"   → 201 {"file": {...}}
POST /api/v1/conversations/7/messages   {"text": "", "file_ids": [12]}
```

`GET /files/<id>/<name>` downloads a file (it honors `Range`; `?download=1`
asks for an attachment) and `GET /thumbs/<id>` an image's preview.
`DELETE /api/v1/files/<id>` removes your own upload before it is sent (a sent
file answers 409; delete its message instead). Uploads never sent are removed
after a day.

## People

| Route | |
| --- | --- |
| `GET /api/v1/me`, `PATCH /api/v1/me` | `{name, handle, title, timezone, theme, notify, notify_sound, enter_sends, compact}` |
| `POST`, `DELETE /api/v1/me/avatar` | multipart `file`; stored as a 256px WebP |
| `PUT /api/v1/me/status` | `{emoji, text, minutes}`; minutes null keeps it until cleared |
| `PUT /api/v1/me/away` | `{away}` |
| `PUT /api/v1/me/dnd` | `{minutes}` pauses notifications; null resumes |
| `GET /api/v1/users`, `GET /api/v1/users/<id>` | `?deactivated=1` includes deactivated accounts |
| `GET /api/v1/users/<id>/avatar` | The image |
| `GET /api/v1/presence` | `{"active": [ids]}` |

## Lists and search

| Route | |
| --- | --- |
| `GET /api/v1/threads` | Followed threads: `{root, replies (latest 3), unread, last_read_id}` |
| `GET /api/v1/activity` | Mentions of you and reactions to your messages |
| `GET /api/v1/saved` | Saved messages |
| `GET /api/v1/search?q=&page=&tz=` | `{messages, more, page, terms, conversations, channels, users}` |

Search matches whole words and word beginnings, all words required, newest
first, 30 a page, from the conversations the person is in and every public
channel. `-word` leaves out messages with that word. Modifiers:
`from:@handle` (or `from:me`), `in:#channel`, `in:@handle` (the direct
message), `in:@a,@b` (the group message), `has:file`, `has:image`,
`has:link`, `has:pin`, and `before:`, `after:`, `on:` with a
`2026-11-01` date, `today` or `yesterday`, read as days in `tz` (an IANA
zone name; the person's own time zone if not given). `terms` are the words
matched, lower case without accents, for highlighting. `conversations` are
the ones the messages are in; `channels` and `users` match the words, on the
first page of a search without modifiers.

## Custom emoji and push

| Route | |
| --- | --- |
| `GET /api/v1/emoji` | Custom emoji |
| `POST /api/v1/emoji` | multipart `name` and `image` |
| `DELETE /api/v1/emoji/<name>` | Who added it, or an admin |
| `POST`, `DELETE /api/v1/push/subscription` | A browser's Web Push subscription: `{endpoint, keys: {p256dh, auth}}` |

Native apps will use their platforms' push services (APNs, FCM), which are not
in the API yet.

## Events

Open a WebSocket to `/api/v1/ws`, with the bearer token as `?token=` (some
platforms can't set headers on a socket) or the `Authorization` header, and
`?client=` naming the app. The server says hello, then sends events as they
happen, and a `{"type": "ping"}` when the line has been quiet; answer it with
a ping of your own or ignore it.

```
→ {"type": "hello", "user_id": 7, "presence": {"active": [1, 7]}}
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
| `presence` | `user_id`, `presence` (`active` or `away`) |
| `user.updated` | `user` |
| `emoji.changed` | Custom emoji were added or removed: fetch them again |

A socket refused for want of a sign-in closes with code 4401. A client that
falls too far behind is disconnected; reconnect with a backoff and catch up
over HTTP.
