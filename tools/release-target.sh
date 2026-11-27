# What differs between the two things this repository releases, for the
# release tools to source:
#
#   . tools/release-target.sh server     # the server, with the web app it serves
#   . tools/release-target.sh desktop    # the desktop app, in desktop/
#
# It sets TAG_PREFIX (v, desktop-v), CHANGELOG, VERSION_FILES (what a release
# commit changes besides the changelog) and defines current_version and
# set_version VERSION. Which commits count toward each is in next-version.sh.
case "${1:?server or desktop}" in
    server)
        TAG_PREFIX=v
        CHANGELOG=CHANGELOG.md
        VERSION_FILES=$(ls */__init__.py | grep -vE '^(tests|tools)/' | head -1)
        current_version() { sed -n 's/^__version__ = "\(.*\)"/\1/p' "$VERSION_FILES"; }
        set_version() { sed -i "s/^__version__ = \".*\"/__version__ = \"$1\"/" "$VERSION_FILES"; }
        ;;
    desktop)
        TAG_PREFIX=desktop-v
        CHANGELOG=desktop/CHANGELOG.md
        VERSION_FILES="desktop/Cargo.toml desktop/Cargo.lock desktop/packaging/linux/org.hyprlab.Flaq.metainfo.xml"
        current_version() { python3 tools/desktop-version.py get; }
        set_version() { python3 tools/desktop-version.py set "$1"; }
        ;;
    *) echo "server or desktop, not $1" >&2; return 2 2>/dev/null || exit 2 ;;
esac
