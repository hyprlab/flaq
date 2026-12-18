# What the desktop builds take from a release tag (sourced by
# build-desktop.sh and build-windows.sh): the Rust workspace with every
# member, the encryption reference and the formats it loads from the server
# (passports.py, kem.py, webhook_crypto.py), the server's __version__ file that check-docs reads,
# the emoji list the app's picker embeds, the translations, and the console
# look Connect builds in.
# shellcheck disable=SC2034
PARTS=(Cargo.toml Cargo.lock .cargo rustfmt.toml crates clients/desktop gate connect relay tools locale
    server/flaq/__init__.py server/flaq/passports.py server/flaq/kem.py server/flaq/webhook_crypto.py server/flaq/icons.py server/flaq/static/emoji/emoji.json
    server/flaq/static/css
    server/flaq/static/ui/fonts server/flaq/static/img server/flaq/static/js)
