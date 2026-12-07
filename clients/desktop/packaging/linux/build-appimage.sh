#!/bin/sh
# Builds Flaq-<version>-<arch>.AppImage in clients/desktop/dist, inside the
# Ubuntu 22.04 container (Containerfile), with podman or docker. ARCH=aarch64
# builds the ARM one in the arm64 container: on an ARM machine, as the
# release's is (.github/workflows/arm.yml), or emulated elsewhere, slowly.
#
#   clients/desktop/packaging/linux/build-appimage.sh
#   ARCH=aarch64 clients/desktop/packaging/linux/build-appimage.sh
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
DESKTOP="$(cd "$HERE/../.." && pwd)"
# The Cargo workspace is the repository root.
REPO="$(cd "$DESKTOP/../.." && pwd)"
ENGINE="$(command -v podman || command -v docker)"
ARCH="${ARCH:-x86_64}"
case "$ARCH" in
  x86_64) PLATFORM=linux/amd64 SUFFIX= ;;
  aarch64) PLATFORM=linux/arm64 SUFFIX=-aarch64 ;;
  *) echo "ARCH is x86_64 or aarch64" >&2; exit 1 ;;
esac
IMAGE="flaq-desktop-build:ubuntu22.04$SUFFIX"
# Flaq's version: the workspace's, which every crate takes (tools/version.py).
VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$REPO/Cargo.toml")"

"$ENGINE" build -q --platform "$PLATFORM" -t "$IMAGE" -f "$HERE/Containerfile" "$HERE" >/dev/null
mkdir -p "$DESKTOP/dist"
# The registry and target directory are volumes, so rebuilds are quick and
# the host's own target/ is left alone.
"$ENGINE" run --rm --platform "$PLATFORM" \
  -v "$REPO:/src:Z" \
  -v flaq-cargo-registry:/root/.cargo/registry \
  -v "flaq-target-ubuntu22$SUFFIX:/target" \
  -e CARGO_TARGET_DIR=/target \
  -e VERSION="$VERSION" \
  "$IMAGE" sh /src/clients/desktop/packaging/linux/appdir.sh
echo "$DESKTOP/dist/Flaq-$VERSION-$ARCH.AppImage"
