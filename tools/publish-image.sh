#!/usr/bin/env bash
# Build a tagged version's Docker images and push them to Docker Hub: the
# Flaq Server (hyprlab/flaq, the gate inside), and, with WITH_CONNECT=1,
# Flaq Connect (hyprlab/flaq-connect) and Flaq Relay (hyprlab/flaq-relay),
# all at the release's one version. Connect and the relay are paused
# (docs/CONNECT.md), so by default only the server is published.
#
#   tools/publish-image.sh 1.3.0          # pushes :1.3.0, :1.3 and :latest
#   tools/publish-image.sh 1.4.0-beta.1   # pushes :1.4.0-beta.1 and :beta
#
# A beta never moves :latest, so anyone on the default compose file stays on
# stable. Builds from the tag, not the working tree, so what is pushed is
# exactly what was released. linux/amd64 only, built on this machine. arm64 is
# never built or emulated here (no linux/arm64 in PLATFORMS): an image that
# needs it gets a workflow on GitHub's ARM runners, as Tiles has.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="${1:?usage: tools/publish-image.sh X.Y.Z[-beta.N]}"
TAG="v$VERSION"
OWNER="${OWNER:-hyprlab}"
PLATFORMS="${PLATFORMS:-linux/amd64}"
# Each image and its Dockerfile, all built from the repository root.
IMAGES=("flaq server/Dockerfile")
if [ "${WITH_CONNECT:-0}" = 1 ]; then
    IMAGES+=("flaq-connect connect/Dockerfile" "flaq-relay relay/Dockerfile")
fi

git rev-parse -q --verify "refs/tags/$TAG" >/dev/null || { echo "no tag $TAG" >&2; exit 1; }
src=$(mktemp -d)
trap 'rm -rf "$src"' EXIT
git archive "$TAG" | tar -x -C "$src"
tagged=$(python3 tools/version.py --dir "$src" get)
[ "$tagged" = "$VERSION" ] || { echo "$TAG carries version $tagged, not $VERSION" >&2; exit 1; }

for entry in "${IMAGES[@]}"; do
    read -r name dockerfile <<<"$entry"
    image="$OWNER/$name"
    if [[ "$VERSION" == *-* ]]; then
        tags=(-t "$image:$VERSION" -t "$image:beta")
    else
        tags=(-t "$image:$VERSION" -t "$image:${VERSION%.*}" -t "$image:latest")
    fi
    echo "Building $image for $VERSION ($PLATFORMS) from $TAG"
    docker buildx build --platform "$PLATFORMS" \
        --label "org.opencontainers.image.version=$VERSION" \
        --label "org.opencontainers.image.revision=$(git rev-parse "$TAG^{commit}")" \
        --label "org.opencontainers.image.source=https://github.com/$OWNER/flaq" \
        -f "$src/$dockerfile" "${tags[@]}" --push "$src"
    echo "Pushed: $(printf '%s ' "${tags[@]}" | sed 's/-t //g')"
done
