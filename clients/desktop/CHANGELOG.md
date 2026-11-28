# Changelog

All notable changes to the Flaq desktop app are documented here. The server
has its own [changelog](../../CHANGELOG.md) and its own versions; any desktop release works with any server that has the
same [API](../../docs/API.md). The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the app uses
[Semantic Versioning](https://semver.org/).

## Unreleased

### Added
- A desktop app for Linux, as an AppImage, drawn natively rather than in a browser
- Signing in to several Flaq servers at once, and staying signed in to them between runs
- Adding a server by its address, then creating an account on it when it takes new ones, or signing in; a server that takes no one new says so
- Changing your password in a server's Settings > Account, which keeps your keys and signs your other apps out
- The server rail at the left edge: each server's own icon and name, unread and mention counts on the ones you aren't looking at, and a plus to add a server
- The sidebar: channels, direct messages, unread and mention counts, and presence
- Conversations opened end to end, with Flaq's formatting, mentions, quotes, code, links and thread summaries
- Sending messages, with mentions of people and channels
- Live updates, reconnecting by themselves when the connection drops
- A window frame like GNOME's own apps: rounded corners, square only when maximized or fullscreen, and round minimize, maximize and close buttons where the desktop puts them
- App settings, from Flaq's mark at the top of the server rail: the theme (light, dark or the system's) for every server, the servers you're signed in to with a way to sign out of each and, where you're an admin, its admin console, and the app's version
- The menu from your name in the sidebar: set or clear a status, set yourself away or active, pause notifications, and reach your profile, the app's preferences and the admin console, which opens already signed in
- Each server's settings, from the gear in its sidebar: your name, username and title there, and the apps signed in to your account with a way to sign each out
- Starting a direct or group message with the pencil or the plus beside Direct messages, and creating a channel, public or private, with the plus beside Channels
- The Channels view, to find, join and open channels, and the People view, to find anyone and message them
- The Threads, Activity and Saved views: the threads you follow with their latest replies, mentions of you and reactions to your messages, and what you saved, each opening its conversation
- Threads beside the conversation: the first message and every reply, replying with or without sending to the conversation too, and following
- A toolbar over the message under the pointer: reply in a thread, react, and on your own messages edit or delete
- Reactions under messages, yours outlined, and an emoji picker with a search and every emoji
- Files: attach them from the composer, see a picture's preview under its message and open it, and save any other file to Downloads
- Search across your conversations, with from:, in:, has:, before:, after: and on:, without the server learning the words
- Desktop notifications for new messages, with Settings > Notifications to choose all of them, only mentions and direct messages, or none
- The composer's emoji button, which puts the chosen emoji where the cursor is
- Security codes: compare one with someone in person or on a call and mark them as verified, from the shield in a direct message or the members list
- A warning in a direct message when someone's keys change in a way that isn't expected, and a quiet notice when they change after a password reset
- Joining a server by a Flaq Connect invite link, typed or pasted where a server's address goes: the app finds the server, checks it is the one the link names, and reaches it directly, punching through routers where it has to, without the server needing a domain of its own
- Typing a server's name alone, such as anas-place, finds it on your Flaq Connects; App settings > Flaq Connect lists them and adds more
- A server reached through Flaq Connect is also found on your own network, so it opens at home without the internet
- A server that later answers with another identity than the one it had when you added it is refused, with what to do about it
- The members list, from the count in a channel's bar: each person's part and security code, adding people to a channel, and, for its owner or an admin, removing someone
- Emoji draw in color everywhere, also on systems whose own emoji font the app couldn't draw, such as Fedora's
- Controls the desktop app doesn't have yet, such as pins and the composer's formatting buttons, say so when pointed at instead of looking clickable
