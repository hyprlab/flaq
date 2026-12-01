#!/usr/bin/env python3
"""Make the desktop app's emoji pictures, assets/emoji.pack.

    .venv/bin/python clients/desktop/dev/emoji-images.py [SOURCE.ttf]

The app draws every emoji as a picture rather than from a font: GPUI paints
color glyphs from color-bitmap fonts (CBDT) on Linux but only COLR fonts on
Windows, so no one font draws on both, and a picture is the same on every
system. They come from Noto Color Emoji in its color-bitmap form, as
Ubuntu's fonts-noto-color-emoji ships it (the default SOURCE), under the
SIL Open Font License 1.1 (assets/OFL-emoji.txt). Each emoji of the list
the server checks shortcodes against (server/flaq/static/emoji/emoji.json),
with its skin tones where it has them, is shaped with HarfBuzz to the one
glyph the font draws it with, whose bitmap is saved 64 pixels wide as WebP,
named by its code points in hex without U+FE0F (emoji.rs reads them so).
They go into one file rather than thousands: a little-endian u32, the
length of a JSON index of {name: [offset, length]}, the index, then the
pictures one after another (assets.rs serves them as emoji/NAME.webp).

Needs fontTools, uharfbuzz and Pillow; run it again only to update them.
"""

import io
import json
import sys
from pathlib import Path

import uharfbuzz as hb
from fontTools.ttLib import TTFont
from PIL import Image

SOURCE = "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf"
DESKTOP = Path(__file__).resolve().parents[1]
OUT = DESKTOP / "assets" / "emoji.pack"
LIST = DESKTOP.parents[1] / "server" / "flaq" / "static" / "emoji" / "emoji.json"
TONES = [chr(c) for c in range(0x1F3FB, 0x1F400)]
WIDTH = 64


def name_of(emoji: str) -> str:
    return "-".join(f"{ord(c):x}" for c in emoji if c != "\ufe0f")


def main() -> None:
    source = sys.argv[1] if len(sys.argv) > 1 else SOURCE
    font = TTFont(source)
    shaper = hb.Font(hb.Face(hb.Blob.from_file_path(source)))
    strike, order = font["CBDT"].strikeData[0], font.getGlyphOrder()

    def glyph(text: str) -> str | None:
        buf = hb.Buffer()
        buf.add_str(text)
        buf.guess_segment_properties()
        hb.shape(shaper, buf)
        found = buf.glyph_infos
        name = order[found[0].codepoint] if len(found) == 1 else None
        return name if name in strike else None

    groups = json.loads(LIST.read_text(encoding="utf-8"))["groups"]
    emoji = [item[0] for group in groups for item in group[2]]
    index, blob = {}, bytearray()
    for base in emoji:
        plain = glyph(base)
        toned = [base[0] + tone + base[1:] for tone in TONES]
        for text in [base, *toned]:
            name = glyph(text)
            if name is None or (text != base and name == plain):
                continue
            image = Image.open(io.BytesIO(strike[name].imageData)).convert("RGBA")
            image = image.resize((WIDTH, round(WIDTH * image.height / image.width)), Image.LANCZOS)
            out = io.BytesIO()
            image.save(out, "WEBP", quality=88, method=6)
            index[name_of(text)] = [len(blob), len(out.getvalue())]
            blob += out.getvalue()
    head = json.dumps(index, separators=(",", ":"), sort_keys=True).encode()
    OUT.write_bytes(len(head).to_bytes(4, "little") + head + bytes(blob))
    print(f"{len(index)} emoji, {OUT.stat().st_size // 1024} KB, in {OUT}")


if __name__ == "__main__":
    main()
