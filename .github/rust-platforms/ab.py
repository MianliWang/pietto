"""A/B the native wheel in dist/ against the pure build of this tree (rust-platforms.yml).

    python -I .github/rust-platforms/ab.py     (cwd: the repository root)
    AB_SHARD=K/N python -I .github/rust-platforms/ab.py     (one shard of N, K in 0..N-1)

Two venvs under $RUNNER_TEMP: the native wheel and the pure Python oracle (pip install of this
tree); each gets ab-requirements.txt (the ANTLR runtime and uv_build, by hash) first.
corpus.tar.xz (the porting sandbox's tools/native/platform/build_pack.py) holds the
database-free corpus subset: the harness baseline tables and every input file once by sha256;
materialize() writes them out as $RUNNER_TEMP/baseline, and the harness checks each input's digest
before any cell runs. AB_SHARD keeps the cells whose position in the sorted cell list is K modulo N
(default 0/1: all). On Windows the lsp cells are left out: the harness replays an LSP session only
under a cwd it can write into a plain file:// URI (harness.py URI_SAFE), which a drive path is not.
Exits with harness.py's code: 0 equal, 1 divergent, 2 error.
"""

import json
import os
from pathlib import Path, PurePosixPath
import subprocess
import sys
import tarfile

HERE = Path(__file__).resolve().parent
NT = os.name == "nt"


def materialize(pack: Path, dest: Path, shard: str = "0/1", lsp: bool = True) -> int:
    """Write the pack's baseline to ``dest`` with the cells of ``shard`` (K/N), without the lsp cells
    unless ``lsp``; return the number of cells."""

    k, n = (int(x) for x in shard.split("/"))
    if not 0 <= k < n:
        raise SystemExit(f"AB_SHARD {shard!r} is not K/N with 0 <= K < N")
    with tarfile.open(pack) as tar:
        members = {m.name: tar.extractfile(m).read() for m in tar if m.isfile()}

    def rows(name: str) -> list[dict]:
        return [json.loads(line) for line in members[name].decode("utf-8").splitlines()]

    def write(rel: str, data: bytes) -> None:
        pure = PurePosixPath(rel)
        # Windows reads a backslash in a part as a separator and a ":" as a drive or an NTFS stream
        if pure.is_absolute() or any(part == ".." or "\\" in part or ":" in part for part in pure.parts):
            raise SystemExit(f"unsafe path in the pack: {rel}")
        path = dest.joinpath(*pure.parts)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)

    cells = sorted((m for m in members if m.startswith("baseline/corpus/cells/")), key=str.encode)
    ids = sorted((r["id"] for m in cells for r in rows(m) if lsp or not r["id"].startswith("lsp.")), key=str.encode)
    keep = set(ids[k::n])
    for name in cells:
        for table in (name, name.replace("baseline/corpus/cells/", "baseline/golden/index/")):
            lines = members[table].splitlines(keepends=True)
            write(table[len("baseline/") :], b"".join(line for line in lines if json.loads(line)["id"] in keep))
    write("corpus/manifest.json", members["baseline/corpus/manifest.json"])
    write("corpus/inputs.jsonl", members["baseline/corpus/inputs.jsonl"])
    layout = {r["id"]: r["files"] for r in rows("layout.jsonl")}
    for record in rows("baseline/corpus/inputs.jsonl"):
        where = f"corpus/inputs/{record['id']}"
        if record["kind"] == "file":
            write(where, members[f"blobs/{record['sha256']}"])
        elif record["kind"] == "tree":
            for rel, digest in layout[record["id"]].items():
                write(f"{where}/{rel}", members[f"blobs/{digest}"])
    return len(keep)


def venv(tmp: Path, name: str, requirement: str, implementation: str) -> Path:
    root = tmp / name
    subprocess.run([sys.executable, "-m", "venv", str(root)], check=True)
    bin_dir = root / ("Scripts" if NT else "bin")
    python = str(bin_dir / ("python.exe" if NT else "python"))
    pip = [python, "-m", "pip", "install", "--disable-pip-version-check"]
    # Only hash-pinned files come from the index; pietto itself (the wheel, or this tree built by
    # the pinned uv_build) is installed without it.
    pins = ["--require-hashes", "--no-deps", "--only-binary", ":all:", "-r", str(HERE / "ab-requirements.txt")]
    subprocess.run([*pip, *pins], check=True)
    # uv_build's hook runs the uv-build found on PATH; pip adds the venv's scripts only when isolated.
    path = {**os.environ, "PATH": os.pathsep.join([str(bin_dir), os.environ.get("PATH", "")])}
    subprocess.run([*pip, "--no-deps", "--no-index", "--no-build-isolation", requirement], check=True, env=path)
    # A broken extension must not pass as a pure install that trivially equals the oracle.
    check = f"from pietto import _dispatch; assert _dispatch.implementation() == {implementation!r}"
    subprocess.run([python, "-I", "-c", check], check=True)
    spec = {
        "name": name,
        "cli": [str(bin_dir / ("pietto.exe" if NT else "pietto"))],
        "api": [python, "-I", str(HERE / "api_driver.py")],
        "path": [str(bin_dir)],
    }
    path = tmp / f"{name}.json"
    path.write_text(json.dumps(spec, indent=1), encoding="utf-8")
    return path


def main() -> int:
    tmp = Path(os.environ["RUNNER_TEMP"])
    shard = os.environ.get("AB_SHARD", "0/1")
    (wheel,) = Path("dist").glob("*.whl")
    native = venv(tmp, "native", str(wheel), "native")
    oracle = venv(tmp, "oracle", ".", "python")
    baseline = tmp / "baseline"
    cells = materialize(HERE / "corpus.tar.xz", baseline, shard, lsp=not NT)
    run_dir = tmp / "ab"
    code = subprocess.run(
        [sys.executable, "-I", str(HERE / "harness.py"), "ab", "--baseline", str(baseline),
         "--oracle", str(oracle), "--candidate", str(native), "--run-dir", str(run_dir), "--jobs", "4"]
    ).returncode
    report = run_dir / "report.json"
    summary = json.loads(report.read_text(encoding="utf-8")) if report.exists() else {}
    with open(os.environ.get("GITHUB_STEP_SUMMARY", os.devnull), "a", encoding="utf-8") as out:
        totals = {k: summary.get(k) for k in ("cells", "identical", "divergent", "value_equal_only", "masked")}
        out.write(f"harness exit {code} for {wheel.name}, shard {shard} ({cells} cells): {json.dumps(totals)}\n")
        out.write(f"by family: {json.dumps(summary.get('by_family', {}))}\n")
    return code


if __name__ == "__main__":
    sys.exit(main())
