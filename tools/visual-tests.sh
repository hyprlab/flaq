#!/usr/bin/env bash
# The visual comparison (server/tests/browser/test_visual.py), in the
# container CI runs it in. The baselines were drawn there, and another
# system's fonts draw every letter a little differently, so on most machines
# the host's own browser fails each shot.
#
#   tools/visual-tests.sh                      # compare with the baselines
#   tools/visual-tests.sh -k landing           # pytest's own arguments
#   UPDATE_BASELINES=1 tools/visual-tests.sh   # accept a new look
#
# The image is the one .github/workflows/ci.yml names. Needs podman or
# docker. In CI, which is already inside that container, it runs directly.
set -euo pipefail
cd "$(dirname "$0")/.."

TESTS=server/tests/browser/test_visual.py
if [ -n "${CI:-}" ]; then exec "${PYTHON:-python3}" -m pytest -q "$TESTS" "$@"; fi

ENGINE=$(command -v podman || command -v docker) || { echo "The visual tests need podman or docker." >&2; exit 1; }
IMAGE=$(sed -n 's/^ *container: *\(mcr\.microsoft\.com\/playwright\/.*\)$/\1/p' .github/workflows/ci.yml)
[ -n "$IMAGE" ] || { echo "No Playwright container in .github/workflows/ci.yml." >&2; exit 1; }

# The tree is read-only there but for what the comparison writes.
OUT=server/tests/browser
mkdir -p $OUT/baselines $OUT/visual-diffs
"$ENGINE" run --rm --init --ipc=host --security-opt label=disable \
    -v "$PWD:/src:ro" -v "$PWD/$OUT/baselines:/src/$OUT/baselines" \
    -v "$PWD/$OUT/visual-diffs:/src/$OUT/visual-diffs" \
    -v flaq-visual-pip:/root/.cache/pip -w /src \
    -e PYTHONDONTWRITEBYTECODE=1 -e DATA_DIR=/tmp/flaq -e "UPDATE_BASELINES=${UPDATE_BASELINES:-}" \
    "$IMAGE" sh -c 'pip install -q --break-system-packages --root-user-action=ignore \
        --disable-pip-version-check -r server/requirements-dev.txt &&
        exec python3 -m pytest -q -p no:cacheprovider "$@"' sh "$TESTS" "$@"
