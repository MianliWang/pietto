"""Rebuild rust/vendor/duckdb: the crates.io duckdb crate plus Pietto's pending patch.

The patch adds two things: ``stream_arrow_pending``, DuckDB's pending result,
and ``write_bound_rows``, a table function's output whose strings point into
the bound batch, so that the scan never copies them into an engine heap that
throws beyond ``memory_limit``.

    python3 -I scripts/vendor_duckdb.py [--check]

Takes ``duckdb-VERSION.crate`` from cargo's registry cache (when it is not
there, cargo fetches it through a throwaway manifest and checks it against the
index), checks its sha256 against ``SHA256``, unpacks it and applies
``rust/vendor/patches/duckdb-VERSION-pending.patch`` (``patch -p1``, no fuzz).
Without ``--check`` it replaces ``rust/vendor/duckdb`` with the result (a bump:
set ``VERSION`` and ``SHA256``, rename the patch, then run it); with
``--check`` it writes nothing and fails on any file of ``rust/vendor/duckdb``
that is missing, extra or different. Either way it checks that
``rust/Cargo.lock`` takes duckdb ``VERSION`` from the vendored path (no
``source`` line), so the ``[patch.crates-io]`` entry is in use. Scratch goes to
``TMPDIR``.
"""

from __future__ import annotations

import hashlib
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
VERSION = "1.20001.0"
# The .crate's sha256 as both the crates.io index and its API publish it.
SHA256 = "eb19e64a2117302336d7e1cc85156b04e7cc2e6fbd974df918cf3b90d35e9f05"


def files(root: Path) -> dict[str, bytes]:
    return {
        p.relative_to(root).as_posix(): p.read_bytes()
        for p in sorted(root.rglob("*"))
        if p.is_file()
    }


def crate_file(rust: Path, scratch: Path) -> Path:
    name = f"duckdb-{VERSION}.crate"
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    cache = cargo_home / "registry/cache"
    found = sorted(cache.glob(f"*/{name}"))
    if not found:
        fetch = scratch / "fetch"
        (fetch / "src").mkdir(parents=True)
        (fetch / "src/lib.rs").write_text("", encoding="utf-8")
        (fetch / "Cargo.toml").write_text(
            '[package]\nname = "fetch"\nversion = "0.0.0"\nedition = "2024"\n\n'
            f'[dependencies]\nduckdb = {{ version = "={VERSION}", '
            "default-features = false }\n\n[workspace]\n",
            encoding="utf-8",
        )
        # The tree's lock keeps every other crate at its vetted version;
        # cargo re-resolves only duckdb.
        shutil.copyfile(rust / "Cargo.lock", fetch / "Cargo.lock")
        # From the checkout, so rustup takes the toolchain rust-toolchain.toml pins.
        subprocess.run(
            ["cargo", "fetch", "--manifest-path", str(fetch / "Cargo.toml")],
            check=True,
            cwd=REPO_ROOT,
        )
        found = sorted(cache.glob(f"*/{name}"))
    for path in found:
        if hashlib.sha256(path.read_bytes()).hexdigest() == SHA256:
            return path
    raise SystemExit(f"[vendor-duckdb] error: no {name} with sha256 {SHA256}")


def rebuild(rust: Path, scratch: Path) -> Path:
    prefix = f"duckdb-{VERSION}/"
    with tarfile.open(crate_file(rust, scratch), "r:gz") as crate:
        members = crate.getmembers()
        if not all(
            m.name.startswith(prefix) and (m.isfile() or m.isdir()) for m in members
        ):
            raise SystemExit(
                "[vendor-duckdb] error: the crate holds an entry outside its "
                "directory or not a file"
            )
        crate.extractall(scratch, filter="data")
    tree = scratch / prefix
    patch = rust / f"vendor/patches/duckdb-{VERSION}-pending.patch"
    subprocess.run(
        [
            "patch",
            "-p1",
            "-s",
            "-F0",
            "--forward",
            "--no-backup-if-mismatch",
            "-d",
            str(tree),
            "-i",
            str(patch),
        ],
        check=True,
        stdin=subprocess.DEVNULL,
    )
    return tree


def main(argv: list[str]) -> int:
    if argv not in ([], ["--check"]):
        raise SystemExit("usage: vendor_duckdb.py [--check]")
    rust = REPO_ROOT / "rust"
    vendor = rust / "vendor/duckdb"
    status = 0
    with tempfile.TemporaryDirectory(prefix="vendor-duckdb-") as scratch:
        tree = rebuild(rust, Path(scratch))
        if not argv:
            shutil.rmtree(vendor, ignore_errors=True)
            shutil.copytree(tree, vendor)
            print(f"[vendor-duckdb] wrote rust/vendor/duckdb from duckdb {VERSION}")
        else:
            want, have = files(tree), files(vendor) if vendor.is_dir() else {}
            for path in sorted(want.keys() | have.keys()):
                if want.get(path) != have.get(path):
                    kind = (
                        "missing"
                        if path not in have
                        else "extra"
                        if path not in want
                        else "differs"
                    )
                    print(
                        f"[vendor-duckdb] error: {kind}: rust/vendor/duckdb/{path}",
                        file=sys.stderr,
                    )
                    status = 1
    lock = tomllib.loads((rust / "Cargo.lock").read_text(encoding="utf-8"))
    entries = [
        (p["version"], p.get("source"))
        for p in lock["package"]
        if p["name"] == "duckdb"
    ]
    if entries != [(VERSION, None)]:
        print(
            f"[vendor-duckdb] error: rust/Cargo.lock does not take duckdb {VERSION} "
            f"from rust/vendor/duckdb: {entries}",
            file=sys.stderr,
        )
        status = 1
    if status == 0 and argv:
        print(
            f"[vendor-duckdb] verified rust/vendor/duckdb: duckdb {VERSION} "
            f"({SHA256[:12]}) plus its pending patch"
        )
    return status


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
