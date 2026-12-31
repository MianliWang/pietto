"""Scan what a candidate adds over its base for what a public repository must not hold.

    python -I scripts/privacy_scan.py --base REV

The candidate is the working tree of the repository around the current directory
against REV (tracked files that differ from REV, and untracked files that
.gitignore does not exclude), with the messages of the commits REV..HEAD. A line
that it adds fails when it names a home directory (``/home/<name>``,
``/Users/<name>``, ``C:\\Users\\<name>``, or ``/mnt/<drive>/Users/<name>`` as
WSL shows it), the Rust sandbox's directory name or an agent's configuration
directory, or holds an e-mail address other than the commit identity's or a
GitHub or PyPI token (PRIVATE); and when it holds CJK in
code, outside the string literals of a code file under rust/, src/, scripts/ or
tests/ that is not a fixture, never in documentation, which may quote the owner
in Chinese. A modified file's added lines are those its REV version lacks; a tar
archive's members are added whole. A compressed file, archive or member (.gz, .xz,
.bz2, .zst and the short tar suffixes, in any case) is read as its decompressed
text, never its compressed bytes: zstd through Python 3.14's compression.zstd or
else the zstd command. The scan cannot run with neither, or when a compressed file
or an archive is damaged, is not in the format its suffix names, or data follows
the archive's end. A symbolic link is read as its target's text. The files of
ALLOWED are not scanned. Prints
``where:line: kinds`` for each failing line, never the matched text, and exits 1
when there is one, 2 when the scan cannot run.
"""

from __future__ import annotations

import argparse
import bz2
import gzip
import io
import lzma
import os
import re
import subprocess
import sys
import tarfile
import zlib
from pathlib import Path

# The commit identity (scripts/publish_release.py), the one address a line may hold.
EMAIL = "mianli.wang@mail.utoronto.ca"
# The character classes keep this file's own lines from matching.
PRIVATE = re.compile(
    "|".join(
        (
            r"(?P<home>(?<![\w.])/(?:home|Users)/[\w.-]+|/mnt/[A-Za-z]/Users/[\w.-]+"
            r"|\b[A-Za-z]:\\{1,2}Users\\{1,2}[\w.-]+)",
            r"(?P<sandbox>rust[_]migrations)",
            r"(?P<agent>[.]claude/)",
            # Tried at word starts only, which keeps a large archive's scan linear. Domain
            # labels start with a word character, unlike a Pietto identity key's "-" labels.
            r"(?P<email>(?<![\w.%+-])[\w.%+-]+@\w[\w-]*(?:\.\w[\w-]*)*\.[A-Za-z]{2,}\b)",
            r"(?P<token>\b(?:gh[oprsu]_|github_pat_|pypi-AgE)[\w-]{16,})",
        )
    )
)
CJK = re.compile(
    "[\u2e80-\u9fff\uac00-\ud7af\uf900-\ufaff\uff00-\uffef\U00020000-\U0003ffff]"
)
# An apostrophe after a letter (the owner's) opens no literal.
STRING = re.compile(r""""(?:\\.|[^"\\])*"|(?<!\w)'(?:\\.|[^'\\])*'""")
CODE_ROOTS = ("rust", "src", "scripts", "tests")
CODE = tuple(".py .pyi .rs .toml .sh .js .c .h .cpp .yml .yaml".split())
ARCHIVES = tuple(
    ".tar .tar.gz .tgz .tar.xz .txz .tar.bz2 .tbz .tbz2 .tar.zst .tzst".split()
)
# Files allowed by name: those that held such lines (local evidence paths) before this
# scan existed, and a Rust oracle fixture whose Pietto identity keys read as addresses.
ALLOWED = frozenset(
    {
        "docs/spec/phase64-slice8-row-equivalence-distinct-quotient-grain-origin-v1.md",
        "docs/spec/validation-consolidation-c01-v1.md",
        # Upstream licence texts that name their authors (the native wheels' notices): byte
        # copies whose SHA-256 LICENSES/SOURCES.md records, and the generated crate list
        # (scripts/gen_native_notices.py --check).
        "LICENSES/CPython-3.13.13-pysqlite-notice.txt",
        "LICENSES/DuckDB-2.0.1/pdqsort-LICENSE",
        "LICENSES/DuckDB-2.0.1/thrift-LICENSE",
        "LICENSES/DuckDB-2.0.1/vergesort-LICENSE",
        "LICENSES/DuckDB-2.0.1/yyjson-LICENSE",
        "LICENSES/Rust-1.100.0-COPYRIGHT-library.html",
        "LICENSES/Rust-crates.txt",
        "rust/crates/pietto-project-core/tests/fixtures/relation_graph.jsonl",
        # Upstream crates.io bytes that name the crate's authors. The entry exempts every
        # later line too, so scripts/vendor_duckdb.py --check fails on any edit to the file.
        "rust/vendor/duckdb/Cargo.toml",
    }
)


def unzstd(data: bytes) -> bytes:
    """``data`` decompressed by Python 3.14's compression.zstd, else by the zstd command."""
    if sys.version_info >= (3, 14):
        try:
            from compression import zstd
        except ImportError:  # a CPython built without libzstd
            pass
        else:
            try:
                return zstd.decompress(data)
            except zstd.ZstdError as error:
                raise ValueError(error) from error
    return subprocess.run(
        ("zstd", "-dcq"), input=data, stdout=subprocess.PIPE, check=True
    ).stdout


# A compressed file's suffix, in lower case, and how to read its text, never its
# compressed bytes.
DECOMPRESS = {
    ".gz": gzip.decompress,
    ".tgz": gzip.decompress,
    ".xz": lzma.decompress,
    ".txz": lzma.decompress,
    ".bz2": bz2.decompress,
    ".tbz": bz2.decompress,
    ".tbz2": bz2.decompress,
    ".zst": unzstd,
    ".tzst": unzstd,
}


def plain(path: str, data: bytes) -> bytes:
    """``data`` decompressed when ``path`` names a compressed file; ValueError when it
    cannot be (the scan cannot run)."""
    unpack = DECOMPRESS.get(os.path.splitext(path)[1].lower())
    if unpack is None or not data:
        return data
    try:
        return unpack(data)
    except (
        EOFError,
        OSError,
        zlib.error,
        lzma.LZMAError,
        ValueError,
        subprocess.CalledProcessError,
    ) as error:
        raise ValueError(f"{path}: {error}") from error


def members(path: str, data: bytes) -> list[str]:
    """The failing lines of the regular members of the tar archive ``data``, read
    whole; ValueError when it is damaged or data follows its end."""
    found = []
    try:
        with tarfile.open(fileobj=io.BytesIO(data), mode="r:") as tar:
            for member in tar:
                content = tar.extractfile(member) if member.isfile() else None
                if content is not None:
                    name = f"{path}/{member.name}"
                    text = plain(name, content.read()).decode(errors="replace")
                    found += lines(name, text, is_code(name))
            end = tar.offset
    except tarfile.TarError as error:
        raise ValueError(f"{path}: {error}") from error
    if data[end:].strip(b"\0"):
        raise ValueError(f"{path}: data after the archive's end")
    return found


def lines(
    where: str, text: str, code: bool, seen: frozenset[str] = frozenset()
) -> list[str]:
    """``where:line: kinds`` for each line of ``text`` not in ``seen`` that fails; in
    ``code``, CJK outside string literals fails too."""
    if not PRIVATE.search(text) and not (code and CJK.search(text)):
        return []
    found = []
    for number, line in enumerate(text.split("\n"), 1):
        if line in seen:
            continue
        kinds = [
            m.lastgroup or "" for m in PRIVATE.finditer(line) if m[0].lower() != EMAIL
        ]
        if code and CJK.search(STRING.sub("", line)):
            kinds.append("CJK")
        if kinds:
            found.append(f"{where}:{number}: {' '.join(kinds)}")
    return found


def is_code(path: str) -> bool:
    """Whether CJK fails in ``path``: a code file under CODE_ROOTS, not a fixture."""
    parts = path.split("/")
    return parts[0] in CODE_ROOTS and path.endswith(CODE) and "fixtures" not in parts


def git(root: Path, *args: str) -> bytes:
    return subprocess.run(
        ("git", *args), cwd=root, stdout=subprocess.PIPE, check=True
    ).stdout


def scan(root: Path, base: str) -> list[str]:
    """The failing lines that the working tree of ``root`` and the commits
    ``base..HEAD`` add over ``base``."""
    # Each change is ":<REV mode> <mode> <REV blob> <blob> <kind>" and its path.
    status = git(root, "diff", "--raw", "--no-renames", "-z", base).decode().split("\0")
    untracked = git(root, "ls-files", "-z", "--others", "--exclude-standard")
    changed = [
        (meta.split()[-1], meta.startswith(":120000"), path)
        for meta, path in zip(status[::2], status[1::2])
    ]
    changed += [("A", False, path) for path in untracked.decode().split("\0") if path]
    found = []
    for kind, old_link, path in changed:
        if kind == "D" or path in ALLOWED:
            continue
        file = root / path
        # A symbolic link's blob is its target's text, never compressed.
        if file.is_symlink():
            data = os.readlink(file).encode()
        else:
            data = plain(path, file.read_bytes())
            if path.lower().endswith(ARCHIVES):
                found += members(path, data)
                continue
        old = b"" if kind == "A" else git(root, "cat-file", "blob", f"{base}:{path}")
        old = old if old_link else plain(path, old)
        seen = frozenset(old.decode(errors="replace").split("\n"))
        found += lines(path, data.decode(errors="replace"), is_code(path), seen)
    log = git(root, "log", "-z", "--format=%H%n%B", f"{base}..HEAD").decode()
    for entry in filter(None, log.split("\0")):
        commit, _, message = entry.partition("\n")
        found += lines(f"commit {commit[:12]}", message, False)
    return found


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--base", required=True, help="the commit the candidate builds on"
    )
    base = parser.parse_args(argv).base
    try:
        root = Path(
            git(Path.cwd(), "rev-parse", "--show-toplevel").decode().rstrip("\n")
        )
        found = scan(root, base)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"privacy_scan: {error}", file=sys.stderr)
        return 2
    for line in found:
        print(line)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
