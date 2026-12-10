"""Ready a restored Rust build cache for cargo (the native CI jobs, PL.153 (4)).

cargo rebuilds a path crate whose sources are newer than its last build, and a checkout
dates every file now. The third-party layer holds the build of rust/vendor/ and the Pietto
layer the build of every other crate; a file whose mode and blob equal its entry in the
manifest of the layer that holds its crate is the file that build read, so an old date is
true. Every other file keeps its checkout date, and cargo rebuilds its crate and their
dependents.

A crate's build that a job no longer uses stays in the restored layer, and the next save
would file it under the newer manifest: once its sources changed, their old date would make
cargo take it as fresh when it comes back. So before cargo runs, each build of a path crate
(rust/crates/, rust/vendor/) is deleted when a file its rustc dep-info lists is newer than
that dep-info or gone: cargo would rebuild it if this run used it, and incremental builds
are off, so only an unused one is lost, the one that could come back stale. A path crate's
build-script run is deleted too: cargo runs it again (pietto-native's reads src/pietto,
outside rust/, which is never dated back, so it reruns on every checkout anyway). Every
build left was rebuilt from the files it lists or read only files dated back, so the next
save's manifest is true of it.

Usage: ci_rust_cache.py DEPS_MANIFEST OWN_MANIFEST  (an empty or missing manifest, a layer
not restored, dates none of its files back). Runs from the repository root, with the
runner's Python.
"""

from __future__ import annotations

import glob
import os
import shutil
import subprocess
import sys

OLD = 946684800  # 2000-01-01T00:00:00Z


def entries(manifest: str) -> set[bytes]:
    if not manifest or not os.path.exists(manifest):
        return set()
    with open(manifest, "rb") as handle:
        return {entry for entry in handle.read().split(b"\0") if entry}


def date_back(deps: str, own: str) -> tuple[int, int]:
    listing = subprocess.run(
        ["git", "ls-files", "--stage", "-z", "--", "rust"],
        check=True,
        capture_output=True,
    ).stdout
    current = [entry for entry in listing.split(b"\0") if entry]
    layers = {True: entries(deps), False: entries(own)}
    dated = 0
    for entry in current:
        name = os.fsdecode(entry.split(b"\t", 1)[1])
        regular = entry.split(b" ", 1)[0] in (b"100644", b"100755")
        if regular and entry in layers[name.startswith("rust/vendor/")]:
            os.utime(name, (OLD, OLD))
            dated += 1
    return dated, len(current)


def stale(unit: str) -> bool:
    if os.path.isdir(os.path.join(unit, "run")):
        return True
    infos = glob.glob(os.path.join(unit, "out", "*.d"))
    for info in infos:
        built = os.stat(info).st_mtime
        with open(info, encoding="utf-8") as handle:
            sources = handle.readline().partition(": ")[2].split()
        for source in sources:
            # rustc runs in rust/, the workspace root; an absolute path stays one.
            path = os.path.join("rust", source)
            if not os.path.exists(path) or os.stat(path).st_mtime > built:
                return True
    return not infos


def prune() -> int:
    units = [
        unit
        for top in ("crates", "vendor")
        for manifest in glob.glob(os.path.join("rust", top, "*", "Cargo.toml"))
        for layout in ("*", os.path.join("*", "*"))
        for unit in glob.glob(
            os.path.join(
                "rust",
                "target",
                layout,
                "build",
                os.path.basename(os.path.dirname(manifest)),
                "*",
            )
        )
    ]
    dropped = [unit for unit in units if stale(unit)]
    for unit in dropped:
        shutil.rmtree(unit)
    return len(dropped)


def main(deps: str, own: str) -> None:
    dated, tracked = date_back(deps, own)
    print(f"dated back {dated} of {tracked} tracked rust/ files")
    print(f"deleted {prune()} stale builds of path crates")


if __name__ == "__main__":
    main(*sys.argv[1:3])
