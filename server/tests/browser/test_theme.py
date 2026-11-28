"""Light, dark and system themes on the browser's pages, set before the
first paint: the admin's own choice (set in the apps, kept on the account),
or the system's."""

import pytest

THEME_AT_BODY = """
window.__themeAtBody = "unset";
new MutationObserver(function (records, observer) {
  if (document.body) {
    window.__themeAtBody = document.documentElement.getAttribute("data-theme");
    observer.disconnect();
  }
}).observe(document, { childList: true, subtree: true });
"""


@pytest.mark.parametrize(
    "pref, scheme, expected",
    [
        ("system", "dark", "dark"),
        ("system", "light", "light"),
        ("dark", "light", "dark"),
        ("light", "dark", "light"),
    ],
)
def test_the_admins_theme_is_set_before_the_body_exists(new_page, api, pref, scheme, expected):
    api.send("PATCH", "/api/v1/me", {"theme": pref})
    page = new_page(api, color_scheme=scheme)
    page.add_init_script(THEME_AT_BODY)
    page.goto("/admin")
    assert page.evaluate("window.__themeAtBody") == expected


@pytest.mark.parametrize("path", ["/admin/login", "/setup"])
def test_signed_out_pages_follow_the_system(new_page, server, path):
    if path == "/admin/login":
        from .conftest import Api

        Api(server).setup()
    page = new_page(color_scheme="dark")
    page.add_init_script(THEME_AT_BODY)
    page.goto(path)
    assert page.evaluate("window.__themeAtBody") == "dark"
