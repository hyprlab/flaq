"""The repository tooling: the commit-msg hook, the documentation check, the
load tool and the desktop app's encryption vectors. These keep the history
clean and the clients in step, so they are tested like code."""

import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent
HOOK = ROOT / "tools" / "git-hooks" / "commit-msg"


def hook(tmp_path, message: str) -> int:
    msg = tmp_path / "msg"
    msg.write_text(message, encoding="utf-8")
    return subprocess.run([sys.executable, str(HOOK), str(msg)], capture_output=True).returncode


@pytest.mark.parametrize(
    "message",
    [
        "feat(auth): add a sign-in throttle",
        "fix(db): keep deleted records deleted (#12)",
        "feat(auth): OAuth sign-in for Google",
        "chore(release): 1.4.0",
        "chore(release): 1.5.0-beta.1",
        "feat(api)!: rename the items endpoint",
        "docs: explain the backup command\n\nA paragraph on one line, explaining why.",
        "fix: credit a person\n\nCo-Authored-By: Jane Doe <1+jane@users.noreply.github.com>",
        "Merge branch 'main' into beta",
        'Revert "feat: something"',
    ],
)
def test_commit_messages_accepted(tmp_path, message):
    assert hook(tmp_path, message) == 0


@pytest.mark.parametrize(
    "message",
    [
        "Add a sign-in throttle",
        "feat(auth): Add a sign-in throttle",
        "feat(auth): add a sign-in throttle.",
        "feat: " + "x" * 80,
        "fix: thing\n\nCo-Authored-By: Claude <noreply@anthropic.com>",
        "fix: thing\n\nGenerated with Claude Code",
        "fix: thing\n\nClaude-Session: abc",
        "fix: thing — with a dash",
        "fix: thing\n\n" + "word " * 101,
        "fix: thing\nA body with no blank line before it.",
        "Merge branch 'x'\n\nCo-Authored-By: Claude <noreply@anthropic.com>",
    ],
)
def test_commit_messages_refused(tmp_path, message):
    assert hook(tmp_path, message) == 1


def test_documentation_check_passes():
    result = subprocess.run(
        [sys.executable, str(ROOT / "tools" / "check-docs.py")], capture_output=True, text=True
    )
    assert result.returncode == 0, result.stderr


@pytest.mark.slow
def test_the_load_tool_delivers_ciphertext_that_opens(tmp_path):
    """tools/loadtest.py against the app under gunicorn: every message reaches
    every other socket, and each receiver opens it with its own key."""
    import json

    from .core_support import Gunicorn

    with Gunicorn(tmp_path) as server:
        args = [server.url, "--clients", "4", "--duration", "2", "--rate", "4", "--sample", "1", "--json"]
        result = subprocess.run(
            [sys.executable, str(ROOT / "tools" / "loadtest.py"), *args],
            capture_output=True,
            text=True,
            timeout=120,
        )
    assert result.returncode == 0, result.stderr
    report = json.loads(result.stdout)
    assert report["keys_opened"] == report["sockets_open"] == 4 and report["errors"] == {}
    assert report["deliveries_missed"] == 0
    assert report["deliveries_opened"] == report["deliveries_expected"] == 3 * report["messages_posted"]


def _vectors(*args) -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, str(ROOT / "tools" / "crypto-vectors.py"), *args], capture_output=True, text=True
    )


def test_the_desktop_vectors_still_open_with_the_reference():
    """The desktop core's tests open these; if the reference changes a format,
    this fails until they are written again (docs/DESKTOP.md)."""
    vectors = ROOT / "desktop" / "crates" / "flaq-core" / "tests" / "vectors.json"
    result = _vectors("check", str(vectors))
    assert result.returncode == 0, result.stderr


def test_fresh_vectors_round_trip(tmp_path):
    out = tmp_path / "vectors.json"
    assert _vectors("write", str(out)).returncode == 0
    result = _vectors("check", str(out))
    assert result.returncode == 0, result.stderr
