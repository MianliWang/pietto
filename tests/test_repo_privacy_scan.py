"""scripts/privacy_scan.py, the privacy scan of what a candidate adds over its base.

Each test builds a temporary repository. The hits below are escaped so that the
scan does not read this file's own lines as hits.
"""

from __future__ import annotations

import bz2
import gzip
import io
import lzma
import os
import shutil
import subprocess
import sys
import tarfile
from pathlib import Path

import pytest

from scripts import privacy_scan, publish_release

HOME = "\x2fhome/ada/work"
WSL = "\x2fmnt/c/Users/ada/notes.txt"
SANDBOX = "rust\x5fmigrations"
AGENT = "~/\x2eclaude/settings.json"
# Digit-led and hyphenated domain labels, which an address may have.
ADDRESS = "ada\x401-x.2-y.example.org"
TOKEN = "ghp\x5f" + "a" * 36
SNOW = "雪"
# A Pietto identity key, which the address pattern must not read as one.
IDENTITY = "n\x400.2.-.-.tf"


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


def _zstd(data: bytes) -> bytes:
    return subprocess.run(
        ("zstd", "-qc"), input=data, stdout=subprocess.PIPE, check=True
    ).stdout


COMPRESS = {".gz": gzip.compress, ".xz": lzma.compress, ".bz2": bz2.compress}
COMPRESS[".zst"] = _zstd


def _tar(name: str, data: bytes) -> bytes:
    archive = io.BytesIO()
    with tarfile.open(fileobj=archive, mode="w") as tar:
        member = tarfile.TarInfo(name)
        member.size = len(data)
        tar.addfile(member, io.BytesIO(data))
    return archive.getvalue()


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


def test_a_compressed_file_or_member_is_read_as_its_decompressed_text(
    repo: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    text = ("x\n" * 50 + f"{HOME}\n").encode()
    (repo / "v").mkdir()
    # gzip, unlike zstd, keeps no line verbatim: the REV version is decompressed too.
    (repo / "v/kept.jsonl.gz").write_bytes(gzip.compress(text))
    base = _commit(repo, "Add a vector")
    (repo / "v/kept.jsonl.gz").write_bytes(
        gzip.compress(f"{text.decode()}{ADDRESS}\n".encode())
    )
    (repo / "v/a.jsonl.gz").write_bytes(gzip.compress(text))
    (repo / "v/b.jsonl.zst").write_bytes(_zstd(text))
    corpus = io.BytesIO()
    with tarfile.open(fileobj=corpus, mode="w") as tar:
        member = tarfile.TarInfo("cases/c.txt.xz")
        member.size = len(payload := lzma.compress(text))
        tar.addfile(member, io.BytesIO(payload))
    (repo / "v/corpus.tar").write_bytes(corpus.getvalue())
    _write(repo, {"docs/keys.md": f"{IDENTITY}\n"})
    monkeypatch.chdir(repo)

    assert privacy_scan.main(["--base", base]) == 1
    assert capsys.readouterr().out.splitlines() == [
        "v/kept.jsonl.gz:52: email",
        "v/a.jsonl.gz:51: home",
        "v/b.jsonl.zst:51: home",
        "v/corpus.tar/cases/c.txt.xz:51: home",
    ]


def test_without_a_zstd_decompressor_the_scan_cannot_run(
    repo: Path,
    tmp_path_factory: pytest.TempPathFactory,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    base = _git(repo, "rev-parse", "HEAD")
    (repo / "vector.jsonl.zst").write_bytes(_zstd(b"x\n"))
    path = tmp_path_factory.mktemp("bin")
    git = shutil.which("git")
    assert git is not None
    (path / "git").symlink_to(git)
    monkeypatch.setenv("PATH", str(path))
    monkeypatch.setitem(sys.modules, "compression", None)
    monkeypatch.chdir(repo)

    assert privacy_scan.main(["--base", base]) == 2
    assert capsys.readouterr().err.startswith("privacy_scan: vector.jsonl.zst: ")


def test_suffixes_match_in_any_case_and_short_tar_suffixes_are_archives(
    repo: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    base = _git(repo, "rev-parse", "HEAD")
    text = ("x\n" * 50 + f"{HOME}\n").encode()
    archives = {
        "a.tgz": ".gz",
        "b.TXZ": ".xz",
        "c.tbz2": ".bz2",
        "d.tar.bz2": ".bz2",
        "e.tar.zst": ".zst",
        "f.tzst": ".zst",
        "G.Tar.Gz": ".gz",
        "i.tbz": ".bz2",
    }
    (repo / "v").mkdir()
    for name, suffix in archives.items():
        (repo / "v" / name).write_bytes(COMPRESS[suffix](_tar("c.txt", text)))
    (repo / "v/H.jsonl.Gz").write_bytes(gzip.compress(text))
    monkeypatch.chdir(repo)

    assert privacy_scan.main(["--base", base]) == 1
    assert sorted(capsys.readouterr().out.splitlines()) == sorted(
        [f"v/{name}/c.txt:51: home" for name in archives] + ["v/H.jsonl.Gz:51: home"]
    )


@pytest.mark.parametrize(
    ("name", "damage", "command"),
    [
        *(
            (f"v.jsonl{suffix}", damage, False)
            for suffix in COMPRESS
            for damage in ("truncated", "garbage")
        ),
        # The zstd command where Python 3.14's compression.zstd would read it.
        ("v.jsonl.zst", "truncated", True),
        ("v.jsonl.zst", "garbage", True),
        ("v.tar.gz", "truncated", False),
        ("v.tar", "truncated", False),
        ("v.tar", "garbage", False),
        ("v.tar", "joined", False),
        ("v.tar.gz", "joined", False),
        ("v.tar", "block", False),
    ],
)
def test_a_damaged_compressed_file_or_archive_cannot_be_scanned(
    repo: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    name: str,
    damage: str,
    command: bool,
) -> None:
    base = _git(repo, "rev-parse", "HEAD")
    text = ("x\n" * 50 + f"{HOME}\n").encode()
    data = _tar("c.txt", text) if ".tar" in name else text
    compress = COMPRESS.get(os.path.splitext(name)[1])
    data = compress(data) if compress else data
    if damage == "truncated":  # a bare tar inside its member, not its end blocks
        data = data[:600] if name.endswith(".tar") else data[: len(data) // 2]
    elif damage == "joined":  # a second archive after the first one's end
        data += compress(_tar("d.txt", text)) if compress else _tar("d.txt", text)
    elif damage == "block":  # a non-NUL block right after the last member
        data = data[:1024] + f"{HOME}\n".encode().ljust(512, b"\0") + bytes(1024)
    else:
        data = b"garbage\n" * 8
    (repo / name).write_bytes(data)
    if command:
        monkeypatch.setitem(sys.modules, "compression", None)
    monkeypatch.chdir(repo)

    assert privacy_scan.main(["--base", base]) == 2
    assert capsys.readouterr().err.startswith(f"privacy_scan: {name}: ")


def test_a_symbolic_link_is_read_as_its_target_text_never_decompressed(
    repo: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    (repo / "v").mkdir()
    (repo / "v/kind.jsonl.gz").symlink_to("elsewhere.jsonl.gz")
    base = _commit(repo, "Add a link")
    (repo / "v/kind.jsonl.gz").unlink()
    (repo / "v/kind.jsonl.gz").write_bytes(gzip.compress(f"{HOME}\n".encode()))
    (repo / "v/home.gz").symlink_to(f"{HOME}/x.gz")
    (repo / "v/latest.jsonl.zst").symlink_to("v1.jsonl.zst")
    (repo / "v/corpus.tar.gz").symlink_to("corpus-1.tar.gz")
    monkeypatch.chdir(repo)

    assert privacy_scan.main(["--base", base]) == 1
    assert capsys.readouterr().out.splitlines() == [
        "v/kind.jsonl.gz:1: home",
        "v/home.gz:1: home",
    ]


def test_each_allowed_file_holds_a_line_that_fails() -> None:
    root = Path(__file__).resolve().parents[1]
    for path in privacy_scan.ALLOWED:
        text = (root / path).read_bytes().decode(errors="replace")
        assert privacy_scan.lines(path, text, privacy_scan.is_code(path)), path
