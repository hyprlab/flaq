#!/usr/bin/env bash
# Build the desktop app's Windows installer from the release tag, on a
# Windows machine over ssh, as build-desktop.sh builds the AppImage: the
# file attached to the release is exactly what was tagged.
#
#   WIN_HOST=user@host tools/build-windows.sh 1.2.0
#
# The machine needs OpenSSH, Rust with the MSVC tools and WiX 5 on its PATH
# (docs/DESKTOP.md). It leaves clients/desktop/dist/Flaq-1.2.0-x86_64.msi and
# publishes nothing, so run it before pushing the tag.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="${1:?usage: WIN_HOST=user@host tools/build-windows.sh X.Y.Z}"
HOST="${WIN_HOST:?WIN_HOST names the Windows machine, such as user@host}"
TAG="v$VERSION"
MSI="Flaq-$VERSION-x86_64.msi"
git rev-parse -q --verify "refs/tags/$TAG" >/dev/null || { echo "There is no tag $TAG." >&2; exit 1; }
source tools/desktop-parts.sh
OUT=clients/desktop/dist
# One target directory across releases, so each build compiles only what changed.
DIR="C:/flaq-release/$TAG"
win() { ssh "$HOST" "powershell -NoProfile -ExecutionPolicy Bypass -Command \"$1\""; }

win "Remove-Item -Recurse -Force $DIR -ErrorAction SilentlyContinue; New-Item -ItemType Directory -Force $DIR | Out-Null"
git archive "$TAG" "${PARTS[@]}" | ssh "$HOST" "tar -xf - -C $DIR"
win "\$env:CARGO_TARGET_DIR = 'C:/flaq-release/target'; & $DIR/clients/desktop/packaging/windows/build-msi.ps1"
mkdir -p $OUT
scp -q "$HOST:$DIR/$OUT/$MSI" $OUT/
win "Remove-Item -Recurse -Force $DIR"
echo "$OUT/$MSI"
