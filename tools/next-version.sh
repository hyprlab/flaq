#!/usr/bin/env bash
# Say which version SemVer calls for, from the commits since the last release.
#
#   tools/next-version.sh           # the next stable of the server
#   tools/next-version.sh beta      # the next beta of it
#   tools/next-version.sh desktop   # the next release of the desktop app
#   tools/next-version.sh --why     # also list the commits that decided it
#
# The Conventional Commit types decide it: a "!" or a BREAKING CHANGE footer is
# MAJOR, a feat is MINOR, anything else (fix, perf, ...) is PATCH. Commits that
# change nothing a user sees (docs, test, ci, style, chore, build, refactor)
# do not force a release at all. Below 1.0.0 a breaking change is MINOR, as
# Cargo reads versions. docs/RELEASING.md has the judgment calls this cannot
# make: a schema change an older version can't read is MAJOR however the
# commit was typed.
#
# The server and the desktop app are versioned apart. A commit counts toward
# the desktop app if it touches desktop/, and toward the server if it touches
# anything else, unless its scope is (desktop): a desktop change that also
# updates docs/ is still only the desktop's. A change to the encryption
# formats touches both, and counts for both.
set -euo pipefail
cd "$(dirname "$0")/.."

CHANNEL=stable; TARGET=server; WHY=0
for arg in "$@"; do
    case "$arg" in
        beta) CHANNEL=beta ;; stable) ;; desktop) TARGET=desktop ;; --why) WHY=1 ;;
        *) echo "unknown: $arg" >&2; exit 1 ;;
    esac
done
[ "$TARGET:$CHANNEL" != desktop:beta ] || { echo "The desktop app has no beta channel." >&2; exit 1; }
. tools/release-target.sh "$TARGET"

# The newest stable tag reachable from here: on a stable-X.Y branch that is
# the line's own last release, not whatever main has shipped since.
last=$(git describe --tags --abbrev=0 --match "${TAG_PREFIX}[0-9]*" --exclude "${TAG_PREFIX}*-*" HEAD 2>/dev/null || true)
if [ -z "$last" ]; then
    base=$(current_version)
    range="HEAD"
else
    base="${last#"$TAG_PREFIX"}"
    range="$last..HEAD"
fi
IFS=. read -r MA MI PA <<<"${base%%-*}"

counts() {
    local files
    files=$(git diff-tree --no-commit-id --name-only -r --root "$1")
    if [ "$TARGET" = desktop ]; then
        grep -q '^desktop/' <<<"$files"
    else
        [ "$2" != desktop ] && grep -qv -e '^desktop/' -e '^docs/DESKTOP\.md$' <<<"$files"
    fi
}

log=$(git log --no-merges --format='%H%x1f%s%x1f%b%x1e' $range 2>/dev/null || true)
level=none
while IFS=$'\x1f' read -r -d $'\x1e' sha subject body; do
    sha="${sha#$'\n'}"
    [ -z "$subject" ] && continue
    scope=$(printf '%s' "$subject" | sed -nE 's/^[a-z]+\(([^)]*)\).*/\1/p')
    counts "$sha" "$scope" || continue
    type=$(printf '%s' "$subject" | sed -nE 's/^([a-z]+)(\([^)]*\))?(!?):.*/\1\3/p')
    if [[ "$type" == *'!' ]] || printf '%s' "$body" | grep -q '^BREAKING[ -]CHANGE:'; then
        this=major
    elif [ "$type" = feat ]; then
        this=minor
    elif [[ "$type" =~ ^(fix|perf|revert)$ ]]; then
        this=patch
    else
        this=none
    fi
    case "$level:$this" in
        *:major) level=major ;;
        none:minor|patch:minor) level=minor ;;
        none:patch) level=patch ;;
    esac
    [ "$WHY" = 1 ] && [ "$this" != none ] && printf '  %-5s %s\n' "$this" "$subject" >&2
done <<<"$log"

[ "$MA" != 0 ] || [ "$level" != major ] || level=minor
case "$level" in
    major) next="$((MA + 1)).0.0" ;;
    minor) next="$MA.$((MI + 1)).0" ;;
    patch) next="$MA.$MI.$((PA + 1))" ;;
    none)  echo "Nothing since ${last:-the start} calls for a release." >&2; exit 2 ;;
esac

if [ "$CHANNEL" = beta ]; then
    k=$(git tag -l "$TAG_PREFIX$next-beta.*" | sed 's/.*-beta\.//' | sort -n | tail -1)
    next="$next-beta.$(( ${k:-0} + 1 ))"
fi
echo "$next"
