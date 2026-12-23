"""Another app at the same address: browsers share cookies between a host's
ports, so this one's sign-in needs cookies no other app sets."""


def test_each_install_names_its_own_cookies(app):
    from flaq.config import _cookie_name

    key = app.config["SECRET_KEY"]
    assert app.config["SESSION_COOKIE_NAME"] == _cookie_name("session", key)
    assert app.config["REMEMBER_COOKIE_NAME"] == _cookie_name("remember", key)
    assert _cookie_name("session", key) != _cookie_name("session", "another key")


def test_another_apps_cookies_sign_nobody_out(client, admin):
    client.set_cookie("session", "another-app")
    client.set_cookie("remember_token", "another-app")
    assert client.get("/admin").status_code == 200
    assert client.get_cookie("session").value == "another-app"
    assert client.get_cookie("remember_token").value == "another-app"
