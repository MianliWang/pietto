"""S18 installation and compatibility; import acquires nothing.

Explicit bounded families, each in registered workers with fresh interpreters
(`-I -B`, clean environment, unrelated working directory):

- install: a verified wheelhouse of the lock's exact artifacts, six fresh
  prefixes each materialized by one normal resolver command (no --no-deps, no
  preloaded drivers), `uv pip check`, an installed fact worker per prefix, two
  resolver negatives and three damaged-installation negatives.
- compat: the v1-v7 capability matrix of the current installed runtime and of
  the installed archived S17 runtime, unknown envelopes before SQLite, a
  recognized schema damage, the archived S16 runtime on an S18 v7 workspace,
  S17 compiled-code incompatibility and a fresh current acceptance.

Producers write raw facts only; `_pietto_execution_installation_check` judges.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import time
import tomllib
import urllib.request

import _pietto_execution_publication_probe as s16

ROOT = Path(__file__).resolve().parents[1]
PREFIX = "pietto-phase68-slice18-"
RECIPES = {
    "core": (),
    "arrow": ("arrow",),
    "execute-postgres": ("execute-postgres",),
    "execute-mysql": ("execute-mysql",),
    "execute-postgres-adbc": ("execute-postgres-adbc",),
    "union": ("execute-postgres", "execute-mysql", "execute-postgres-adbc"),
}
# The exact CPython 3.13 Linux x86-64 artifact of each selected distribution.
WHEELHOUSE = {
    "antlr4-python3-runtime": "antlr4_python3_runtime-4.13.2-py3-none-any.whl",
    "pyarrow": "pyarrow-26.0.1-cp313-cp313-manylinux_2_28_x86_64.whl",
    "psycopg": "psycopg-3.3.9-py3-none-any.whl",
    "psycopg-binary": "psycopg_binary-3.3.9-cp313-cp313-manylinux2014_x86_64.manylinux_2_17_x86_64.whl",
    "mysql-connector-python": "mysql_connector_python-26.10.0-cp313-cp313-manylinux_2_28_x86_64.whl",
    "adbc-driver-manager": "adbc_driver_manager-1.13.0-cp313-cp313-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",
    "adbc-driver-postgresql": "adbc_driver_postgresql-1.13.0-py3-none-manylinux_2_26_x86_64.manylinux_2_28_x86_64.whl",
    "typing-extensions": "typing_extensions-4.16.0-py3-none-any.whl",
}
TRACKED = (
    "psycopg",
    "psycopg_binary",
    "psycopg_c",
    "mysql",
    "_mysql_connector",
    "adbc_driver_manager",
    "adbc_driver_postgresql",
    "pyarrow",
)
INPUTS = {
    "check_input": "examples/basic/types.pietto",
    "postgres_input": "tests/fixtures/postgres/compatibility_ordering_metadata.pietto",
    "mysql_input": "tests/fixtures/mysql/compatibility_ordering_metadata.pietto",
}
MAX_ARTIFACT = 96 * 1024 * 1024


_write = s16._write_private


def _environment(cache):
    """The registered-worker environment without any ambient interpreter,
    project or uv configuration; installers get an explicit owned cache."""
    from _pietto_target_conformance_resources import clean_environment

    env = {
        k: v
        for k, v in clean_environment().items()
        if k
        not in {
            "VIRTUAL_ENV",
            "PYTHONPATH",
            "PYTHONHOME",
            "UV_PYTHON",
            "UV_PROJECT_ENVIRONMENT",
            "UV_NO_SYNC",
            "UV_LOCKED",
            "CONDA_PREFIX",
        }
    }
    env.update(UV_CACHE_DIR=str(cache), UV_NO_CONFIG="1", UV_NO_PROGRESS="1")
    env["PYTHONNOUSERSITE"] = "1"
    return env


def _run(argv, log, *, env, cwd, seconds=900):
    with log.open("ab") as handle:
        handle.write(("$ " + " ".join(map(str, argv)) + "\n").encode())
        handle.flush()
        result = subprocess.run(
            [str(a) for a in argv],
            cwd=cwd,
            env=env,
            capture_output=True,
            timeout=seconds,
        )
        handle.write(result.stdout + result.stderr)
    return {
        "argv": [str(a) for a in argv],
        "returncode": result.returncode,
        "stdout": result.stdout.decode("utf-8", "replace")[-16384:],
        "stderr": result.stderr.decode("utf-8", "replace")[-16384:],
    }


def _download(url, path, size, attempts=3):
    """A bounded transfer of an exact recorded artifact from its URL: 1 MiB
    reads, an idle timeout and a deadline per attempt, at most `attempts`
    attempts, each recorded; a partial file never survives an attempt."""
    temporary = path.with_name(path.name + ".partial")
    record = []
    for attempt in range(1, attempts + 1):
        started = time.monotonic()
        temporary.unlink(missing_ok=True)
        try:
            request = urllib.request.Request(
                url, headers={"User-Agent": "pietto-s18-probe"}
            )
            with urllib.request.urlopen(request, timeout=60) as response:
                final, status, received = response.geturl(), response.status, 0
                with temporary.open("wb") as out:
                    while True:
                        if time.monotonic() - started > 900:
                            raise TimeoutError("S18_ARTIFACT_DEADLINE")
                        chunk = response.read(1024 * 1024)
                        if not chunk:
                            break
                        received += len(chunk)
                        if received > min(size, MAX_ARTIFACT):
                            raise ValueError("S18_ARTIFACT_SIZE:" + path.name)
                        out.write(chunk)
            if received != size:
                raise ValueError("S18_ARTIFACT_SIZE:" + path.name)
            temporary.rename(path)
            record.append(
                {
                    "attempt": attempt,
                    "status": status,
                    "final_url_host": final.split("/")[2],
                    "bytes": received,
                    "seconds": time.monotonic() - started,
                }
            )
            return record
        except (OSError, TimeoutError) as error:
            record.append(
                {
                    "attempt": attempt,
                    "error": type(error).__name__,
                    "seconds": time.monotonic() - started,
                }
            )
    temporary.unlink(missing_ok=True)
    raise ValueError("S18_ARTIFACT_TRANSFER:" + path.name + ":" + json.dumps(record))


def wheelhouse(directory):
    """The lock's exact artifacts, verified by size and hash; reused when an
    identical verified file already exists in this owned directory."""
    lock = tomllib.loads((ROOT / "uv.lock").read_text())
    target = directory / (PREFIX + "wheelhouse")
    target.mkdir(mode=0o700, exist_ok=True)
    entries = []
    packages = {p["name"]: p for p in lock["package"]}
    for name, filename in WHEELHOUSE.items():
        (wheel,) = [
            w
            for w in packages[name]["wheels"]
            if w["url"].rsplit("/", 1)[1] == filename
        ]
        path = target / filename
        transfer = None
        if not path.exists():
            transfer = _download(wheel["url"], path, wheel["size"])
        data = path.read_bytes()
        digest = hashlib.sha256(data).hexdigest()
        if len(data) != wheel["size"] or "sha256:" + digest != wheel["hash"]:
            raise ValueError("S18_WHEELHOUSE:" + filename)
        entries.append(
            {
                "name": name,
                "version": packages[name]["version"],
                "file": filename,
                "url": wheel["url"],
                "bytes": len(data),
                "sha256": digest,
                "transfer": transfer,
            }
        )
    constraints = directory / (PREFIX + "constraints.txt")
    constraints.write_text(
        "".join(e["name"] + "==" + e["version"] + "\n" for e in entries)
    )
    return target, constraints, entries


def materialize(prefix, interpreter, wheel, extras, house, constraints, cache, log):
    """One fresh prefix and one normal resolver command for this selection."""
    env = _environment(cache)
    cwd = prefix.parent
    venv = _run(["uv", "venv", "--python", interpreter, prefix], log, env=env, cwd=cwd)
    if venv["returncode"]:
        raise ValueError("S18_PREFIX:" + prefix.name)
    python = prefix / "bin/python"
    target = str(wheel) + ("[" + ",".join(extras) + "]" if extras else "")
    install = _run(
        [
            "uv",
            "pip",
            "install",
            "--python",
            python,
            "--no-index",
            "--find-links",
            house,
            "--constraint",
            constraints,
            "--link-mode",
            "copy",
            "--strict",
            target,
        ],
        log,
        env=env,
        cwd=cwd,
    )
    check = _run(["uv", "pip", "check", "--python", python], log, env=env, cwd=cwd)
    freeze = _run(["uv", "pip", "freeze", "--python", python], log, env=env, cwd=cwd)
    return {"venv": venv, "install": install, "check": check, "freeze": freeze}


INSTALLED = r"""
import sys
if sys.stdin.read(1) != "1":
    raise RuntimeError("registered worker gate required")
import hashlib, importlib, importlib.abc, importlib.metadata, io, json, os, platform
import sqlite3
from contextlib import redirect_stdout
from pathlib import Path
config = json.loads(Path(sys.argv[1]).read_text())
os.chdir(config["cwd"])
TRACKED = set(config["tracked"])
def loaded():
    return sorted({n.split(".")[0] for n in sys.modules} & TRACKED)
facts = {"prefix": sys.prefix, "executable": sys.executable, "python": sys.version,
    "platform": [platform.system(), platform.machine(), list(platform.libc_ver())]}
connection = sqlite3.connect(":memory:")
facts["sqlite"] = {"version": sqlite3.sqlite_version,
    "source_id": connection.execute("SELECT sqlite_source_id()").fetchone()[0],
    "options": [r[0] for r in connection.execute("PRAGMA compile_options")]}
connection.close()
facts["distributions"] = {d.metadata["Name"]: d.version
    for d in importlib.metadata.distributions()}
own = importlib.metadata.distribution("pietto")
facts["direct_url"] = json.loads(own.read_text("direct_url.json") or "null")
facts["installer"] = (own.read_text("INSTALLER") or "").strip()
facts["wheel_sha256"] = hashlib.sha256(Path(config["wheel"]).read_bytes()).hexdigest()
import pietto
root = Path(pietto.__file__).resolve().parent
names = sorted("pietto." + str(p.relative_to(root).with_suffix("")).replace("/", ".")
    for p in root.rglob("*.py"))
for name in names:
    importlib.import_module(name[:-9] if name.endswith(".__init__") else name)
facts["lazy"] = loaded()
facts["origins"] = {}
for name, module in tuple(sys.modules.items()):
    filename = getattr(module, "__file__", None)
    if (name == "pietto" or name.startswith("pietto.")) and type(filename) is str:
        path = Path(filename).resolve()
        facts["origins"][name] = {"path": str(path),
            "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
from pietto import cli
def run(*arguments):
    out = io.StringIO()
    with redirect_stdout(out):
        try:
            status = cli.main(list(arguments))
        except SystemExit as error:
            status = error.code
    return [status, hashlib.sha256(out.getvalue().encode()).hexdigest()]
facts["cli"] = {"check": run("check", config["check_input"])[0],
    "postgres": run("emit-sql", config["postgres_input"], "--dialect", "postgres"),
    "mysql": run("emit-sql", config["mysql_input"], "--dialect", "mysql",
        "--format", "json")}
from pietto._project import project_execution_postgres as pg
from pietto._project import project_execution_postgres_adbc_native as adbc
from pietto._project import project_execution_mysql_native as my
from pietto._project.project_execution import ExecutionError
LOADERS = {"postgres_rows": pg.drivers, "postgres_adbc": adbc.drivers,
    "mysql_rows": my.drivers}
def attempt(route):
    before = set(loaded())
    try:
        LOADERS[route]()
        result = "OK"
    except ExecutionError as error:
        result = str(error)
    except ImportError as error:
        result = type(error).__name__
    return {"result": result, "loaded": sorted(set(loaded()) - before)}
if config["recipe"] == "union":
    # Each route's own module made unavailable in a combined installation:
    # the selected route refuses; no other installed driver is a substitute.
    blocked = []
    for route, module in (("postgres_adbc", "adbc_driver_postgresql"),
            ("postgres_rows", "psycopg"), ("mysql_rows", "mysql")):
        class Block(importlib.abc.MetaPathFinder):
            def find_spec(self, name, path=None, target=None):
                if name == module or name.startswith(module + "."):
                    raise ModuleNotFoundError("unavailable", name=name)
                return None
        blocker = Block()
        sys.meta_path.insert(0, blocker)
        try:
            blocked.append({"route": route, "module": module, **attempt(route)})
        finally:
            sys.meta_path.remove(blocker)
    facts["no_fallback"] = blocked
facts["routes"] = {route: attempt(route) for route in LOADERS}
from pietto._project.project_arrow_result import _arrow
from pietto._project.project_result_contract import ResultError
try:
    facts["arrow"] = _arrow().__version__
except ResultError as error:
    facts["arrow"] = str(error)
from pietto._project import project_job_workspace as w
try:
    w.storage_profile(config["cwd"])
    facts["storage"] = "QUALIFIED"
except w.JobStoreError as error:
    facts["storage"] = str(error)
Path(config["raw"]).write_text(json.dumps(facts, sort_keys=True))
"""

DRIVER_CHECK = r"""
import sys
if sys.stdin.read(1) != "1":
    raise RuntimeError("registered worker gate required")
import ctypes.util, importlib, json, os
from pathlib import Path
config = json.loads(Path(sys.argv[1]).read_text())
os.chdir(config["cwd"])
from pietto._project.project_execution import ExecutionError
module = importlib.import_module("pietto._project." + config["owner"])
try:
    module.drivers()
    result = "OK"
except ExecutionError as error:
    result = str(error)
except ImportError as error:
    result = type(error).__name__
Path(config["raw"]).write_text(json.dumps({"result": result, "prefix": sys.prefix,
    "psycopg_impl_env": os.environ.get("PSYCOPG_IMPL"),
    "libpq": ctypes.util.find_library("pq")}))
"""


def _worker(
    directory,
    ledger,
    interpreter,
    program,
    config,
    name,
    *,
    origin,
    seconds=600,
    drop=(),
    inputs=(),
):
    """One registered fresh interpreter in an unrelated working directory (with
    copies of the named checkout inputs)."""
    from _pietto_execution_deployment_probe import worker_process
    from _pietto_target_conformance_resources import clean_environment

    cwd = directory / (name + "-cwd")
    cwd.mkdir(mode=0o700)
    for relative in inputs:
        (cwd / relative).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / relative, cwd / relative)
    raw = directory / (name + "-raw.json")
    path = directory / (name + "-config.json")
    _write(path, {**config, "cwd": str(cwd), "raw": str(raw)})
    env = {
        k: v
        for k, v in clean_environment().items()
        if k not in {"PYTHONPATH", "PYTHONHOME", "VIRTUAL_ENV", *drop}
    }
    env["PYTHONNOUSERSITE"] = "1"
    with (directory / (name + ".log")).open("wb") as log:
        status = worker_process(
            [str(interpreter), "-I", "-B", "-c", program, str(path)],
            env,
            ledger,
            log,
            origin=origin,
            group="s18-" + name.removeprefix(PREFIX),
            directory=directory,
            seconds=seconds,
        )
    path.unlink(missing_ok=True)
    if status:
        raise ValueError("S18_WORKER:" + name + ":" + str(status))
    return json.loads(raw.read_text())


def _distributions(prefix):
    import importlib.metadata as md

    sites = list((prefix / "lib").glob("python3.*/site-packages"))
    return {
        d.metadata["Name"]: d.version
        for site in sites
        for d in md.distributions(path=[str(site)])
    }


def install(directory, ledger, *, dist, interpreter, cache, house_root=None):
    """Six clean resolver cells over one wheel, then the negatives; the
    independent checker and the installation damages judge the raw record."""
    import _pietto_execution_installation_check as check

    directory.mkdir(mode=0o700)
    (wheel,) = sorted(Path(dist).glob("*.whl"))
    (sdist,) = sorted(Path(dist).glob("*.tar.gz"))
    started = time.monotonic()
    house, constraints, entries = wheelhouse(house_root or directory)
    log = directory / (PREFIX + "install-commands.log")
    cells, prefixes = [], {}
    for recipe, extras in RECIPES.items():
        prefix = directory / (PREFIX + "env-" + recipe)
        commands = materialize(
            prefix, interpreter, wheel, extras, house, constraints, cache, log
        )
        if commands["install"]["returncode"]:
            raise ValueError("S18_RESOLVER:" + recipe)
        facts = _worker(
            directory,
            ledger,
            prefix / "bin/python",
            INSTALLED,
            {"recipe": recipe, "wheel": str(wheel), "tracked": list(TRACKED), **INPUTS},
            PREFIX + "facts-" + recipe,
            origin="installed",
            inputs=tuple(INPUTS.values()),
        )
        prefixes[recipe] = prefix
        cells.append(
            {
                "recipe": recipe,
                "extras": list(extras),
                "prefix": str(prefix),
                "wheel": str(wheel),
                "interpreter": str(interpreter),
                "install": commands["install"],
                "check": commands["check"],
                "freeze": commands["freeze"]["stdout"].splitlines(),
                "facts": facts,
            }
        )
    negatives = []
    conflicting = directory / (PREFIX + "constraints-conflicting.txt")
    conflicting.write_text(
        constraints.read_text().replace("pyarrow==26.0.1", "pyarrow==25.0.0")
    )
    partial = directory / (PREFIX + "wheelhouse-without-mysql")
    partial.mkdir(mode=0o700)
    for item in house.iterdir():
        if not item.name.startswith("mysql_connector_python"):
            shutil.copy2(item, partial / item.name)
    # Both failing resolutions target one fresh prefix, empty after each.
    prefix = directory / (PREFIX + "negative")
    for index, (kind, recipe, use_house, use_constraints) in enumerate(
        (
            ("conflicting_constraint", "arrow", house, conflicting),
            ("missing_artifact", "execute-mysql", partial, constraints),
        )
    ):
        env = _environment(cache)
        if index == 0:
            venv = _run(
                ["uv", "venv", "--python", interpreter, prefix],
                log,
                env=env,
                cwd=directory,
            )
            if venv["returncode"]:
                raise ValueError("S18_PREFIX:" + prefix.name)
        extras = RECIPES[recipe]
        install = _run(
            [
                "uv",
                "pip",
                "install",
                "--python",
                prefix / "bin/python",
                "--no-index",
                "--find-links",
                use_house,
                "--constraint",
                use_constraints,
                "--link-mode",
                "copy",
                "--strict",
                str(wheel) + "[" + ",".join(extras) + "]",
            ],
            log,
            env=env,
            cwd=directory,
        )
        negatives.append(
            {
                "kind": kind,
                "recipe": recipe,
                "returncode": install["returncode"],
                "stderr": install["stderr"][-2000:],
                "distributions": _distributions(prefix),
            }
        )
    damaged = []
    # One copy of the combined installation carries all three damages; each
    # route's own check reads only its own pins and library.
    copy = directory / (PREFIX + "damaged-union")
    shutil.copytree(prefixes["union"], copy, symlinks=True)
    (site,) = list((copy / "lib").glob("python3.*/site-packages"))
    (meta,) = list(site.glob("mysql_connector_python-26.10.0.dist-info/METADATA"))
    meta.write_text(meta.read_text().replace("Version: 26.10.0", "Version: 26.6.0", 1))
    (site / "adbc_driver_postgresql/libadbc_driver_postgresql.so").unlink()
    for native in (site / "psycopg_binary").glob("*.so"):
        native.write_bytes(b"")
    # The registered-worker environment forces PSYCOPG_IMPL=binary (Phase66
    # facility); the broken binary is also checked without that override.
    for label, owner, drop in (
        ("driver_version", "project_execution_mysql_native", ()),
        ("adbc_library", "project_execution_postgres_adbc_native", ()),
        ("psycopg_binary", "project_execution_postgres", ()),
        ("psycopg_binary_unforced", "project_execution_postgres", ("PSYCOPG_IMPL",)),
    ):
        result = _worker(
            directory,
            ledger,
            copy / "bin/python",
            DRIVER_CHECK,
            {"owner": owner},
            PREFIX + "damaged-" + label,
            origin="installed-damaged",
            drop=drop,
        )
        damaged.append({"kind": label, "recipe": "union", **result})
    evidence = {
        "wheel_bytes": wheel.read_bytes(),
        "sdist_bytes": sdist.read_bytes(),
        "lock": tomllib.loads((ROOT / "uv.lock").read_text()),
        "wheelhouse": [
            {k: e[k] for k in ("file", "url", "bytes", "sha256")} for e in entries
        ],
        "cells": cells,
        "negatives": negatives,
        "damaged": damaged,
    }
    raw = {
        k: v
        for k, v in evidence.items()
        if k not in ("wheel_bytes", "sdist_bytes", "lock")
    }
    raw.update(
        wheel={
            "path": str(wheel),
            "sha256": hashlib.sha256(evidence["wheel_bytes"]).hexdigest(),
            "bytes": len(evidence["wheel_bytes"]),
        },
        sdist={
            "path": str(sdist),
            "sha256": hashlib.sha256(evidence["sdist_bytes"]).hexdigest(),
            "bytes": len(evidence["sdist_bytes"]),
        },
        wheelhouse_transfers=entries,
    )
    _write(directory / (PREFIX + "install-raw.json"), raw)
    report: dict = {"verdict": check.check_install(evidence)}
    evidence["foreign_sha256"] = _foreign_member()
    report["damages"] = {
        kind: check.rejects(kind, evidence)
        for kind, (_d, family, _law) in check.DAMAGES.items()
        if family == "install"
    }
    report["seconds"] = time.monotonic() - started
    _write(directory / (PREFIX + "install-report.json"), report)
    return report


S17_WHEEL = (
    Path.home()
    / ".local/state/pietto/evidence/pietto-phase68-slice17-20261006T081611Z"
    / "pietto-phase68-slice17-wheel01/pietto-0.1.0-py3-none-any.whl"
)
S16_WHEEL = (
    Path.home()
    / ".local/state/pietto/evidence/pietto-phase68-slice16-20261006T034808Z"
    / "pietto-phase68-slice16-wheel01/pietto-0.1.0-py3-none-any.whl"
)


def _foreign_member():
    """The same-version (0.1.0) archived S17 wheel's own bytes of a module that
    S18 changed: an origin substituted from another installation (D3)."""
    import zipfile

    with zipfile.ZipFile(S17_WHEEL) as archive:
        data = archive.read("pietto/_project/project_job_runtime.py")
    return hashlib.sha256(data).hexdigest()


# ---------------------------------------------------------------------------
# Compatibility: formats, envelopes, schema, archived runtimes, compiled code.

ORIGINS = r"""
def origins():
    out = {}
    for name, module in tuple(sys.modules.items()):
        filename = getattr(module, "__file__", None)
        if (name == "pietto" or name.startswith("pietto.")) and type(filename) is str:
            path = Path(filename).resolve()
            out[name] = {"path": str(path),
                "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
    return out
"""

HEADER = (
    r"""
import sys
if sys.stdin.read(1) != "1":
    raise RuntimeError("registered worker gate required")
import hashlib, json, os, shutil, sqlite3
from pathlib import Path
config = json.loads(Path(sys.argv[1]).read_text())
os.chdir(config["cwd"])
CWD = Path(config["cwd"])
"""
    + ORIGINS
)

MATRIX = r"""
from pietto._project import project_job_workspace as w
from pietto._project import project_job_capture as c, project_job_replay as r
from pietto._project import project_job_extraction as x, project_job_delivery as d
from pietto._project import project_job_publication as p, project_job_collection as col
from pietto._project import project_job_runtime as rt
Z = "0" * 32
OBSERVERS = {
    "result-chunks": lambda ws: c.checkpoint_snapshot(ws, "job-" + Z, "gen-" + Z),
    "saved-replay": lambda ws: r.consumer_state(ws, "csm-" + Z),
    "extraction-resume": lambda ws: x.extraction_state(ws, "job-" + Z, "gen-" + Z),
    "cooperative-delivery": lambda ws: d.stream_state(ws, "stm-" + Z),
    "complete-publication": lambda ws: p.publication(ws, "job-" + Z, "gen-" + Z),
    "concurrent-gc": lambda ws: col.protection(ws, "job-" + Z),
}
def rows(ws):
    con = ws.use()
    names = [n for (n,) in con.execute(
        "SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")]
    return {n: sorted(map(repr, con.execute('SELECT * FROM "' + n + '"'))) for n in names}
def outcome(call):
    try:
        call()
        return "RETURNED"
    except w.JobStoreError as error:
        return str(error)
def opened(ws):
    runtime = rt.open_runtime(ws.root, expected_identity=ws.identity, policy=rt.Policy())
    runtime.close(timeout=30)
matrix = {}
for index, fmt in enumerate(w.VERSIONS, start=1):
    root = CWD / ("v" + str(index))
    ws = w.create_workspace(str(root), format=fmt)
    envelope = json.loads((root / w.ENVELOPE).read_text())
    con = ws.use()
    schema = sorted(con.execute(
        "SELECT type, name, tbl_name, coalesce(sql, '') FROM sqlite_schema"))
    before = rows(ws)
    gates = {f: outcome(lambda o=o: o(ws)) for f, o in OBSERVERS.items()}
    unchanged = rows(ws) == before
    gate = outcome(lambda: opened(ws))
    gates["bounded-job-runtime"] = "OPENED" if gate == "RETURNED" else gate
    if gate != "RETURNED":
        unchanged = unchanged and rows(ws) == before
    matrix[envelope["format"]] = {"features": envelope["features"],
        "user_version": con.execute("PRAGMA user_version").fetchone()[0],
        "application_id": con.execute("PRAGMA application_id").fetchone()[0],
        "schema_sha256": hashlib.sha256(json.dumps(schema).encode()).hexdigest(),
        "dirs": sorted(q.name for q in root.iterdir() if q.is_dir()),
        "gates": gates, "runtime": gates["bounded-job-runtime"], "unchanged": unchanged}
    ws.close()
Path(config["raw"]).write_text(json.dumps({"matrix": matrix, "origins": origins(),
    "prefix": sys.prefix}))
"""

ENVELOPES = r"""
from pietto._project import project_job_workspace as w
def tree(path):
    return sorted((os.path.relpath(os.path.join(d, n), path),
        os.lstat(os.path.join(d, n)).st_size, os.lstat(os.path.join(d, n)).st_mtime_ns)
        for d, names, files in os.walk(path) for n in names + files)
valid = CWD / "valid-v7"
ws = w.create_workspace(str(valid), format=w.FORMAT_V7)
identity = ws.identity
ws.close()
DAMAGES = {
    "future_format": lambda e: {**e, "format": "pietto.job-workspace.v8"},
    "unknown_feature": lambda e: {**e, "features": e["features"] + ["gc"]},
    "relabeled_v6": lambda e: {**e, "format": "pietto.job-workspace.v6"},
    "reordered_features": lambda e: {**e, "features": list(reversed(e["features"]))},
}
results = []
for name, damage in DAMAGES.items():
    copy = CWD / name
    shutil.copytree(valid, copy)
    envelope = json.loads((copy / w.ENVELOPE).read_text())
    (copy / w.ENVELOPE).write_text(json.dumps(damage(envelope)))
    before = tree(copy)
    try:
        w.open_workspace(str(copy), expected_identity=identity).close()
        outcome = "ACCEPTED"
    except w.JobStoreError as error:
        outcome = str(error)
    results.append({"damage": name, "outcome": outcome, "unchanged": tree(copy) == before})
schema = CWD / "schema-damage"
shutil.copytree(valid, schema)
con = sqlite3.connect(schema / w.DATABASE)
con.execute("CREATE TABLE s18_extra (value INTEGER)")
con.commit()
con.close()
try:
    w.open_workspace(str(schema), expected_identity=identity).close()
    recognized = "ACCEPTED"
except w.JobStoreError as error:
    recognized = str(error)
old = CWD / "for-archived-s16"
shutil.copytree(valid, old)
Path(config["raw"]).write_text(json.dumps({"envelopes": results,
    "schema": {"outcome": recognized}, "archived_subject": str(old),
    "archived_identity": identity, "origins": origins(), "prefix": sys.prefix}))
"""

OLD16 = r"""
from pietto._project import project_job_workspace as w
def tree(path):
    return sorted((os.path.relpath(os.path.join(d, n), path),
        os.lstat(os.path.join(d, n)).st_size, os.lstat(os.path.join(d, n)).st_mtime_ns)
        for d, names, files in os.walk(path) for n in names + files)
before = tree(config["subject"])
try:
    w.open_workspace(config["subject"], expected_identity=config["identity"]).close()
    outcome = "ACCEPTED"
except w.JobStoreError as error:
    outcome = str(error)
Path(config["raw"]).write_text(json.dumps({"outcome": outcome,
    "unchanged": tree(config["subject"]) == before, "format": w.FORMAT,
    "origins": origins(), "prefix": sys.prefix}))
"""

PRODUCE = r"""
sys.path.insert(0, config["tests"])
from _pietto_execution_jobs_probe import compiled_template
from pietto._project.project_compiled_loading import load_compiled, supported_compatibility
from pietto._project import project_job_store as s, project_job_workspace as w
from pietto._project import project_job_capture as c
from pietto._project.project_execution_template import bind_values
template, built = compiled_template(CWD / "project", entry="bundle")
bundle = CWD / "bundle.json"
bundle.write_bytes(built.payload)
trust = dict(expected_pin=built.pin, accepted_producer=built.producer,
    accepted_compatibility=tuple(built.compatibility))
load_compiled(built.payload, **trust)
ws = w.create_workspace(str(CWD / "workspace"), format=w.FORMAT_V7)
job = s.register_job(ws, template, operation=s.new_operation()).get("job")
publisher = s.claim_publisher(ws, job, operation=s.new_operation())
binding = bind_values(template, tuple(zip(template.slots, (1,), strict=True)))
record = s.register_binding(publisher, binding, operation=s.new_operation()).get("binding")
generation = s.register_generation(publisher, record, binding, route="postgres_rows",
    isolation="stable", operation=s.new_operation()).get("generation")
publisher.close()
c.stored_binding(ws, job, generation, **trust)
identity = ws.identity
ws.close()
Path(config["raw"]).write_text(json.dumps({"identity": supported_compatibility()[-1],
    "compatibility": list(built.compatibility), "pin": built.pin,
    "producer": built.producer, "bundle": str(bundle),
    "workspace": str(CWD / "workspace"), "workspace_identity": identity, "job": job,
    "generation": generation, "self_load": "LOADED", "self_binding": "BOUND",
    "origins": origins(), "prefix": sys.prefix}))
"""

CONSUME = r"""
from pietto._project.project_compiled_loading import load_compiled, supported_compatibility
from pietto._project.project_compiled_schema import CompiledError
from pietto._project import project_job_workspace as w, project_job_capture as c
old = config["old"]
trust = dict(expected_pin=old["pin"], accepted_producer=old["producer"],
    accepted_compatibility=tuple(old["compatibility"]))
try:
    load_compiled(Path(old["bundle"]).read_bytes(), **trust)
    load = "LOADED"
except CompiledError as error:
    load = str(error)
ws = w.open_workspace(old["workspace"], expected_identity=old["workspace_identity"])
def bound(**trust_):
    try:
        c.stored_binding(ws, old["job"], old["generation"], **trust_)
        return "BOUND"
    except (w.JobStoreError, CompiledError) as error:
        return str(error)
binding_old = bound(**trust)
binding_current = bound(**{**trust, "accepted_compatibility": supported_compatibility()})
ws.close()
sys.path.insert(0, config["tests"])
from _pietto_execution_jobs_probe import compiled_template
from pietto._project import project_job_store as s
from pietto._project.project_execution_template import bind_values
template, built = compiled_template(CWD / "project", entry="bundle")
fresh = w.create_workspace(str(CWD / "fresh"), format=w.FORMAT_V7)
job = s.register_job(fresh, template, operation=s.new_operation()).get("job")
publisher = s.claim_publisher(fresh, job, operation=s.new_operation())
binding = bind_values(template, tuple(zip(template.slots, (1,), strict=True)))
record = s.register_binding(publisher, binding, operation=s.new_operation()).get("binding")
generation = s.register_generation(publisher, record, binding, route="postgres_rows",
    isolation="stable", operation=s.new_operation()).get("generation")
publisher.close()
c.stored_binding(fresh, job, generation, expected_pin=built.pin,
    accepted_producer=built.producer, accepted_compatibility=tuple(built.compatibility))
fresh.close()
Path(config["raw"]).write_text(json.dumps({"identity": supported_compatibility()[-1],
    "load": load, "open": "OPENED", "binding_s17": binding_old,
    "binding_current": binding_current, "fresh": "ACCEPTED",
    "origins": origins(), "prefix": sys.prefix}))
"""


def compat(
    directory,
    ledger,
    *,
    wheel,
    current,
    house,
    constraints,
    interpreter,
    cache,
    archived_from=None,
):
    """Format matrix (current vs archived S17 runtime), envelopes before SQLite,
    recognized schema damage, archived S16 refusal, S17 code compatibility."""
    import _pietto_execution_saved_read_probe as s13
    import _pietto_execution_installation_check as check
    from pietto._project.project_compiled_loading import supported_compatibility

    directory.mkdir(mode=0o700)
    started = time.monotonic()
    log = directory / (PREFIX + "compat-commands.log")
    archived = {}
    for label, path, digest in (
        (
            "s16",
            S16_WHEEL,
            "035fa6057afce966045c8003855a7cf2eaeae2c472ed2b6d865251867a0c5a7a",
        ),
        (
            "s17",
            S17_WHEEL,
            "8d4e9044633f4bb3da31d050858bb80f3cd212a9a7b11df4e347aeffd2368c12",
        ),
    ):
        if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise ValueError("S18_ARCHIVED_WHEEL:" + label)
        if archived_from is None:
            prefix = directory / (PREFIX + "archived-" + label)
            commands = materialize(
                prefix, interpreter, path, (), house, constraints, cache, log
            )
            if commands["install"]["returncode"]:
                raise ValueError("S18_ARCHIVED_INSTALL:" + label)
        else:
            # An exact-input archived materialization reused with its recorded
            # provenance; every worker below re-verifies its origins by bytes.
            prefix = Path(archived_from) / (PREFIX + "archived-" + label)
            recorded = json.loads(
                (Path(archived_from) / (PREFIX + "compat-raw.json")).read_text()
            )["archived"][label]
            commands = {
                "install": recorded["install"],
                "check": recorded["check"],
                "reused_from": str(archived_from),
            }
        archived[label] = {"prefix": prefix, "wheel": path, "commands": commands}

    def run(interpreter_, program, name, config=None):
        return _worker(
            directory,
            ledger,
            interpreter_,
            HEADER + program,
            {"tests": str(ROOT / "tests"), **(config or {})},
            PREFIX + name,
            origin="installed",
        )

    current_python = Path(current) / "bin/python"
    s17_python = archived["s17"]["prefix"] / "bin/python"
    matrices = {
        "current": run(current_python, MATRIX, "matrix-current"),
        "s17": run(s17_python, MATRIX, "matrix-s17"),
    }
    envelopes = run(current_python, ENVELOPES, "envelopes")
    old16 = run(
        archived["s16"]["prefix"] / "bin/python",
        OLD16,
        "archived-s16-refusal",
        {
            "subject": envelopes["archived_subject"],
            "identity": envelopes["archived_identity"],
        },
    )
    produced = run(s17_python, PRODUCE, "s17-producer")
    consumed = run(current_python, CONSUME, "current-consumer", {"old": produced})
    for data, origin_wheel in (
        (matrices["current"], wheel),
        (envelopes, wheel),
        (consumed, wheel),
        (matrices["s17"], S17_WHEEL),
        (produced, S17_WHEEL),
        (old16, S16_WHEEL),
    ):
        s13.installed_members(data, origin_wheel)
    (antlr,) = sorted(Path(house).glob("antlr4_python3_runtime-*.whl"))
    evidence = {
        "formats": {k: v["matrix"] for k, v in matrices.items()},
        "envelopes": envelopes["envelopes"],
        "schema": envelopes["schema"],
        "s16": {k: old16[k] for k in ("outcome", "unchanged", "format")},
        "code": {
            "s17_identity": produced["identity"],
            "current_identity": consumed["identity"],
            "source_identity": supported_compatibility()[-1],
            "s17_self": produced["self_load"],
            "s17_binding": produced["self_binding"],
            **{
                k: consumed[k]
                for k in ("load", "open", "binding_s17", "binding_current", "fresh")
            },
        },
        "s17_wheel": S17_WHEEL.read_bytes(),
        "current_wheel": Path(wheel).read_bytes(),
        "antlr_wheel": antlr.read_bytes(),
    }
    raw = {k: v for k, v in evidence.items() if not k.endswith("_wheel")}
    raw["archived"] = {
        label: {
            "prefix": str(a["prefix"]),
            "wheel": str(a["wheel"]),
            "install": a["commands"]["install"],
            "check": a["commands"]["check"],
            "reused_from": a["commands"].get("reused_from"),
        }
        for label, a in archived.items()
    }
    _write(directory / (PREFIX + "compat-raw.json"), raw)
    report: dict = {"verdict": check.check_compat(evidence)}
    report["damages"] = {
        kind: check.rejects(kind, evidence)
        for kind, (_d, family, _law) in check.DAMAGES.items()
        if family == "compat"
    }
    report["seconds"] = time.monotonic() - started
    _write(directory / (PREFIX + "compat-report.json"), report)
    return report
