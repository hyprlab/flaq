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
  of earlier versions is taken over). A session saved before identities had
  an ML-KEM key (docs/POST-QUANTUM.md) shows a card asking for the password
  once (`kem_prompt.rs`): it opens the backup and takes the key from it, or
  adds one, and every session with the same identity keeps it. Not now puts
  it off until the app next opens; a server too old to keep the key never
  asks.
- The server rail at the window's left edge (`servers.rs`, like Discord's):
  each server's icon, or its initials on a color of its own, as its admin
  set them (`GET /api/v1/server`); the one on screen marked; unread dots and
  mention counts on the others, which stay connected; and a plus to sign in
  to one more. Signing out of a server takes it off the rail; the rail
  stays, with Home, the plus and app settings, even with no server at all.
- The sidebar: the server's name and icon, channels, direct messages,
  unread and mention counts, and presence. Channels sit as Discord lays
  them out (`categories.rs`): those outside any category, then each
  category, which folds away but for the channel on screen and any unread.
  Admins drag channels and categories into order, add a channel to a
  category from its plus, and rename or remove a category from its menu
  (`category_menu.rs`); the server keeps the order (flaq-core's `layout`).
  A new channel is text, announcement, forum or media (`new_channel.rs`),
  each with its icon; in an announcement channel only its owner and admins
  post.
- The menu from your name in the sidebar's foot (`me_menu.rs`): setting or
  clearing a status (`status_dialog.rs`), showing as online, idle, do not
  disturb (which also stops notifications) or invisible, pausing
  notifications, and Account settings and Server settings for that server.
  Everyone's picture carries Discord's marks for these
  (`presence.rs`): a dot, a moon, a bar, or a ring for offline.
- The member list (`member_list.rs`), beside a channel or group and shown or
  hidden from the people button in its bar: those online under their highest
  hoisted role, then Online, then Offline, drawn only as far as is on
  screen. A click on someone there, or on a name or picture in a message,
  opens their profile card (`profile.rs`): banner or accent color, how they
  show, pronouns, status, About Me, when they joined, roles (given and taken
  there by whoever may manage roles), a private note, friend and block
  buttons, and a box that messages them.
- View Server As Role (`perms.rs`), from a role's settings: the app works
  out what that role may see and do, as the server would, and shows the
  server so until Back. Change Nickname is in the member menu, for yourself
  with Change Nickname and for others with Manage Nicknames. Profiles show
  mutual friends, and the other servers you share with the person. A
  friend request, accepting one, or a block made on one server is made on
  each of your servers where the same account is, and Home lists a friend
  once. Server settings > Community has an onboarding editor
  (`settings_onboarding.rs`).
- Friends (`friends_ui.rs`), the sidebar's Friends view: Online, All,
  Pending (with its count in the sidebar), Blocked, Everyone on the server,
  and Add Friend by username. A blocked person's messages fold to "Blocked
  message" until shown, and direct messages between you close.
- Muting and notifications from the sidebar's menus (`notify_menus.rs`): a
  conversation, or every channel in a category, muted for 15 minutes to a
  day or until unmuted; a conversation's notification level; Mark As Read on
  a category, and on a whole server from its menu on the rail
  (`rail_menu.rs`). A server's settings add whether @everyone and role
  mentions call on you, and Privacy & Safety: direct messages from anyone
  there or only friends, and friend requests (`settings_privacy.rs`).
- The Inbox (`inbox.rs`), from the tray in a conversation's bar: For You
  (friend requests, mentions, reactions to your messages) and Unreads, each
  to open or mark read.
- The rail arranged by dragging (`rail_folders.rs`): a server dropped
  between two others moves there, and onto another makes a folder of both;
  a folder opens and closes with a click and is named and colored from its
  right-click menu. The order and folders are kept on this computer.
- Zoom and the chat's text size (`zoom.rs`): every size the app draws goes
  through `zoom::px`, so App settings > Appearance scales the whole window
  from 80% to 150%, and messages' text on its own. Keybinds
  (`keybinds.rs`) are changed in App settings by pressing the new key.
- App settings (`app_prefs.rs`, `prefs.rs`) also has Accessibility (reduced
  motion, which keeps GIFs still, and role colors in names), Notifications
  (desktop notifications, and Flaq's own sounds, `sounds.rs`, made in code
  and played by the system's player), Keybinds, Language, Window (open at
  sign-in, and minimize instead of closing), Streamer Mode (email and server
  addresses hidden), Advanced (developer mode's Copy ID), and compact
  messages under Appearance.
- The tray icon (`tray.rs`): Flaq's mark, with a red dot while a mention
  waits, a click bringing the window back, and Open and Quit in its menu;
  a StatusNotifierItem on Linux (ksni: KDE, Ubuntu's GNOME, and GNOME with
  the AppIndicator extension show it) and a notification-area icon on
  Windows.
- Moderation (`moderation_ui.rs`): a right click on someone in the member
  list or on their name opens what may be done to them: Timeout (60 seconds
  to a week), Kick and Ban, each with a reason, a ban with how much of what
  they said to delete. Server settings add Members (search, filter by role,
  prune), Bans, the Audit Log (`settings_moderation.rs`), and for Manage
  Server, Community (rules, screening, the verification wait, the welcome),
  AutoMod and Invites (`settings_community.rs`).
- Community (`community_ui.rs`): where the composer would be, why you can't
  post yet (a timeout, rules to accept, the verification wait), and
  slowmode counting down after you send; the rules to read and accept;
  onboarding once, with the welcome, its channels and questions that give
  roles. AutoMod's keyword and link rules are checked here: a message that
  breaks one isn't sent (its text is copied to change), and one read folds to
  "Blocked by AutoMod".
- Events (`events_ui.rs`): the sidebar's Events row opens the server's
  events, each with Interested, and Create Event; the interested get a
  notification when one starts.
- Bots and webhooks (`bots_ui.rs`, `settings_integrations.rs`): a BOT badge
  by a bot's name; its slash commands offered after `/` in the composer and
  sent as sealed invocations; its embeds with fields, its buttons (a press
  goes to the bot alone), and "Only you can see this" under an ephemeral
  reply. A webhook's message shows its name with an APP badge and says it
  isn't end-to-end encrypted. Server settings > Integrations makes bots
  (their token shown once) and each channel's webhooks.
- Sound files and voice messages play in place (`audio.rs`, `audio_ui.rs`):
  a play button, a waveform that fills in as it plays (a click on it jumps
  there) and the time; one plays at a time. The app decodes them itself
  (symphonia: MP3, AAC, FLAC, Vorbis, WAV; opus-pure: Opus) and hands the
  samples to the system, PipeWire's or PulseAudio's player on Linux and
  PlaySound on Windows, so no audio library is bundled. The sender's app
  seals each sound's length and waveform in its entry (`media_facts.rs`).
- Voice messages (`recorder.rs`, `voice_ui.rs`): the composer's microphone
  records at 48 kHz, through PipeWire's or PulseAudio's recorder on Linux
  and the waveIn API on Windows; Send encodes it to Opus in Ogg (opus-pure)
  and sends it on its own, sealed like any file, with its waveform.
- Videos play in place too (`video.rs`, `video_ui.rs`), decoded on a thread
  of their own, their sound through `audio.rs` on the same clock, with a bar
  to pause, jump and open it in the computer's player. The sender's app
  makes the poster, the first picture.
  - An MP4 or QuickTime file with H.264, as most phones and tools make them
    (`video_mp4.rs`), read by the `mp4` crate and decoded by Cisco's
    OpenH264 (`h264.rs`). Cisco pays the H.264 royalties only for copies it
    builds, so the app doesn't bundle one: the first time an H.264 video
    plays it downloads Cisco's build for the system and loads it only if its
    SHA-256 is a known one.
  - A WebM or Matroska file (`video_webm.rs`), read by `matroska-demuxer`:
    VP8 and VP9 by libvpx's own decoders (the `flaq-vpx` crate), AV1 by
    rav1d, the Rust port of dav1d (`av1.rs`); Opus or Vorbis sound. All
    three are royalty-free (Google's patent grant for VP8 and VP9, the
    Alliance for Open Media's for AV1) and BSD-licensed, so they are built
    into the app and a WebM plays the same everywhere.
  - HEVC, as iPhones record it, is converted to H.264 by the sender's app
    before uploading (`convert.rs`), so no reader needs an HEVC decoder.
    Nothing for HEVC is shipped: the computer's own decoder reads the
    pictures, GStreamer on Linux (`convert_gst.rs`) and Media Foundation on
    Windows (`convert_mf.rs`, with Windows' HEVC extension), and OpenH264
    encodes them, upright and at most 1280 pixels on the longest side; the
    AAC sound is copied over as it is. The tray shows "Converting to
    H.264" with how far along it is. A video the computer can't read is
    sent as it is and opens in the reader's player.
- Home (`home_page.rs`), from Flaq's mark at the top of the rail: your
  direct messages from every server you're signed in to, newest first,
  friends online on any of them, and friend requests waiting; each a click
  from its server.
- Conversations: messages opened end to end, with mentions, links, day
  dividers and thread summaries; messages whose key hasn't arrived yet open
  by themselves when it does. New messages follow Discord's formatting
  (flaq-core's `markdown`: headings, subtext, lists, quotes, spoilers that
  show on a click, masked links, `<t:...>` times, code blocks colored by
  `highlight.rs`); a message written before keeps Flaq's first rules
  (`markup`), by the `fmt` it was sealed with, through any edit.
- Inline replies (`replies.rs`): Reply quotes the message above the
  composer, with Discord's mention toggle; a reply shows what it answers
  above it, jumping there on a click.
- Link previews (`embeds_ui.rs`, flaq-core's `embeds`): made as you send,
  when Show link previews is on and the channel allows Embed Links, by
  fetching each page here (never one at a private address) and sealing its
  title, description, color and picture into the message; drawn from the
  message alone, with Remove preview for the author. Unlike Discord, the
  message waits for its previews before it goes, and removing one marks
  the message edited.
- Stickers (`sticker_picker.rs`, `settings_pictures.rs`, flaq-core's
  `stickers`): Server settings > Stickers adds and removes them as Emoji
  does emoji; the composer's sticker button sends one, drawn at 160 pixels.
- GIFs (`gif_picker.rs`, flaq-core's `gifs`): the composer's GIF button,
  when the server has a KLIPY key, opens trending GIFs and results as you
  type, all through the server; a click uploads the GIF sealed and sends it.
- Motion (`motion.rs`, `workspace_motion.rs`): the shared timings (150 ms
  for menus and toolbars, 240 ms for panels, sheets and pages), the
  ease-out curve and helpers to arrive, fade in, slide a panel open and
  ease to a value with a spring. Popovers and the member list keep what is
  leaving for a moment so it can fade or slide out. Reduce motion sets
  GPUI's `reduce_motion`, which holds every animation at its end.
- Animated pictures (`animated.rs`): a GIF or WebP up to 10 MB is
  downloaded whole the first time it is drawn and plays over its still
  preview; the viewer plays it too, and animated custom emoji move.
- Search (`search_view.rs`): words and Discord's filters, offered as chips
  under the box, newest or oldest first, with the count; the words go to
  the server only as hashes.
- Spoilers and descriptions (`composer_files.rs`, `message_files.rs`): each
  upload in the composer can be marked as a spoiler and described (alt
  text); a spoiler picture is drawn from a blurred copy of its preview
  until clicked, and a described one has an ALT badge with the description.
- Forwarding (`forward_ui.rs`, flaq-core's `forward`): Forward in a
  message's menu chooses up to five conversations and an optional message;
  the message is sealed again in each, its files uploaded again under new
  keys, mentioning no one, and drawn under "Forwarded" with where it came
  from.
- Polls (`polls_ui.rs`): the composer's poll button opens Create a poll
  (a question, up to ten answers, a duration, multiple answers); the
  message draws it with each answer's share once you have voted or it has
  ended, a click votes or changes the vote, and its author can end it.
- Threads (`thread.rs`, `threads_ui.rs`): a pane beside the conversation
  with the first message and every reply, opened from the card under the
  message that starts one or from its menu (Create Thread asks for a name);
  replying, with "Also send to the conversation"; following; naming it and
  archiving it from the pane's bar. A thread's name is sealed like a message
  (flaq-core's `threads`). The Threads button in a channel's bar lists its
  threads, active or archived.
- The toolbar over a message under the pointer (`msgbar.rs`): react, edit
  your own, reply in a thread, and More, which opens the message's menu,
  as a right click on it does (`popover.rs`): reactions, edit, reply in a
  thread, pin, save, copy its text, mark it unread, copy its link, and
  delete (`message_dialogs.rs`; an admin may delete anyone's). Editing gives
  back the text as typed, with `@name` and `#channel` for the mentions
  (flaq-core's `outgoing::editable`); Up in an empty composer edits your
  last message.
- History (`history.rs`): older messages load as you scroll up to them; a
  "New" line marks the first message since you last read; scrolled up,
  "Jump to present" brings back the newest. A message's link,
  `https://server/c/<conversation>/<message>`, jumps to it when clicked in
  any message (`links.rs`), loading the messages around it; opened in a
  browser, the server's page for it offers to open the app (`site.py`).
- Pinned messages from the pin in the conversation's bar, each with Jump
  and Unpin. The bar shows a channel's topic.
- A conversation's menu in the sidebar, from a right click
  (`conversation_menu.rs`): mark it read, mute it, Edit Channel
  (`channel_settings.rs`: the name and archiving for its owner or an admin,
  the topic and description for any member), leave a channel, or close a
  direct message. The top of a conversation's history says what it is.
- Drafts: what you typed and didn't send stays with its conversation.
- People's pictures (`pictures.rs`), fetched once each with the server's
  sign-in and drawn wherever their initials were; yours is changed or
  removed in Account settings > Profile.
- "Ada is typing..." under the composer (`typing.rs`), from the socket's
  `typing` events, which this app sends too while you type.
- Reactions (`reactions.rs`): chips under a message, yours outlined, a click
  adding or taking back yours; the emoji picker (`emoji_picker.rs`) with a
  search, the usual few, the server's custom emoji, and every emoji from the
  server's `static/emoji/emoji.json`. A `:shortcode:` in text shows its
  emoji, or a custom one's picture (`rich.rs`), large in a line of nothing
  else.
- Files (`composer_files.rs`, `message_files.rs`): attached from the
  composer's paperclip with the system's file chooser, dropped on the
  conversation, or a picture pasted (GPUI reads pictures from the clipboard
  under Wayland and on Windows, not under X11); each sealed and uploaded at
  once with a preview for a picture (flaq-core's `uploads`), and sent with
  the message. Under a message, a picture's preview opens the viewer
  (`viewer.rs`: fitted or full size, Left and Right through the
  conversation's pictures, open in another app, save), and a card saves any
  other file to Downloads.
- The keyboard (`switcher.rs`): Ctrl+K, the quick switcher; Alt+Up and
  Alt+Down, the conversation above or below, with Shift the next unread;
  Ctrl+/, the sheet of shortcuts.
- The composer's emoji button opens the picker and puts the emoji at the
  cursor; its formatting buttons wrap the selection in Discord's marks. As
  you type it suggests (`composer_suggest.rs`, `autocomplete.rs`) people,
  roles, @everyone and @here after `@`, channels after `#` and emoji after
  `:`; a role named in a message mentions everyone holding it.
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
  Friends, and the lists of Threads, Activity and Saved (`lists_view.rs`,
  fetched by flaq-core's `lists`).
- New conversations: a direct or group message (`new_dm.rs`) and a channel,
  public or private (`new_channel.rs`), in the dialog frame of `dialog.rs`.
- Settings in two places, in one frame (`settings_frame.rs`). The gear at
  the foot of the rail opens the app's (`app_settings.rs`): the theme, light,
  dark or the system's, kept on this computer for every server rather than
  on any account; the servers signed in to, each with Sign out, and adding
  one; and About (`about.rs`): the version, the license and Hyprlab as
  links, the updates, and buttons to this version's release notes, the
  source code and the issue tracker. Account settings and Server settings, separate sheets
  from the menu at your name or a server's on the rail, are that
  server's (`settings.rs`, `settings_profile.rs`): your profile there (picture, banner, accent color, name, username, pronouns, About Me, title), your password
  (Account: the keys stay the same, their backup sealed again under the new
  one, and your other apps are signed out), and the apps signed in to your
  account (signing one out); Notifications; and the server's Emoji
  (`settings_pictures.rs`), added from an image and removed by whoever added
  one or an admin; and for an admin, the server's Overview
  (`settings_server.rs`): its name and icon, which every app hears of
  (`server.updated`); and for whoever may manage roles, Roles
  (`settings_roles.rs`): each role's name, color, permissions and holders.
  What the app offers follows the permissions the server sends with each
  conversation (`perms.rs`); names take their highest role's color. A
  channel's settings > Permissions (`channel_perms.rs`) makes it private or
  not and sets, for each role or person, every permission to allow, deny or
  their roles'. A category's menu has Category Permissions, the same editor
  for what its channels take first.
- For an admin, Server settings ends with a Server admin group that does
  what the admin console does (`settings_admin.rs`, `settings_admin_people.rs`,
  docs/API.md#administration): Overview with the server's numbers and how it
  runs, Accounts (making accounts, new passwords derived in the app, admin
  and active), Sign-up and limits (sign-up, the largest upload, background
  work, GIFs), Email, and Security (which homes' accounts may join). Turning
  Turnstile on needs Cloudflare's widget, so Security opens the console there,
  already signed in (`POST /api/v1/admin/session` with `page`).
- The Admin role is the server's admins: Roles lists it, holding it makes an
  admin, and it can't be deleted. The Owner role is the server's owner, whom
  no other admin can unmake, deactivate or give a new password; the owner
  hands it to another admin with Make owner in Accounts. Account settings >
  Account shows your roles.
- Deleting anything in settings (an emoji, a sticker, a role, a rule, an
  invite, a webhook, a bot, the server's icon, your picture or banner), and
  deactivating an account, asks first on a card over the sheet
  (`settings_modal.rs`). Invites can be copied, and made with an expiry and a
  limit on uses.
- Trusting keys (docs/ENCRYPTION.md#trusting-keys): flaq-core's `trust`
  pins every identity version of each person the first time the app sees
  it, in a file per server and account beside `accounts.json`, forgotten at
  sign-out. A direct message asks for the other person's keys when it
  opens; a version seen before with other keys puts a warning over the
  conversation and in its bar until the two compare codes, and a newer one
  (a password reset) a quiet notice that can be dismissed. The security code
  dialog (`security_dialog.rs`) shows the twelve groups and marks the pair
  verified, which lapses by itself when either identity changes.
- The members dialog (`members.rs`), from Manage members atop a channel's
  member list: everyone with their part, each one's security code, someone whose
  keys changed marked, adding people to a channel, and removing someone for
  the channel's owner or an admin.

- Calls, as Discord has them (`call.rs` and the files beside it): clicking
  a voice channel joins it and shows the call in the pane, everyone a tile
  outlined green while heard, with the channel's chat beside it on request;
  a direct or group message has a call button, rings the others with a
  card and a ringtone for a minute, and keeps a line in its history saying
  how long the call lasted or that you missed it. The Voice Connected panel
  sits above your name, which gains Mute, Deafen and App settings; the
  people in each voice channel are listed under it with their mute and
  deafen. Right-clicking someone in voice sets their volume for you (0 to
  200%), mutes them for you alone, and for those allowed, server mutes,
  deafens, disconnects or moves them. App settings > Voice & Video chooses
  the microphone and speakers and their volumes, tests the microphone (you
  hear yourself), and switches between voice activity, with its
  sensitivity worked out or set, and push to talk, whose key is in
  Keybinds with Toggle Mute and Toggle Deafen. Push to talk works while
  Flaq is in the background too (`ptt_global.rs`): on Windows and X11 the
  key's state is read every 15 ms during a call; on Wayland, where no app
  may read the keyboard, the GlobalShortcuts portal (GNOME 48 and later,
  KDE Plasma) says when it goes down and up, after the desktop asks once to
  allow it, and its own settings change the key from then on.
- Cameras in calls (`call_camera.rs`, `call_video.rs`): Video in the call's
  bar and the Voice Connected panel turns yours on, sent at up to 720p
  with smaller layers for small tiles and sealed like the voice; everyone's
  shows in their tile, and a click puts a tile in focus, the rest in a row
  under it. A channel set to 720p video quality always asks for the full
  size. App settings > Voice & Video chooses the camera and tests it. nokhwa
  reaches cameras (V4L2 on Linux, Media Foundation on Windows), and with
  `FLAQ_TEST_CAMERA` set a moving test pattern is a camera too, which
  `dev/calls.sh` uses.
- Go Live (`go_live.rs`, `call_screen.rs`, `call_stream.rs`): Screen in the
  call's bar and the Voice Connected panel opens the picker, with
  Applications and Screens and a picture of each, then the resolution
  (720p to Source) and frame rate (15 to 60), up to the highest the admin
  allows. WebRTC's own capturer does the capturing: Windows Graphics
  Capture or DXGI on Windows, X11 on Linux, and on Wayland the desktop
  portal's picker, which then chooses what is shared, so the picker asks
  only how. A stream shows as a tile of its own with LIVE; as on Discord,
  it arrives only once you choose Watch Stream, and a double click fills
  the screen with it. Someone going live in a conversation you follow
  shows a notification. On X11 an Xlib error inside the capturer is let
  pass rather than ending the app.
- A stream's sound (`stream_audio.rs`), with Share sound in the picker:
  everything the computer plays but Flaq, as Discord shares it. On Linux
  each application's output is recorded apart with `parec
  --monitor-stream` (PulseAudio and PipeWire's pulse server both offer it,
  found with `pactl`) and mixed; any Flaq, and the sounds Flaq plays
  itself, are left out. On Windows it is WASAPI's process loopback
  (`stream_audio_windows.rs`): everything but Flaq's process tree for a
  screen, the window's own application for a window. It is a track of
  its own, heard only while watching, at a volume of its own.
- Stage channels (`stage_view.rs`): the topic (the channel's status), the
  speakers as tiles and the audience below, a hand beside anyone asking to
  speak. The audience raises a hand or leaves quietly; speakers have the
  call's controls and Move to Audience; a stage's moderators (Manage
  Channels, Mute Members and Move Members there) invite people up or move
  them down from the menu on someone.
- Camera backgrounds (`camera_background.rs`, `camera_pictures.rs`), in
  App settings > Voice & Video under the camera: None, Blur, four pictures
  of the app's own (soft gradients made in code, so nothing ships), or a
  picture of yours, kept in the config folder cropped to 720p. MediaPipe's
  selfie segmentation model (`models/`, 447 KB, built into the app) finds
  you in every other frame, run on the CPU with tract in about 17 ms on
  saginaw; the mask is blended with the last one and the frame composited
  in I420 on the camera's thread, so the preview and the call both get
  the changed frame and nothing else leaves the computer. A blur is the
  frame shrunk to a fortieth and grown again. `FLAQ_TEST_CAMERA` set to a
  picture's path makes the test camera that picture.
- The soundboard (`soundboard.rs`), from the call's bar or the Voice
  Connected panel: a grid of Flaq's own sounds (made in the app, as its
  chimes are) and the server's, which Server settings > Soundboard adds
  (`settings_soundboard.rs`: an MP3, OGG or WAV of five seconds at most).
  The server tells everyone in the call which sound was played, and each
  app plays it mixed into the call's sound, so a deafened person hears
  none.
- A call's media goes through LiveKit inside the server's image, connected
  with the LiveKit Rust SDK through `/rtc` on the server's own address, and
  sealed end to end with the call key (docs/ENCRYPTION.md#calls), made
  again by whoever has been in the call longest each time someone joins or
  leaves. The app does its own sound (`call_audio.rs`): cpal reaches the
  devices (PulseAudio's or PipeWire's on Linux, by name, WASAPI on
  Windows), WebRTC's audio processing cancels echo, suppresses noise and
  evens out the level, and everyone is mixed at their own volume. The
  devices are opened with a 20 ms buffer; left to its default, PulseAudio
  buffers two seconds. The SDK
  brings libwebrtc, which holds a libvpx of its own, so `crates/flaq-vpx`
  gives every libvpx symbol of its own a prefix (`vpx_rename.h`).

**Where it stops short of Discord.** Left out on purpose: Nitro, boosts,
the shop, quests, Activities and server discovery. Not built yet, or
different:

- On a Wayland desktop without the GlobalShortcuts portal, push to talk
  works only while Flaq is in front.

- An HEVC video plays in place only once converted, which the sender's
  computer can do when it reads HEVC itself (GStreamer with an HEVC decoder
  on Linux, Windows' HEVC extension); otherwise it opens in the reader's
  player.
- Each server keeps its own accounts, so a profile is the account on that
  server; a nickname shows in place of its name there.
- Messages are sealed, so the server can't read them: link previews are
  made by the sender's app and follow the message a moment later,
  AutoMod's keyword and link rules are enforced by the apps (which can
  test guesses against its hidden keywords), and a webhook's words reach
  the server in plain text, as the posting service sends them; it seals
  them at once (docs/ENCRYPTION.md#webhooks).

Controls for what isn't built yet are drawn in place without a hover or hand
cursor, with a tooltip saying they aren't in the desktop app yet
(`ui::unbuilt`); a working control goes through `ui::clickable`.

**Emoji** are pictures, not a font: GPUI paints color-bitmap fonts on Linux
but only COLR fonts on Windows, so no one emoji font draws on both, and a
picture looks the same on each. `assets/emoji.pack` holds Noto Color Emoji's,
64 pixels wide, made by `dev/emoji-images.py`; `emoji.rs` cuts text into
words and emoji (flaq-core's `emoji::ranges` finds them) and draws each from
the pack, as `rich.rs` draws a custom emoji. An emoji the pack lacks is left
to the system's font. A text box can only draw from a font, so the Linux
build also carries Noto Color Emoji as one, renamed "Flaq Emoji"
(`assets/linux/FlaqEmoji.ttf`, made by `dev/emoji-font.py`), as the
fallback after Inter; Windows falls back to Segoe UI Emoji.

**The same on Linux and Windows.** `tools/desktop-shots.py` builds the app
on saginaw and the Windows laptop, runs both against one seeded server at
the same size and scale (125%, the laptop's), steps through a set of
scenes, and compares the screenshots: every pixel, and after shrinking
both, which ignores most of the fraction of a pixel by which the two
systems' text rasterizers place letters (still up to about 0.6% of a scene:
it fails above 1%). Each phase of work adds its scenes. Xvfb has no
window manager, so on Linux there the app falls back to the system's frame
and draws no window controls; the tool leaves that corner out, and the frame
is checked under GNOME by hand.

## Layout

```
Cargo.toml                the repository's Rust workspace
crates/flaq-core/         no UI: the API client, the socket, the encryption,
                          the keyring, message markup and outgoing mentions
crates/flaq-vpx/          libvpx's VP8 and VP9 decoders, built from C (below)
clients/desktop/          the GPUI app; assets/ holds Inter (static weights made
                          from Inter's variable font), Flaq's icons as SVG, and
                          the app icon
  packaging/linux/        the build container, the AppImage's layout, the
                          desktop entry and the AppStream metadata
  packaging/windows/      the installer (WiX), its build script and the icon
  dev/                    a seeded throwaway server, a script that sends a
                          message as someone else, headless runners (Xvfb,
                          and GNOME Shell for the window's own frame), and two
                          people in a call on one machine (calls.sh)
```

`flaq-core` is everything without a screen, for every app: `keyring.rs` holds
the keys, `conversation.rs` opens what arrives and `outgoing.rs` seals what
is sent, `markup.rs` reads Flaq's formatting, `session.rs` signs in and up,
`call.rs` and `call_key.rs` join calls and make and open their keys.
The views follow [DESIGN.md](DESIGN.md): `sidebar.rs` is the sidebar,
`messages.rs` and `rich.rs` the conversation, `composer.rs` the composer, and
`palette.rs` holds the tokens. A call is `call.rs` (the session, one at a
time), `call_audio.rs` (its sound), `call_panel.rs` and `call_view.rs` (how it
looks), `voice_menu.rs`, `ring_ui.rs` and `voice_settings.rs`. `chrome.rs`, the window's frame, follows
GNOME's own apps (libadwaita).

## Building

Rust (stable), a C compiler (for libvpx), and, on Linux, the development
packages for xkbcommon, xcb, Wayland, Vulkan, fontconfig, freetype, ALSA and
GLib (calls), and libclang (the camera crate's V4L2 bindings). The LiveKit SDK downloads a prebuilt libwebrtc the first time
it builds; on Windows it is built with the static C runtime, so
`.cargo/config.toml` builds the whole app that way.

`crates/flaq-vpx/libvpx/` is the part of libvpx 1.15.2 (the WebM Project's
release tarball, SHA-256 `26fcd3db…b4636aa`) that its VP8 and VP9 decoders
compile and include, with its LICENSE and PATENTS, found by building it
with `configure --target=generic-gnu --disable-vp8-encoder
--disable-vp9-encoder --disable-vp9-highbitdepth --enable-multithread
--disable-postproc --disable-vp9-postproc` and reading the compiler's
dependency files. `generated/` holds what configure wrote for that target,
plain C with no assembly, so the same files build with GCC and MSVC;
`build.rs` fills in what differs by system (threads, `inline`).
`sources.txt` lists the files compiled. Replacing it with a newer release
is the same steps again.

From the repository's root:

```
cargo run -p flaq-desktop             # the app
cargo test -p flaq-core               # the core, interop included
clients/desktop/packaging/linux/build-appimage.sh   # clients/desktop/dist/Flaq-<version>-x86_64.AppImage
ARCH=aarch64 clients/desktop/packaging/linux/build-appimage.sh   # Flaq-<version>-aarch64.AppImage, for ARM
```

The AppImage is built in an Ubuntu 22.04 container (podman or docker), so it
runs on any distribution with glibc 2.35 or newer. The ARM one is built in
the arm64 image of the same container, on an ARM machine: a release's on
GitHub's (`.github/workflows/arm.yml`). An x86_64 machine can run it under
emulation (`qemu-user-static`), but slowly. It links only xcb,
xkbcommon and ALSA's libasound, which every Linux desktop has, and loads
Wayland or X11, Vulkan and the fonts it needs at run time.

Desktops find a window's icon, and the app for `flaq://` links, through a
desktop file named for the app's id, which an AppImage carries only inside
the image. So on each start the AppImage writes `org.hyprlab.Flaq.desktop`,
starting the image where it now is, to `~/.local/share/applications`, and
its icon to `~/.local/share/icons/hicolor` (`appimage.rs`); a file already
the same is left alone.

The app draws its own window frame, as GNOME's apps do: corners rounded to
12 pixels, square only when the window is maximized or fullscreen; a top bar
that moves the window, maximizes it on a double click and opens the window
menu on a right click; and round minimize, maximize and close buttons where
the desktop's button layout puts them. The round corners are part of the
design on every desktop, so the macOS and Windows builds keep them; macOS
keeps its own window buttons. On Windows the system draws the corners and
works the round buttons as its own caption buttons, so snap layouts and
dragging behave as in any Windows app.

## Windows

The app builds on Windows with Rust's MSVC toolchain (the Visual Studio
Build Tools' C++ workload) and, for the installer, the WiX 5 tool (`dotnet
tool install --global wix --version 5.0.2`, on .NET 8; version 5 because
later ones ask companies for a fee). On a Windows machine, from the root:

```
cargo run -p flaq-desktop
powershell -ExecutionPolicy Bypass -File clients\desktop\packaging\windows\build-msi.ps1
```

The second leaves `clients/desktop/dist/Flaq-<version>-x86_64.msi`; with
`-Arch aarch64`, `Flaq-<version>-aarch64.msi`, for Windows on ARM. That
needs Rust's `aarch64-pc-windows-msvc` target and Visual Studio's MSVC ARM64
and C++ Clang components (clang assembles ring's and aws-lc's ARM64 code);
it builds on Windows on ARM, or cross-compiled on x64. A release builds the
x64 one from the tag with `tools/build-windows.sh` over ssh, and the ARM64
one on GitHub's Windows on ARM ([RELEASING.md](RELEASING.md#the-desktop-app)).

- **The installer** (`flaq.wxs`) installs for the one user, with no
  administrator, to `%LOCALAPPDATA%\Programs\Flaq`: the app, a
  Start menu entry carrying the app's identity (`org.hyprlab.Flaq`, which its
  toasts and taskbar button use), and the `flaq:` links. It closes a running
  copy, installs, and opens the app again. Its version is the release's
  numbers only, so same-version upgrades are allowed for the betas.
- **Updates** come from flaq.dev's feed (`updates_windows.rs`; a beta reads
  the beta feed, a stable the stable one), which has an installer for each
  processor (`sparkle:os`); the app reads only its own machine's. The
  installer downloads to the temporary folder and is used only when
  flaq.dev's signature over it checks out against the key built into the
  app (`update_get.rs`). Restart now runs it `/passive`, which opens the
  app again; at quit it runs `/qn`, which leaves it closed. Only the
  installed copy updates itself; one run from cargo sends you to flaq.dev.
  [Updates](#updates) has the rest.
- **Notifications** are Windows toasts (GPUI's); a click opens the
  conversation.
- **The app's files** (accounts, keys, pinned security codes) are in
  `%LOCALAPPDATA%\Hyprlab\Flaq\config`, the local folder, never the roaming one.
- **Builds aren't signed yet**, so SmartScreen warns on the first run.

## Updates

Every few hours (`updates.rs`), unless App settings > About turns it off,
the app asks flaq.dev for the newest Flaq on its channel: a beta follows the
betas and the stable releases, a stable release the stable ones. As Sparkle
does on macOS, a newer one downloads in the background and is checked
(`update_get.rs`), then a prompt (`update_prompt.rs`) shows its version and
its notes from the feed, with Restart now, Later and Skip this version.
Later leaves it to install when the app quits; Skip this version leaves that
version out (no download, prompt or rail button) until a newer one comes.
With "Download updates automatically" off in About, the prompt comes first
and Update now downloads. A newer version also puts an update button above
the gear at the rail's foot, and About says which version it is, links to
its release notes, and has Update now. When a server runs a newer Flaq than
the app (`version` in `GET /api/v1/server`), a notice over its
conversations says that the app needs updating for the server's new
features; closed, it stays away until the server's next version
(`update_ui.rs`). A build from main between releases is 0.0.0 and does none
of this.

On Linux an AppImage updates itself (`updates_linux.rs`): flaq.dev's zsync
file for the channel and this machine (`/download/beta/Flaq-x86_64.AppImage.zsync`,
or `Flaq-aarch64` on ARM) names the newest AppImage, its size and its SHA-1; the app downloads it beside the
running one, keeps it only when both match, and puts it in place on Restart
now (starting again from the same path, so the desktop entry and the start
at sign-in keep working) or at quit. The check is the hash over HTTPS from
flaq.dev, not a signature as on Windows. Outside an AppImage, Update opens
flaq.dev.

## Links and one copy

`flaq://` and a server's address opens the app on that server, as if the
address had been pasted on the welcome or behind the rail's plus: an invite
page offers "Open in Flaq" with `flaq://<host>/invite/<code>` (`links.rs`).
The Windows installer and the Linux desktop entry register the scheme. Only
one copy runs: a second one, started from a link or the menu, hands its link
to the first through a local socket (its port and a random token in the
config folder) and quits, and the first comes forward.

## Versions and releases

The desktop app is released with the rest of Flaq, on the same version
(the Cargo workspace's, kept equal to the server's by `tools/version.py`),
and its AppImage and Windows installer are attached to each release. A change to the app adds its
line to [CHANGELOG.md](../CHANGELOG.md), starting "Desktop app:".
[RELEASING.md](RELEASING.md#the-desktop-app) has the steps.

`tools/check.sh desktop` runs everything CI checks here: `cargo fmt`, clippy
with warnings as errors, the core's tests, and the encryption both ways
against the reference. CI runs it whenever `clients/desktop/` or `crates/flaq-core/` changes, and skips the
server's jobs when nothing else did; a second job runs clippy and the app's
own tests on Windows.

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

For screenshots, `clients/desktop/dev/demo/` makes a whole community: a
server named Hyprlab with about fifty made-up members, their pictures,
roles, categories and channels of every kind, and two weeks of conversation
(`talk.txt`, `people.txt`), all sealed as the apps seal it, then moved to
when it happened. It runs inside the server's image, against an empty
server (`compose.yml` there starts one on 127.0.0.1:8190); `life.py` keeps some members online and typing, and `refresh.py`
brings the history up to the present on a later day. The pictures of faces
are generated and not in the repository: `seed.py` says where they go. Sign
in as elena@example.com from an app with a profile of its own
(`FLAQ_CONFIG_DIR`), unpacked from the AppImage so it leaves the installed
app's desktop entry alone.

```
podman compose run --rm tools python /src/clients/desktop/dev/demo/seed.py
podman compose up -d life
```

To try a call: a fresh server from the image (calls need its LiveKit),
seeded with Ada, Bob and a voice channel, then both apps on one machine,
each on a virtual display with a private PipeWire standing in for devices.
Ada's microphone hears a tone; `heard` measures Bob's speakers; each
camera is the test pattern.

```
docker run -d --name flaq-calltest -p 8196:8000 -p 7895:7895 -p 7896:7896/udp \
  -e CALL_PUBLIC_IP=<this machine> -e CALL_TCP_PORT=7895 -e CALL_UDP_PORT=7896 hyprlab/flaq:beta
.venv/bin/python clients/desktop/dev/call_seed.py http://<this machine>:8196
clients/desktop/dev/calls.sh start http://<this machine>:8196
clients/desktop/dev/calls.sh click 78 150 492; clients/desktop/dev/calls.sh click 79 150 492   # both join #lounge
clients/desktop/dev/calls.sh heard        # Bob hears: rms 2900, about 440 Hz
clients/desktop/dev/calls.sh stop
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
