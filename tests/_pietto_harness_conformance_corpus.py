"""The conformance corpus: the stored pack, its materialized baseline and the cell selection.

``tests/conformance/corpus.tar.xz`` holds the database-free corpus of the
reference release (``tests/conformance/README.md``), its ``exec`` cells the
in-process execution sessions: ``corpus/manifest.json``,
``corpus/inputs.jsonl``, ``corpus/cells/*.jsonl``, ``golden/index/*.jsonl``
(one row per cell: exit code, part digests and the
``pietto-conformance-outcome-1`` digest), ``layout.jsonl`` (each tree input's files
and links) and ``blobs/<sha256>`` (every distinct input file once); its
``golden/masks.jsonl`` gives way to ``tests/conformance/masks.jsonl``, the digest of each
stdout that prints a query bundle, its bundle frames empty. The pack is binary, so Git's ``* text=auto
eol=lf`` never rewrites an input's line endings. ``materialize`` writes the
selected cells' baseline and inputs out; ``Corpus`` loads it and cross-checks
it, and checks every input against its digest before any cell runs. A cell
under env ``E0-linux`` has an in-tree file name or an argument that is not
UTF-8 (a surrogate escape in the pack's JSON); it runs on Linux only.
"""

from __future__ import annotations

import fnmatch
import hashlib
import json
from pathlib import Path, PurePosixPath
import os
import posixpath
import shutil
import sys
import tarfile
from typing import Callable

CONFORMANCE = Path(__file__).resolve().parent / "conformance"
PACK = CONFORMANCE / "corpus.tar.xz"
MASKS = CONFORMANCE / "masks.jsonl"
REGISTER = CONFORMANCE / "register.toml"
SCHEMAS = ("conformance-manifest-1", "conformance-manifest-1-draft")
KINDS = ("cli", "api", "lsp", "exec")
OUT = "pietto-out"
# The fixed CI subsets: every cell whose position in the sorted list of its kind's cells (the
# exec cells or all others) is 0 modulo that kind's stride, plus the first cell of every route
# and of every lsp and exec variant the stride misses.
STRIDE = 199
EXEC_STRIDE = 47
LINUX_ENV = "E0-linux"
LINUX_ONLY = "Linux only: a file name or argument that is not UTF-8, which macOS (APFS) and Windows cannot store"


class CorpusError(Exception):
    """A pack, corpus or selection defect: the comparison stops (fail closed)."""


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def utf8(text: str) -> bytes:
    return text.encode("utf-8")


def fsname(text: str) -> bytes:
    """An in-tree file name's bytes; a name that is not UTF-8 is held as surrogate escapes."""

    return text.encode("utf-8", "surrogateescape")


def read_jsonl(data: bytes) -> list[dict]:
    return [json.loads(line) for line in data.decode("utf-8").splitlines()]


def split_cell(ident: str) -> list[str]:
    parts = ident.split("::")
    if len(parts) != 4 or not all(parts):
        raise CorpusError(f"cell id {ident!r} is not route::variant::input::env")
    return parts


def safe_relative(path: str) -> bool:
    pure = PurePosixPath(path)
    return bool(path) and not pure.is_absolute() and ".." not in pure.parts


def split_selector(selector: str) -> list[str]:
    patterns = selector.split("::")
    if len(patterns) != 4:
        raise CorpusError(f"selector {selector!r} needs four '::' segments")
    return patterns


def selector_matches(selector: str, ident: str) -> bool:
    """A register selector: four ``::`` segments, each an ``fnmatchcase`` glob of its own segment."""

    return all(
        fnmatch.fnmatchcase(part, pattern)
        for pattern, part in zip(split_selector(selector), split_cell(ident))
    )


def ids_digest(ids) -> str:
    return sha(b"".join(utf8(ident) + b"\n" for ident in sorted(ids, key=utf8)))


def family(ident: str) -> str:
    """The cell's output family, a label for counts; the comparison is bytes."""

    route, variant = split_cell(ident)[:2]
    if route.startswith("exec."):
        return "exec"
    if route == "api.cli":
        return "argparse"
    if route == "project.emit.bundle":
        return "bundle"
    if route.startswith("lsp."):
        return "lsp"
    if route in ("file.fmt", "file.migrate", "project.check.fmt"):
        return "fmt-migrate"
    if route == "api.compiler" or variant.startswith(("json", "all-")):
        return "json"
    if route.startswith(("file.emit-sql.", "project.emit.")):
        return "sql"
    if route in ("file.explain", "project.explain"):
        return "explain-text"
    if route in ("file.check", "project.check.check"):
        return "diagnostics-text"
    return "other"


def pack_members(pack: Path = PACK) -> dict[str, bytes]:
    with tarfile.open(pack) as tar:
        members = {}
        for member in tar:
            if not member.isfile():
                raise CorpusError(f"pack member {member.name} is not a regular file")
            extracted = tar.extractfile(member)
            assert extracted is not None
            members[member.name] = extracted.read()
    members["golden/masks.jsonl"] = MASKS.read_bytes()
    return members


def pack_ids(members: dict[str, bytes]) -> list[str]:
    """Every cell id of the pack, sorted by UTF-8 bytes."""

    tables = (name for name in members if name.startswith("corpus/cells/"))
    return sorted(
        (row["id"] for name in tables for row in read_jsonl(members[name])), key=utf8
    )


def shard(ids: list[str], spec: str) -> list[str]:
    """The cells whose position in ``ids`` is K modulo N (``spec`` is ``K/N``)."""

    k, n = (int(x) for x in spec.split("/"))
    if not 0 <= k < n:
        raise CorpusError(f"shard {spec!r} is not K/N with 0 <= K < N")
    return ids[k::n]


def runs_here(ident: str) -> bool:
    return split_cell(ident)[3] != LINUX_ENV or sys.platform == "linux"


def is_exec(ident: str) -> bool:
    """An in-process execution session (``exec`` invocation): it needs the execute-duckdb extra."""

    return split_cell(ident)[0].startswith("exec.")


def ci_subset(ids: list[str], exec_cells: bool = False) -> list[str]:
    """The fixed CI subset of the cells other than exec (``exec_cells``: of the exec cells): a
    uniform stride plus the first cell of every route and lsp or exec variant. Linux-only cells
    are in neither, so the subset is the same on every platform."""

    def kind(ident: str) -> str:
        route, variant = split_cell(ident)[:2]
        return f"{route}::{variant}" if route.startswith(("lsp.", "exec.")) else route

    ids = [i for i in ids if is_exec(i) == exec_cells and split_cell(i)[3] != LINUX_ENV]
    picked = set(ids[:: EXEC_STRIDE if exec_cells else STRIDE])
    seen = {kind(i) for i in picked}
    for ident in ids:
        if kind(ident) not in seen:
            seen.add(kind(ident))
            picked.add(ident)
    return sorted(picked, key=utf8)


def _write(
    dest: Path, rel: str, data: bytes | None, portable: bool = True, link: str = ""
) -> None:
    """Write ``data`` at ``rel`` (None: a symbolic link to ``link``); a Linux-only input's
    names need not be portable."""

    pure = PurePosixPath(rel)
    # Windows reads a backslash in a part as a separator and a ":" as a drive or an NTFS stream.
    if pure.is_absolute() or any(
        part in ("", "..") or (portable and ("\\" in part or ":" in part))
        for part in pure.parts
    ):
        raise CorpusError(f"unsafe path in the pack: {rel}")
    path = dest.joinpath(*pure.parts)
    path.parent.mkdir(parents=True, exist_ok=True)
    if data is None:
        path.symlink_to(link)
    else:
        path.write_bytes(data)


def materialize(
    dest: Path, keep: Callable[[str], bool], members: dict[str, bytes] | None = None
) -> "Corpus":
    """Write the cells ``keep`` accepts that run on this platform, their tables and their inputs
    out under ``dest``; load it. The cells left out for the platform are its ``skipped``."""

    members = pack_members() if members is None else members
    kept: set[str] = set()
    skipped: set[str] = set()
    for name, data in sorted(members.items()):
        if name.startswith(("corpus/cells/", "golden/index/")):
            lines = []
            for line in data.splitlines(keepends=True):
                ident = json.loads(line)["id"]
                if keep(ident) and runs_here(ident):
                    kept.add(ident)
                    lines.append(line)
                elif keep(ident):
                    skipped.add(ident)
            _write(dest, name, b"".join(lines))
        elif name in (
            "corpus/manifest.json",
            "corpus/inputs.jsonl",
            "golden/masks.jsonl",
        ):
            _write(dest, name, data)
    layout = {row["id"]: row for row in read_jsonl(members["layout.jsonl"])}
    needed = {split_cell(i)[2] for i in kept}
    linux = {split_cell(i)[2] for i in kept if split_cell(i)[3] == LINUX_ENV}
    for record in read_jsonl(members["corpus/inputs.jsonl"]):
        where, portable = f"corpus/inputs/{record['id']}", record["id"] not in linux
        if record["id"] not in needed:
            continue
        if record["kind"] == "file":
            _write(dest, where, members[f"blobs/{record['sha256']}"])
        elif record["kind"] == "tree":
            row = layout[record["id"]]
            for rel, digest in row["files"].items():
                _write(dest, f"{where}/{rel}", members[f"blobs/{digest}"], portable)
            for rel, target in row.get("links", {}).items():
                inside = posixpath.normpath(
                    posixpath.join(posixpath.dirname(rel), target)
                )
                if target != posixpath.normpath(target) or not safe_relative(inside):
                    raise CorpusError(
                        f"link {where}/{rel} -> {target} leaves its input"
                    )
                _write(dest, f"{where}/{rel}", None, portable, target)
    loaded = Corpus(dest)
    loaded.skipped = sorted(skipped, key=utf8)
    return loaded


def tree_digest(root: Path) -> str:
    lines = []
    for path in sorted(
        (p for p in root.rglob("*") if p.is_symlink() or not p.is_dir()),
        key=lambda p: fsname(p.relative_to(root).as_posix()),
    ):
        rel = path.relative_to(root).as_posix()
        if path.is_symlink():
            lines.append(f"symlink {os.readlink(path)}  {rel}\n")
        elif path.is_file():
            lines.append(f"{sha(path.read_bytes())}  {rel}\n")
        else:
            raise CorpusError(f"non-regular file in input tree {path}")
    return sha(fsname("".join(lines)))


class Corpus:
    """A materialized baseline: manifest, inputs, cell table and stored outcomes, cross-checked."""

    def __init__(self, root: Path):
        self.root = root
        manifest = json.loads(
            (root / "corpus" / "manifest.json").read_text(encoding="utf-8")
        )
        if manifest.get("schema") not in SCHEMAS:
            raise CorpusError(f"unknown manifest schema {manifest.get('schema')!r}")
        self.manifest = manifest
        self.envs = {name: dict(spec["set"]) for name, spec in manifest["envs"].items()}
        platforms = {
            n: s["platform"] for n, s in manifest["envs"].items() if "platform" in s
        }
        if platforms not in ({}, {LINUX_ENV: "linux"}):
            raise CorpusError(f"only env {LINUX_ENV} names a platform, and it is linux")
        self.skipped: list[str] = []
        self.invocations = manifest["invocations"]
        for route, variants in self.invocations.items():
            for variant, spec in variants.items():
                if (
                    spec.get("kind") not in KINDS
                    or spec.get("compare", "bytes") != "bytes"
                    or spec.get("needs")
                ):
                    raise CorpusError(
                        f"{route}::{variant}: not a database-free {KINDS} invocation compared as bytes"
                    )
        self.inputs = self._by_id(
            read_jsonl((root / "corpus" / "inputs.jsonl").read_bytes()), "input"
        )
        if not all(safe_relative(i) for i in self.inputs):
            raise CorpusError("an input id is not a safe relative path")
        self.cells = self._table(root / "corpus" / "cells", "cell")
        self.index = self._table(root / "golden" / "index", "index row")
        masks = root / "golden" / "masks.jsonl"
        self.masks = (
            self._by_id(read_jsonl(masks.read_bytes()), "mask")
            if masks.exists()
            else {}
        )
        if set(self.cells) != set(self.index):
            raise CorpusError(
                "the cell table and the stored outcomes cover different cells"
            )
        for ident, cell in self.cells.items():
            route, variant, input_id, env = split_cell(ident)
            spec = self.invocations.get(route, {}).get(variant)
            if spec is None or env not in self.envs:
                raise CorpusError(
                    f"{ident}: no invocation {route}::{variant} or no env {env}"
                )
            if input_id not in self.inputs and (
                spec["kind"] == "lsp" or any("{input}" in a for a in spec["argv"])
            ):
                raise CorpusError(f"{ident}: input {input_id} is not in inputs.jsonl")
            row = self.index[ident]
            if (
                row["outcome"] != cell["outcome"]
                or row.get("argv", spec["argv"]) != spec["argv"]
            ):
                raise CorpusError(
                    f"{ident}: the stored outcome disagrees with the cell table or invocation"
                )
            if not all(safe_relative(path) for path in row["files"]):
                raise CorpusError(f"{ident}: unsafe file path in the stored outcome")
        self.ids = sorted(self.cells, key=utf8)

    @staticmethod
    def _by_id(rows: list[dict], what: str) -> dict[str, dict]:
        table: dict[str, dict] = {}
        for row in rows:
            if row["id"] in table:
                raise CorpusError(f"duplicate {what} {row['id']}")
            table[row["id"]] = row
        return table

    def _table(self, directory: Path, what: str) -> dict[str, dict]:
        return self._by_id(
            [
                r
                for p in sorted(directory.glob("*.jsonl"))
                for r in read_jsonl(p.read_bytes())
            ],
            what,
        )

    def argv(self, ident: str) -> tuple[str, list[str]]:
        route, variant, input_id, _ = split_cell(ident)
        spec = self.invocations[route][variant]
        values = {
            "input": input_id,
            "out": OUT,
            **self.inputs.get(input_id, {}).get("args", {}),
        }
        return spec["kind"], [item.format(**values) for item in spec["argv"]]

    def verify_inputs(self, ids: list[str]) -> None:
        """Inputs are opened bytes (a trust boundary): each must match its inputs.jsonl digest."""

        for input_id in sorted(
            {split_cell(i)[2] for i in ids} & set(self.inputs), key=utf8
        ):
            record = self.inputs[input_id]
            path = self.root / "corpus" / "inputs" / input_id
            if record["kind"] == "absent":
                if path.exists() or path.is_symlink():
                    raise CorpusError(f"absent input {input_id} exists")
                continue
            if path.is_symlink():
                raise CorpusError(f"input {input_id} is a symlink")
            if record["kind"] == "file" and path.is_file():
                digest = sha(path.read_bytes())
            elif record["kind"] == "tree" and path.is_dir():
                digest = tree_digest(path)
            else:
                raise CorpusError(f"input {input_id} is not a {record['kind']}")
            if digest != record["sha256"]:
                raise CorpusError(f"input {input_id} does not match inputs.jsonl")

    def place(self, input_id: str, cwd: Path) -> None:
        record = self.inputs.get(input_id)
        if record is None or record["kind"] == "absent":
            return
        source, target = self.root / "corpus" / "inputs" / input_id, cwd / input_id
        if record["kind"] == "file":
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
        else:
            shutil.copytree(
                source, target, symlinks=True, copy_function=shutil.copyfile
            )
