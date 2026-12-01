"""The release tools: one version for every part of Flaq, which commits call
for which version, where the version lives, and which parts of the
repository CI checks. They run in a throwaway repository here."""

import re
import shutil
import subprocess
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
TOOLS = ("next-version.sh", "version.py", "ci-parts.sh", "parts.sh")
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
    """Flaq before its first release: everything at 0.0.0, nothing tagged."""
    (tmp_path / "tools").mkdir()
    for tool in TOOLS:
        shutil.copy2(ROOT / "tools" / tool, tmp_path / "tools" / tool)
    for path in ("Cargo.toml", "Cargo.lock", METAINFO):
        (tmp_path / path).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT / path, tmp_path / path)
    (tmp_path / "server" / "flaq").mkdir(parents=True)
    (tmp_path / "server" / "flaq" / "__init__.py").write_text('__version__ = "0.0.0"\n', encoding="utf-8")
    git(tmp_path, "init", "-q", "-b", "main")
    commit(tmp_path, "chore: start")
    return tmp_path


def released(repo: Path) -> Path:
    """The same repository, with 1.0.0 out."""
    commit(repo, "feat(api): the first feature", "server/flaq/api.py")
    git(repo, "tag", "v1.0.0")
    return repo


def next_version(repo: Path, *args: str) -> str:
    result = run(repo, "next-version.sh", *args)
    return result.stdout.strip() if result.returncode == 0 else f"exit {result.returncode}"


def test_the_first_release_is_one_point_oh(repo):
    commit(repo, "feat(api)!: drop the old client", "server/flaq/api.py")
    assert next_version(repo) == "1.0.0"
    assert next_version(repo, "beta") == "1.0.0-beta.1"
    git(repo, "tag", "v1.0.0-beta.1")
    assert next_version(repo, "beta") == "1.0.0-beta.2"


def test_every_part_counts_toward_the_one_version(repo):
    released(repo)
    commit(repo, "fix(desktop): keep the sidebar open", "clients/desktop/src/a.rs")
    assert next_version(repo) == "1.0.1"
    commit(repo, "feat(connect): names", "connect/src/names.rs")
    assert next_version(repo) == "1.1.0"
    commit(repo, "feat(api)!: a new token format", "server/flaq/api.py")
    assert next_version(repo) == "2.0.0"


def test_changes_nobody_sees_call_for_no_release(repo):
    released(repo)
    commit(repo, "docs(readme): a typo", "README.md")
    assert next_version(repo) == "exit 2"


def test_setting_the_version_keeps_every_file_in_step(repo):
    result = run(repo, "version.py", "set", "1.2.0", "2026-12-01")
    assert result.returncode == 0, result.stderr
    assert run(repo, "version.py", "get").stdout.strip() == "1.2.0"
    assert 'version = "1.2.0"' in (repo / "Cargo.toml").read_text(encoding="utf-8")
    lock = (repo / "Cargo.lock").read_text(encoding="utf-8")
    for crate in ("flaq-desktop", "flaq-core", "flaq-vpx", "flaq-gate", "flaq-connect", "flaq-relay"):
        assert f'name = "{crate}"\nversion = "1.2.0"' in lock
    # Every crate of the workspace's own moves, and nothing from crates.io.
    local = re.findall(r'^name = "[^"]+"\nversion = "([^"]+)"\n(?!source = )', lock, re.M)
    assert len(local) >= 8 and set(local) == {"1.2.0"}
    registry = re.compile(r"^name = .*\nversion = .*\nsource = .*$", re.M)
    assert registry.findall(lock) == registry.findall((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    assert '<release version="1.2.0" date="2026-12-01"/>' in (repo / METAINFO).read_text(encoding="utf-8")


def test_a_beta_is_a_development_release_for_software_centers(repo):
    run(repo, "version.py", "set", "1.0.0-beta.1", "2026-12-01")
    text = (repo / METAINFO).read_text(encoding="utf-8")
    assert '<release version="1.0.0-beta.1" date="2026-12-01" type="development"/>' in text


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
