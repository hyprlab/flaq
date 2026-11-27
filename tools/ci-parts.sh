#!/usr/bin/env bash
# Say which parts of the repository a push or pull request changed, for CI
# to skip the jobs of the parts it left alone:
#
#   tools/ci-parts.sh BASE     # prints server=true|false and desktop=true|false
#
# The desktop part is desktop/ and what its checks run (the encryption
# reference, check.sh); the server part is everything but desktop/ and
# docs/DESKTOP.md. A change to the workflows, or a BASE this clone doesn't
# have (a new branch, a force push), runs both.
set -euo pipefail
cd "$(dirname "$0")/.."

base="${1:-}"
if [ -z "${base//0/}" ] || ! git cat-file -e "$base^{commit}" 2>/dev/null; then
    echo "server=true"
    echo "desktop=true"
    exit 0
fi
files=$(git diff --name-only "$base" HEAD)
any() { grep -qE "$1" <<<"$files" && echo true || echo false; }
echo "server=$(grep -vE '^(desktop/|docs/DESKTOP\.md$)' <<<"$files" | grep -q . && echo true || echo false)"
echo "desktop=$(any '^(desktop/|\.github/workflows/|tools/(flaqcrypto\.py|crypto-vectors\.py|check\.sh)$)')"
