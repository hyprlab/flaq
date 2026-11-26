#!/bin/sh
# Inside the build container: the release binary, laid out as an AppDir
# with the libraries it links that a desktop may lack, then the AppImage.
set -eu
cargo build --release --locked -p flaq-desktop
APPDIR=/tmp/Flaq.AppDir
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib" "$APPDIR/usr/share/metainfo" "$APPDIR/usr/share/applications"
cp /target/release/flaq "$APPDIR/usr/bin/flaq"
for lib in libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
  cp -L "$(ldconfig -p | awk -v l="$lib" '$1 == l && /x86-64/ { print $NF; exit }')" "$APPDIR/usr/lib/$lib"
done
P=/src/packaging/linux
cp "$P/AppRun" "$APPDIR/AppRun"
cp "$P/org.hyprlab.Flaq.desktop" "$APPDIR/"
cp "$P/org.hyprlab.Flaq.desktop" "$APPDIR/usr/share/applications/"
cp "$P/org.hyprlab.Flaq.metainfo.xml" "$APPDIR/usr/share/metainfo/"
cp /src/crates/flaq-desktop/assets/img/icon-512.png "$APPDIR/org.hyprlab.Flaq.png"
ln -sf org.hyprlab.Flaq.png "$APPDIR/.DirIcon"
cd /src/dist
ARCH=x86_64 appimagetool --appimage-extract-and-run --no-appstream "$APPDIR" "Flaq-$VERSION-x86_64.AppImage" >/dev/null
