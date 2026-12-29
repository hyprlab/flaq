"""Static files reach the browser versioned, so a redeploy is never served
from a stale cache. The JavaScript modules import each other by relative
paths, which carry no version; the import map in base.html adds it."""

import json
import os
import re
from pathlib import Path

import pytest

JS = Path(__file__).resolve().parent.parent / "flaq" / "static" / "js"
# The specifier of every import "x", import ... from "x", export ... from "x",
# and dynamic import("x").
SPECIFIER = re.compile(
    r"""^\s*import\s*["']([^"']+)["']"""
    r"""|^\s*(?:import|export)\b[^;"']*?\bfrom\s*["']([^"']+)["']"""
    r"""|\bimport\(\s*["']([^"']+)["']""",
    re.M,
)


def page(client, path):
    html = client.get(path).data.decode()
    import_map = json.loads(re.search(r'<script type="importmap">(.*?)</script>', html, re.S).group(1))
    preloads = re.findall(r'<link rel="modulepreload" href="([^"]+)">', html)
    entries = re.findall(r'<script type="module" src="([^"]+)"></script>', html)
    return import_map["imports"], preloads, entries


def versioned(name: str) -> str:
    return f"/static/js/{name}?v={int(os.path.getmtime(JS / name))}"


def imports_of(name: str) -> list[str]:
    text = (JS / name).read_text(encoding="utf-8")
    return [next(g for g in groups if g) for groups in SPECIFIER.findall(text)]


def test_every_import_is_a_relative_path_to_a_module_here():
    for module in JS.glob("*.js"):
        for spec in imports_of(module.name):
            assert re.fullmatch(r"\./[\w-]+\.js", spec), f"{module.name} imports {spec!r}"
            assert (JS / spec[2:]).exists(), f"{module.name} imports {spec}, which is missing"


ENTRIES = {"/setup": "wizard.js", "/admin/login": "e2e-auth.js", "/admin": "admin.js"}
# The pages a link opens: an emailed one, which test_mail.py loads, and an
# invite link's, which test_invites.py loads.
LINKED = ("reset.js", "invite.js")


def reachable_from(entry: str) -> list[str]:
    found, queue = [], [entry]
    while queue:
        name = queue.pop(0)
        if name not in found:
            found.append(name)
            queue += [spec[2:] for spec in imports_of(name)]
    return found


@pytest.mark.parametrize("path", ENTRIES)
def test_each_page_loads_its_own_entry_and_what_it_imports(request, client, csrf, path):
    if path != "/setup":
        request.getfixturevalue("admin")
    if path == "/admin/login":
        client.post("/admin/logout", headers={"X-CSRF": csrf})
    mapping, preloads, entries = page(client, path)
    modules = reachable_from(ENTRIES[path])
    # In the console, the UI kit's popover too, for the sidebar's sign-out question.
    popover = f"/static/ui/js/popover.js?v={int(os.path.getmtime(JS.parent / 'ui/js/popover.js'))}"
    console = [popover] if ENTRIES[path] == "admin.js" else []
    assert entries == [*console, versioned(ENTRIES[path])]
    assert sorted(preloads) == sorted(versioned(name) for name in modules)
    assert mapping == {f"/static/js/{m.name}": versioned(m.name) for m in JS.glob("*.js")}


def test_every_module_is_some_pages(client):
    """A module no page reaches is dead code."""
    used = {name for entry in (*ENTRIES.values(), *LINKED) for name in reachable_from(entry)}
    assert sorted(m.name for m in JS.glob("*.js")) == sorted(used)


def test_a_page_without_an_entry_runs_no_script(client, admin):
    html = client.get("/").data.decode()
    assert '<script type="module"' not in html and "importmap" not in html


def test_stylesheets_and_images_are_versioned(client, csrf, admin):
    html = client.get("/admin").data.decode()
    for url in re.findall(r'(?:href|src)="(/static/[^"]+)"', html):
        assert re.search(r"\?v=\d+$", url), url


@pytest.mark.parametrize("query", ["", "?v=1", "?v=nope", "CURRENT"])
def test_static_files_are_revalidated_on_every_use(client, query):
    url = versioned("api.js") if query == "CURRENT" else "/static/js/api.js" + query
    resp = client.get(url)
    assert resp.status_code == 200 and resp.headers["Cache-Control"] == "no-cache"


def test_a_missing_module_does_not_break_the_page(app, client, csrf, admin, monkeypatch):
    from flaq import templating

    real = templating.IMPORT_RE

    class WithAGhost:
        def findall(self, text):
            return real.findall(text) + ["ghost.js"]

    monkeypatch.setattr(templating, "IMPORT_RE", WithAGhost())
    templating._js_assets.cache_clear()
    assert client.get("/admin").status_code == 200
    templating._js_assets.cache_clear()
