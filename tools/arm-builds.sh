#!/usr/bin/env bash
# Fetch a release's ARM builds from GitHub: pushing the tag started
# .github/workflows/arm.yml, which builds the ARM AppImage and the Windows on
# ARM installer on GitHub's ARM machines. This waits for that run and leaves
# clients/desktop/dist/Flaq-X.Y.Z-aarch64.AppImage and Flaq-X.Y.Z-aarch64.msi
# beside the x86_64 ones. It publishes nothing.
#
#   tools/arm-builds.sh 1.2.0
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="${1:?usage: tools/arm-builds.sh X.Y.Z}"
TAG="v$VERSION"
OUT=clients/desktop/dist

# The run starts a few seconds after the push.
run=""
for _ in $(seq 1 30); do
    run=$(gh run list --workflow arm.yml --branch "$TAG" --limit 1 --json databaseId -q '.[0].databaseId')
    [ -n "$run" ] && break
    sleep 10
done
[ -n "$run" ] || { echo "No ARM build started for $TAG: is the tag pushed?" >&2; exit 1; }
echo "Waiting for the ARM builds: $(gh run view "$run" --json url -q .url)"
while [ "$(gh run view "$run" --json status -q .status)" != completed ]; do
    sleep 60
done
if [ "$(gh run view "$run" --json conclusion -q .conclusion)" != success ]; then
    echo "The ARM builds failed: gh run view $run --log-failed" >&2
    exit 1
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
gh run download "$run" -D "$work"
mkdir -p $OUT
for file in "Flaq-$VERSION-aarch64.AppImage" "Flaq-$VERSION-aarch64.msi"; do
    found=$(find "$work" -name "$file" | head -1)
    [ -n "$found" ] || { echo "The run has no $file" >&2; exit 1; }
    cp "$found" "$OUT/$file"
    echo "$OUT/$file"
done
chmod +x "$OUT/Flaq-$VERSION-aarch64.AppImage"
