"""Running one implementation on one conformance cell: environment E0, the cell's process and its record.

Each cell is one fresh process (``_pietto_harness_conformance_launch.py`` under
the given interpreter) in an environment that starts empty and holds only the
manifest env's ``set`` (``LANG``, ``LC_ALL``, ``TZ``, ``COLUMNS``), ``PATH``
(the interpreter's directory, then ``/usr/bin:/bin``), a fresh empty absolute
``HOME`` and ``PYTHONHASHSEED``; its cwd is a fresh directory holding only a
copy of the cell's input at its input id; stdin is ``/dev/null``. An ``lsp``
cell replays its input's ``transcript.jsonl`` on stdin, each step answered
before the next is written (a ``workspace/symbol`` barrier), and writes the
cwd's absolute path as ``{cwd}`` in its output; an ``exec`` cell runs the exec-render-1
driver on its input's ``exec.json``, which writes it so itself. The record is the stored
outcome's shape: exit code, part digests, the files created, changed or
deleted under the cwd, ``HOME``'s entries, the outcome digest, and the
``_dispatch._TRACE`` of the run.
"""

from __future__ import annotations

import concurrent.futures
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import threading
import time

from _pietto_harness_conformance_compare import diff, judge, outcome, witness
from _pietto_harness_conformance_corpus import (
    Corpus,
    CorpusError,
    fsname,
    safe_relative,
    sha,
    split_cell,
    utf8,
)

LAUNCH = Path(__file__).resolve().with_name("_pietto_harness_conformance_launch.py")
MODES = ("current", "python")
TIMEOUT = 600
TRANSCRIPT = "transcript.jsonl"
LSP_HEADER = re.compile(rb"Content-Length: ([0-9]+)\r\n\r\n")
URI_SAFE = re.compile(r"/[A-Za-z0-9/._~-]+")
# An lsp transcript's file changes, paths relative to the placed input.
FS_OPS = {"write": 3, "delete": 2, "rename": 3, "symlink": 3, "mkdir": 2}


def command(python: str, mode: str, trace: Path, kind: str) -> list[str]:
    """The launcher's argv prefix. CLI cells run as the console script runs (no ``-I``, so
    ``PYTHONHASHSEED`` holds; ``-P`` keeps ``tests/`` off ``sys.path``), API and exec cells as
    ``python -I``."""

    if mode not in MODES:
        raise CorpusError(f"unknown mode {mode!r}")
    driver = kind if kind in ("api", "exec") else "cli"
    return [
        python,
        "-P" if driver == "cli" else "-I",
        str(LAUNCH),
        mode,
        str(trace),
        driver,
    ]


def snapshot(root: Path) -> dict[str, tuple[str, bytes]]:
    found = {}
    for path in root.rglob("*"):
        rel = path.relative_to(root).as_posix()
        if path.is_symlink():
            found[rel] = ("symlink", b"symlink:" + os.fsencode(os.readlink(path)))
        elif path.is_file():
            found[rel] = ("file", path.read_bytes())
    return found


def changes(before: dict, after: dict) -> dict[str, tuple[str, bytes]]:
    out = {}
    for rel in sorted(set(before) | set(after), key=fsname):
        if before.get(rel) == after.get(rel):
            continue
        if rel not in after:
            out[rel] = ("deleted", b"")
        elif after[rel][0] == "symlink":
            out[rel] = ("symlink", after[rel][1])
        else:
            out[rel] = ("new" if rel not in before else "modified", after[rel][1])
    return out


def fs_step(op, root: str, where: str):
    """The transcript's file change ``op`` as a callable on the input placed at ``root``."""

    if (
        not isinstance(op, list)
        or not all(isinstance(x, str) for x in op)
        or len(op) != FS_OPS.get(op[0] if op else "", -1)
    ):
        raise CorpusError(
            f"{where}: an fs step is one of {sorted(FS_OPS)} with its string arguments"
        )
    paths = op[1:] if op[0] == "rename" else op[1:2]
    inside = [
        *paths,
        *(
            [os.path.normpath(os.path.join(os.path.dirname(op[1]), op[2]))]
            if op[0] == "symlink"
            else []
        ),
    ]
    if not all(safe_relative(p) and p == os.path.normpath(p) for p in inside):
        raise CorpusError(
            f"{where}: fs paths are normal relative paths inside the input: {op}"
        )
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


def lsp_steps(transcript: Path, root: str) -> list:
    """Each step's bytes and whether a barrier follows it, or a file change: ``{"send": MESSAGE}``,
    ``{"raw": TEXT}`` (with ``"sync": false`` to skip the barrier) or ``{"fs": OP}``; ``{root}``
    becomes the placed input's absolute path."""

    if not transcript.is_file() or transcript.is_symlink():
        raise CorpusError(f"lsp input has no regular {TRANSCRIPT}: {transcript}")
    steps: list = []
    for n, line in enumerate(transcript.read_text(encoding="utf-8").splitlines(), 1):
        step = json.loads(line)
        if isinstance(step, dict) and set(step) == {"fs"}:
            steps.append(fs_step(step["fs"], root, f"{transcript} line {n}"))
            continue
        if (
            not isinstance(step, dict)
            or len({"send", "raw"} & set(step)) != 1
            or not set(step) <= {"send", "raw", "sync"}
            or type(step.get("sync", True)) is not bool
        ):
            raise CorpusError(
                f"{transcript} line {n}: a step is {{send | raw[, sync]}} or {{fs}}"
            )
        if "send" in step:
            body = utf8(json.dumps(step["send"]).replace("{root}", root))
            data = b"Content-Length: %d\r\n\r\n%b" % (len(body), body)
        else:
            data = utf8(step["raw"].replace("{root}", root))
        steps.append((data, step.get("sync", True)))
    return steps


def barrier(n: int) -> tuple[bytes, bytes]:
    """A request the server answers only once no analysis is pending, and its id."""

    marker = f'"harness-sync-{n:04d}"'
    body = utf8(
        f'{{"jsonrpc": "2.0", "id": {marker}, "method": "workspace/symbol", "params": {{"query": " "}}}}'
    )
    return b"Content-Length: %d\r\n\r\n%b" % (len(body), body), utf8(marker)


def run_lsp(
    argv: list[str], cwd: Path, env: dict, steps: list
) -> tuple[int, bytes, bytes, bool]:
    """Replay ``steps`` on stdin, each answered before the next is sent, then close stdin."""

    process = subprocess.Popen(
        argv,
        cwd=cwd,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    assert (
        process.stdin is not None
        and process.stdout is not None
        and process.stderr is not None
    )
    streams = {"stdout": bytearray(), "stderr": bytearray()}
    ended: set[str] = set()
    arrived = threading.Condition()

    def pump(name: str) -> None:
        source = process.stdout if name == "stdout" else process.stderr
        assert source is not None
        while chunk := os.read(source.fileno(), 65536):
            with arrived:
                streams[name] += chunk
                arrived.notify_all()
        with arrived:
            ended.add(name)
            arrived.notify_all()

    pumps = [
        threading.Thread(target=pump, args=(name,), daemon=True) for name in streams
    ]
    for thread in pumps:
        thread.start()
    fired: list[bool] = []
    killer = threading.Timer(TIMEOUT, lambda: (fired.append(True), process.kill()))
    killer.start()
    try:
        for n, step in enumerate(steps):
            if callable(step):
                step()
                continue
            data, sync = step
            process.stdin.write(data)
            marker = b""
            if sync:
                frame_bytes, marker = barrier(n)
                process.stdin.write(frame_bytes)
            process.stdin.flush()
            if sync:
                with arrived:
                    arrived.wait_for(
                        lambda: marker in streams["stdout"] or "stdout" in ended
                    )
                if "stdout" in ended:
                    break
        process.stdin.close()
    except (BrokenPipeError, ConnectionResetError):
        pass
    except BaseException:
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
    return (
        (-9 if fired else exit_code),
        bytes(streams["stdout"]),
        bytes(streams["stderr"]),
        bool(fired),
    )


def lsp_normal(data: bytes, cwd: str) -> bytes:
    """``data`` with the cell's cwd written ``{cwd}``; each leading frame's Content-Length follows its body."""

    parts, at, path = [], 0, utf8(cwd)
    while (head := LSP_HEADER.match(data, at)) and head.end() + int(
        head.group(1)
    ) <= len(data):
        body = data[head.end() : head.end() + int(head.group(1))].replace(
            path, b"{cwd}"
        )
        parts.append(b"Content-Length: %d\r\n\r\n%b" % (len(body), body))
        at = head.end() + int(head.group(1))
    return b"".join([*parts, data[at:].replace(path, b"{cwd}")])


def _retry(func, path, exc: BaseException) -> None:
    """``rmtree`` on Windows: clear the read-only bit and retry a path a just-exited child may hold."""

    for delay in (0.05, 0.1, 0.2, 0.4, 0.8, None):
        try:
            os.chmod(path, stat.S_IWRITE)
            func(path)
            return
        except OSError:
            if delay is None:
                raise
            time.sleep(delay)


def run_cell(
    corpus: Corpus, python: str, mode: str, ident: str, work: Path, hashseed: str = "0"
) -> tuple[dict, dict[str, bytes]]:
    """Run one cell under ``python`` in ``mode``; its record (with ``trace``) and its bytes by digest."""

    kind, argv = corpus.argv(ident)
    input_id, env_id = split_cell(ident)[2:]
    cwd, home, trace = work / "cwd", work / "home", work / "trace.json"
    cwd.mkdir(parents=True)
    home.mkdir()
    corpus.place(input_id, cwd)
    before = snapshot(cwd)
    env = {
        **corpus.envs[env_id],
        "PATH": os.pathsep.join([str(Path(python).parent), "/usr/bin", "/bin"]),
        "HOME": str(home),
        "PYTHONHASHSEED": hashseed,
    }
    if os.name == "nt":  # a Windows child needs SystemRoot (subprocess docs)
        env["SYSTEMROOT"] = os.environ["SYSTEMROOT"]
    prefix = command(python, mode, trace, kind)
    timed_out = False
    if kind == "lsp":
        root = str(cwd.resolve())
        if not URI_SAFE.fullmatch(root):
            raise CorpusError(
                f"lsp cell cwd {root} needs percent-encoding in a file URI"
            )
        steps = lsp_steps(cwd / input_id / TRANSCRIPT, f"{root}/{input_id}")
        exit_code, stdout, stderr, timed_out = run_lsp(
            [*prefix, *argv], cwd, env, steps
        )
        stdout, stderr = lsp_normal(stdout, root), lsp_normal(stderr, root)
    else:
        with (work / "stdout").open("w+b") as out, (work / "stderr").open("w+b") as err:
            try:
                exit_code = subprocess.run(
                    [*prefix, *argv],
                    cwd=cwd,
                    env=env,
                    stdin=subprocess.DEVNULL,
                    stdout=out,
                    stderr=err,
                    timeout=TIMEOUT,
                ).returncode
            except subprocess.TimeoutExpired:
                exit_code, timed_out = -9, True
            out.seek(0)
            stdout = out.read()
            err.seek(0)
            stderr = err.read()
    files = changes(before, snapshot(cwd))
    home_entries = sorted(p.relative_to(home).as_posix() for p in home.rglob("*"))
    recorded = (
        json.loads(trace.read_text(encoding="utf-8")) if trace.is_file() else None
    )
    shutil.rmtree(work, onexc=_retry if os.name == "nt" else None)
    blobs = {
        sha(data): data
        for data in (stdout, stderr, *(data for _, data in files.values()))
    }
    record = {
        "id": ident,
        "exit": exit_code,
        "stdout": {"bytes": len(stdout), "sha256": sha(stdout)},
        "stderr": {"bytes": len(stderr), "sha256": sha(stderr)},
        "files": {
            rel: {"bytes": len(data), "op": op, "sha256": sha(data)}
            for rel, (op, data) in files.items()
        },
        "outcome": outcome(exit_code, stdout, stderr, files),
        "home": home_entries,
        "timed_out": timed_out,
        "trace": [tuple(entry) for entry in recorded] if recorded is not None else None,
    }
    return record, blobs


class Incomparable(Exception):
    """A pure install on another interpreter or platform than the anchor's: some stored
    outcomes are the anchor interpreter's (from CPython 3.13.14 and 3.14.5 ``argparse``
    quotes the choices of an invalid choice), so they are not that install's to compare."""


def probe(python: str) -> tuple[str, frozenset[str], tuple[str, str], bool]:
    """The implementation that ``python``'s install runs, the keys it routes (``pietto._dispatch``),
    its interpreter and platform, named as the pack's anchor names them, and whether it has the
    execute-duckdb extra's modules, which the exec cells need."""

    code = (
        "import json, platform, sys, sysconfig; from importlib.util import find_spec;"
        " from pietto import _dispatch as d; n = d._native();"
        " print(json.dumps([d.implementation(), sorted(n[1]) if n else [],"
        " [sys.implementation.name + '-' + platform.python_version(),"
        " sysconfig.get_platform()], all(map(find_spec, ('pyarrow', 'duckdb')))]))"
    )
    implementation, routes, runtime, extras = json.loads(
        subprocess.run(
            [python, "-I", "-c", code], check=True, capture_output=True, text=True
        ).stdout
    )
    return implementation, frozenset(routes), (runtime[0], runtime[1]), extras


def compare_cells(
    corpus: Corpus,
    ids: list[str],
    all_ids: list[str],
    register: dict,
    python: str,
    work: Path,
    jobs: int = 1,
) -> dict:
    """The verdict of ``python``'s install on ``ids`` (``compare.judge``): a pure install against the stored
    reference outcomes (``anchor~current``) on the anchor's interpreter and platform only
    (``Incomparable`` elsewhere), a native install's native path against its Python path
    (``current~native``, with the activity witness of each cell)."""

    implementation, routes, runtime, extras = probe(python)
    if not extras and any(corpus.argv(i)[0] == "exec" for i in ids):
        # Without them every exec cell fails alike on both paths: an equal that proves nothing.
        raise CorpusError(
            f"exec cells need pyarrow and duckdb (the execute-duckdb extra) in {python}'s install"
        )
    native = implementation == "native"
    anchor = corpus.manifest["anchor"]
    if not native and runtime != (anchor["interpreter"], anchor["platform"]):
        raise Incomparable(
            f"a pure install is compared with {anchor['release']}'s stored outcomes only on"
            f" {anchor['interpreter']} on {anchor['platform']}, not on {runtime[0]} on {runtime[1]}"
        )
    stored = {ident: row["masked_sha256"] for ident, row in corpus.masks.items()}
    nothing = lambda digest: None  # noqa: E731

    def one(item: tuple[int, str]):
        n, ident = item
        current, blobs = run_cell(corpus, python, "current", ident, work / f"{n}-c")
        if not native:
            return (
                ident,
                diff(corpus.index[ident], current, nothing, blobs.get, stored),
                None,
            )
        reference, python_blobs = run_cell(
            corpus, python, "python", ident, work / f"{n}-p"
        )
        return (
            ident,
            diff(reference, current, python_blobs.get, blobs.get),
            witness(routes, current["trace"] or [], reference["trace"] or []),
        )

    started = time.monotonic()
    findings, claims = {}, {}
    if jobs > 1:
        with concurrent.futures.ThreadPoolExecutor(max_workers=jobs) as pool:
            results = list(pool.map(one, enumerate(ids)))
    else:
        results = [one(item) for item in enumerate(ids)]
    for ident, found, claim in results:
        findings[ident] = found
        claims[ident] = claim
    verdict = judge(
        register,
        "current~native" if native else "anchor~current",
        all_ids,
        findings,
        claims if native else None,
    )
    verdict.update(
        {
            "implementation": implementation,
            "routes": sorted(routes),
            "seconds": round(time.monotonic() - started, 1),
        }
    )
    return verdict
