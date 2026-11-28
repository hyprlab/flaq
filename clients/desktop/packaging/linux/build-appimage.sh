#!/bin/sh
# Builds Flaq-<version>-x86_64.AppImage in clients/desktop/dist, inside the
# Ubuntu 22.04 container (Containerfile), with podman or docker.
#
#   clients/desktop/packaging/linux/build-appimage.sh
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
DESKTOP="$(cd "$HERE/../.." && pwd)"
# The Cargo workspace is the repository root.
REPO="$(cd "$DESKTOP/../.." && pwd)"
ENGINE="$(command -v podman || command -v docker)"
IMAGE=flaq-desktop-build:ubuntu22.04
# Flaq's version: the workspace's, which every crate takes (tools/version.py).
VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$REPO/Cargo.toml")"

"$ENGINE" build -q -t "$IMAGE" -f "$HERE/Containerfile" "$HERE" >/dev/null
mkdir -p "$DESKTOP/dist"
# The registry and target directory are volumes, so rebuilds are quick and
# the host's own target/ is left alone.
"$ENGINE" run --rm \
  -v "$REPO:/src:Z" \
  -v flaq-cargo-registry:/root/.cargo/registry \
  -v flaq-target-ubuntu22:/target \
  -e CARGO_TARGET_DIR=/target \
  -e VERSION="$VERSION" \
  "$IMAGE" sh /src/clients/desktop/packaging/linux/appdir.sh
echo "$DESKTOP/dist/Flaq-$VERSION-x86_64.AppImage"
