"""Build server/flaq/static/emoji/emoji.json, the emoji the picker offers and the
:shortcodes: messages may use. A development tool, run by hand when the data
should move to a newer Unicode release; its output is checked in.

    .venv/bin/python tools/emoji-data.py [--test-file emoji-test.txt]

Sources:
- Unicode's emoji-test.txt: every emoji in keyboard order, with its group
  and name. Fetched from unicode.org, or read from --test-file.
- The `emoji` package (server/requirements-dev.txt): GitHub and Slack style
  shortcodes (thumbsup, +1, tada, white_check_mark).
- CLDR's English annotations: search keywords ("happy", "lol"). Optional:
  without them, the words of each emoji's Unicode subgroup are used.

Output, kept compact (arrays rather than objects):

    {"version": "<emoji version>",
     "groups": [[id, label, [[char, name, [shortcode, ...], "keywords"], ...]], ...]}

Skin tone variants are left out: the picker offers the default (yellow) form.
Emoji newer than MAX_VERSION are left out, since common system fonts can't
draw them yet.
"""

import argparse
import json
import re
import sys
import unicodedata
from pathlib import Path

import emoji
import requests

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "server" / "flaq" / "static" / "emoji" / "emoji.json"
TEST_URL = "https://unicode.org/Public/emoji/latest/emoji-test.txt"
CLDR_URL = (
    "https://raw.githubusercontent.com/unicode-org/cldr-json/main/cldr-json/"
    "cldr-annotations-full/annotations/en/annotations.json"
)
MAX_VERSION = 15.1

# Unicode group -> (id, label) of the picker's category, Slack's way: faces
# and people share a tab. "Component" (bare skin tones, hair) has none.
GROUPS = {
    "Smileys & Emotion": ("people", "Smileys & People"),
    "People & Body": ("people", "Smileys & People"),
    "Animals & Nature": ("nature", "Animals & Nature"),
    "Food & Drink": ("food", "Food & Drink"),
    "Activities": ("activity", "Activity"),
    "Travel & Places": ("travel", "Travel & Places"),
    "Objects": ("objects", "Objects"),
    "Symbols": ("symbols", "Symbols"),
    "Flags": ("flags", "Flags"),
}

LINE_RE = re.compile(r"^([0-9A-F ]+?)\s*;\s*fully-qualified\s*#\s*(\S+)\s+E(\d+\.\d+)\s+(.+)$")
SKIN_TONES = {chr(c) for c in range(0x1F3FB, 0x1F400)}
REGIONAL_A = 0x1F1E6


def fetch(url: str) -> str | None:
    try:
        resp = requests.get(url, timeout=30)
        resp.raise_for_status()
        return resp.text
    except requests.RequestException as err:
        print(f"Could not fetch {url}: {err}", file=sys.stderr)
        return None


def parse_test_file(text: str) -> list[dict]:
    """Fully-qualified emoji, in order, with their group and subgroup."""
    rows, group, subgroup = [], None, ""
    for line in text.splitlines():
        if line.startswith("# group:"):
            group = line.split(":", 1)[1].strip()
        elif line.startswith("# subgroup:"):
            subgroup = line.split(":", 1)[1].strip()
        else:
            match = LINE_RE.match(line)
            if match and group in GROUPS:
                char, version, name = match.group(2), float(match.group(3)), match.group(4)
                rows.append({"char": char, "version": version, "name": name, "group": group, "sub": subgroup})
    return rows


def slug(text: str) -> str:
    """A shortcode as people type it: lower case ASCII, words joined by _."""
    text = unicodedata.normalize("NFKD", text).encode("ascii", "ignore").decode().lower()
    text = re.sub(r"[^a-z0-9_+-]+", "_", text)
    return re.sub(r"_+", "_", text).strip("_")


def package_entry(char: str) -> dict:
    data = emoji.EMOJI_DATA
    return data.get(char) or data.get(char.replace("\ufe0f", "")) or {}


def flag_code(char: str) -> str | None:
    """flag-us for a country flag made of two regional indicators."""
    points = [ord(c) - REGIONAL_A for c in char]
    if len(points) == 2 and all(0 <= p < 26 for p in points):
        return "flag-" + "".join(chr(ord("a") + p) for p in points)
    return None


def shortcodes(row: dict) -> list[str]:
    """Slack's flag-xx and the GitHub/Slack aliases first (the first is the one
    shown), then the CLDR-style name."""
    entry = package_entry(row["char"])
    names = [flag_code(row["char"]) or ""] + [a.strip(":") for a in entry.get("alias", []) if a[1] != "_"]
    names.append(entry["en"].strip(":") if entry else row["name"])
    seen = []
    for name in map(slug, names):
        if name and name not in seen:
            seen.append(name)
    return seen


def keywords(row: dict, cldr: dict) -> str:
    """Search words not already in the name: CLDR's, or the subgroup's."""
    note = cldr.get(row["char"].replace("\ufe0f", "")) or cldr.get(row["char"]) or {}
    words = note.get("default") or re.split(r"[-\s]+", row["sub"])
    have = set(row["name"].lower().split())
    out = []
    for word in (w.lower() for w in words):
        if word and word not in have and word not in out:
            out.append(word)
    return " ".join(out)


def keep(row: dict) -> bool:
    return row["version"] <= MAX_VERSION and not SKIN_TONES & set(row["char"])


def build(rows: list[dict], cldr: dict) -> dict:
    groups, taken = {}, set()
    for row in filter(keep, rows):
        codes = [c for c in shortcodes(row) if c not in taken]
        if not codes:
            continue
        taken.update(codes)
        gid, label = GROUPS[row["group"]]
        groups.setdefault(gid, [gid, label, []])[2].append(
            [row["char"], row["name"], codes, keywords(row, cldr)]
        )
    version = max(r["version"] for r in rows if keep(r))
    return {"version": str(version), "groups": list(groups.values())}


def load_cldr() -> dict:
    text = fetch(CLDR_URL)
    if not text:
        print("Keywords fall back to Unicode subgroups.", file=sys.stderr)
        return {}
    return json.loads(text)["annotations"]["annotations"]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--test-file", type=Path, help="a local copy of emoji-test.txt")
    args = parser.parse_args()
    text = args.test_file.read_text(encoding="utf-8") if args.test_file else fetch(TEST_URL)
    if not text:
        print("Pass --test-file with a copy of emoji-test.txt.", file=sys.stderr)
        return 1
    data = build(parse_test_file(text), load_cldr())
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(data, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf-8")
    count = sum(len(g[2]) for g in data["groups"])
    print(f"Wrote {count} emoji in {len(data['groups'])} groups to {OUT.relative_to(ROOT)}.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
