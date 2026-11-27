#!/usr/bin/env bash
# Check and build the desktop app's AppImage from its release tag, not the
# working tree, so the file attached to the release is exactly what was
# tagged and what passed tools/check.sh desktop.
#
#   tools/build-desktop.sh 0.2.0                          # here: podman or docker
#   BUILD_HOST=user@host tools/build-desktop.sh 0.2.0     # on a Linux machine, over ssh
#
# The machine needs Rust, podman or docker, and python3 with cryptography for
# the reference. It leaves desktop/dist/Flaq-0.2.0-x86_64.AppImage and
# publishes nothing, so run it before pushing the tag.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="${1:?usage: tools/build-desktop.sh X.Y.Z}"
TAG="desktop-v$VERSION"
APPIMAGE="Flaq-$VERSION-x86_64.AppImage"
git rev-parse -q --verify "refs/tags/$TAG" >/dev/null || { echo "There is no tag $TAG." >&2; exit 1; }
INIT=$(git ls-tree --name-only "$TAG" -- */__init__.py | grep -vE '^(tests|tools)/' | head -1)
# One target directory across releases, so each check builds only what changed.
BUILD='PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="$HOME/.cache/flaq-release-target" tools/check.sh desktop && desktop/packaging/linux/build-appimage.sh'
mkdir -p desktop/dist

if [ -n "${BUILD_HOST:-}" ]; then
    dir="flaq-release/$TAG"
    git archive "$TAG" desktop tools "$INIT" | ssh "$BUILD_HOST" \
        "rm -rf ~/$dir && mkdir -p ~/$dir && tar -x -C ~/$dir && cd ~/$dir && $BUILD"
    scp -q "$BUILD_HOST:$dir/desktop/dist/$APPIMAGE" desktop/dist/
    ssh "$BUILD_HOST" "rm -rf ~/$dir"
else
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT
    git archive "$TAG" desktop tools "$INIT" | tar -x -C "$work"
    (cd "$work" && sh -c "$BUILD")
    cp "$work/desktop/dist/$APPIMAGE" desktop/dist/
fi
echo "desktop/dist/$APPIMAGE"
