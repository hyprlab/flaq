"""The server's translations: each request answered in the best language
it asks for that has a catalog, English otherwise, for the pages, their
scripts and the messages the apps show."""

import pytest

from flaq import i18n

GERMAN = r"""msgid ""
msgstr ""
"Content-Type: text/plain; charset=UTF-8\n"
"Plural-Forms: nplurals=2; plural=(n != 1);\n"

msgid "Saved"
msgstr "Gespeichert"

msgid "%(n)s file"
msgid_plural "%(n)s files"
msgstr[0] "%(n)s Datei"
msgstr[1] "%(n)s Dateien"

#, fuzzy
msgid "Not sure"
msgstr "Nicht sicher"
"""


@pytest.fixture()
def german(tmp_path, monkeypatch):
    po = tmp_path / "de" / "LC_MESSAGES" / "server.po"
    po.parent.mkdir(parents=True)
    po.write_text(GERMAN, encoding="utf-8")
    monkeypatch.setattr(i18n, "LOCALE", tmp_path)
    i18n.catalogs.cache_clear()
    yield
    i18n.catalogs.cache_clear()


def test_tags_name_languages_the_way_locale_does():
    assert [i18n.normalize(t) for t in ("de-DE", "pt_br", "fr", "sr_RS@latin")] == [
        "de_DE",
        "pt_BR",
        "fr",
        "sr_RS",
    ]
    assert i18n.pick(["en", "de"], "de_AT") == "de"
    assert i18n.pick(["en", "pt_BR"], "pt_PT") is None


def test_a_request_gets_the_best_language_it_asks_for(app, german):
    with app.test_request_context(headers={"Accept-Language": "fr;q=1.0, de-AT;q=0.8, en;q=0.5"}):
        assert i18n.language() == "de"
        assert i18n._("Saved") == "Gespeichert"
        assert i18n._("Not sure") == "Not sure", "a fuzzy translation isn't used"
        assert i18n._("Something else") == "Something else"
        assert i18n.ngettext("%(n)s file", "%(n)s files", 3) % {"n": 3} == "3 Dateien"
        assert i18n.js_catalog()["messages"]["%(n)s file"] == ["%(n)s Datei", "%(n)s Dateien"]
    with app.test_request_context(headers={"Accept-Language": "ja"}):
        assert (i18n.language(), i18n._("Saved"), i18n.js_catalog()) == ("en", "Saved", {})
    with app.app_context():
        assert i18n._("Saved") == "Saved", "outside a request, English"


def test_a_page_says_its_language_and_carries_its_catalog(client, german):
    page = client.get("/", headers={"Accept-Language": "de"}, follow_redirects=True).get_data(as_text=True)
    assert '<html lang="de"' in page and 'id="i18n"' in page and "Gespeichert" in page
    english = client.get("/", follow_redirects=True).get_data(as_text=True)
    assert '<html lang="en"' in english and 'id="i18n"' not in english
