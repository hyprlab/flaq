"""The release tools keep the server's and the desktop app's versions apart:
which commits count toward which, where each version lives, and which parts
of the repository CI checks. They run in a throwaway repository here."""

import shutil
import subprocess
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
TOOLS = ("next-version.sh", "release-target.sh", "desktop-version.py", "ci-parts.sh", "parts.sh")
METAINFO = "clients/desktop/packaging/linux/org.hyprlab.Flaq.metainfo.xml"


def git(repo: Path, *args: str) -> str:
    env = {"GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.com", "GIT_COMMITTER_NAME": "t"}
    env |= {"GIT_COMMITTER_EMAIL": "t@example.com", "PATH": "/usr/bin:/bin", "HOME": str(repo)}
    return subprocess.run(
        ["git", *args], cwd=repo, env=env, capture_output=True, text=True, check=True
    ).stdout


def commit(repo: Path, subject: str, *paths: str) -> None:
    for path in paths:
        (repo / path).parent.mkdir(parents=True, exist_ok=True)
        (repo / path).write_text(subject, encoding="utf-8")
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", subject)


def run(repo: Path, tool: str, *args: str) -> subprocess.CompletedProcess:
    return subprocess.run([str(repo / "tools" / tool), *args], cwd=repo, capture_output=True, text=True)


@pytest.fixture
def repo(tmp_path):
    """The server at 1.0.0, tagged, and the desktop app never released."""
    (tmp_path / "tools").mkdir()
    for tool in TOOLS:
        shutil.copy2(ROOT / "tools" / tool, tmp_path / "tools" / tool)
    for path in ("clients/desktop/Cargo.toml", "Cargo.lock", METAINFO):
        (tmp_path / path).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT / path, tmp_path / path)
    (tmp_path / "server" / "flaq").mkdir(parents=True)
    (tmp_path / "server" / "flaq" / "__init__.py").write_text('__version__ = "1.0.0"\n', encoding="utf-8")
    git(tmp_path, "init", "-q", "-b", "main")
    commit(tmp_path, "chore(release): 1.0.0")
    git(tmp_path, "tag", "v1.0.0")
    return tmp_path


def next_version(repo: Path, *args: str) -> str:
    result = run(repo, "next-version.sh", *args)
    return result.stdout.strip() if result.returncode == 0 else f"exit {result.returncode}"


def test_a_desktop_change_releases_only_the_desktop_app(repo):
    commit(repo, "feat(desktop): draw the sidebar", "clients/desktop/src/a.rs", "docs/DESKTOP.md")
    assert next_version(repo) == "exit 2"
    assert next_version(repo, "desktop") == "0.1.0"


def test_a_server_change_releases_only_the_server(repo):
    commit(repo, "fix(api): keep deleted messages deleted", "server/flaq/api.py")
    assert next_version(repo) == "1.0.1"
    assert next_version(repo, "desktop") == "exit 2"


def test_a_format_change_releases_both(repo):
    commit(repo, "feat(e2e): seal file names", "tools/flaqcrypto.py", "clients/desktop/src/file.rs")
    assert next_version(repo) == "1.1.0"
    assert next_version(repo, "desktop") == "0.1.0"


def test_below_one_a_breaking_change_is_minor(repo):
    commit(repo, "feat(desktop): a first view", "clients/desktop/src/a.rs")
    git(repo, "tag", "desktop-v0.1.0")
    commit(repo, "feat(desktop)!: a new session file", "clients/desktop/src/b.rs")
    assert next_version(repo, "desktop") == "0.2.0"


def test_the_desktop_app_has_no_beta(repo):
    assert next_version(repo, "desktop", "beta") == "exit 1"


def test_setting_the_desktop_version_keeps_its_files_in_step(repo):
    result = run(repo, "desktop-version.py", "set", "0.3.0", "2026-12-01")
    assert result.returncode == 0, result.stderr
    assert run(repo, "desktop-version.py", "get").stdout.strip() == "0.3.0"
    lock = (repo / "Cargo.lock").read_text(encoding="utf-8")
    assert 'name = "flaq-desktop"\nversion = "0.3.0"' in lock
    assert 'name = "flaq-core"\nversion = "0.0.0"' in lock, "the core keeps its own version"
    assert '<release version="0.3.0" date="2026-12-01"/>' in (repo / METAINFO).read_text(encoding="utf-8")


def parts(repo: Path, base: str) -> str:
    return run(repo, "ci-parts.sh", base).stdout.replace("\n", " ").strip()


def test_ci_checks_only_the_parts_that_changed(repo):
    base = git(repo, "rev-parse", "HEAD").strip()
    commit(repo, "feat(desktop): a view", "clients/desktop/src/a.rs", "docs/DESKTOP.md")
    assert parts(repo, base) == "server=false desktop=true"
    commit(repo, "fix(api): a fix", "server/flaq/api.py")
    assert parts(repo, base) == "server=true desktop=true"
    middle = git(repo, "rev-parse", "HEAD~1").strip()
    assert parts(repo, middle) == "server=true desktop=false"


def test_ci_checks_everything_without_a_base(repo):
    assert parts(repo, "0" * 40) == "server=true desktop=true"
