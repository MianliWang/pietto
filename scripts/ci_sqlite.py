"""Use the compiler's locked SQLite for the hosted CPython SQL tests.

The runner's system library can have a different planner and no percentile_cont.
This build is only for the test interpreter, never for a Pietto wheel.
"""

from __future__ import annotations

import hashlib
import io
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tomllib
import urllib.request

ROOT = Path(__file__).resolve().parents[1]


def amalgamation() -> bytes:
    lock = tomllib.loads((ROOT / "rust/Cargo.lock").read_text(encoding="utf-8"))
    (pin,) = [p for p in lock["package"] if p["name"] == "libsqlite3-sys"]
    crate = f"libsqlite3-sys-{pin['version']}"
    url = f"https://static.crates.io/crates/libsqlite3-sys/{crate}.crate"
    with urllib.request.urlopen(url, timeout=60) as response:
        data = response.read()
    if hashlib.sha256(data).hexdigest() != pin["checksum"]:
        raise ValueError("libsqlite3-sys archive differs from Cargo.lock")
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
        source = archive.extractfile(f"{crate}/sqlite3/sqlite3.c")
        if source is None:
            raise ValueError("no SQLite amalgamation in libsqlite3-sys")
        return source.read()


def main() -> None:
    target = Path(os.environ["RUNNER_TEMP"]) / "pietto-sqlite"
    target.mkdir(mode=0o700)
    (target / "sqlite3.c").write_bytes(amalgamation())
    features = [
        "-DSQLITE_ENABLE_" + name
        for name in ("PERCENTILE", "MATH_FUNCTIONS", "FTS5", "RTREE")
    ]
    if sys.platform == "win32":
        # Load the DLL next to the importing extension without changing the
        # runner's Python installation.
        shutil.copyfile(
            Path(sys.base_prefix) / "DLLs/_sqlite3.pyd", target / "_sqlite3.pyd"
        )
        command = ["clang", "-DSQLITE_API=__declspec(dllexport)", "-o", "sqlite3.dll"]
        variable = "PYTHONPATH"
    else:
        command = ["cc", "-fPIC", "-o", "libsqlite3.so.0"]
        variable = "LD_LIBRARY_PATH"
    subprocess.run(
        [*command, "-O2", "-shared", *features, "sqlite3.c"], cwd=target, check=True
    )
    before = os.environ.get(variable)
    value = str(target) + (os.pathsep + before if before else "")
    probe = """import sqlite3
with sqlite3.connect(':memory:') as db:
    result = db.execute('SELECT sqlite_version(), percentile_cont(2, 0.5)').fetchone()
    print('SQL test engine', result)
    if result != ('3.53.1', 2.0):
        raise SystemExit('unexpected SQLite test engine')
"""
    subprocess.run(
        [sys.executable, "-c", probe], env={**os.environ, variable: value}, check=True
    )
    with Path(os.environ["GITHUB_ENV"]).open("a", encoding="utf-8") as output:
        print(f"{variable}={value}", file=output)


if __name__ == "__main__":
    main()
