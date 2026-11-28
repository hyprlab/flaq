#!/usr/bin/env python3
"""Make the desktop app's emoji font, assets/fonts/FlaqEmoji.ttf.

    python3 clients/desktop/dev/emoji-font.py [SOURCE.ttf]

The source is Noto Color Emoji in its color-bitmap form (CBDT), as Ubuntu's
fonts-noto-color-emoji ships it (the default SOURCE). Its family is renamed
"Flaq Emoji": the app names that family on every emoji it draws, so a
system font of the old name, such as Fedora's COLRv1 Noto Color Emoji that
the text system can't paint, never stands in for it. The font is under the
SIL Open Font License 1.1 (assets/fonts/OFL-emoji.txt), which allows this.
Two more changes make the text system use it: "m" is mapped to the space's
glyph, since GPUI won't make a font a run's primary font without an "m" to
measure (the app gives this family emoji only, so it never draws one); and
the PostScript name stays "NotoColorEmoji", since GPUI draws a font's
glyphs in color only for that name.
Needs fontTools (pip install fonttools); run it again only to update the font.
"""

import sys
from pathlib import Path

from fontTools.ttLib import TTFont

SOURCE = "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf"
OUT = Path(__file__).resolve().parents[1] / "assets" / "fonts" / "FlaqEmoji.ttf"
# The family is renamed; the PostScript name (6) is kept, since GPUI draws a
# font's glyphs in color only when that is "NotoColorEmoji".
NAMES = {1: "Flaq Emoji", 3: "Flaq Emoji", 4: "Flaq Emoji", 16: "Flaq Emoji"}


def main(source: str) -> None:
    font = TTFont(source)
    if "CBDT" not in font:
        sys.exit(f"{source} has no color bitmaps (CBDT); the app's text system can't paint any other kind")
    for record in font["name"].names:
        if record.nameID in NAMES:
            record.string = NAMES[record.nameID]
    for table in font["cmap"].tables:
        if table.isUnicode() and 0x20 in table.cmap:
            table.cmap[ord("m")] = table.cmap[0x20]
    font.save(OUT)
    print(f"{OUT}: {OUT.stat().st_size // 1024} KiB")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else SOURCE)
