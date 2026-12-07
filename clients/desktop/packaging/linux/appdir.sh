#!/bin/sh
# Inside the build container: the release binary, laid out as an AppDir,
# then the AppImage. The libraries it links (xcb, xkbcommon, and ALSA's
# libasound for calls' devices) are on every Linux desktop; bundling Ubuntu 22.04's xkbcommon broke compose keys on
# newer systems, whose keyboard data it is too old to read.
set -eu
cargo build --release --locked -p flaq-desktop
APPDIR=/tmp/Flaq.AppDir
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/metainfo" "$APPDIR/usr/share/applications"
cp /target/release/flaq "$APPDIR/usr/bin/flaq"
P=/src/clients/desktop/packaging/linux
cp "$P/AppRun" "$APPDIR/AppRun"
cp "$P/org.hyprlab.Flaq.desktop" "$APPDIR/"
cp "$P/org.hyprlab.Flaq.desktop" "$APPDIR/usr/share/applications/"
cp "$P/org.hyprlab.Flaq.metainfo.xml" "$APPDIR/usr/share/metainfo/"
cp /src/clients/desktop/assets/img/icon-512.png "$APPDIR/org.hyprlab.Flaq.png"
ln -sf org.hyprlab.Flaq.png "$APPDIR/.DirIcon"
cd /src/clients/desktop/dist
# x86_64 or aarch64: the container's own machine (build-appimage.sh).
ARCH="$(uname -m)"
ARCH="$ARCH" appimagetool --appimage-extract-and-run --no-appstream \
  --runtime-file /usr/local/share/appimage-runtime "$APPDIR" "Flaq-$VERSION-$ARCH.AppImage" >/dev/null
