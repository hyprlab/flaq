#!/usr/bin/env python3
"""Flaq's translation catalogs (docs/TRANSLATING.md): one template per part,
locale/<domain>.pot, and a translation per language,
locale/<lang>/LC_MESSAGES/<domain>.po.

    tools/i18n.py extract            write the .pot files from the code
    tools/i18n.py check              fail if a .pot is behind the code (CI)
    tools/i18n.py init LANG          start LANG's .po files from the templates
    tools/i18n.py update             bring every .po up to its template
    tools/i18n.py markdown [DOMAIN]  the templates as Markdown, to read the wording

The text is found where the code marks it: _() and N_() and ngettext() in
the server's Python, templates and JavaScript; tr!(), trn!() and tr_noop!()
in Rust. A comment starting "Translators:" just above is kept for them.
"""

import io
import re
import sys
from pathlib import Path

from babel.messages.catalog import Catalog
from babel.messages.extract import extract_from_file
from babel.messages.pofile import read_po, write_po

ROOT = Path(__file__).resolve().parent.parent
LOCALE = ROOT / "locale"
KEYWORDS = {"_": None, "N_": None, "gettext": None, "ngettext": (1, 2)}
COMMENTS = ["Translators:"]

# Each part's catalog: where its text is, read with which extractor.
DOMAINS = {
    "server": [
        ("server/flaq/**/*.py", "python"),
        ("server/flaq/templates/**/*.html", "jinja2.ext:babel_extract"),
        ("server/flaq/static/js/*.js", "javascript"),
    ],
    "desktop": [
        ("clients/desktop/src/**/*.rs", "rust"),
        ("crates/flaq-core/src/**/*.rs", "rust"),
    ],
    "connect": [
        ("connect/src/**/*.rs", "rust"),
        ("connect/src/**/*.html", "jinja2.ext:babel_extract"),
        ("connect/src/**/*.js", "javascript"),
        # The console shares these with the server's (connect/src/console/assets.rs).
        ("server/flaq/static/js/api.js", "javascript"),
        ("server/flaq/static/js/toast.js", "javascript"),
        ("server/flaq/static/js/e2e-form.js", "javascript"),
        ("server/flaq/static/js/reset.js", "javascript"),
    ],
}

RUST_MACRO = re.compile(r"\b(trn|tr_noop|tr)!\s*\(")
RUST_STRING = re.compile(r'r(#*)"(.*?)"\1|"((?:\\.|[^"\\])*)"', re.S)


def rust_unescape(text: str) -> str:
    text = re.sub(r"\\\n\s*", "", text)  # a line continuation
    escapes = {"n": "\n", "t": "\t", '"': '"', "\\": "\\", "'": "'", "0": "\0"}
    return re.sub(r"\\(.)", lambda m: escapes.get(m.group(1), m.group(0)), text)


def extract_rust(path: Path):
    """(line, keyword, message, comments) for each tr!, trn! and tr_noop!."""
    text = path.read_text(encoding="utf-8")
    lines = text.splitlines()
    for m in RUST_MACRO.finditer(text):
        line = text.count("\n", 0, m.start()) + 1
        prefix = text[text.rfind("\n", 0, m.start()) + 1 : m.start()]
        if "//" in prefix:
            continue  # in a comment, such as this crate's own docs
        literals = []
        at = m.end()
        for s in RUST_STRING.finditer(text, at):
            if text[at : s.start()].strip(" \t\n,") or len(literals) == (2 if m.group(1) == "trn" else 1):
                break
            literals.append(s.group(2) if s.group(2) is not None else rust_unescape(s.group(3)))
            at = s.end()
        if not literals:
            continue
        above = []
        for prev in reversed(lines[: line - 1]):
            stripped = prev.strip()
            if not stripped.startswith("//"):
                break
            above.insert(0, stripped.lstrip("/ ").strip())
        comments = [c.removeprefix("Translators:").strip() for c in above if c.startswith("Translators:")]
        message = tuple(literals) if m.group(1) == "trn" else literals[0]
        yield line, m.group(1), message, comments


def files(pattern: str):
    return sorted(p for p in ROOT.glob(pattern) if p.is_file())


def template(domain: str) -> Catalog:
    catalog = Catalog(
        project="Flaq",
        copyright_holder="Hyprlab",
        msgid_bugs_address="https://github.com/hyprlab/flaq/issues",
        fuzzy=False,
    )
    for pattern, method in DOMAINS[domain]:
        for path in files(pattern):
            rel = str(path.relative_to(ROOT))
            if method == "rust":
                found = extract_rust(path)
            else:
                options = {"extensions": "jinja2.ext.i18n"} if "jinja2" in method else {}
                found = extract_from_file(method, path, KEYWORDS, COMMENTS, options, strip_comment_tags=True)
                found = ((line, None, msg, comments) for line, msg, comments, _ in found)
            for line, _, message, comments in found:
                if not message or (isinstance(message, tuple) and not all(message)):
                    continue
                catalog.add(message, locations=[(rel, line)], auto_comments=comments)
    return catalog


def render(catalog: Catalog) -> str:
    out = io.BytesIO()
    write_po(out, catalog, width=100, sort_by_file=False)
    return out.getvalue().decode()


def without_date(text: str) -> str:
    return re.sub(r'^"POT-Creation-Date: .*\\n"\n', "", text, flags=re.M)


def behind(domain: str) -> str | None:
    """The template `domain` should have, if the one in locale/ isn't it."""
    path = LOCALE / f"{domain}.pot"
    new = render(template(domain))
    current = path.read_text(encoding="utf-8") if path.exists() else ""
    return new if without_date(current) != without_date(new) else None


def extract() -> int:
    LOCALE.mkdir(exist_ok=True)
    for domain in DOMAINS:
        if (new := behind(domain)) is not None:
            (LOCALE / f"{domain}.pot").write_text(new, encoding="utf-8")
            print(f"wrote locale/{domain}.pot")
    return 0


def check() -> int:
    stale = [domain for domain in DOMAINS if behind(domain) is not None]
    for domain in stale:
        print(
            f"i18n: locale/{domain}.pot is behind the code. Run: python3 tools/i18n.py extract",
            file=sys.stderr,
        )
    return 1 if stale else 0


def read(path: Path, locale: str | None = None) -> Catalog:
    with path.open("rb") as f:
        return read_po(f, locale=locale)


def write(path: Path, catalog: Catalog) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("wb") as f:
        write_po(f, catalog, width=100, sort_by_file=False, omit_header=False)


def init(lang: str) -> int:
    for domain in DOMAINS:
        target = LOCALE / lang / "LC_MESSAGES" / f"{domain}.po"
        if target.exists():
            print(f"{target.relative_to(ROOT)} exists already; tools/i18n.py update keeps it current")
            continue
        catalog = read(LOCALE / f"{domain}.pot", locale=lang)
        catalog.locale = lang
        catalog.revision_date = catalog.creation_date
        write(target, catalog)
        print(f"wrote {target.relative_to(ROOT)}")
    return 0


def update() -> int:
    for po in sorted(LOCALE.glob("*/LC_MESSAGES/*.po")):
        lang, domain = po.parent.parent.name, po.stem
        catalog = read(po, locale=lang)
        catalog.update(read(LOCALE / f"{domain}.pot"))
        write(po, catalog)
        print(f"updated {po.relative_to(ROOT)}")
    return 0


TITLES = {"desktop": "The desktop app", "server": "The Messaging Server", "connect": "Flaq Connect"}


def markdown(domains: list[str]) -> int:
    """The templates as one document to read and change the English in."""
    print("# Flaq's wording\n")
    print("Every message in the translation templates (`locale/*.pot`). Change the text after each `>` and")
    print("keep the id line above it, which says which message it is and where the code uses it. A line")
    print("in *italics* is a note for translators. `%(name)s` and `{name}` are filled in when the message")
    print("is shown: keep them, moving them within the sentence if you like. Two `>` lines are a plural,")
    print("the first for one and the second for more.\n")
    for domain in domains:
        print(f"## {TITLES[domain]} (`locale/{domain}.pot`)\n")
        markdown_domain(domain)
    return 0


def markdown_domain(domain: str) -> None:
    file = None
    for n, message in enumerate((m for m in read(LOCALE / f"{domain}.pot") if m.id), 1):
        where = message.locations[0][0] if message.locations else ""
        if where != file:
            file = where
            print(f"### `{file}`\n")
        lines = ", ".join(str(line) for path, line in message.locations if path == file)
        others = sorted({path for path, _ in message.locations if path != file})
        also = f" (also in {', '.join(others)})" if others else ""
        print(f"`{domain}-{n:04d}` · line {lines}{also}")
        for comment in message.auto_comments:
            print(f"*{comment}*  ")
        for text in message.id if isinstance(message.id, tuple) else (message.id,):
            print("> " + text.replace("\n", "⏎"))
        print()


def main(argv: list[str]) -> int:
    match argv:
        case ["extract"]:
            return extract()
        case ["check"]:
            return check()
        case ["init", lang]:
            return init(lang)
        case ["update"]:
            return update()
        case ["markdown", *domains] if all(d in DOMAINS for d in domains):
            return markdown(domains or list(DOMAINS))
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
