# Which part of the repository a path belongs to, for the release tools and
# CI to source. Each part is released on its own version line, so a commit
# counts toward the parts whose paths it touches:
#
#   desktop  clients/desktop/, the core it is built on, docs/DESKTOP.md, and
#            the Cargo workspace's own files
#   server   server/ and everything not owned by another part (docs, tools)
#
# The encryption reference (tools/flaqcrypto.py, tools/crypto-vectors.py)
# belongs to the server and is what the desktop core is checked against, so
# CI checks both when it changes (ci-parts.sh).
PART_DESKTOP='^(clients/desktop/|crates/flaq-core/|docs/DESKTOP\.md$|Cargo\.(toml|lock)$|rustfmt\.toml$)'
PART_CRYPTO='^tools/(flaqcrypto\.py|crypto-vectors\.py)$'
# Server files the desktop app builds in: CI checks it when they change.
PART_DESKTOP_USES='^server/flaq/static/emoji/emoji\.json$'
# Everything owned by a part other than the server.
PART_NOT_SERVER="$PART_DESKTOP"
