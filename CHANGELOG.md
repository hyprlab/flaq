# Changelog

All notable changes to Flaq are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

### Added
- `PUBLIC_URL`: set to the server's HTTPS address, it sends anyone who opens Flaq over plain HTTP, at its LAN address too, to that address
- The server's own name and icon, set in the admin console's Server settings, for the apps to tell servers apart
- The API's list of signed-in apps marks the app asking (`current`), so an app can leave itself out of "sign out"

### Changed
- The compose files are in the repository's `server/` directory: download `server/docker-compose.yml`. An install's own copy keeps working as it is

### Fixed
- Opened over plain HTTP, the setup wizard, sign-in and unlocking say that Flaq needs HTTPS, instead of a browser error after the form is filled in

## [1.0.0] — 2026-11-27

### Added
- A public page for the server at `/`, with sign in, sign up when it is open, and the way into the app or the admin console
- An admin console at `/admin` with an overview of the server (its numbers, database, live updates, sign-up and Turnstile), People, Server settings and Security; admins reach it from Settings or their menu, and "Back to Flaq" at the top of every console page returns to the app
- A desktop app for Linux, as an AppImage: drawn natively rather than in a browser, with the sidebar, end-to-end encrypted conversations, sending and live updates so far

### Changed
- About lists what Flaq runs on: PostgreSQL and Redis instead of SQLite and Cloudflare
- The web app moved to `/app`; chat Settings now holds only personal sections and custom emoji
- Flaq has its own icon, in the browser tab, on home screens, in notifications and across the app, and a new violet accent, with white text on its buttons in both themes
- The wording is about private, encrypted conversation rather than teams and work: new tagline, sign-in and setup text, everyday status presets, and a Server group in Settings where Workspace was

## [0.1.0] — 2026-11-25

### Added
- Channels, public and private, with topics, descriptions, pins, members, archiving and a channel browser
- Direct and group messages, and a note to self
- Threads, with replies that can also be sent to the channel, and a Threads view
- Emoji reactions from a hover drawer or the full picker, and custom emoji
- Photos, video, audio and files of any kind, with previews and a viewer
- Formatting, mentions, @here and @channel, channel links and slash commands
- Browser notifications, also while Flaq is closed, with per-conversation settings and Do Not Disturb
- Presence, status with an emoji, and typing indicators
- Search with filters, a quick switcher and keyboard shortcuts
- Saved items, Activity, editing, deleting and marking unread
- End-to-end encryption of messages, files and search, unlocked by your password alone, with history shared to newcomers by other members' apps
- A security code to compare with someone from their profile, and a notice in your direct message when their keys change
- An API with bearer tokens for desktop and phone apps
