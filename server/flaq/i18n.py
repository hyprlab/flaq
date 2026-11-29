"""The server's translations (docs/TRANSLATING.md): its catalog is
locale/<lang>/LC_MESSAGES/server.po, one per language, and its template
locale/server.pot, which tools/i18n.py writes from the text marked here.

  _("Saved")                          the asker's language, for this request
  _("Hello %(name)s") % {"name": n}   placeholders are filled after translating
  ngettext("%(n)s file", "%(n)s files", n) % {"n": n}
  N_("Saved")                         marks text kept in a constant; _() it where used

The language is the best match for the request's Accept-Language among the
catalogs there are: a browser sends its own, and the apps send the system's,
so the messages the apps show come back in it. Outside a request, English.
Templates use the same _() and ngettext() (Jinja's i18n extension); the
browser pages' scripts get the catalog with the page (js_catalog, i18n.js).
"""

import gettext as stdlib
import io
from functools import lru_cache
from pathlib import Path

from babel.messages.mofile import write_mo
from babel.messages.pofile import read_po
from babel.support import Translations
from flask import Flask, g, has_request_context, request

DOMAIN = "server"
_HERE = Path(__file__).resolve().parent
# In the image locale/ sits beside the package; in the repository, at its root.
LOCALE = next(
    (p for p in (_HERE.parent / "locale", _HERE.parent.parent / "locale") if p.is_dir()), _HERE.parent
)


@lru_cache(maxsize=1)
def catalogs() -> dict[str, Translations]:
    """Each language's translations, read once from its .po."""
    found = {}
    for po in sorted(LOCALE.glob(f"*/LC_MESSAGES/{DOMAIN}.po")):
        lang = po.parent.parent.name
        with po.open("rb") as f:
            catalog = read_po(f, locale=lang)
        compiled = io.BytesIO()
        write_mo(compiled, catalog, use_fuzzy=False)
        compiled.seek(0)
        found[lang] = Translations(compiled, domain=DOMAIN)
    return found


def normalize(tag: str) -> str:
    """de-DE, de_de or de_DE.UTF-8 as de_DE, the way locale/ names them."""
    tag = tag.split(".")[0].split("@")[0].strip().replace("-", "_")
    lang, _, region = tag.partition("_")
    return f"{lang.lower()}_{region.upper()}" if region else lang.lower()


def pick(available: list[str], wanted: str) -> str | None:
    """`wanted` itself, or its language without the region, if on offer."""
    base = wanted.split("_")[0]
    return wanted if wanted in available else base if base in available else None


def language() -> str:
    """The language this request is answered in."""
    if not has_request_context():
        return "en"
    if "language" not in g:
        available = ["en", *catalogs()]
        asked = (normalize(tag) for tag, q in request.accept_languages if q > 0)
        g.language = next((found for tag in asked if (found := pick(available, tag))), "en")
    return g.language


def _translations() -> stdlib.NullTranslations:
    return catalogs().get(language()) or stdlib.NullTranslations()


def _(text: str) -> str:
    return _translations().gettext(text)


def ngettext(one: str, other: str, n: int) -> str:
    return _translations().ngettext(one, other, n)


def N_(text: str) -> str:
    """Marks `text` for the catalog without translating it yet."""
    return text


def js_catalog() -> dict:
    """The page's language for its scripts (static/js/i18n.js): every
    translated message, and the rule that picks a plural form."""
    translations = catalogs().get(language())
    if translations is None:
        return {}
    messages, plurals = {}, {}
    for key, value in translations._catalog.items():
        if isinstance(key, tuple):  # (msgid, form index) for a plural
            plurals.setdefault(key[0], {})[key[1]] = value
        elif key:
            messages[key] = value
    messages.update({msgid: [forms[i] for i in sorted(forms)] for msgid, forms in plurals.items()})
    plural = translations._info.get("plural-forms", "nplurals=2; plural=(n != 1);")
    return {"messages": messages, "plural": plural}


def init_app(app: Flask) -> None:
    app.jinja_env.add_extension("jinja2.ext.i18n")
    app.jinja_env.install_gettext_callables(gettext=_, ngettext=ngettext, newstyle=True)
    app.add_template_global(language)
    app.add_template_global(js_catalog)
