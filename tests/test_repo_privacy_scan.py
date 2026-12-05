"""scripts/privacy_scan.py, the privacy scan of what a candidate adds over its base.

Each test builds a temporary repository. The hits below are escaped so that the
scan does not read this file's own lines as hits.
"""

from __future__ import annotations

import io
import os
import subprocess
import tarfile
from pathlib import Path

import pytest

from scripts import privacy_scan, publish_release

HOME = "\x2fhome/ada/work"
WSL = "\x2fmnt/c/Users/ada/notes.txt"
SANDBOX = "rust\x5fmigrations"
AGENT = "~/\x2eclaude/settings.json"
ADDRESS = "ada\x40example.org"
TOKEN = "ghp\x5f" + "a" * 36
SNOW = "雪"


@pytest.fixture
def repo(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    """A repository without the user's git configuration, at its first commit."""
    for name in [name for name in os.environ if name.startswith("GIT_")]:
        monkeypatch.delenv(name)
    monkeypatch.setenv("GIT_CONFIG_GLOBAL", os.devnull)
    monkeypatch.setenv("GIT_CONFIG_NOSYSTEM", "1")
    _write(
        tmp_path,
        {
            ".gitignore": "ignored.txt\n",
            "docs/gone.md": f"{HOME}\n",
            "docs/guide.md": f"intro\nold {HOME}\n",
            "docs/spec/validation-consolidation-c01-v1.md": "base\n",
            "src/pietto/mod.py": "x = 1\n",
        },
    )
    _git(tmp_path, "init", "-q")
    _commit(tmp_path, "Base")
    return tmp_path


def _write(root: Path, files: dict[str, str]) -> None:
    for path, text in files.items():
        (root / path).parent.mkdir(parents=True, exist_ok=True)
        (root / path).write_text(text, encoding="utf-8")


def _git(repo: Path, *args: str) -> str:
    return subprocess.run(
        ("git", *args), cwd=repo, check=True, capture_output=True, text=True
    ).stdout.strip()


def _commit(repo: Path, message: str) -> str:
    identity = (
        f"user.name={publish_release.NAME}",
        f"user.email={publish_release.EMAIL}",
    )
    _git(repo, "add", "-A")
    _git(repo, "-c", identity[0], "-c", identity[1], "commit", "-q", "-m", message)
    return _git(repo, "rev-parse", "HEAD")


def test_each_added_line_that_fails_is_reported_with_its_kinds(
    repo: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    base = _git(repo, "rev-parse", "HEAD")
    _write(repo, {"tests/fixtures/case.py": f"# {SNOW}\n{HOME}\n"})
    commit = _commit(repo, f"Add a fixture\n\nAsked {ADDRESS}, {SNOW}")
    (repo / "docs/gone.md").unlink()
    _write(
        repo,
        {
            "docs/guide.md": f"intro\nold {HOME}\n{SNOW} quoted\nsee {HOME}\n"
            f"mail {publish_release.EMAIL}\n{ADDRESS} {TOKEN}\nwsl {WSL}\n",
            "docs/spec/validation-consolidation-c01-v1.md": f"base\n{HOME}\n",
            "ignored.txt": f"{HOME}\n",
            "scripts/run.sh": f"cd {SANDBOX} && cat {AGENT}\n# {SNOW}\n",
            "src/pietto/mod.py": f'x = 1\ns = "{SNOW}"  # {SNOW}\nt = "{SNOW}"\n'
            f"u = 2  # the owner's {SNOW} rule's\n",
        },
    )
    corpus = io.BytesIO()
    with tarfile.open(fileobj=corpus, mode="w:gz") as tar:
        member = tarfile.TarInfo("cases/a.txt")
        member.size = len(ADDRESS) + 1
        tar.addfile(member, io.BytesIO(f"{ADDRESS}\n".encode()))
    (repo / "corpus.tar.gz").write_bytes(corpus.getvalue())
    monkeypatch.chdir(repo / "src")

    assert privacy_scan.main(["--base", base]) == 1
    assert capsys.readouterr().out.splitlines() == [
        "docs/guide.md:4: home",
        "docs/guide.md:6: email token",
        "docs/guide.md:7: home",
        "src/pietto/mod.py:2: CJK",
        "src/pietto/mod.py:4: CJK",
        "tests/fixtures/case.py:2: home",
        "corpus.tar.gz/cases/a.txt:1: email",
        "scripts/run.sh:1: sandbox agent",
        "scripts/run.sh:2: CJK",
        f"commit {commit[:12]}:3: email",
    ]


def test_a_clean_candidate_passes_and_an_unknown_base_cannot_run(
    repo: Path, monkeypatch: pytest.MonkeyPatch, capfd: pytest.CaptureFixture[str]
) -> None:
    _write(repo, {"docs/guide.md": f"intro\nold {HOME}\n{SNOW}\n"})
    base = _git(repo, "rev-parse", "HEAD")
    _commit(repo, "Quote the owner in the guide")
    monkeypatch.chdir(repo)

    assert privacy_scan.main(["--base", base]) == 0
    assert capfd.readouterr().out == ""
    assert privacy_scan.main(["--base", "0" * 40]) == 2
    assert "privacy_scan: " in capfd.readouterr().err
