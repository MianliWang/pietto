"""A/B differential parity harness (DRAFT) for the Pietto Rust rebuild sandbox.

    python3 -I harness/harness.py ab --oracle SPEC --candidate SPEC --run-dir DIR [options]
    python3 -I harness/harness.py golden --candidate SPEC --run-dir DIR [options]
    python3 -I harness/harness.py diff --from BASELINE --to BASELINE --run-dir DIR [options]
    python3 -I harness/harness.py recapture --oracle SPEC --anchor FILE --out DIR [--baseline DIR]

    options: --select SELECTOR (repeatable), --family FAMILY (repeatable),
             --jobs N, --hashseed N, --between ANCHOR~SIDE, --baseline DIR

``ab`` runs the oracle and the candidate on every selected cell of the Stage 0
corpus (``baseline/corpus``) and compares them. ``golden`` runs only the
candidate and compares it with the stored baseline (``baseline/golden/index``
digests); it never runs the oracle. The local ``golden/blobs`` bytes, when
present, are only read to locate the first differing byte. ``diff`` runs
nothing: it compares two stored baselines cell by cell (DRAFT against freeze).
``recapture`` swaps the oracle: it captures the whole corpus twice with the
given oracle (forward and reverse order, two hash seeds), requires the two
captures to be identical and writes a complete new baseline to DIR.

SPEC is a JSON file ``{"name", "cli", "api", "path"}`` plus an optional
``exec``: ``cli``, ``api`` and ``exec`` are the argv prefixes for the
manifest's ``cli``, ``api`` and ``exec`` invocations (``lsp`` uses ``cli``),
``path`` the directories put before ``/usr/bin:/bin`` in ``PATH``. An ``exec``
cell runs ``exec_driver.py`` on an input tree's ``exec.json`` (the execution
routes in process). A cell whose invocation ``needs`` an engine runs only with
``--engines FILE``, the JSON that ``exec_engines.py`` writes for the containers
it started (it names every engine the cell needs), passed to the driver in
``PIETTO_HARNESS_ENGINES``; without it such a cell is refused before any run.

Each cell is one fresh process under its manifest environment (E0: an empty
environment plus the env's ``set``, ``PATH``, a fresh empty absolute ``HOME``
and ``PYTHONHASHSEED``), in a fresh cwd holding only a copy of the cell's input
at its input id, with stdin ``/dev/null``. Parity is bytes: a cell is
identical when the exit code, stdout, stderr and every file created, changed or
deleted under the cwd are byte-identical (the ``pietto-conformance-outcome-1``
digest), ``HOME`` stays as the oracle left it and nothing timed out. A JSON
part is also compared canonically, only to classify a divergence as
``value-equal`` or ``differ``; both are divergences.

``ab``, ``golden`` and ``diff`` write to DIR: ``run.json``, ``report.json``
(counts per output family, one entry per divergent cell),
``register-proposed.toml`` (one unapproved divergence-register row per
divergent cell), ``divergent/`` (the bytes of divergent cells) and, for runs,
``records-*.jsonl`` (golden-index shaped). Exit 0: no divergence (recapture:
published); 1: divergences (recapture: the two captures differ or a cell timed
out, nothing published); 2: a corpus, spec or usage defect (fail closed).
Standard library only; it reads no Git, network or user configuration.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import fnmatch
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import subprocess
import sys
import threading
import time
import traceback

SANDBOX = Path(__file__).resolve().parent.parent
SCHEMAS = ("conformance-manifest-1", "conformance-manifest-1-draft")
COMPARE_RULES = ("bytes",)
BETWEEN = ("current~native", "anchor~current", "pure-3.12.13~current", "pure-3.14.5~current")
FAMILIES = ("argparse", "bundle", "diagnostics-text", "exec", "explain-text", "fmt-migrate", "json", "lsp", "sql")
SPEC_KEYS = {"name", "cli", "api", "path"}
SPEC_OPTIONAL = {"exec"}  # the argv prefix of exec cells (harness/exec_driver.py under a venv with the execution extras)
OUT = "pietto-out"
TIMEOUT = 600
MAX_ROWS = 9999
# Same code pattern as baseline/tools/stage0.py, so a recapture tags cells the same way.
CODE = re.compile(r"PIE-[A-Z]+[0-9]+(?:-[A-Z]+)?")
# Lead ruling R-W9-26 (PL.109 (6), r19 3.3 family 6): a bundle cell compares bytes except its
# producer-identity records, these api-render-1 frames: the code identity digest, the producer
# digest derived from it and the content pin of the payload that carries both.
IDENTITY_FRAMES = ("bundle.compatibility", "bundle.producer", "bundle.pin")
CONTENT_DOMAIN = b"pietto.compiled-execution.content.v1\0"  # pietto _project/project_compiled_schema.content_pin
API_FRAME = re.compile(rb"([a-z.]+) (0|[1-9][0-9]*)\n")
HEX64 = re.compile(rb"[0-9a-f]{64}")
# lsp cells: a transcript replayed over stdio (run_lsp); the cwd must stay the same in a file:// URI.
KINDS = ("cli", "api", "lsp", "exec")
# Engines an exec invocation may name in "needs"; exec_engines.py provides them (--engines).
ENGINES = ("postgres", "mysql", "postgres-r2", "mysql-r2")  # -r2: the retained-source fixture
ENGINES_ENV = "PIETTO_HARNESS_ENGINES"
TRANSCRIPT = "transcript.jsonl"
LSP_HEADER = re.compile(rb"Content-Length: ([0-9]+)\r\n\r\n")
URI_SAFE = re.compile(r"/[A-Za-z0-9/._~-]+")


class HarnessError(Exception):
    """A corpus, spec or usage defect: the harness stops (fail closed)."""


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def utf8(text: str) -> bytes:
    return text.encode("utf-8")


def jsonl(obj) -> str:
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":")) + "\n"


def write_json(path: Path, obj) -> None:
    path.write_text(json.dumps(obj, ensure_ascii=False, indent=1, sort_keys=True) + "\n", encoding="utf-8")


def read_jsonl(path: Path) -> list[dict]:
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]


def by_id(rows: list[dict], what: str) -> dict[str, dict]:
    table: dict[str, dict] = {}
    for row in rows:
        if row["id"] in table:
            raise HarnessError(f"duplicate {what} {row['id']}")
        table[row["id"]] = row
    return table


def split_cell(ident: str) -> list[str]:
    parts = ident.split("::")
    if len(parts) != 4 or not all(parts):
        raise HarnessError(f"cell id {ident!r} is not route::variant::input::env")
    return parts


def safe_relative(path: str) -> bool:
    pure = PurePosixPath(path)
    return bool(path) and not pure.is_absolute() and ".." not in pure.parts


def tree_digest(root: Path) -> str:
    lines = []
    for path in sorted((p for p in root.rglob("*") if not p.is_dir()), key=lambda p: utf8(p.relative_to(root).as_posix())):
        if path.is_symlink() or not path.is_file():
            raise HarnessError(f"non-regular file in input tree {path}")
        lines.append(f"{sha(path.read_bytes())}  {path.relative_to(root).as_posix()}\n")
    return sha(utf8("".join(lines)))


# Selectors (divergence-register-format.md section 5) ---------------------------


def selector_matches(selector: str, ident: str) -> bool:
    patterns = selector.split("::")
    if len(patterns) != 4:
        raise HarnessError(f"selector {selector!r} needs four '::' segments")
    return all(fnmatch.fnmatchcase(part, pattern) for pattern, part in zip(patterns, split_cell(ident)))


def selector_of(ident: str) -> str:
    """The selector matching exactly this cell id: glob metacharacters escaped per segment."""

    return "::".join(re.sub(r"[*?\[]", lambda m: f"[{m.group()}]", part) for part in split_cell(ident))


def ids_digest(ids: list[str]) -> str:
    return sha(b"".join(utf8(ident) + b"\n" for ident in sorted(ids, key=utf8)))


# Output families (r19 3.3); a label and a subset, the comparison is bytes ----------


def family(ident: str) -> str:
    route, variant = split_cell(ident)[:2]
    if route == "api.cli":
        return "argparse"
    if route == "project.emit.bundle":
        return "bundle"
    if route.startswith("lsp."):
        return "lsp"
    if route.startswith("exec."):
        return "exec"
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


def selected(ids, args) -> list[str]:
    """The cells matching any --select selector and any --family (each absent: all)."""

    picked = [
        i
        for i in ids
        if (not args.select or any(selector_matches(s, i) for s in args.select)) and (not args.family or family(i) in args.family)
    ]
    if not picked:
        raise HarnessError("the selection matches no cell")
    return picked


# Corpus ---------------------------------------------------------------------------


class Corpus:
    """The Stage 0 corpus: manifest, inputs, cell table and golden index, cross-checked."""

    def __init__(self, baseline: Path):
        self.baseline = baseline
        corpus = baseline / "corpus"
        self.manifest = manifest = json.loads((corpus / "manifest.json").read_text(encoding="utf-8"))
        if manifest.get("schema") not in SCHEMAS:
            raise HarnessError(f"unknown manifest schema {manifest.get('schema')!r}")
        self.anchor = manifest.get("anchor", {})
        self.envs = {name: dict(spec["set"]) for name, spec in manifest["envs"].items()}
        self.invocations = manifest["invocations"]
        for route, variants in self.invocations.items():
            for variant, spec in variants.items():
                if spec.get("kind") not in KINDS:
                    raise HarnessError(f"{route}::{variant}: unsupported kind {spec.get('kind')!r}")
                if spec.get("compare", "bytes") not in COMPARE_RULES:
                    raise HarnessError(f"{route}::{variant}: unknown compare rule {spec.get('compare')!r}")
                needs = spec.get("needs", [])
                if not isinstance(needs, list) or not set(needs) <= set(ENGINES) or (needs and spec["kind"] != "exec"):
                    raise HarnessError(f"{route}::{variant}: needs must list engines {ENGINES} of an exec invocation")
        self.inputs = by_id(read_jsonl(corpus / "inputs.jsonl"), "input")
        for ident in self.inputs:
            if not safe_relative(ident):
                raise HarnessError(f"input id {ident!r} is not a safe relative path")
        self.cells = by_id([r for p in sorted((corpus / "cells").glob("*.jsonl")) for r in read_jsonl(p)], "cell")
        self.index = by_id([r for p in sorted((baseline / "golden" / "index").glob("*.jsonl")) for r in read_jsonl(p)], "index row")
        if set(self.cells) != set(self.index):
            raise HarnessError("the cell table and the golden index cover different cells")
        for ident, cell in self.cells.items():
            route, variant, input_id, env = split_cell(ident)
            spec = self.invocations.get(route, {}).get(variant)
            if spec is None:
                raise HarnessError(f"{ident}: no invocation {route}::{variant}")
            if env not in self.envs:
                raise HarnessError(f"{ident}: no env {env}")
            if input_id not in self.inputs and (spec["kind"] in ("lsp", "exec") or any("{input}" in item for item in spec["argv"])):
                raise HarnessError(f"{ident}: input {input_id} is not in inputs.jsonl")
            row = self.index[ident]
            if row["outcome"] != cell["outcome"] or row.get("argv", spec["argv"]) != spec["argv"]:
                raise HarnessError(f"{ident}: golden index row disagrees with the cell table or invocation")
            if any(not safe_relative(path) for path in row["files"]):
                raise HarnessError(f"{ident}: unsafe file path in the golden index")
        self.ids = sorted(self.cells, key=utf8)
        self.engines: Path | None = None  # --engines: the exec_engines.py file the driver reads

    def argv(self, ident: str) -> tuple[str, list[str]]:
        route, variant, input_id, _ = split_cell(ident)
        spec = self.invocations[route][variant]
        values = {"input": input_id, "out": OUT, **self.inputs.get(input_id, {}).get("args", {})}
        return spec["kind"], [item.format(**values) for item in spec["argv"]]

    def verify_inputs(self, ids: list[str]) -> None:
        """Inputs are opened bytes (a trust boundary): each must match its inputs.jsonl digest."""

        for input_id in sorted({split_cell(i)[2] for i in ids} & set(self.inputs), key=utf8):
            record = self.inputs[input_id]
            path = self.baseline / "corpus" / "inputs" / input_id
            if record["kind"] == "absent":
                if path.exists() or path.is_symlink():
                    raise HarnessError(f"absent input {input_id} exists")
                continue
            if path.is_symlink():
                raise HarnessError(f"input {input_id} is a symlink")
            if record["kind"] == "file" and path.is_file():
                digest = sha(path.read_bytes())
            elif record["kind"] == "tree" and path.is_dir():
                digest = tree_digest(path)
            else:
                raise HarnessError(f"input {input_id} is not a {record['kind']}")
            if digest != record["sha256"]:
                raise HarnessError(f"input {input_id} does not match inputs.jsonl")

    def check_runnable(self, ids: list[str], specs: list[dict]) -> None:
        """Before any cell runs: every exec cell needs an exec prefix in each spec and the engines it names."""

        available = set(json.loads(self.engines.read_text(encoding="utf-8"))) if self.engines else set()

        for ident in ids:
            route, variant = split_cell(ident)[:2]
            invocation = self.invocations[route][variant]
            if invocation["kind"] != "exec":
                continue
            if any("exec" not in spec for spec in specs):
                raise HarnessError(f"{ident}: an exec cell needs an implementation spec with an exec prefix")
            if not set(invocation.get("needs", [])) <= available:
                raise HarnessError(f"{ident}: the cell needs {invocation['needs']}; run it under exec_engines.py with --engines")

    def place(self, input_id: str, cwd: Path) -> None:
        record = self.inputs.get(input_id)
        if record is None or record["kind"] == "absent":
            return
        source, target = self.baseline / "corpus" / "inputs" / input_id, cwd / input_id
        if record["kind"] == "file":
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
        else:
            shutil.copytree(source, target, copy_function=shutil.copyfile)


def load_spec(path: Path) -> dict:
    spec = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(spec, dict) or not SPEC_KEYS <= set(spec) <= SPEC_KEYS | SPEC_OPTIONAL:
        raise HarnessError(f"{path}: an implementation spec has the keys {sorted(SPEC_KEYS)} and optionally {sorted(SPEC_OPTIONAL)}")
    for key in ("cli", "api", "path", *SPEC_OPTIONAL & set(spec)):
        value = spec[key]
        if not isinstance(value, list) or not all(isinstance(item, str) and item for item in value):
            raise HarnessError(f"{path}: {key} must be a list of non-empty strings")
    if not all(spec[key] for key in set(spec) - {"name", "path"}) or not all(Path(d).is_absolute() for d in spec["path"]):
        raise HarnessError(f"{path}: cli, api and exec must be non-empty, path entries absolute")
    return spec


# Running one implementation on one cell -------------------------------------------


def snapshot(root: Path) -> dict[str, tuple[str, bytes]]:
    found = {}
    for path in root.rglob("*"):
        rel = path.relative_to(root).as_posix()
        if path.is_symlink():
            # Same bytes as baseline/tools/stage0.py: "symlink:" + target.
            found[rel] = ("symlink", b"symlink:" + os.fsencode(os.readlink(path)))
        elif path.is_file():
            found[rel] = ("file", path.read_bytes())
    return found


def changes(before: dict, after: dict) -> dict[str, tuple[str, bytes]]:
    out = {}
    for rel in sorted(set(before) | set(after), key=utf8):
        if before.get(rel) == after.get(rel):
            continue
        if rel not in after:
            out[rel] = ("deleted", b"")
        elif after[rel][0] == "symlink":
            out[rel] = ("symlink", after[rel][1])
        else:
            out[rel] = ("new" if rel not in before else "modified", after[rel][1])
    return out


def frame(name: str, data: bytes) -> bytes:
    return utf8(name) + b" " + str(len(data)).encode() + b"\n" + data + b"\n"


def outcome(exit_code: int, stdout: bytes, stderr: bytes, files: dict[str, tuple[str, bytes]]) -> str:
    """The pietto-conformance-outcome-1 digest (corpus-manifest-schema.md section 7)."""

    parts = [b"pietto-conformance-outcome-1\n", f"exit {exit_code}\n".encode(), frame("stdout", stdout), frame("stderr", stderr)]
    for rel in sorted(files, key=utf8):
        op, data = files[rel]
        parts.append(frame("deleted " + rel, b"") if op == "deleted" else frame("file " + rel, data))
    return sha(b"".join(parts))


def lsp_steps(transcript: Path, root: str) -> list:
    """The bytes of each transcript step and whether a barrier follows it, or a file change to make. A line
    is ``{"send": MESSAGE}`` (framed as ``Content-Length: N\\r\\n\\r\\n`` plus ``json.dumps(MESSAGE)``) or
    ``{"raw": TEXT}`` (written as is), with ``"sync": false`` to skip the barrier, or ``{"fs": OP}`` (see
    ``FS_OPS``), made under the placed input once the step before it is answered; ``{root}`` becomes the placed
    input's absolute path."""

    if not transcript.is_file() or transcript.is_symlink():
        raise HarnessError(f"lsp input has no regular {TRANSCRIPT}: {transcript}")
    steps = []
    for n, line in enumerate(transcript.read_text(encoding="utf-8").splitlines(), 1):
        step = json.loads(line)
        if isinstance(step, dict) and set(step) == {"fs"}:
            steps.append(fs_step(step["fs"], root, f"{transcript} line {n}"))
            continue
        if not isinstance(step, dict) or len({"send", "raw"} & set(step)) != 1 or not set(step) <= {"send", "raw", "sync"} or type(step.get("sync", True)) is not bool:
            raise HarnessError(f"{transcript} line {n}: a step is {{send | raw[, sync]}} or {{fs}}")
        if "send" in step:
            body = utf8(json.dumps(step["send"]).replace("{root}", root))
            data = b"Content-Length: %d\r\n\r\n%b" % (len(body), body)
        else:
            data = utf8(step["raw"].replace("{root}", root))
        steps.append((data, step.get("sync", True)))
    return steps


# An lsp transcript's file changes (the tests' mid-session edits, links and directories), paths relative to
# the placed input: [write, PATH, TEXT], [delete, PATH], [rename, PATH, PATH], [symlink, PATH, TARGET], [mkdir, PATH].
FS_OPS = {"write": 3, "delete": 2, "rename": 3, "symlink": 3, "mkdir": 2}


def fs_step(op, root: str, where: str):
    """The file change ``op`` as a callable on the input placed at ``root``; a malformed one stops the harness."""

    if not isinstance(op, list) or not all(isinstance(x, str) for x in op) or len(op) != FS_OPS.get(op[0] if op else "", -1):
        raise HarnessError(f"{where}: an fs step is one of {sorted(FS_OPS)} with its string arguments")
    paths = op[1:] if op[0] == "rename" else op[1:2]
    # A symlink target is relative to the link's directory and stays inside the input.
    inside = [*paths, *([os.path.normpath(os.path.join(os.path.dirname(op[1]), op[2]))] if op[0] == "symlink" else [])]
    if not all(safe_relative(p) and p == os.path.normpath(p) for p in inside):
        raise HarnessError(f"{where}: fs paths are normal relative paths inside the input: {op}")
    base = Path(root)

    def make() -> None:
        target = base / op[1]
        if op[0] == "write":
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(utf8(op[2].replace("{root}", root)))
        elif op[0] == "delete":
            target.unlink()
        elif op[0] == "rename":
            target.rename(base / op[2])
        elif op[0] == "symlink":
            target.parent.mkdir(parents=True, exist_ok=True)
            target.symlink_to(op[2])
        else:
            target.mkdir(parents=True, exist_ok=True)

    return make


def barrier(n: int) -> tuple[bytes, bytes]:
    """A request every server answers only once no analysis is pending (``workspace/symbol`` is held while
    any unit is dirty; before ``initialize`` and after ``shutdown`` it is refused at once), and its id."""

    marker = f'"harness-sync-{n:04d}"'
    body = utf8(f'{{"jsonrpc": "2.0", "id": {marker}, "method": "workspace/symbol", "params": {{"query": " "}}}}')
    return b"Content-Length: %d\r\n\r\n%b" % (len(body), body), utf8(marker)


def run_lsp(command: list[str], cwd: Path, env: dict, steps: list) -> tuple[int, bytes, bytes, bool]:
    """Replay ``steps`` on stdin, each step answered before the next is sent (a barrier after each step
    unless it opts out), then close stdin; the server's batches are thus the steps, whatever the timing."""

    process = subprocess.Popen(command, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    streams = {"stdout": bytearray(), "stderr": bytearray()}
    ended = set()
    arrived = threading.Condition()

    def pump(name: str) -> None:
        source = getattr(process, name)
        while chunk := os.read(source.fileno(), 65536):
            with arrived:
                streams[name] += chunk
                arrived.notify_all()
        with arrived:
            ended.add(name)
            arrived.notify_all()

    pumps = [threading.Thread(target=pump, args=(name,), daemon=True) for name in streams]
    for thread in pumps:
        thread.start()
    fired = []
    killer = threading.Timer(TIMEOUT, lambda: (fired.append(True), process.kill()))  # also unblocks a stuck write
    killer.start()
    try:
        for n, step in enumerate(steps):
            if callable(step):  # a file change, after the step before it is answered
                step()
                continue
            data, sync = step
            process.stdin.write(data)
            if sync:
                frame_bytes, marker = barrier(n)
                process.stdin.write(frame_bytes)
            process.stdin.flush()
            if sync:
                with arrived:
                    arrived.wait_for(lambda: marker in streams["stdout"] or "stdout" in ended)
                if "stdout" in ended:
                    break
        process.stdin.close()
    except (BrokenPipeError, ConnectionResetError):
        pass
    except BaseException:  # a file change failed: stop the server too
        killer.cancel()
        process.kill()
        process.wait()
        raise
    exit_code = process.wait()
    killer.cancel()
    for thread in pumps:
        thread.join()
    process.stdout.close()
    process.stderr.close()
    return (-9 if fired else exit_code), bytes(streams["stdout"]), bytes(streams["stderr"]), bool(fired)


def lsp_normal(data: bytes, cwd: str) -> bytes:
    """``data`` with the cell's absolute cwd written ``{cwd}``; each leading LSP frame's Content-Length
    follows its body, the rest is replaced as is."""

    parts, at, path = [], 0, utf8(cwd)
    while (head := LSP_HEADER.match(data, at)) and head.end() + int(head.group(1)) <= len(data):
        body = data[head.end() : head.end() + int(head.group(1))].replace(path, b"{cwd}")
        parts.append(b"Content-Length: %d\r\n\r\n%b" % (len(body), body))
        at = head.end() + int(head.group(1))
    return b"".join([*parts, data[at:].replace(path, b"{cwd}")])


def retry_removal(func, path, exc: BaseException) -> None:
    """``shutil.rmtree`` ``onexc`` for Windows: clear the read-only bit and retry a path that a
    just-exited child or a scanner may still hold, a few times with a short sleep."""

    for delay in (0.05, 0.1, 0.2, 0.4, 0.8, None):
        try:
            os.chmod(path, stat.S_IWRITE)
            func(path)
            return
        except OSError:
            if delay is None:
                raise
            time.sleep(delay)


def remove_tree(path: Path) -> None:
    shutil.rmtree(path, onexc=retry_removal if os.name == "nt" else None)


def run_impl(corpus: Corpus, spec: dict, ident: str, work: Path, hashseed: str) -> tuple[dict, dict[str, bytes]]:
    """Run one implementation on one cell; return its golden-index-shaped record and its bytes by digest."""

    kind, argv = corpus.argv(ident)
    input_id, env_id = split_cell(ident)[2:]
    cwd, home = work / "cwd", work / "home"
    cwd.mkdir(parents=True)
    home.mkdir()
    corpus.place(input_id, cwd)
    before = snapshot(cwd)
    env = {
        **corpus.envs[env_id],
        "PATH": os.pathsep.join([*spec["path"], "/usr/bin", "/bin"]),
        "HOME": str(home),
        "PYTHONHASHSEED": hashseed,
    }
    if os.name == "nt":  # a Windows child needs SystemRoot (subprocess docs)
        env["SYSTEMROOT"] = os.environ["SYSTEMROOT"]
    if corpus.invocations[split_cell(ident)[0]][split_cell(ident)[1]].get("needs"):
        env[ENGINES_ENV] = str(corpus.engines)
    timed_out = False
    if kind == "lsp":
        root = str(cwd.resolve())
        if not URI_SAFE.fullmatch(root):
            raise HarnessError(f"lsp cell cwd {root} needs percent-encoding in a file URI; use a plainer --run-dir")
        steps = lsp_steps(cwd / input_id / TRANSCRIPT, f"{root}/{input_id}")
        exit_code, stdout, stderr, timed_out = run_lsp([*spec["cli"], *argv], cwd, env, steps)
        stdout, stderr = lsp_normal(stdout, root), lsp_normal(stderr, root)
    else:
        with (work / "stdout").open("w+b") as out, (work / "stderr").open("w+b") as err:
            try:
                exit_code = subprocess.run(
                    [*spec[kind], *argv], cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=out, stderr=err, timeout=TIMEOUT
                ).returncode
            except subprocess.TimeoutExpired:
                exit_code, timed_out = -9, True
            out.seek(0)
            stdout = out.read()
            err.seek(0)
            stderr = err.read()
    files = changes(before, snapshot(cwd))
    home_entries = sorted(p.relative_to(home).as_posix() for p in home.rglob("*"))
    remove_tree(work)
    blobs = {sha(data): data for data in (stdout, stderr, *(data for _, data in files.values()))}
    record = {
        "id": ident,
        "exit": exit_code,
        "stdout": {"bytes": len(stdout), "sha256": sha(stdout)},
        "stderr": {"bytes": len(stderr), "sha256": sha(stderr)},
        "files": {rel: {"bytes": len(data), "op": op, "sha256": sha(data)} for rel, (op, data) in files.items()},
        "outcome": outcome(exit_code, stdout, stderr, files),
        "home": home_entries,
        "timed_out": timed_out,
    }
    # Same code tags as stage0.py: every PIE code in stdout, stderr and the written files.
    text = b"\n".join([stdout, stderr, *(data for _, data in files.values())])
    record["codes"] = sorted(set(CODE.findall(text.decode("utf-8", "replace"))))
    return record, blobs


def run_all(ids: list[str], one, jobs: int, label: str) -> tuple[dict, float]:
    """Run ``one(ident) -> (ident, value)`` on every id, in submission order, on ``jobs`` threads."""

    started = time.time()
    results = {}
    with concurrent.futures.ThreadPoolExecutor(max_workers=jobs) as pool:
        for done, future in enumerate(concurrent.futures.as_completed([pool.submit(one, i) for i in ids]), 1):
            ident, value = future.result()
            results[ident] = value
            if done % 2000 == 0:
                print(f"harness {label}: {done}/{len(ids)} cells, {time.time() - started:.0f}s", file=sys.stderr, flush=True)
    return results, time.time() - started


# Comparison ------------------------------------------------------------------------


def canonical_json(data: bytes) -> str | None:
    def pairs(items):
        if len({key for key, _ in items}) != len(items):
            raise ValueError("duplicate key")
        return dict(items)

    def constant(name):
        raise ValueError(name)

    try:
        value = json.loads(data.decode("utf-8"), object_pairs_hook=pairs, parse_constant=constant)
    except (UnicodeDecodeError, ValueError, RecursionError):
        return None
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def byte_at(data: bytes, offset: int) -> str:
    return f"0x{data[offset]:02x}" if offset < len(data) else "EOF"


def describe(part: str, oracle_meta: dict, candidate_meta: dict, oracle: bytes | None, candidate: bytes | None) -> dict:
    finding = {"part": part, "oracle": oracle_meta, "candidate": candidate_meta}
    if oracle is None or candidate is None:
        finding.update({"class": "differ", "summary": f"{part}: digests differ (bytes not available)"})
        return finding
    offset = next((i for i, (x, y) in enumerate(zip(oracle, candidate)) if x != y), min(len(oracle), len(candidate)))
    finding.update(
        {
            "offset": offset,
            "line": oracle.count(b"\n", 0, offset) + 1,
            "column": offset - oracle.rfind(b"\n", 0, offset),
            "oracle_byte": byte_at(oracle, offset),
            "candidate_byte": byte_at(candidate, offset),
        }
    )
    if oracle.endswith(b"\n") and oracle[:-1] == candidate:
        finding["hint"] = "trailing newline dropped"
    elif candidate.endswith(b"\n") and candidate[:-1] == oracle:
        finding["hint"] = "trailing newline added"
    left = canonical_json(oracle)
    finding["class"] = "value-equal" if left is not None and left == canonical_json(candidate) else "differ"
    hint = f", {finding['hint']}" if "hint" in finding else ""
    finding["summary"] = (
        f"{part} offset {offset}: {finding['oracle_byte']} vs {finding['candidate_byte']}"
        f" ({len(oracle)} vs {len(candidate)} bytes{hint}; {finding['class']})"
    )
    return finding


def api_frames(data: bytes) -> list[tuple[bytes, bytes]] | None:
    """The api-render-1 frames ``NAME LEN\\nBYTES\\n`` of ``data``, or None unless it is exactly such frames."""

    found, at = [], 0
    while at < len(data):
        head = API_FRAME.match(data, at)
        if head is None:
            return None
        start = head.end()
        end = start + int(head.group(2))
        if data[end : end + 1] != b"\n":
            return None
        found.append((head.group(1), data[start:end]))
        at = end + 1
    return found


def identity_mask(data: bytes) -> tuple[bytes, dict[str, str]] | None:
    """``data`` with its R-W9-26 producer-identity values masked, and those values; None when there is
    no well-formed identity to mask: each frame once, 64 lowercase hex digits, and the pin the content
    pin of the printed payload. Masks keep their length, so frame lengths still compare."""

    frames = api_frames(data)
    if frames is None:
        return None
    named = dict(frames)
    values = {name: named.get(name.encode(), b"") for name in IDENTITY_FRAMES}
    payload = named.get(b"bundle.payload")
    if len(named) != len(frames) or payload is None or not all(HEX64.fullmatch(v) for v in values.values()):
        return None
    if values["bundle.pin"].decode() != sha(CONTENT_DOMAIN + len(payload).to_bytes(8, "big") + payload):
        return None
    for name, value in values.items():
        data = data.replace(value, f"<{name}>".ljust(64, "#").encode())
    return data, {name: value.decode() for name, value in values.items()}


def masked(oracle: bytes | None, candidate: bytes | None) -> dict | None:
    """The R-W9-26 record of a bundle stdout that is equal once both sides' identity values are masked."""

    left = identity_mask(oracle) if oracle is not None and candidate is not None else None
    right = identity_mask(candidate) if left is not None else None
    if right is None or left[0] != right[0]:
        return None
    fields = {name: {"oracle": left[1][name], "candidate": right[1][name]} for name in IDENTITY_FRAMES if left[1][name] != right[1][name]}
    return {"part": "stdout", "class": "masked", "ruling": "R-W9-26", "fields": fields, "summary": f"stdout equal with {', '.join(fields)} masked (R-W9-26)"}


def diff(oracle: dict, candidate: dict, fetch_oracle, fetch_candidate, mask: bool = False) -> list[dict]:
    """Every part in which two golden-index-shaped records differ, oracle side first. With ``mask`` (a
    bundle cell) a stdout equal under the R-W9-26 identity mask is a ``masked`` finding, not a divergence."""

    found = []
    if oracle["exit"] != candidate["exit"]:
        found.append({"part": "exit", "class": "differ", "oracle": oracle["exit"], "candidate": candidate["exit"], "summary": f"exit {oracle['exit']} vs {candidate['exit']}"})
    for name in ("stdout", "stderr"):
        if oracle[name] != candidate[name]:
            left, right = fetch_oracle(oracle[name]["sha256"]), fetch_candidate(candidate[name]["sha256"])
            found.append((mask and name == "stdout" and masked(left, right)) or describe(name, oracle[name], candidate[name], left, right))
    for rel in sorted(set(oracle["files"]) | set(candidate["files"]), key=utf8):
        left, right = oracle["files"].get(rel), candidate["files"].get(rel)
        part = f"file {rel}"
        if left == right:
            continue
        if left is None or right is None:
            side = "oracle" if right is None else "candidate"
            found.append({"part": part, "class": "differ", "oracle": left, "candidate": right, "summary": f"{part}: {(left or right)['op']} only in {side}"})
        elif left["op"] != right["op"]:
            found.append({"part": part, "class": "differ", "oracle": left, "candidate": right, "summary": f"{part}: op {left['op']} vs {right['op']}"})
        else:
            found.append(describe(part, left, right, fetch_oracle(left["sha256"]), fetch_candidate(right["sha256"])))
    if oracle["home"] != candidate["home"]:
        found.append({"part": "home", "class": "differ", "oracle": oracle["home"], "candidate": candidate["home"], "summary": f"HOME entries {oracle['home']} vs {candidate['home']}"})
    if oracle["timed_out"] or candidate["timed_out"]:
        found.append({"part": "timeout", "class": "differ", "oracle": oracle["timed_out"], "candidate": candidate["timed_out"], "summary": f"timed out {oracle['timed_out']} vs {candidate['timed_out']}"})
    if not found and oracle["outcome"] != candidate["outcome"]:
        found.append({"part": "outcome", "class": "differ", "oracle": oracle["outcome"], "candidate": candidate["outcome"], "summary": "every part equal but the outcome digests differ (harness or index defect)"})
    return found


def golden_fetch(baseline: Path):
    root = baseline / "golden" / "blobs"

    def fetch(digest: str) -> bytes | None:
        try:
            data = (root / digest[:2] / digest).read_bytes()
        except FileNotFoundError:
            return None
        if sha(data) != digest:
            raise HarnessError(f"golden blob {digest} does not match its digest")
        return data

    return fetch


def diverges(findings: list[dict]) -> bool:
    return any(f["class"] != "masked" for f in findings)


def tally(ids: list[str], outcomes: dict) -> tuple[list[dict], list[dict], dict]:
    """Divergences, R-W9-26 masked cells and per-family counts from ``outcomes[ident] = (findings, saved)``."""

    divergences, masks, by_family = [], [], {}
    for ident in ids:
        findings, saved = outcomes[ident]
        counts = by_family.setdefault(family(ident), {"cells": 0, "divergent": 0, "identical": 0, "masked": 0, "value_equal_only": 0})
        counts["cells"] += 1
        if not findings:
            counts["identical"] += 1
            continue
        if not diverges(findings):
            counts["masked"] += 1
            masks.append({"id": ident, "family": family(ident), "findings": findings, "summary": "; ".join(f["summary"] for f in findings)})
            continue
        counts["divergent"] += 1
        value_equal = all(f["class"] != "differ" for f in findings)  # a divergent cell has a non-masked finding
        counts["value_equal_only"] += value_equal
        divergences.append(
            {
                "id": ident,
                "family": family(ident),
                "class": "value-equal" if value_equal else "differ",
                "findings": findings,
                "saved": saved,
                "summary": "; ".join(f["summary"] for f in findings),
            }
        )
    return divergences, masks, dict(sorted(by_family.items()))


# Outputs ---------------------------------------------------------------------------


def toml_str(text: str) -> str:
    return json.dumps(text, ensure_ascii=False).replace("\x7f", "\\u007f")


def register_text(divergences: list[dict], between: str) -> str:
    lines = [
        "# Proposed divergence register rows (divergence-register-format.md), one per",
        "# divergent cell, written by harness/harness.py. They are proposals, not",
        "# registrations: category is UNCLASSIFIED and approved is absent, so every row",
        "# is invalid until the lead or owner classifies and approves it. Row ids",
        "# restart at RG-0001 in every run; renumber when merging into register.toml.",
    ]
    if len(divergences) > MAX_ROWS:
        lines.append(f"# Only the first {MAX_ROWS} of {len(divergences)} divergent cells have a row.")
    lines += ['schema = "conformance-register-1"', 'stage = "port"']
    for n, item in enumerate(divergences[:MAX_ROWS], 1):
        lines += [
            "",
            "[[row]]",
            f'id = "RG-{n:04d}"',
            'category = "UNCLASSIFIED"',
            f"between = {toml_str(between)}",
            f"cells = [{toml_str(selector_of(item['id']))}]",
            f'match = {{ count = 1, ids_sha256 = "{ids_digest([item["id"]])}" }}',
            f"reason = {toml_str(item['summary'])}",
        ]
    return "\n".join(lines) + "\n"


def masked_register_text(masks: list[dict], between: str) -> str:
    """One proposed row per R-W9-26 masked cell, naming each masked field and both sides' values."""

    def table(fields: dict, side: str) -> str:
        return "{ " + ", ".join(f"{toml_str(name)} = {toml_str(value[side])}" for name, value in fields.items()) + " }"

    lines = [
        "# Proposed divergence register rows for the cells that are byte-equal only under the",
        "# R-W9-26 producer-identity mask, one per cell with every masked field and both",
        "# values, written by harness/harness.py. Proposals like register-proposed.toml:",
        "# UNCLASSIFIED and unapproved until the lead registers them; ids restart at RM-0001.",
    ]
    if len(masks) > MAX_ROWS:
        lines.append(f"# Only the first {MAX_ROWS} of {len(masks)} masked cells have a row.")
    lines += ['schema = "conformance-register-1"', 'stage = "port"']
    for n, item in enumerate(masks[:MAX_ROWS], 1):
        fields = {name: value for f in item["findings"] for name, value in f["fields"].items()}
        lines += [
            "",
            "[[row]]",
            f'id = "RM-{n:04d}"',
            'category = "UNCLASSIFIED"',
            'ruling = "R-W9-26"',
            f"between = {toml_str(between)}",
            f"cells = [{toml_str(selector_of(item['id']))}]",
            f'match = {{ count = 1, ids_sha256 = "{ids_digest([item["id"]])}" }}',
            f"masked = [{', '.join(toml_str(name) for name in fields)}]",
            f"oracle = {table(fields, 'oracle')}",
            f"candidate = {table(fields, 'candidate')}",
            f"reason = {toml_str(item['summary'])}",
        ]
    return "\n".join(lines) + "\n"


def save_side(dest: Path, record: dict, fetch) -> None:
    dest.mkdir(parents=True)
    write_json(dest / "record.json", record)
    items = [(name, record[name]["sha256"]) for name in ("stdout", "stderr")]
    items += [(f"files/{rel}", item["sha256"]) for rel, item in record["files"].items() if item["op"] != "deleted"]
    for name, digest in items:
        data = fetch(digest)
        if data is not None:
            (dest / name).parent.mkdir(parents=True, exist_ok=True)
            (dest / name).write_bytes(data)


def dump_jsonl(path: Path, rows: list[dict]) -> None:
    path.write_text("".join(jsonl(r) for r in rows), encoding="utf-8")


def publish_report(run_dir: Path, report: dict, meta: dict) -> int:
    write_json(run_dir / "report.json", report)
    (run_dir / "register-proposed.toml").write_text(register_text(report["divergences"], report["between"]), encoding="utf-8")
    (run_dir / "register-masked.toml").write_text(masked_register_text(report["masked_cells"], report["between"]), encoding="utf-8")
    write_json(run_dir / "run.json", meta)
    keys = ("mode", "cells", "identical", "masked", "divergent", "value_equal_only", "max_abs_error", "only_from", "only_to")
    print(json.dumps({k: report[k] if not isinstance(report.get(k), list) else len(report[k]) for k in keys if k in report}, ensure_ascii=False))
    return 1 if report["divergences"] or report.get("only_from") or report.get("only_to") else 0


def first_error(divergences: list[dict]) -> str:
    if not divergences:
        return "0 (byte-identical)"
    return f"cell {divergences[0]['id']} {next(f for f in divergences[0]['findings'] if f['class'] != 'masked')['summary']}"


def check_common(args) -> None:
    if not args.hashseed.isdigit() or int(args.hashseed) > 4294967295:
        raise HarnessError("--hashseed must be an integer in [0, 4294967295]")
    if args.jobs < 1:
        raise HarnessError("--jobs must be at least 1")


def new_dir(path: Path) -> Path:
    path = path.resolve()
    if path.exists():
        raise HarnessError(f"{path} exists")
    return path


# Commands ---------------------------------------------------------------------------


def command_compare(args) -> int:
    """ab and golden: run the candidate (and, for ab, the oracle) on the selected cells."""

    check_common(args)
    corpus = Corpus(args.baseline)
    corpus.engines = args.engines and args.engines.resolve()
    ids = selected(corpus.ids, args)
    corpus.verify_inputs(ids)
    oracle = load_spec(args.oracle) if args.mode == "ab" else None
    candidate = load_spec(args.candidate)
    corpus.check_runnable(ids, [s for s in (oracle, candidate) if s is not None])
    run_dir = new_dir(args.run_dir)
    (run_dir / "work").mkdir(parents=True)
    from_golden = golden_fetch(args.baseline)
    position = {ident: n for n, ident in enumerate(corpus.ids)}

    def one(ident: str):
        work = run_dir / "work" / f"{position[ident]:06d}"
        cand_record, cand_blobs = run_impl(corpus, candidate, ident, work / "c", args.hashseed)
        if oracle is not None:
            oracle_record, oracle_blobs = run_impl(corpus, oracle, ident, work / "o", args.hashseed)
            fetch_oracle = oracle_blobs.get
        else:
            oracle_record = {k: v for k, v in corpus.index[ident].items() if k != "argv"}
            fetch_oracle = from_golden
        findings = diff(oracle_record, cand_record, fetch_oracle, cand_blobs.get, family(ident) == "bundle")
        saved = None
        if diverges(findings):
            saved = f"divergent/{position[ident]:06d}"
            save_side(run_dir / saved / "oracle", oracle_record, fetch_oracle)
            save_side(run_dir / saved / "candidate", cand_record, cand_blobs.get)
        return ident, (oracle_record, cand_record, findings, saved)

    results, wall = run_all(ids, one, args.jobs, args.mode)
    started = time.time() - wall
    remove_tree(run_dir / "work")
    divergences, masks, by_family = tally(ids, {i: results[i][2:] for i in ids})
    report = {
        "mode": args.mode,
        "between": args.between,
        "oracle": oracle["name"] if oracle else f"golden baseline ({corpus.anchor.get('status', corpus.anchor.get('release'))})",
        "candidate": candidate["name"],
        "cells": len(ids),
        "identical": len(ids) - len(divergences) - len(masks),
        "masked": len(masks),
        "divergent": len(divergences),
        "value_equal_only": sum(d["class"] == "value-equal" for d in divergences),
        "by_family": by_family,
        "max_abs_error": first_error(divergences),
        "divergences": divergences,
        "masked_cells": masks,
    }
    if oracle is not None:
        dump_jsonl(run_dir / "records-oracle.jsonl", [results[i][0] for i in ids])
    dump_jsonl(run_dir / "records-candidate.jsonl", [results[i][1] for i in ids])
    meta = {
        "mode": args.mode,
        "between": args.between,
        "cells": len(ids),
        "select": args.select,
        "family": args.family,
        "hashseed": args.hashseed,
        "jobs": args.jobs,
        "oracle": oracle,
        "candidate": candidate,
        "manifest_sha256": sha((args.baseline / "corpus" / "manifest.json").read_bytes()),
        "harness_sha256": sha(Path(__file__).read_bytes()),
        "started_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(started)),
        "wall_s": round(wall, 3),
    }
    return publish_report(run_dir, report, meta)


def command_diff(args) -> int:
    """Per-cell diff of two stored baselines (e.g. DRAFT against freeze); runs nothing."""

    old, new = Corpus(args.from_), Corpus(args.to)
    ids = selected(sorted(set(old.ids) | set(new.ids), key=utf8), args)
    run_dir = new_dir(args.run_dir)
    run_dir.mkdir(parents=True)
    fetch_old, fetch_new = golden_fetch(args.from_), golden_fetch(args.to)
    common = [i for i in ids if i in old.cells and i in new.cells]
    outcomes = {}
    for n, ident in enumerate(common):
        left, right = old.index[ident], new.index[ident]
        findings = []
        input_id = split_cell(ident)[2]
        before, after = old.inputs.get(input_id, {}).get("sha256"), new.inputs.get(input_id, {}).get("sha256")
        if before != after:
            findings.append({"part": "input", "class": "differ", "oracle": before, "candidate": after, "summary": f"input {input_id} bytes differ"})
        if old.argv(ident) != new.argv(ident):
            findings.append({"part": "argv", "class": "differ", "oracle": old.argv(ident), "candidate": new.argv(ident), "summary": "invocation argv differs"})
        findings += diff(left, right, fetch_old, fetch_new, family(ident) == "bundle")
        saved = None
        if diverges(findings):
            saved = f"divergent/{n:06d}"
            save_side(run_dir / saved / "from", left, fetch_old)
            save_side(run_dir / saved / "to", right, fetch_new)
        outcomes[ident] = (findings, saved)
    divergences, masks, by_family = tally(common, outcomes)
    report = {
        "mode": "diff",
        "between": args.between,
        "oracle": old.anchor,
        "candidate": new.anchor,
        "cells": len(common),
        "identical": len(common) - len(divergences) - len(masks),
        "masked": len(masks),
        "divergent": len(divergences),
        "value_equal_only": sum(d["class"] == "value-equal" for d in divergences),
        "by_family": by_family,
        "max_abs_error": first_error(divergences),
        "divergences": divergences,
        "masked_cells": masks,
        "only_from": [i for i in ids if i not in new.cells],
        "only_to": [i for i in ids if i not in old.cells],
    }
    meta = {
        "mode": "diff",
        "between": args.between,
        "select": args.select,
        "family": args.family,
        "from": {"path": str(args.from_.resolve()), "manifest_sha256": sha((args.from_ / "corpus" / "manifest.json").read_bytes())},
        "to": {"path": str(args.to.resolve()), "manifest_sha256": sha((args.to / "corpus" / "manifest.json").read_bytes())},
        "harness_sha256": sha(Path(__file__).read_bytes()),
    }
    return publish_report(run_dir, report, meta)


def compare_captures(a: dict[str, dict], b: dict[str, dict]) -> list[dict]:
    differences = []
    for ident in sorted(set(a) | set(b), key=utf8):
        left, right = a.get(ident), b.get(ident)
        if left is None or right is None:
            differences.append({"id": ident, "field": "missing"})
            continue
        differences += [{"id": ident, "field": key} for key in sorted(set(left) | set(right)) if left.get(key) != right.get(key)]
    return differences


def comparator_selftest(records: dict[str, dict]) -> dict:
    """Inject six defects into copies of a capture; the capture comparator must see each one (G11)."""

    ident = next(iter(records))
    first = records[ident]
    injected = {
        "missing cell": lambda r: r.pop(ident),
        "exit": lambda r: r.__setitem__(ident, {**first, "exit": first["exit"] + 1}),
        "stdout digest": lambda r: r.__setitem__(ident, {**first, "stdout": {**first["stdout"], "sha256": "0" * 64}}),
        "stderr bytes": lambda r: r.__setitem__(ident, {**first, "stderr": {**first["stderr"], "bytes": first["stderr"]["bytes"] + 1}}),
        "extra file": lambda r: r.__setitem__(ident, {**first, "files": {**first["files"], "x": {"bytes": 0, "op": "new", "sha256": sha(b"")}}}),
        "outcome": lambda r: r.__setitem__(ident, {**first, "outcome": "0" * 64}),
    }
    detected = 0
    for inject in injected.values():
        copy = dict(records)
        inject(copy)
        detected += [d["id"] for d in compare_captures(records, copy)] == [ident]
    return {"injected": len(injected), "detected": detected}


def store_blob(root: Path, digest: str, data: bytes) -> None:
    path = root / digest[:2] / digest
    if not path.exists():
        path.parent.mkdir(parents=True, exist_ok=True)
        temporary = path.with_name(f".{digest}.{threading.get_ident()}")
        temporary.write_bytes(data)
        os.replace(temporary, path)


def command_recapture(args) -> int:
    """Swap the oracle: capture the corpus twice with it and publish a new baseline (G11)."""

    if args.jobs < 1 or len(args.hashseeds) != 2 or len(set(args.hashseeds)) != 2 or not all(s.isdigit() for s in args.hashseeds):
        raise HarnessError("--jobs must be at least 1 and --hashseeds two different integers")
    corpus = Corpus(args.baseline)
    corpus.engines = args.engines and args.engines.resolve()
    corpus.verify_inputs(corpus.ids)
    oracle = load_spec(args.oracle)
    corpus.check_runnable(corpus.ids, [oracle])
    anchor = json.loads(args.anchor.read_text(encoding="utf-8"))
    if not isinstance(anchor, dict) or set(anchor) != set(corpus.anchor):
        raise HarnessError(f"--anchor must be a JSON object with exactly the keys {sorted(corpus.anchor)}")
    registry = None
    if args.diagnostics_spec is not None:
        registry = set(CODE.findall(args.diagnostics_spec.read_text(encoding="utf-8")))
    out = new_dir(args.out)
    blobs = out / "golden" / "blobs"
    position = {ident: n for n, ident in enumerate(corpus.ids)}
    captures, runs = [], []
    for n, (seed, order) in enumerate(zip(args.hashseeds, ("forward", "reverse"))):
        work = out / f"work-{n}"  # equal-length cwd paths in both captures

        def one(ident: str, n=n, seed=seed, work=work):
            record, data = run_impl(corpus, oracle, ident, work / f"{position[ident]:06d}", seed)
            if n == 0:
                for digest, payload in data.items():
                    store_blob(blobs, digest, payload)
            return ident, record

        records, wall = run_all(corpus.ids if order == "forward" else corpus.ids[::-1], one, args.jobs, f"recapture {order}")
        remove_tree(work)
        captures.append(records)
        runs.append({"hashseed": seed, "order": order, "jobs": args.jobs, "tool_sha256": sha(Path(__file__).read_bytes()), "started_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() - wall)), "wall_s": round(wall, 3)})
    differences = compare_captures(*captures)
    timed_out = [i for i in corpus.ids if captures[0][i]["timed_out"] or captures[1][i]["timed_out"]]
    selftest = comparator_selftest(captures[0])
    (out / "capture").mkdir()
    write_json(
        out / "capture" / "recapture.json",
        {
            "oracle": oracle,
            "source_baseline": {"path": str(args.baseline.resolve()), "manifest_sha256": sha((args.baseline / "corpus" / "manifest.json").read_bytes())},
            "runs": runs,
            "cells": len(corpus.ids),
            "differences": len(differences),
            "identical": not differences,
            "items": differences[:200],
            "timed_out": timed_out,
            "comparator_selftest": selftest,
        },
    )
    if differences or timed_out or selftest["detected"] != selftest["injected"]:
        shutil.rmtree(out / "golden", ignore_errors=True)
        print(f"harness: recapture not published: {len(differences)} differences between the captures, {len(timed_out)} timed out, self-test {selftest}", file=sys.stderr)
        return 1
    records = captures[0]
    shutil.copytree(args.baseline / "corpus" / "inputs", out / "corpus" / "inputs", copy_function=shutil.copyfile)
    shutil.copyfile(args.baseline / "corpus" / "inputs.jsonl", out / "corpus" / "inputs.jsonl")
    index, cells = out / "golden" / "index", out / "corpus" / "cells"
    index.mkdir(parents=True)
    cells.mkdir(parents=True)
    parts: dict[str, list[str]] = {}
    cell_rows: dict[str, list[str]] = {}
    used = set()
    for ident in corpus.ids:
        record = records[ident]
        route = split_cell(ident)[0]
        part = route.split(".")[0]
        row = {**record, "argv": corpus.invocations[route][split_cell(ident)[1]]["argv"]}
        parts.setdefault(part, []).append(jsonl(row))
        tags = {"MOD"} if route.startswith(("project.", "api.compiler")) else set()
        tags |= {"SYN"} if any(code.startswith("PIE-P") for code in record["codes"]) else set()
        cell_rows.setdefault(part, []).append(jsonl({"codes": record["codes"], "families": sorted(tags), "id": ident, "outcome": record["outcome"]}))
        used |= {record["stdout"]["sha256"], record["stderr"]["sha256"], *(item["sha256"] for item in record["files"].values())}
    for part in parts:
        (index / f"{part}.jsonl").write_text("".join(parts[part]), encoding="utf-8")
        (cells / f"{part}.jsonl").write_text("".join(cell_rows[part]), encoding="utf-8")
    total = 0
    for digest in sorted(used):
        data = (blobs / digest[:2] / digest).read_bytes()
        if sha(data) != digest:
            raise HarnessError(f"blob digest mismatch {digest}")
        total += len(data)
    (out / "golden" / "blobs.sha256sum").write_text("".join(f"{d}  blobs/{d[:2]}/{d}\n" for d in sorted(used)), encoding="utf-8")
    old = corpus.manifest
    hit = sorted({code for record in records.values() for code in record["codes"]})
    if registry is None:
        registry = set(old.get("codes_hit", [])) | set(old.get("codes_unhit_vs_docs_spec_diagnostics", []))
    manifest = {
        **old,
        "anchor": anchor,
        "capture": {
            "identical": True,
            "differences": 0,
            "runs": runs,
            "comparator_selftest": selftest,
        },
        "codes_hit": hit,
        "codes_unhit_vs_docs_spec_diagnostics": sorted(registry - set(hit)),
        "totals": {**old["totals"], "cells": len(corpus.ids), "golden_blob_bytes": total, "golden_blobs": len(used)},
    }
    write_json(out / "corpus" / "manifest.json", manifest)
    Corpus(out)  # the published baseline must load and cross-check like any other
    print(json.dumps({"published": str(out), "cells": len(corpus.ids), "golden_blobs": len(used), "golden_blob_bytes": total}))
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="harness.py", description="A/B differential parity harness (bytes).")
    sub = parser.add_subparsers(dest="mode", required=True)
    for mode in ("ab", "golden", "diff"):
        command = sub.add_parser(mode)
        if mode == "ab":
            command.add_argument("--oracle", type=Path, required=True)
        if mode == "diff":
            command.add_argument("--from", dest="from_", type=Path, required=True)
            command.add_argument("--to", type=Path, required=True)
        else:
            command.add_argument("--candidate", type=Path, required=True)
            command.add_argument("--jobs", type=int, default=8)
            command.add_argument("--hashseed", default="0")
            command.add_argument("--baseline", type=Path, default=SANDBOX / "baseline")
            command.add_argument("--engines", type=Path)
        command.add_argument("--run-dir", type=Path, required=True)
        command.add_argument("--select", action="append", default=[])
        command.add_argument("--family", action="append", default=[], choices=FAMILIES)
        command.add_argument("--between", choices=BETWEEN, default="anchor~current" if mode == "diff" else "current~native")
    recapture = sub.add_parser("recapture")
    recapture.add_argument("--oracle", type=Path, required=True)
    recapture.add_argument("--anchor", type=Path, required=True)
    recapture.add_argument("--out", type=Path, required=True)
    recapture.add_argument("--baseline", type=Path, default=SANDBOX / "baseline")
    recapture.add_argument("--diagnostics-spec", type=Path)
    recapture.add_argument("--jobs", type=int, default=8)
    recapture.add_argument("--hashseeds", type=lambda s: s.split(","), default=["0", "1"])
    recapture.add_argument("--engines", type=Path)
    args = parser.parse_args(argv)
    commands = {"ab": command_compare, "golden": command_compare, "diff": command_diff, "recapture": command_recapture}
    try:
        return commands[args.mode](args)
    except HarnessError as error:
        print(f"harness: {error}", file=sys.stderr)
    except Exception:  # an unexpected failure must never read as exit 1 (divergences)
        traceback.print_exc()
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
