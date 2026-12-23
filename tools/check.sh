#!/usr/bin/env bash
# Everything CI checks, in the same order, so "it passes" means one thing.
#
#   tools/check.sh                  # all of it: static, tests, browser, image
#   tools/check.sh --fast           # static and tests: no browser, no Docker
#   tools/check.sh static tests     # just these stages
#
#   static   ruff (lint, format), check-code.py, check-docs.py, commit messages
#   tests    pytest without the browser, with the coverage floor
#   browser  the Playwright suite, then the visual comparison in CI's
#            container (visual-tests.sh; needs podman or docker)
#   postgres the API's tests against PostgreSQL: TEST_DATABASE_URL, or a
#            throwaway container on port 55432
#   image    docker build of the server's image
#   desktop  the desktop app: cargo fmt, clippy and the core's tests, and its
#            encryption opened by the reference; needs Rust, so it is not in
#            the default run on a machine without it (docs/DESKTOP.md)
#
# CI runs each stage in its own job (.github/workflows/ci.yml) by calling this
# script, so a check is defined here once. CHECK_BASE is the commit the
# message check starts from; it defaults to origin/main, else main.
# Stages run in order and stop at the first that fails.
set -euo pipefail
cd "$(dirname "$0")/.."

# PYTHON picks the interpreter; otherwise the project's venv, else python3.
if [ -n "${PYTHON:-}" ]; then py=$PYTHON; elif [ -x .venv/bin/python ]; then py=.venv/bin/python; else py=python3; fi

step() { printf '\n==> %s\n' "$*"; }

commit_messages() {
    local base="${CHECK_BASE:-}" status=0
    # A push that creates a branch reports a base of all zeros.
    if [ -z "$base" ] || [ -z "${base//0/}" ]; then
        base=$(git rev-parse -q --verify origin/main || git rev-parse -q --verify main || true)
    fi
    [ -n "$base" ] || { echo "no base to compare with; skipped"; return 0; }
    for sha in $(git rev-list --no-merges "$base..HEAD"); do
        git log -1 --format=%B "$sha" > "${TMPDIR:-/tmp}/check-msg-$$"
        if ! "$py" tools/git-hooks/commit-msg "${TMPDIR:-/tmp}/check-msg-$$"; then
            echo "    in $(git log -1 --format='%h %s' "$sha")" >&2
            status=1
        fi
    done
    rm -f "${TMPDIR:-/tmp}/check-msg-$$"
    return $status
}

static() {
    # No cache: a stale one passed a file here that CI, starting clean, refused.
    step "ruff check";            "$py" -m ruff check --no-cache .
    step "ruff format --check";   "$py" -m ruff format --check --no-cache .
    step "check-code";            "$py" tools/check-code.py
    step "check-docs";            "$py" tools/check-docs.py
    step "translation templates"; "$py" tools/i18n.py check
    step "commit messages";       commit_messages
}

tests() {
    step "pytest, with the coverage floor"
    "$py" -m pytest -q -m "not browser" --cov --cov-report=term
}

browser() {
    step "browser suite"
    # The suite skips itself without Playwright; here that is a failure.
    "$py" -c "import playwright.sync_api" 2>/dev/null || {
        echo "Playwright is not installed: pip install -r server/requirements-dev.txt," >&2
        echo "then $py -m playwright install chromium" >&2
        return 1
    }
    "$py" -m pytest -q -m browser --ignore=server/tests/browser/test_visual.py
    step "visual comparison"
    PYTHON="$py" tools/visual-tests.sh
}

# The API and its rules, against the database production runs on. Tests that
# reach into SQLite itself (the backup command, the pragmas) stay on SQLite.
postgres() {
    step "API tests on PostgreSQL"
    local url="${TEST_DATABASE_URL:-}" started=""
    if [ -z "$url" ]; then
        docker run -d --rm --name flaq-check-pg -p 127.0.0.1:55432:5432 -e POSTGRES_USER=flaq \
            -e POSTGRES_PASSWORD=flaq -e POSTGRES_DB=flaq postgres:16-alpine >/dev/null
        started=1
        url=postgresql://flaq:flaq@127.0.0.1:55432/flaq
        for _ in $(seq 1 30); do docker exec flaq-check-pg pg_isready -U flaq -q 2>/dev/null && break; sleep 1; done
    fi
    local status=0
    local t=server/tests
    TEST_DATABASE_URL="$url" "$py" -m pytest -q -p no:cacheprovider $t/test_core_*.py $t/test_channels.py \
        $t/test_conversations.py $t/test_search.py $t/test_files.py $t/test_e2e.py $t/test_signup.py \
        $t/test_emoji.py $t/test_settings_profile.py $t/test_admin_people.py $t/test_setup.py || status=$?
    [ -z "$started" ] || docker stop flaq-check-pg >/dev/null
    return $status
}

image() {
    step "docker build"
    docker build -q -f server/Dockerfile -t flaq-check . >/dev/null && echo "built flaq-check"
}

# What a crate's example makes, checked by a reference tool in tools/.
made_in_rust() {
    local crate=$1 example=$2 tool=$3 out="${TMPDIR:-/tmp}/check-$2-$$.json" status=0
    step "what $crate makes, checked by the reference"
    cargo run --locked -q -p "$crate" --example "$example" > "$out" && "$py" "tools/$tool" check "$out" || status=$?
    rm -f "$out"
    return $status
}

# Every Rust crate (the desktop app, the gate, Connect, the relay, and the crates they
# share): formatting, lints with warnings as errors, the tests (the shared
# crates' check what tools/flaqcrypto.py and tools/flaqproto.py made), then
# the other way round.
desktop() {
    command -v cargo >/dev/null || { echo "The desktop stage needs Rust: see docs/DESKTOP.md" >&2; return 1; }
    step "cargo fmt --check";       cargo fmt --all --check
    step "cargo clippy";            cargo clippy --locked --all-targets -- -D warnings
    step "cargo test";              cargo test --locked -q -p flaq-i18n -p flaq-proto -p flaq-core -p flaq-gate -p flaq-connect -p flaq-relay
    made_in_rust flaq-core seal-vectors crypto-vectors.py && made_in_rust flaq-proto proto-vectors proto-vectors.py
}

stages=("$@")
if [ ${#stages[@]} -eq 0 ]; then
    stages=(static tests browser postgres image)
    if command -v cargo >/dev/null; then stages+=(desktop); else echo "No Rust here: the desktop stage is left to CI."; fi
fi
[ "${stages[0]}" != "--fast" ] || stages=(static tests)
for stage in "${stages[@]}"; do
    case "$stage" in
        static|tests|browser|postgres|image|desktop) "$stage" ;;
        *) echo "unknown stage: $stage (static, tests, browser, postgres, image, desktop, or --fast)" >&2; exit 2 ;;
    esac
done
step "all checks passed: ${stages[*]}"
