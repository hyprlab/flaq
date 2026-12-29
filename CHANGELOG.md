# Changelog

All notable changes to Flaq are documented here: the Flaq Server, the
desktop app, Flaq Connect and Flaq Relay, which are released together on one
version. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

## [1.0.0-beta.18] — 2026-12-23

### Added
- Post-quantum encryption: the keys to conversations, calls and webhooks' messages are now wrapped with ML-KEM-768 as well as P-256, so a quantum computer can't open messages copied from a server today; conversations move over once every member has the new key, and an app that was already signed in asks for the password once (docs/POST-QUANTUM.md)
- Desktop app: updates download in the background, then a prompt shows the new version and what it changes, with Restart now, Later (it installs when you quit) and Skip this version; App settings > About can turn the background download off, so the prompt comes first
- Desktop app: builds for ARM computers, an AppImage for 64-bit ARM Linux and an installer for Windows on ARM, beside the Intel/AMD ones; the app updates itself from its own processor's build
- Voice and stage channels, and calls in direct and group messages, carried by LiveKit inside the server's image with the voice end-to-end encrypted: calls need ports 7881/tcp and 7882/udp opened to the server (docs/INSTALL.md#calls)
- Calls follow the server's public address when it changes, as a home connection's can: the server looks it up every five minutes, so `CALL_PUBLIC_IP` can stay unset
- Voice permissions as Discord has them (Connect, Speak, Video, Use Voice Activity, Priority Speaker, Mute, Deafen and Move Members, Request to Speak, Use Soundboard, Set Voice Channel Status), server mute and deafen, moving and disconnecting people, each in the audit log
- A voice channel's bitrate, user limit, video quality and status, and in the admin console the highest bitrate a voice channel may have
- Desktop app: voice channels and voice calls in direct and group messages, as Discord has them: the call in the pane with everyone's tiles outlined green while they speak, the Voice Connected panel, Mute, Deafen and settings beside your name, the people in each voice channel under it in the sidebar, a ringing card for an incoming call, and a line in the history saying how long each call lasted or that you missed it
- Desktop app: App settings > Voice & Video, with the microphone and speakers and their volumes, a microphone test, voice activity or push to talk, and echo cancellation, noise suppression and automatic gain
- Desktop app: right-clicking someone in voice sets their volume for you or mutes them for you alone, and lets moderators server mute, deafen, disconnect or move them
- Desktop app: Toggle Mute, Toggle Deafen and Push to Talk keybinds
- Desktop app: cameras in calls, as Discord has them: Video turns yours on, everyone's shows in their tile, a click puts a tile in focus, and App settings > Voice & Video chooses the camera and shows it with Test Video; at most 25 cameras are on in one call
- Desktop app: Go Live, as Discord has it: share a window or a screen from a picker with a picture of each (on Wayland, the desktop's own picker), at a resolution up to Source and up to 60 frames a second; others see a LIVE tile and choose Watch Stream, and hear about it in a notification
- Desktop app: Go Live shares sound too, as Discord does: everything the computer plays but Flaq, or on Windows a shared window's own application
- Stage channels, as Discord has them: the audience listens and raises a hand, moderators invite speakers up or move them back, and the channel's status is the stage's topic; in the desktop app, a stage shows its speakers and its audience, and Stage is a kind of new channel
- In the admin console, the highest resolution and frame rate Go Live may send
- A soundboard, as Discord has it: anyone in a call can play a sound to everyone there, from Flaq's own or the server's, and anyone on the server can add a sound of five seconds at most; Use Soundboard decides who may play one
- Desktop app: camera backgrounds, as Discord has them: blur what's behind you, or put one of the app's pictures or one of your own there, from App settings > Voice & Video; it is done on your computer, so only the changed picture is sent
- Desktop app: push to talk works while Flaq is in the background, as Discord's does; on Wayland the desktop asks once to allow it
- Desktop app: the soundboard in calls, from the call's bar or the Voice Connected panel, and Server settings > Soundboard for adding and removing the server's sounds
- Desktop app: the app says when a newer Flaq is out, with a button on the rail and in App settings > About that updates it from inside the app, and a notice over a server's conversations when the server runs a newer Flaq than the app, whose new features need the update. On Linux the AppImage downloads and checks the new version and restarts into it; on Windows the installer runs as before. Looking for updates can be turned off in About
- The server's version is in `GET /api/v1/server`, so the apps can tell when they are older than it
- Desktop app: for admins, Server settings ends with a Server admin group that does what the admin console does: the server's numbers, creating accounts and setting a new password for someone who asks, deactivating, sign-up, the largest upload, background work, GIFs, email and which homes' accounts may join. The Server admin menu entry is gone; only turning Turnstile on still opens the console in the browser
- An Admin role that the server's admins hold: it shows on their profile card, in the member list and in Account settings, giving it to someone makes them an admin, and it can't be deleted
- Desktop app: the roles beside each person in Server settings > Members carry their role's color
- Desktop app: Server settings > Roles shows the name of the role it opens first in the Role name box, which was empty until another role was clicked
- An Owner role for the person who set the server up: no other admin can remove their admin rights, deactivate them or change their password, and they can hand the server to another admin. Desktop app: Make owner is in Server settings > Accounts
- Desktop app: invite links have a Copy button, and a new invite can expire after 1, 7 or 30 days or never, and stop after a number of uses
- Desktop app: deleting anything in settings, such as an emoji, a role, a rule, an invite, a webhook or your picture, asks first
- Invite links, made on the admin console's People page: each can run out after a day, a week or a month, or never, and after a number of uses, and be revoked. Opened in a browser, a link shows the server's name and how to join; pasted into the app, it lets someone create an account even when sign-up is closed, or join with an account from another server this one accepts
- Desktop app: pasting a server's invite link offers Create account even where sign-up is closed
- Desktop app for Windows: an installer for one user, with no administrator needed, a Start menu entry, Windows notifications that open their conversation, and updates from flaq.dev
- Desktop app: `flaq://` links open the app on a server, and opening the app again brings its window forward instead of starting a second copy
- An invite link's page has an Open in Flaq button, which opens the desktop app on the link
- Desktop app: older messages load as you scroll up, a "New" line marks where you stopped reading, and "Jump to present" brings back the newest
- Desktop app: a menu on each message, from a right click or the toolbar's More: react, edit, reply in a thread, pin, save, copy its text or link, mark it unread, and delete
- Desktop app: the pinned messages of a conversation, from the pin in its bar, with Jump and Unpin
- Message links: copied from a message's menu, a link jumps to that message in the desktop app, and opened in a browser it offers to open the app
- Desktop app: "is typing..." under the composer, drafts kept with each conversation, and Up to edit your last message
- Desktop app: people's pictures in place of their initials, and changing or removing yours in Account settings > Profile
- Desktop app: a menu on each conversation in the sidebar, from a right click: mark it read, mute it, edit a channel, leave a channel or close a direct message; muted ones show dimmed
- Desktop app: channel settings, with its name, topic and description, and archiving it; the topic shows in the conversation's bar
- Desktop app: the start of a conversation's history says what it is, as "Welcome to #general!"
- Desktop app: Ctrl+K switches to any conversation by name, Alt+Up and Alt+Down move through the sidebar (with Shift, to the next unread), and Ctrl+/ lists the keyboard shortcuts
- Desktop app: files dropped on a conversation are attached, and so are pictures pasted into the message box
- Desktop app: pictures open in a viewer over the window, as large as fits or at full size, with the conversation's other pictures a Left or Right away
- Categories of channels, as Discord has them: admins make, rename and remove them and drag channels and categories into order in the desktop app; categories fold away, keeping the channel on screen and any unread in sight
- Kinds of channel: text, announcement (only its owner and admins post, everyone replies in threads), forum and media, chosen when making one; each shows its own icon
- Threads as Discord has them: a name, sealed so the server never reads it, a card under the message that starts one, a Threads list in a channel's bar with the archived ones apart, and archiving by hand or after an hour, a day, three days or a week without a reply; a reply brings it back
- Desktop app: forum channels list their posts as cards, with their tags, first lines and replies, and media channels as a grid of pictures; a new post is written at the top with its title and tags, and opens beside the list
- Desktop app: admins change the server's name and icon in Account settings > Overview, and every app shows the change at once
- Roles and permissions as Discord has them: roles with colors, an order and a set of permissions, given to people, and overwrites on a category or channel for a role or one person. A private channel is now a channel hidden from @everyone
- Desktop app: Account settings > Roles, for whoever may manage them: roles' names, colors, permissions and holders, and names drawn in their highest role's color; a channel's settings > Permissions sets it private or not, and what each role or person may do there
- Inline replies, as Discord has them: Reply on a message quotes it above yours and mentions its author unless turned off, and a click on the quote jumps to it
- Desktop app: Discord's formatting for new messages: **bold**, *italic*, __underline__, ~~strike~~, ||spoilers||, headings, subtext, lists, quotes, [masked links](https://example.com), times in each reader's zone with <t:...>, and code blocks colored for their language. Messages written before keep the rules they were written by
- Polls, as Discord has them: a question with up to ten answers, running from an hour to a week, with one answer or several; results show once you vote or the poll ends, and its author can end it early. The words stay end-to-end encrypted; the server keeps only which answer number each person chose
- Stickers, as Discord has them: anyone can add one in the desktop app's Server settings > Stickers, and the composer's sticker button sends one on its own, drawn large and animated if it is. Which sticker a message sends stays end-to-end encrypted
- A GIF picker, as Discord's, through KLIPY: an admin saves a KLIPY API key in the console's Settings, and the desktop app's GIF button searches and sends. Searches and pictures go through the server, so KLIPY never sees anyone's address; what is searched for is not encrypted, and the GIF sent is, like any picture
- Desktop app: GIFs and animated WebP pictures play, in messages and in the picture viewer
- Search like Discord's: `mentions:`, `pinned:`, `during:`, and `has:` video, sound, embed and poll beside the filters before; newest or oldest first, and how many match. The desktop app offers the filters as chips under the box and shows results with their pictures
- Desktop app: spoiler attachments and descriptions, as Discord has them: before sending, a file can be marked as a spoiler (or named `SPOILER_...`) and described. A spoiler picture shows blurred until clicked, and a described one carries an ALT badge that shows the description
- Desktop app: Forward, from a message's menu, as Discord has it: to up to five conversations, with an optional message after it. The forwarded message shows where it came from and jumps there on a click, carries its files and previews, and mentions no one again
- Link previews, as Discord shows them: a link's page title, description and picture under the message. The sender's app makes them, so the people reading never reach the site, and they stay end-to-end encrypted. A link written `<https://...>` gets none, the author can remove one, Show link previews in App settings turns them off, and the new Embed Links permission decides who may post them
- Desktop app: the composer suggests as you type, as Discord does: people, roles, @everyone and @here after `@`, channels after `#`, emoji after `:`; a role named mentions everyone holding it, in an edit too. The formatting buttons wrap what is selected
- Desktop app: custom emoji, drawn as pictures in messages and reactions, large in a message of nothing else, and in the emoji picker; added and removed in Account settings > Emoji. Standard shortcodes such as `:tada:` show their emoji
- The Flaq Server, the `hyprlab/flaq` image: private conversations for any group, in channels, direct and group messages and threads, end to end encrypted with nothing to set up. The server never sees a password, a message, a file name or a search word
- The setup wizard, which creates the first admin, and a public page at `/` that says which server this is and how to join it from the app
- The admin console at `/admin`, with its own sign-in: an overview of the server, People, Server settings with the server's own name and icon, Security, and Flaq Connect
- Signing up from the apps when the server takes new accounts, limited by `SIGN_UPS_PER_HOUR` from each address; Turnstile protects the admin console's sign-in
- `PUBLIC_URL`: set to the server's HTTPS address, it sends anyone who opens Flaq over plain HTTP to that address
- Each server has its own key and an id made from it, which the apps keep, so a server answering at the same address with another key is noticed. Keep `server-key.pem` in backups of the data volume
- The desktop app for Linux, as an AppImage, drawn natively rather than in a browser: signed in to several servers at once, each in the server rail with its icon and unread counts
- Desktop app: adding a server by its address, then creating an account when it takes new ones, or signing in; changing your password keeps your keys
- Desktop app: channels, direct and group messages, threads, reactions with an emoji picker, editing and deleting, mentions, files and pictures, and live updates
- Desktop app: the Channels, People, Threads, Activity and Saved views, and search with from:, in:, has:, before:, after: and on:, without the server learning the words
- Desktop app: desktop notifications, set to all messages, mentions and direct messages, or none
- Desktop app: security codes to compare in person and mark as verified, a warning when someone's keys change unexpectedly, and the members list of each channel
- Desktop app: App settings for the theme, the servers you're signed in to and the admin console of each where you're an admin, which opens already signed in
- **Flaq Connect**, the `hyprlab/flaq-connect` image, for a server without a domain of its own: the admin console lists the server on a Connect and gives an invite link, and the gate in the server's image (UDP 4433) serves the apps directly, through a forwarded port, IPv6, or by punching through both sides' routers. A Connect never carries messages and keeps no server's address; only people with an invite link, or already signed in, learn it. `connect.flaq.dev` is Flaq's own
- A name on each Flaq Connect, for invite links short enough to say aloud, such as `connect.flaq.dev/anas-place`. Names belong to the server's own key, first come, first served
- Desktop app: joining a server by its invite link, or by its name alone on the Connects in App settings > Flaq Connect, and finding it on your own network so it opens at home without the internet
- **Flaq Relay**, the `hyprlab/flaq-relay` image, and Hide my home address on the admin console's Flaq Connect page: everything goes through a relay of your choosing, so apps, and Connect, see only the relay's address
- Compose files and `.env` examples for the Flaq Server, Flaq Connect and Flaq Relay, and an installation guide that walks through each, in docs/INSTALL.md
- Flaq Connect's console at `/admin`: what it is doing, the servers listed and their names, blocking a server, suspending or releasing a name, its settings and admins. The first admin is made with a one-time link Connect writes to its log; it never shows where a server or app connects from
- Flaq Connect's home page, and plain pages for addresses that lead nowhere
- Accounts across servers: every account has a handle, `@name@domain`, and an admin can let accounts from other servers join theirs on the console's Security page, or add one by handle on the People page. Your server's accounts may join others unless its admin turns that off. Security codes are now the same on every server you share with someone; codes compared before this need comparing again
- Flaq Connect can be a home for accounts, `@name@connect.example`, turned on from its console: people sign up and sign in there, confirm their email address, set a new password by emailed link, and join servers that take accounts from that Connect. The console's Settings page sets the mail server, with a test message, and its Accounts page lists the people. A server listed by name has handles at `<name>.<connect>`
- Flaq Connect's home accounts can have handles at another domain than its own, such as `@ana@example.com` on `connect.example.com`, with `CONNECT_HANDLE_DOMAIN`; the desktop app signs in at the Connect when given such a handle
- Desktop app: signing in at your home server signs you in to every server you joined with that account, and a server that takes your home's accounts offers Join as @you@home, with no password. Type a Flaq Connect's address, or your handle, to sign in to an account there
- Desktop app: moving your account to another home, a Flaq server or a Connect, from App settings > Servers: your keys, security code and servers come with it, and each server follows you to the new handle
- Email for the Flaq Server, set on the console's Server settings page with a test message: with a mail server set, people who forget their password get a link that sets a new one. Without one, an admin still sets it on the People page
- Desktop app: Forgot your password? at sign-in on any server that emails a link, not only a Flaq Connect
- Choosing your username when you create an account, on a server or a Flaq Connect, with the handle it makes shown as you type; before, it was made from your email address
- Desktop app: a welcome the first time it opens, with three ways to start: an invite link, an account you already have, or a new Flaq account, which it explains first: one account for every server that takes Flaq accounts, kept at Flaq Connect, never your messages, and when you don't need one. A server from an invite that takes Flaq accounts offers to make one first
- Desktop app: signed in at a Flaq Connect with no server yet, the window guides the next steps: confirm your email, with the email sent again if it didn't come, then join your first server by pasting its invite link. Account settings (your password and signed-in devices) and Use another account are there too, and the rail with App settings stays
- Flaq can be translated: the desktop app, the Flaq Server's pages and messages, and Flaq Connect carry their text in gettext catalogs (`locale/`), shown in the language of the computer or the browser. Channel events such as "Ada renamed the channel" and dates, times, numbers and file sizes follow each reader's language too. English is the only language so far; docs/TRANSLATING.md says how to add one
- Desktop app: show as online, idle, do not disturb or invisible, from the menu under your name; everyone's picture carries a mark for how they show, and do not disturb also stops notifications
- Desktop app: a member list beside channels and groups, grouped by hoisted role, then online and offline, shown or hidden from the bar
- Desktop app: profile cards from a click on a name or picture, with banner, pronouns, About Me, roles (given and taken there by those allowed), when the person joined, a private note and a box to message them
- Profiles: pronouns, About Me, an accent color and a banner picture, set in Account settings > Profile
- Friends: friend requests by username, accepted or turned down, and the Friends view with Online, All, Pending and Blocked
- Blocking someone ends any friendship, closes direct messages between you, and folds their messages away in the desktop app
- Notes about people, kept on the server sealed so only your own apps can read them
- Desktop app: Home, from Flaq's mark at the top of the rail, with your direct messages from every server, friends online and friend requests waiting
- Moderation: kick, ban (deleting the last hour, day or week of what they said) and time out for 60 seconds to a week, from a right click on someone; a kicked person comes back with an invite, a banned one doesn't until unbanned
- Slowmode for a channel, set in its settings and counted down in the desktop app
- The audit log of who did what, Server settings > Audit Log
- AutoMod: keyword and link rules the apps enforce, since the server can't read messages, and a limit on mentions the server enforces
- Rules and screening, a verification wait for new accounts, a welcome, and onboarding questions that give roles
- Scheduled events with Interested, and a notification when one starts
- Invites from the desktop app, each landing in a channel, a vanity code, and Server settings > Members with search, role filters and pruning
- Bots: made in Server settings > Integrations, members with their own keys, so encryption holds for them; their slash commands in the composer, embeds, buttons and replies only you can see. A Python library and an example bot are in `bots/` (docs/BOTS.md)
- Incoming webhooks for a channel, taking Discord's or Slack's payload; their messages are marked as not end-to-end encrypted
- Desktop app: sound files and voice messages play in the conversation, with a waveform to follow and jump along; videos open in your video player
- Desktop app: Category Permissions, from a category's menu, set what each role or person may do in all its channels
- Desktop app: videos play in the conversation (MP4 with H.264, decoded with Cisco's OpenH264, fetched from Cisco the first time), with a poster made by the sender's app; Opus sounds play too, and sounds show their waveform before they are downloaded
- Desktop app: record and send voice messages from the composer's microphone, encoded to Opus and sealed like any file
- Desktop app: zoom the whole window from 80% to 150%, set the chat's text size, and change keyboard shortcuts in App settings, with new ones for the Inbox, search and the member list
- Desktop app: a tray icon, with a dot while a mention waits, that brings the window back, and Open and Quit in its menu
- Desktop app: View Server As Role, from a role's settings; Change Nickname from the member menu; mutual friends and shared servers on profiles; friend requests and blocks made on every one of your servers where the same account is; and an onboarding editor in Server settings > Community
- Nicknames, set by the person with Change Nickname or by moderators with Manage Nicknames, and the Manage Webhooks permission in role settings

### Changed
- Admin console: Sign out asks first, just above your name in the sidebar
- The public page and the pages of invite and message links are a centered card like the admin console's sign-in, with the server's address as a labelled field
- The setup, sign-in and public pages and the admin console take their look from the Hyprlab UI kit, shared with the other Hyprlab apps, and keep Flaq's violet: sentence-case field labels, the kit's greys and controls, open pages without a card, and the admin console's sections with an account card at the foot that holds the public page and Sign out
- Desktop app: App settings > About links to the license and to Hyprlab, and has buttons for what's new in this version, the source code and reporting an issue
- Desktop app: settings and every other window open across the whole area beside the server rail instead of floating over a dimmed app, with a back arrow at the top left; the rail and the window controls stay as they are
- Desktop app: Account settings and Server settings are separate, each from its own item in the menu at your name and in a server's right-click menu on the rail
- Desktop app: About Me is a box of several lines, and the profile card shows it as a message is shown, emoji as pictures and Markdown as in Discord; every text box has more room around its text
- Desktop app: your name at the foot of the sidebar sits in a rounded, outlined box, as in Discord, stays in place over Account settings and Server settings, and its menu opens just as wide above it
- Desktop app: a server's name shows beside it on the rail the moment the pointer is over it, and its right-click menu opens in the same place, pointing at it
- Everyone is in every channel they may see, as in Discord, with nothing unread to start; leaving a channel hides it from the sidebar until it is joined again. Server admins don't see a private channel they aren't let into
- Desktop app: a message goes out without waiting for its link previews, which follow a moment later, sealed apart; removing a preview no longer marks the message edited
- Webhooks' messages are sealed by the server the moment they arrive, for the channel's members, and nothing of them is kept in plain; the first member's app to open one seals it again as a message of its own, and the app says who did
- Desktop app: animated custom emoji play, unless Reduce motion is on
- Desktop app: WebM and Matroska videos (VP8, VP9 and AV1) play in place, the same on Linux and Windows
- Desktop app: an HEVC video, as iPhones record it, is converted to H.264 before it is sent, by the computer's own decoder, so everyone can play it in place
- AutoMod keywords are hidden once saved: members' apps match messages against them but can't show them, and the desktop app lists a rule's word count instead
- Flaq Connect and Flaq Relay are paused: their images are no longer published, the admin console shows the Flaq Connect page only with `FLAQ_CONNECT=1`, and the desktop app offers no Flaq accounts, finds no server by name and follows no Connect invite links. Their code stays, so they can return. A server at its own domain makes its own invite links instead
- Desktop app: the welcome is shorter, with "Sign into a server" in place of "I already have an account", a lock beside "Messages are end-to-end encrypted", and a link to the guide to self-hosting a server
- Desktop app: the accent bar beside the chosen conversation in the sidebar stands apart from it, halfway to the sidebar's edge
- The Messaging Server is now called the Flaq Server, in the setup wizard, the docs and on flaq.dev
- Desktop app: menus, settings and other windows, pages, the picture viewer and the incoming call card fade and slide into place instead of appearing at once, and menus close with a short fade
- Desktop app: the member list and a thread slide open beside the conversation, and the member list slides shut when hidden
- Desktop app: a new message eases into place as it arrives, and a message's toolbar drops in under the pointer
- Desktop app: the server icons on the rail ease from round to rounded squares under the pointer, and the bar beside them grows and shrinks smoothly; Reduce motion holds all of it still

### Fixed
- The admin console and another app at the same address on a different port no longer sign each other out. Admins sign in to it once more after this update
- GIF pictures come only from KLIPY itself: the server no longer follows a redirect from KLIPY's address to somewhere else
- Signing in with an account from another home fetches that home's key only from a public address and follows no redirect, so a passport can't make the server ask its own network; a home on the admin's list may still be on a private address
- `/join` no longer lets someone into a channel they can't see, one hidden from them by its permissions or that they were removed from; it answers as if no such channel existed, as joining from the channel list does
- Webhooks' messages from 1.0.0-beta.5 and earlier that no member's app had opened yet were still stored in plain text on the server; the server now seals them when it upgrades, and deleting a webhook's message now erases its sealed words too
- Desktop app: the member list and a call's stage follow the window's rounded bottom-right corner instead of poking out past it
- Desktop app: the device menus in Voice & Video settings open over the settings below them instead of pushing them down

- Desktop app: a click on a server in the rail always returns to its conversations, closing its Account settings, Server settings, a profile card or the picture viewer
- Desktop app: a click on Home, a server or the plus in the rail closes app settings and goes there; Home stayed under the settings
- Desktop app: with app settings open, only the gear is marked in the rail, not the server under it as well
- Desktop app: signed out of every server, or before the first, the server rail stays, with Home, Add a server and app settings, instead of a sign-in screen with no way out
- Desktop app: the Linux AppImage shows Flaq's icon on its window and in the dock, where it showed a generic one, even where another tool left an icon cache, and opens `flaq://` links
- Desktop app: on Linux, emoji typed into a text box show in color instead of as a blank space
- Desktop app: the picture on a profile card keeps its rounded corners inside its ring, and the status mark no longer runs into the ring
- Desktop app: the window's own menu opens only from a right click on the title bar, no longer from the rail or the top of the sidebar, nor under a server's menu in the rail
- A server upgraded from 1.0.0-beta.7 or earlier sets up roles and private channels again; the upgrade could skip them after a failed start
- Desktop app for Windows: emoji show, drawn as pictures that look the same as on Linux
- Desktop app: a file someone shared is saved under a name every system accepts, so its name can never place it outside Downloads
- The compose files and `.env.example` files run the `beta` images until Flaq 1.0.0 is out, since there is no `latest` image before it; they started nothing before
- Flask and requests are updated for their published security fixes

### Security
- Setting up a server creates only one admin account. A request sent to a new server while its owner was finishing the setup could create another admin, which stayed after the setup

