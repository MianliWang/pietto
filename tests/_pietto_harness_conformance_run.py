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
deleted under the cwd, ``HOME``'s entries and the outcome digest.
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

from _pietto_harness_conformance_compare import (
    LSP_HEADER,
    api_frames,
    bundle_digest,
    diff,
    evidence,
    holders,
    judge,
    masked_digest,
    outcome,
    printed_release,
    read_release,
)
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
TIMEOUT = 600
# The route that admits one platform: elsewhere execute() refuses each of its calls with this
# code and detail before any file opens, by design (pietto-execution's `qualified_build`,
# defence 9), so another platform is held to that refusal, not to the anchor run's outcome.
ADMISSION = ("sqlite_file", "linux-x86_64", "PIE-R2002", "engine_build_mismatch")
# SQLite's own companion files of a database, which it may make beside the file it opens.
COMPANIONS = ("-journal", "-wal", "-shm")
# exec-render-1's frame names carry the call's number.
EXEC_FRAME = re.compile(rb"([a-z0-9.]+) (0|[1-9][0-9]*)\n")
TRANSCRIPT = "transcript.jsonl"
URI_SAFE = re.compile(r"/[A-Za-z0-9/._~-]+")
# An lsp transcript's file changes, paths relative to the placed input.
FS_OPS = {"write": 3, "delete": 2, "rename": 3, "symlink": 3, "mkdir": 2}


def command(python: str, kind: str) -> list[str]:
    """The launcher's argv prefix. CLI cells run as the console script runs (no ``-I``, so
    ``PYTHONHASHSEED`` holds; ``-P`` keeps ``tests/`` off ``sys.path``), API and exec cells as
    ``python -I``."""

    driver = kind if kind in ("api", "exec") else "cli"
    return [python, "-P" if driver == "cli" else "-I", str(LAUNCH), driver]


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
    corpus: Corpus,
    python: str,
    ident: str,
    work: Path,
    hashseed: str = "0",
    moved: bool = True,
) -> tuple[dict, dict[str, bytes]]:
    """Run one cell under ``python``; its record and its bytes by digest. ``moved``: the
    install accepts this tree's server releases. False for the reference release, which reads
    the contracts of the corpus as they stand."""

    kind, argv = corpus.argv(ident)
    input_id, env_id = split_cell(ident)[2:]
    cwd, home = work / "cwd", work / "home"
    cwd.mkdir(parents=True)
    home.mkdir()
    corpus.place(input_id, cwd)
    before = snapshot(cwd)
    for rel, (op, data) in before.items() if moved else ():
        if op == "file" and (new := read_release(data)) != data:
            (cwd / rel).write_bytes(new)
            before[rel] = (op, new)
    env = {
        **corpus.envs[env_id],
        "PATH": os.pathsep.join([str(Path(python).parent), "/usr/bin", "/bin"]),
        "HOME": str(home),
        "PYTHONHASHSEED": hashseed,
    }
    if os.name == "nt":  # a Windows child needs SystemRoot (subprocess docs)
        env["SYSTEMROOT"] = os.environ["SYSTEMROOT"]
    prefix = command(python, kind)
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
    printed = printed_release if moved else bytes
    files = {
        rel: (op, printed(data))
        for rel, (op, data) in changes(before, snapshot(cwd)).items()
    }
    stdout, stderr = printed(stdout), printed(stderr)
    home_entries = sorted(p.relative_to(home).as_posix() for p in home.rglob("*"))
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
    }
    return record, blobs


class Incomparable(Exception):
    """An install on another interpreter or platform than the anchor's: some stored outcomes are
    the anchor interpreter's (from CPython 3.13.14 and 3.14.5 ``argparse`` quotes the choices of
    an invalid choice), so they are not that install's to compare."""


def probe(python: str) -> tuple[tuple[str, str], bool]:
    """``python``'s interpreter and platform, named as the pack's anchor names them, and whether
    its install has the execute-duckdb extra's PyArrow, which the exec cells need (the engine is
    compiled in)."""

    code = (
        "import json, platform, sys, sysconfig; from importlib.util import find_spec;"
        " print(json.dumps([sys.implementation.name + '-' + platform.python_version(),"
        " sysconfig.get_platform(), find_spec('pyarrow') is not None]))"
    )
    interpreter, where, extras = json.loads(
        subprocess.run(
            [python, "-I", "-c", code], check=True, capture_output=True, text=True
        ).stdout
    )
    return (interpreter, where), extras


def refused_by_admission(
    corpus: Corpus, ident: str, record: dict, stdout: bytes | None, where: str
) -> bool:
    """Whether ``record`` and its ``stdout``, run on platform ``where``, are exec cell ``ident``
    refused by ADMISSION there: a session of calls only, every one on its route, on a platform
    that route does not admit, each call's error frames alone and of that code and detail."""

    route, admitted, code, detail = ADMISSION
    kind, argv = corpus.argv(ident)
    frames = api_frames(stdout, EXEC_FRAME) if kind == "exec" and stdout else None
    if where == admitted or record["exit"] != 3 or not frames:
        return False
    inputs = corpus.root / "corpus" / "inputs"
    spec = json.loads((inputs / argv[0]).read_text(encoding="utf-8"))
    calls = spec.get("calls", [])
    if not calls or {"steps", "surface"} & set(spec):
        return False
    named = dict(frames)
    text = named.get(b"call.0.error.text", b"")
    failure = named.get(b"call.0.error.failure", b"")
    refusal = (
        ("type", b"RequestRejected"),
        ("text", text),
        ("code", code.encode()),
        ("detail", detail.encode()),
        ("failure", failure),
    )
    expected = [
        (f"call.{n}.error.{part}".encode(), value)
        for n in range(len(calls))
        for part, value in refusal
    ]
    if frames != expected or any(call.get("route") != route for call in calls):
        return False
    try:
        facts = json.loads(failure)
    except ValueError:
        return False
    return (
        text.startswith(code.encode() + b" ")
        and text.endswith(f"(detail={detail})".encode())
        and (facts.get("code"), facts.get("detail")) == (code, detail)
    )


def companions(corpus: Corpus, ident: str) -> set[str]:
    """The companion files (COMPANIONS) of each database that exec cell ``ident``'s session
    names (a call's ``{"sqlite": name}``, beside its spec), as its record names files. A name
    that is not a plain relative path matches no recorded file, so its files still compare."""

    argv = corpus.argv(ident)[1]
    spec = json.loads(
        (corpus.root / "corpus" / "inputs" / argv[0]).read_text(encoding="utf-8")
    )
    tree = Path(argv[0]).parent.as_posix()
    names = {
        call["access"]["sqlite"]
        for call in spec.get("calls", [])
        if isinstance(call.get("access"), dict) and set(call["access"]) == {"sqlite"}
    }
    return {f"{tree}/{name}{suffix}" for name in names for suffix in COMPANIONS}


def compare_cells(
    corpus: Corpus,
    ids: list[str],
    all_ids: list[str],
    register: dict,
    python: str,
    work: Path,
    jobs: int = 1,
    against: dict | None = None,
    moved: bool = True,
) -> dict:
    """The verdict of ``python``'s install on ``ids`` (``compare.judge``) against the reference
    release's stored outcomes (``anchor~current``), on the anchor's interpreter and platform only
    (``Incomparable`` elsewhere). With ``against``, the ``outcomes`` of the same run's install
    on the anchor's platform, another platform's install is compared with those instead
    (``linux~platform``); each build has its own code identity, and the reference release's
    bundles their own format, so a masked difference needs no row there, and a cell that ADMISSION's route refuses there by design
    (``refused_by_admission``) stands for its exit code, its stdout and the companion files
    (``companions``) that only the anchor run changed, since the refusal opens no file, its
    other parts compared; the verdict names those cells (``refused_by_admission``). The
    verdict's ``outcomes`` are this run's records and masked stdout digests, an ``against``
    for the other platforms; without ``against`` the record of a cell that a row holds also has
    the row's evidence (``compare.evidence``). ``moved`` is ``run_cell``'s."""

    runtime, extras = probe(python)
    if not extras and any(corpus.argv(i)[0] == "exec" for i in ids):
        # Without them every exec cell fails: a difference that says nothing of the build.
        raise CorpusError(
            f"exec cells need pyarrow (the execute-duckdb extra) in {python}'s install"
        )
    anchor = corpus.manifest["anchor"]
    if against is None and runtime != (anchor["interpreter"], anchor["platform"]):
        raise Incomparable(
            f"an install is compared with {anchor['release']}'s stored outcomes only on"
            f" {anchor['interpreter']} on {anchor['platform']}, not on {runtime[0]} on {runtime[1]}"
        )
    if against is not None:
        missing = [ident for ident in ids if ident not in against["cells"]]
        if missing:
            raise CorpusError(
                f"{len(missing)} cells are not in the anchor run's outcomes, {missing[0]} first"
            )
    stored = {ident: row["masked_sha256"] for ident, row in corpus.masks.items()}
    nothing = lambda digest: None  # noqa: E731
    held = holders(register.get("row", []), ids) if against is None else {}
    records, masks, refused = {}, {}, []

    def one(item: tuple[int, str]):
        n, ident = item
        current, blobs = run_cell(corpus, python, ident, work / str(n), moved=moved)
        records[ident] = current
        stdout = blobs.get(current["stdout"]["sha256"])
        if ident in held:  # in the record, so that ``changed`` has it from a stored run
            current |= evidence(held[ident], current, blobs)
            # A build that is not the release recipe's: that route refuses its cells by design,
            # so they show nothing of their rows.
            if (
                stdout
                and corpus.argv(ident)[0] == "exec"
                and ADMISSION[3].encode() in stdout
            ):
                current["misfits"] = []
        # A bundle of the reference release has another format: its other frames are compared.
        masks[ident] = masked_digest(stdout) or bundle_digest(stdout)
        if against is None:
            reference = corpus.index[ident]
            return ident, diff(
                reference, current, nothing, blobs.get, stored, anchor["release"]
            )
        found = diff(
            against["cells"][ident], current, nothing, blobs.get, against["masks"]
        )
        if found and refused_by_admission(corpus, ident, current, stdout, runtime[1]):
            refused.append(ident)
            void = {"exit", "stdout"} | {
                f"file {rel}"
                for rel in companions(corpus, ident) - set(current["files"])
            }
            found = [f for f in found if f["part"] not in void]
        return ident, [f for f in found if f["class"] != "masked"]

    started = time.monotonic()
    if jobs > 1:
        with concurrent.futures.ThreadPoolExecutor(max_workers=jobs) as pool:
            findings = dict(pool.map(one, enumerate(ids)))
    else:
        findings = dict(map(one, enumerate(ids)))
    between = "anchor~current" if against is None else "linux~platform"
    verdict = judge(register, between, all_ids, findings, records)
    verdict["seconds"] = round(time.monotonic() - started, 1)
    if refused:
        verdict["refused_by_admission"] = sorted(refused, key=utf8)
    verdict["outcomes"] = {"cells": records, "masks": masks}
    return verdict
