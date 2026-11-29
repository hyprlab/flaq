# Which part of the repository a path belongs to, for CI to source
# (ci-parts.sh), so a change is checked by the jobs for the parts it touches.
# Every part is released together, on one version (docs/RELEASING.md).
#
#   desktop  clients/desktop/, the crates it is built on (flaq-core,
#            flaq-proto, flaq-i18n), the Rust parts' catalogs (locale/
#            desktop and connect), docs/DESKTOP.md, and the workspace's files
#   connect  connect/, Flaq Connect
#   relay    relay/, Flaq Relay
#   server   server/, the gate shipped in its image (gate/), and everything
#            not owned by another part (docs, tools)
#
# The references (tools/flaqcrypto.py and tools/flaqproto.py, with their
# vectors tools) belong to the server and are what the Rust crates are
# checked against, so CI checks both when they change (ci-parts.sh).
PART_DESKTOP='^(clients/desktop/|crates/flaq-(core|proto|i18n)/|locale/([^/]+/LC_MESSAGES/)?(desktop|connect)\.pot?$|docs/DESKTOP\.md$|Cargo\.(toml|lock)$|rustfmt\.toml$)'
PART_CRYPTO='^tools/(flaqcrypto|flaqproto|crypto-vectors|proto-vectors)\.py$'
# Server files the Rust builds take in: the desktop app's emoji list, and
# the console look Connect shares (connect/src/console/assets.rs). CI checks
# the Rust when they change.
PART_DESKTOP_USES='^server/flaq/(static/(emoji/emoji\.json|css/|fonts/|img/icon-(64|128)\.png|js/(api|toast|i18n)\.js)|icons\.py)'
PART_CONNECT='^connect/'
PART_RELAY='^relay/'
# Everything owned by a part other than the server.
PART_NOT_SERVER="$PART_DESKTOP|$PART_CONNECT|$PART_RELAY"
