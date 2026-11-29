#!/usr/bin/env bash
# Check the release's Rust (the desktop app, the gate, Connect, the relay)
# and build the desktop app's AppImage from the release tag, not the working
# tree, so the file attached to the release is exactly what was tagged and
# what passed tools/check.sh desktop.
#
#   tools/build-desktop.sh 1.2.0                          # here: podman or docker
#   BUILD_HOST=user@host tools/build-desktop.sh 1.2.0     # on a Linux machine, over ssh
#
# The machine needs Rust, podman or docker, and python3 with cryptography for
# the reference. It leaves clients/desktop/dist/Flaq-1.2.0-x86_64.AppImage and
# publishes nothing, so run it before pushing the tag.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="${1:?usage: tools/build-desktop.sh X.Y.Z}"
TAG="v$VERSION"
APPIMAGE="Flaq-$VERSION-x86_64.AppImage"
git rev-parse -q --verify "refs/tags/$TAG" >/dev/null || { echo "There is no tag $TAG." >&2; exit 1; }
# The Rust workspace with every member, the encryption reference and the
# account formats it loads from the server (passports.py), the server's
# __version__ file that check-docs reads, the emoji list the app's picker
# embeds, and the console look Connect builds in.
PARTS=(Cargo.toml Cargo.lock rustfmt.toml crates clients/desktop gate connect relay tools
    server/flaq/__init__.py server/flaq/passports.py server/flaq/icons.py server/flaq/static/emoji/emoji.json
    server/flaq/static/css
    server/flaq/static/fonts server/flaq/static/img server/flaq/static/js)
OUT=clients/desktop/dist
# One target directory across releases, so each check builds only what changed.
BUILD='PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$HOME/.cache/flaq-release-target" tools/check.sh desktop && clients/desktop/packaging/linux/build-appimage.sh'
mkdir -p $OUT

if [ -n "${BUILD_HOST:-}" ]; then
    dir="flaq-release/$TAG"
    git archive "$TAG" "${PARTS[@]}" | ssh "$BUILD_HOST" \
        "rm -rf ~/$dir && mkdir -p ~/$dir && tar -x -C ~/$dir && cd ~/$dir && $BUILD"
    scp -q "$BUILD_HOST:$dir/$OUT/$APPIMAGE" $OUT/
    ssh "$BUILD_HOST" "rm -rf ~/$dir"
else
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT
    git archive "$TAG" "${PARTS[@]}" | tar -x -C "$work"
    (cd "$work" && sh -c "$BUILD")
    cp "$work/$OUT/$APPIMAGE" $OUT/
fi
echo "$OUT/$APPIMAGE"
