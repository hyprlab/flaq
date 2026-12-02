# Credits

Flaq is made by [Hyprlab](https://hyprlab.co).

Names are kept in `data/CONTRIBUTORS`, one person per line; this page says
what each person did. When outside work lands, add both
([CONTRIBUTING.md](CONTRIBUTING.md#credit)).

## Code

No outside contributions yet.

## Third-party work

- [Inter](https://rsms.me/inter/) by Rasmus Andersson, under the SIL Open Font
  License 1.1, embedded in `server/flaq/static/fonts/` and the desktop app.
- [Noto Color Emoji](https://github.com/googlefonts/noto-emoji) by Google,
  under the SIL Open Font License 1.1: its pictures, in the desktop app
  (`clients/desktop/assets/emoji.pack`), and the font itself, renamed, in
  the Linux build (`clients/desktop/assets/linux/FlaqEmoji.ttf`).
- [libvpx](https://chromium.googlesource.com/webm/libvpx) by the WebM
  Project authors, under a BSD license with Google's patent grant: its VP8
  and VP9 decoders, built into the desktop app (`crates/flaq-vpx/libvpx/`).
- [rav1d](https://github.com/memorysafety/rav1d), the Rust port of dav1d by
  VideoLAN and the dav1d and rav1d authors, under the BSD 2-Clause license:
  AV1 decoding in the desktop app.
- [OpenH264](https://www.openh264.org) by Cisco, under the BSD 2-Clause
  license: the desktop app downloads Cisco's own build to play and convert
  H.264 video, and doesn't ship it.
- The technology marks in the About section belong to their projects and are used
  to name them.
