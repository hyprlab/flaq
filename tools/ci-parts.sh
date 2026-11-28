#!/usr/bin/env bash
# Say which parts of the repository a push or pull request changed, for CI
# to skip the jobs of the parts it left alone:
#
#   tools/ci-parts.sh BASE     # prints server=true|false and desktop=true|false
#
# The parts are tools/parts.sh's; the desktop's checks also run when what
# they run changes (the encryption reference, check.sh). A change to the
# workflows, or a BASE this clone doesn't have (a new branch, a force push),
# runs both.
set -euo pipefail
cd "$(dirname "$0")/.."
. tools/parts.sh

base="${1:-}"
if [ -z "${base//0/}" ] || ! git cat-file -e "$base^{commit}" 2>/dev/null; then
    echo "server=true"
    echo "desktop=true"
    exit 0
fi
files=$(git diff --name-only "$base" HEAD)
any() { grep -qE "$1" <<<"$files" && echo true || echo false; }
echo "server=$(grep -vE "$PART_NOT_SERVER" <<<"$files" | grep -q . && echo true || echo false)"
# The Rust job checks every crate: the desktop's, the gate's and Connect's.
echo "desktop=$(any "$PART_DESKTOP|$PART_CONNECT|$PART_RELAY|^gate/|$PART_CRYPTO|$PART_DESKTOP_USES|^(\.github/workflows/|tools/(check|parts)\.sh$)")"
