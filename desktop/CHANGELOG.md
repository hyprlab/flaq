# Changelog

All notable changes to the Flaq desktop app are documented here. The server
and the web app it serves have their own [changelog](../CHANGELOG.md) and
their own versions; any desktop release works with any server that has the
same [API](../docs/API.md). The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the app uses
[Semantic Versioning](https://semver.org/).

## Unreleased

### Added
- A desktop app for Linux, as an AppImage, drawn natively rather than in a browser
- Signing in to any Flaq server with an email and password, and staying signed in between runs
- The sidebar: channels, direct messages, unread and mention counts, presence, and the theme kept on your account
- Conversations opened end to end, with the web app's formatting, mentions, quotes, code, links and thread summaries
- Sending messages, with mentions of people and channels
- Live updates, reconnecting by themselves when the connection drops
- A window frame like GNOME's own apps: rounded corners, square only when maximized or fullscreen, and round minimize, maximize and close buttons where the desktop puts them
- Controls the desktop app doesn't have yet, such as the views, settings and search, say so when pointed at instead of looking clickable
