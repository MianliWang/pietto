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

cargo also rebuilds a crate whose dependency's build is newer than its own, and a
third-party layer can be newer than the Pietto layer restored over it: one evicted is saved
again by the next push, whose Pietto key, hit, is never saved again, so each later run would
rebuild every Pietto crate until rust/ changed (lane cispeed: four jobs of each push after
b16e2234c, the Linux wheel's among them). So each file of every Pietto build left is dated
now, at one instant: the files it lists are older (dated back, or its build was deleted),
the third-party builds under it are older and of the same key, and a build that cargo makes
in this run is newer, so what depends on it still rebuilds.

Last, it makes rust/target/tmp, the tests' CARGO_TARGET_TMPDIR, on every run: cargo makes it
only when it compiles an integration test or a bench, and the save action deletes it before
the third-party layer is saved, so a run in which cargo compiles none of the job's integration
tests or benches (both layers hit, as on a push that changes nothing under rust/, or a change
only to unit-test code or to crates outside the job's selection) would start the tests without
it, and a test that makes its directory there with create_dir fails with ENOENT unless another
test happened to make the parent first.

Usage: ci_rust_cache.py DEPS_MANIFEST OWN_MANIFEST  (an empty or missing manifest, a layer
not restored, dates none of its files back). Before saving a new third-party layer,
ci_rust_cache.py --trim-deps omits duplicate outputs from it.
Runs from the repository root, with the runner's Python.
"""

from __future__ import annotations

import glob
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

OLD = 946684800  # 2000-01-01T00:00:00Z


def _archived_objects(out: Path, ar: str) -> set[bytes]:
    members: set[bytes] = set()
    for archive in out.glob("*.a"):
        if (
            archive.name
            not in ("libduckdb.a", "libduckdb_static_extension_autoregister.a")
            or archive.is_symlink()
            or not archive.is_file()
        ):
            return set()
        with archive.open("rb") as stream:
            # A thin archive may refer to a member of the other library.
            if stream.read(8) != b"!<arch>\n":
                return set()
        listing = subprocess.run([ar, "t", archive], capture_output=True)
        if listing.returncode:
            return set()
        members.update(listing.stdout.splitlines())
    return members


def trim_deps() -> tuple[int, int]:
    """Omit duplicate files before the two build layers are separated."""
    ar = shutil.which("ar")
    duplicates: set[Path] = set()
    for layout in ("*", "*/*"):
        for build in Path("rust/target").glob(f"{layout}/build"):
            # Cargo recreates the profile's hard links even on a fresh build.
            for crate in ("pietto-cli-core", "pietto-native"):
                for src in build.glob(f"{crate}/*/out/*"):
                    export = build.parent / src.name
                    if (
                        export.is_file()
                        and not export.is_symlink()
                        and src.resolve() == src.absolute()
                        and export.samefile(src)
                    ):
                        duplicates.add(export)
            if ar is None:
                continue
            for out in build.glob("libduckdb-sys/*/out"):
                if out.resolve() != out.absolute():
                    continue
                members = _archived_objects(out, ar)
                duplicates.update(
                    obj
                    for obj in out.glob("*.o")
                    if os.fsencode(obj.name) in members
                    and not obj.is_symlink()
                    and obj.is_file()
                )
    size = sum(path.stat().st_size for path in duplicates)
    for path in duplicates:
        path.unlink()
    return len(duplicates), size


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


def builds(top: str) -> list[str]:
    """The build directories of the path crates under rust/<top>/."""
    return [
        unit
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


def prune() -> int:
    dropped = [
        unit for top in ("crates", "vendor") for unit in builds(top) if stale(unit)
    ]
    for unit in dropped:
        shutil.rmtree(unit)
    return len(dropped)


def date_now() -> int:
    kept = builds("crates")
    now = time.time()
    for unit in kept:
        for root, _dirs, files in os.walk(unit):
            for name in files:
                os.utime(os.path.join(root, name), (now, now))
    return len(kept)


def main(deps: str, own: str) -> None:
    dated, tracked = date_back(deps, own)
    print(f"dated back {dated} of {tracked} tracked rust/ files")
    print(f"deleted {prune()} stale builds of path crates")
    print(f"dated {date_now()} builds of Pietto's crates now")
    os.makedirs(os.path.join("rust", "target", "tmp"), exist_ok=True)


if __name__ == "__main__":
    if sys.argv[1:] == ["--trim-deps"]:
        count, size = trim_deps()
        print(
            f"omitted {count} duplicate files ({size} bytes) from the third-party layer"
        )
    else:
        main(*sys.argv[1:3])
