# Which part of the repository a path belongs to, for the release tools and
# CI to source. Each part is released on its own version line, so a commit
# counts toward the parts whose paths it touches:
#
#   desktop  clients/desktop/, the crates it is built on (flaq-core,
#            flaq-proto), docs/DESKTOP.md, and the Cargo workspace's own files
#   connect  connect/, Flaq Connect, on its own connect-vX.Y.Z line
#   relay    relay/, Flaq Relay, on its own relay-vX.Y.Z line
#   server   server/, the gate shipped in its image (gate/), and everything
#            not owned by another part (docs, tools)
#
# The references (tools/flaqcrypto.py and tools/flaqproto.py, with their
# vectors tools) belong to the server and are what the Rust crates are
# checked against, so CI checks both when they change (ci-parts.sh).
PART_DESKTOP='^(clients/desktop/|crates/flaq-(core|proto)/|docs/DESKTOP\.md$|Cargo\.(toml|lock)$|rustfmt\.toml$)'
PART_CRYPTO='^tools/(flaqcrypto|flaqproto|crypto-vectors|proto-vectors)\.py$'
# Server files the desktop app builds in: CI checks it when they change.
PART_DESKTOP_USES='^server/flaq/static/emoji/emoji\.json$'
PART_CONNECT='^connect/'
PART_RELAY='^relay/'
# Everything owned by a part other than the server.
PART_NOT_SERVER="$PART_DESKTOP|$PART_CONNECT|$PART_RELAY"
