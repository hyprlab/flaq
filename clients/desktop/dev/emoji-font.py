#!/usr/bin/env python3
"""Make the Linux build's emoji font, assets/linux/FlaqEmoji.ttf.

    .venv/bin/python clients/desktop/dev/emoji-font.py [SOURCE.ttf]

Messages draw emoji as pictures (emoji-images.py), but a text box can only
draw from a font. On Linux GPUI paints color-bitmap fonts (CBDT) and not
the COLRv1 Noto Color Emoji many systems ship, so the Linux build carries
this one and names it as the fallback after Inter (assets.rs); Windows has
Segoe UI Emoji. The source is Noto Color Emoji in its color-bitmap form, as
Ubuntu's fonts-noto-color-emoji ships it (the default SOURCE), the same the
pictures come from, under the SIL Open Font License 1.1
(assets/OFL-emoji.txt), which allows this. Its family is renamed
"Flaq Emoji", so a system font of the old name never stands in for it. The
PostScript name stays "NotoColorEmoji", since GPUI draws a font's glyphs in
color only for that name. And "m" is mapped to the space's glyph: GPUI
loads no family by name, fallbacks included, without an "m" to measure (the
app gives this family emoji only, so it never draws one).
Needs fontTools; run it again only to update the font.
"""

import sys
from pathlib import Path

from fontTools.ttLib import TTFont

SOURCE = "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf"
OUT = Path(__file__).resolve().parents[1] / "assets" / "linux" / "FlaqEmoji.ttf"
NAMES = {1: "Flaq Emoji", 3: "Flaq Emoji", 4: "Flaq Emoji", 16: "Flaq Emoji"}


def main(source: str) -> None:
    font = TTFont(source)
    if "CBDT" not in font:
        sys.exit(f"{source} has no color bitmaps (CBDT); GPUI can't paint any other kind on Linux")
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
