"""Use the compiler's locked SQLite for CPython SQL tests.

The runner's system library can have a different planner and no percentile_cont.
This build is only for the test interpreter, never for a Pietto wheel.
"""

from __future__ import annotations

import argparse
from contextlib import closing
import hashlib
import io
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import tomllib
import urllib.request

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from scripts.rebuild_release_wheel import QUALIFIED_IMAGE

ROOT = Path(__file__).resolve().parents[1]


def amalgamation(archive_path: Path | None = None) -> bytes:
    lock = tomllib.loads((ROOT / "rust/Cargo.lock").read_text(encoding="utf-8"))
    (pin,) = [p for p in lock["package"] if p["name"] == "libsqlite3-sys"]
    crate = f"libsqlite3-sys-{pin['version']}"
    if archive_path is None:
        url = f"https://static.crates.io/crates/libsqlite3-sys/{crate}.crate"
        with urllib.request.urlopen(url, timeout=60) as response:
            data = response.read()
    else:
        data = archive_path.read_bytes()
    if hashlib.sha256(data).hexdigest() != pin["checksum"]:
        raise ValueError("libsqlite3-sys archive differs from Cargo.lock")
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
        source = archive.extractfile(f"{crate}/sqlite3/sqlite3.c")
        if source is None:
            raise ValueError("no SQLite amalgamation in libsqlite3-sys")
        return source.read()


def probe(qualified: bool) -> None:
    import sqlite3

    with closing(sqlite3.connect(":memory:")) as db:
        result = db.execute(
            "SELECT sqlite_version(), percentile_cont(2, 0.5)"
        ).fetchone()
        print("SQL test engine", result)
        if result != ("3.53.2", 2.0):
            raise SystemExit("unexpected SQLite test engine")
        if qualified:
            sys.path.insert(0, str(ROOT / "tests"))
            from _pietto_sql_sqlite import observe, refusal

            build = observe(db)
            if reason := refusal(build):
                raise SystemExit(f"{reason} {build}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--qualified",
        action="store_true",
        help="use the release compiler and verify the full build",
    )
    parser.add_argument(
        "--crate",
        type=Path,
        help="local libsqlite3-sys archive, checked against Cargo.lock",
    )
    args = parser.parse_args()
    if args.qualified and (
        sys.platform != "linux"
        or platform.machine() != "x86_64"
        or sys.maxsize != 2**63 - 1
    ):
        parser.error("--qualified requires Linux x86-64")
    target = Path(os.environ["RUNNER_TEMP"]).resolve() / "pietto-sqlite"
    target.mkdir(mode=0o700)
    (target / "sqlite3.c").write_bytes(amalgamation(args.crate))
    features = ["PERCENTILE", "MATH_FUNCTIONS", "FTS5", "RTREE"]
    libraries = []
    if sys.platform == "win32":
        # Load the DLL next to the importing extension without changing the
        # runner's Python installation.
        shutil.copyfile(
            Path(sys.base_prefix) / "DLLs/_sqlite3.pyd", target / "_sqlite3.pyd"
        )
        command = ["clang", "-DSQLITE_API=__declspec(dllexport)", "-o", "sqlite3.dll"]
        variable = "PYTHONPATH"
    else:
        command = ["cc"]
        if args.qualified:
            features.extend(
                ["DBSTAT_VTAB", "FTS3", "FTS3_PARENTHESIS", "FTS4", "GEOPOLY"]
            )
            command = [
                "docker",
                "run",
                "--rm",
                "--network=none",
                "--user",
                f"{os.getuid()}:{os.getgid()}",
                "-v",
                f"{target}:/build",
                "-w",
                "/build",
                QUALIFIED_IMAGE,
                "gcc",
                # libsqlite3-sys's POSIX flags are absent from PRAGMA compile_options.
                "-DHAVE_LOCALTIME_R",
                "-DHAVE_USLEEP=1",
                "-D_POSIX_THREAD_SAFE_FUNCTIONS",
            ]
        command.extend(["-fPIC", "-o", "libsqlite3.so.0"])
        libraries.append("-lm")
        variable = "LD_LIBRARY_PATH"
    command.extend(["-O3" if args.qualified else "-O2", "-shared"])
    command.extend("-DSQLITE_ENABLE_" + name for name in features)
    subprocess.run([*command, "sqlite3.c", *libraries], cwd=target, check=True)
    before = os.environ.get(variable)
    value = str(target) + (os.pathsep + before if before else "")
    subprocess.run(
        [sys.executable, "-c", f"from ci_sqlite import probe; probe({args.qualified})"],
        cwd=ROOT / "scripts",
        env={**os.environ, variable: value},
        check=True,
    )
    with Path(os.environ["GITHUB_ENV"]).open("a", encoding="utf-8") as output:
        print(f"{variable}={value}", file=output)


if __name__ == "__main__":
    main()
