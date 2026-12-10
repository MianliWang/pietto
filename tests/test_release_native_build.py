"""The native build entry as the installed artifact chooses it (r19 2.2, PL.109 (3)).

Each test observes the installed implementation: the pure install's dispatch
answers python and claims no key, and a native install's extension is the file
its RECORD lists, claims the keys its tree's routes.txt lists, refuses a
second owner and keeps fd 2 clean after a panic. Each claimed key, reached once
through its public entry, runs the installed implementation. On either install, an extension that is recorded or present
but cannot load refuses the dispatch and the code identity: nothing falls back.
"""

from __future__ import annotations

import ast
import contextlib
import csv
import io
import json
from importlib.machinery import EXTENSION_SUFFIXES
from importlib.metadata import distribution
from importlib.util import find_spec
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from typing import Any

import pytest

import _pietto_execution_duckdb as duckdb_query
import _pietto_project_explain_runtime as explain_runtime
import _pietto_sql_duckdb as duckdb_emission
import _pietto_sql_emission as emission
import _pietto_sql_sqlite as sqlite_emission
import pietto
from pietto import _dispatch, cli, compiler, execution, interop

PACKAGE = Path(_dispatch.__file__).resolve().parent
ROOT = Path(__file__).resolve().parents[1]
# The keys a build of this tree claims: a native install has exactly these.
ROUTES = frozenset(
    line
    for line in (ROOT / "rust/crates/pietto-native/routes.txt")
    .read_text(encoding="utf-8")
    .splitlines()
    if line and not line.startswith("#")
)
CHILD = """import sys
sys.path.insert(0, sys.argv[1])
from pietto import _dispatch
from pietto._project.project_compiled_loading import semantic_build_identity
for call in (
    _dispatch.implementation,
    lambda: _dispatch.claimed("no.such.key"),
    semantic_build_identity,
):
    try:
        print("answered", call())
    except _dispatch.NativeRefusal as error:
        print("refused", error)
"""


def _answers(site: Path) -> list[str]:
    """What a fresh process importing Pietto from `site` answers, by call."""
    done = subprocess.run(
        [sys.executable, "-I", "-B", "-c", CHILD, str(site)],
        capture_output=True,
        text=True,
        check=True,
    )
    assert done.stderr == ""
    return done.stdout.splitlines()


def _copy(tmp_path: Path, *recorded: str) -> Path:
    """A site directory holding a copy of the running Pietto's code, without any
    native file, and a pietto RECORD listing its .py files and `recorded`."""
    site = tmp_path / "site"
    shutil.copytree(
        PACKAGE,
        site / "pietto",
        ignore=shutil.ignore_patterns("__pycache__", "_native.*"),
    )
    info = site / "pietto-0.0.0.dist-info"
    info.mkdir()
    (info / "METADATA").write_text(
        "Metadata-Version: 2.4\nName: pietto\nVersion: 0.0.0\n", encoding="utf-8"
    )
    rows = sorted(p.relative_to(site).as_posix() for p in site.rglob("*.py"))
    rows += [f"pietto/{name}" for name in recorded]
    (info / "RECORD").write_text("".join(f"{row},,\n" for row in rows), "utf-8")
    return site


def test_the_installed_artifact_names_its_implementation_and_its_claimed_keys():
    record = distribution("pietto").read_text("RECORD") or ""
    native = sorted(
        row[0]
        for row in csv.reader(record.splitlines())
        if row and row[0].startswith("pietto/_native.")
    )
    assert not _dispatch.claimed("no.such.key")
    if _dispatch.implementation() == "python":
        assert native == [] and find_spec("pietto._native") is None
        return
    build = _dispatch._native()
    assert build is not None
    extension, routes = build
    file = extension.__file__
    assert file is not None
    # The loaded extension and the implementation marker are the RECORD's files.
    assert Path(file).resolve().parent == PACKAGE
    assert native == sorted(("pietto/_native.marker", "pietto/" + Path(file).name))
    assert routes == ROUTES and extension.routes() == sorted(ROUTES)


def test_an_extension_that_cannot_load_refuses_and_nothing_falls_back(tmp_path):
    extension = "_native" + EXTENSION_SUFFIXES[0]
    # The copy itself answers as a pure install.
    site = _copy(tmp_path / "clean")
    assert _answers(site)[:2] == ["answered python", "answered False"]
    refused = ["refused PIETTO_NATIVE_IMPORT"] * 3
    # A recorded extension that is no loadable module.
    site = _copy(tmp_path / "recorded", extension)
    (site / "pietto" / extension).write_bytes(b"not native")
    assert _answers(site) == refused
    # Only the marker recorded, no extension at all.
    site = _copy(tmp_path / "marker", "_native.marker")
    (site / "pietto/_native.marker").write_text("0" * 64, encoding="ascii")
    assert _answers(site) == refused
    # An extension present but not recorded.
    site = _copy(tmp_path / "present")
    (site / "pietto" / extension).write_bytes(b"not native")
    assert _answers(site) == refused


def test_an_extension_with_a_second_owner_refuses(tmp_path):
    if _dispatch.implementation() == "python":
        assert _dispatch._native() is None
        return
    build = _dispatch._native()
    assert build is not None and build[0].__file__ is not None
    extension = Path(build[0].__file__).name
    site = tmp_path / "site"
    shutil.copytree(
        PACKAGE, site / "pietto", ignore=shutil.ignore_patterns("__pycache__")
    )
    (info,) = PACKAGE.parent.glob("pietto-*.dist-info")
    shutil.copytree(info, site / info.name)
    assert _answers(site)[:2] == ["answered native", "answered False"]
    other = site / "pietto-9.9.9.dist-info"
    other.mkdir()
    (other / "METADATA").write_text(
        "Metadata-Version: 2.4\nName: pietto\nVersion: 9.9.9\n", encoding="utf-8"
    )
    (other / "RECORD").write_text(f"pietto/{extension},,\n", encoding="utf-8")
    assert _answers(site) == ["refused PIETTO_NATIVE_OWNER"] * 3


PANIC = """import threading
from pietto import _dispatch
native = _dispatch._native()[0]
def panic():
    try:
        native._panic_witness()
    except BaseException as error:
        print(type(error).__name__, error, flush=True)
panic()
thread = threading.Thread(target=panic)
thread.start()
thread.join()
"""


def test_a_panic_in_the_extension_leaves_fd_2_clean():
    if _dispatch.implementation() == "python":
        assert _dispatch._native() is None
        return
    for backtrace in ("0", "full"):
        done = subprocess.run(
            [sys.executable, "-I", "-B", "-c", PANIC],
            capture_output=True,
            env={**os.environ, "RUST_BACKTRACE": backtrace},
            check=True,
        )
        assert done.stderr == b""
        assert (
            done.stdout.decode().splitlines()
            == ["PanicException pietto-native panic witness"] * 2
        )


SOURCE = """shape Row:
    id: Int
source rows: Row = postgres.table("t")
query result:
    from rows
    select:
        id
"""
LSP = """import json, sys
sys.path.insert(0, sys.argv[1])
from pietto import _dispatch
from pietto.cli import main
_dispatch._TRACE = []
main(["lsp"])
print(json.dumps(_dispatch._TRACE), file=sys.stderr)
"""
EXIT = b'{"jsonrpc":"2.0","method":"exit"}'


def _entries(tmp_path: Path) -> dict[str, list[str]]:
    """One `pietto` command per CLI route key, each reaching its seam once."""
    one = tmp_path / "one.pietto"
    one.write_text(SOURCE, encoding="utf-8")
    columns = tmp_path / "columns"
    columns.mkdir()
    (columns / "pietto.toml").write_text(emission.CONFIG, encoding="utf-8")
    (columns / "main.pietto").write_text(SOURCE, encoding="utf-8")
    schema3 = explain_runtime._write_project(
        tmp_path, explain_runtime._schema3_extension_manifest(), targets=True
    )
    entries = {
        "file.check": ["check", str(one)],
        "file.explain": ["explain", str(one)],
        "file.fmt": ["fmt", str(one)],
        "file.migrate": ["migrate", str(one)],
        "project.check.check": ["check", "--project", str(columns)],
        "project.check.fmt": ["fmt", "--project", str(columns), "--check"],
        "project.check.relation-columns": ["explain", "--project", str(columns)],
        "project.emit.explain": ["explain", "--project", str(schema3)],
    }
    for dialect in ("mysql", "postgres", "sqlite"):
        entries["file.emit-sql." + dialect] = [
            "emit-sql",
            str(one),
            "--dialect",
            dialect,
        ]
    for dialect in ("mysql", "postgres"):
        item = emission.fixture(dialect)
        root = tmp_path / dialect
        root.mkdir()
        (root / "pietto.toml").write_text(emission.CONFIG, encoding="utf-8")
        for name, text in emission.source_files(item["source"]).items():
            (root / name).write_text(text, encoding="utf-8")
        (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    for dialect, helper in (("duckdb", duckdb_emission), ("sqlite", sqlite_emission)):
        helper.write(tmp_path / dialect, helper.PROJECTION, helper.contract())
    for dialect in ("duckdb", "mysql", "postgres", "sqlite"):
        root = tmp_path / dialect
        entries["project.emit." + dialect] = [
            *("emit-sql", "--project", str(root), "--module", "main.pietto"),
            *("--kind", "table", "--name", "result", "--dialect", dialect),
            *("--emission-contract", "contract.json"),
        ]
    return entries


def test_each_claimed_key_runs_the_installed_implementation(tmp_path, monkeypatch):
    """Each route key this tree's build claims, reached once through its public
    entry (the CLI, the compile API, `pietto lsp` reading descriptor 0 in a
    child, `pietto.execution`'s compile_query and create_workspace, an interop
    conversion's batch check), runs native on a native install and Python on a
    pure one: no claimed key falls back (the activity witness)."""
    entries = _entries(tmp_path)
    # Every CLI entry parses its argv: api.cli's witness.
    public = {
        *("api.cli", "api.compiler", "api.lsp", "api.execution", "api.interop"),
        "project.emit.bundle",
    }
    assert ROUTES <= {*entries, *public}, "a claimed key has no witness"
    trace: list[tuple[str, str]] = []
    monkeypatch.setattr(_dispatch, "_TRACE", trace)
    for arguments in entries.values():
        with contextlib.redirect_stdout(io.StringIO()):
            with contextlib.redirect_stderr(io.StringIO()):
                cli.main(arguments)
    compiler.compile_sql(
        tmp_path / "postgres",
        module="main.pietto",
        kind="table",
        name="result",
        dialect="postgres",
        emission_contract="contract.json",
    )
    duckdb_query.compiled(tmp_path / "bundle")
    # Arguments the signatures do not admit, refused at run time: no budget
    # (before any file opens, on every storage profile) and no batch.
    absent: Any = None
    with pytest.raises(execution.RequestRejected, match="PUBLIC_WORKSPACE_BUDGET"):
        execution.create_workspace(tmp_path / "workspace", budget_bytes=absent)
    with pytest.raises(TypeError, match="^to_numpy: batch must be"):
        interop.to_numpy(absent, 0)
    assert _dispatch.witness_failures() == []
    child = subprocess.run(
        [
            sys.executable,
            "-I",
            "-B",
            "-c",
            LSP,
            str(Path(pietto.__file__).resolve().parents[1]),
        ],
        input=b"Content-Length: %d\r\n\r\n" % len(EXIT) + EXIT,
        capture_output=True,
        check=False,
    )
    ran = set(trace)
    ran |= {(key, how) for key, how in json.loads(child.stderr.splitlines()[-1])}
    native = _dispatch.implementation() == "native"
    assert {key for key, how in ran if how == "native"} == (ROUTES if native else set())
    assert {key for key, _ in ran} >= ROUTES


def test_the_compile_api_runs_native_only_for_a_dialect_the_cli_runs_native(
    tmp_path, monkeypatch
):
    """`api.compiler` runs Python for a dialect whose `project.emit.<dialect>` the
    build does not claim (an unknown one), as the CLI does (L2's review, finding
    R-4)."""
    ran = []
    python = compiler.run_project_emit_sql

    def spy(arguments):
        ran.append(next(item for item in arguments if item.startswith("--dialect=")))
        return python(arguments)

    monkeypatch.setattr(compiler, "run_project_emit_sql", spy)
    dialects = ("duckdb", "mysql", "postgres", "sqlite", "unknown")
    for dialect in dialects:
        compiler.compile_sql(
            tmp_path,
            module="main.pietto",
            kind="table",
            name="result",
            dialect=dialect,
            emission_contract="contract.json",
        )
    native = _dispatch.implementation() == "native" and "api.compiler" in ROUTES
    assert ran == [
        "--dialect=" + dialect
        for dialect in dialects
        if not (native and "project.emit." + dialect in ROUTES)
    ]


def test_a_terminal_width_past_i64_prints_what_python_prints(
    tmp_path, monkeypatch, capsysbinary
):
    """COLUMNS of 2**63 or more (L2's review, finding R-5): project emit-sql's
    usage error, help and batch, and the compile API, print on either install
    what Python prints."""
    root = _entries(tmp_path)["project.emit.postgres"][2]
    monkeypatch.setenv("COLUMNS", str(10**20))
    project = ["emit-sql", "--project", root, "--dialect", "postgres"]
    runs = (
        project,
        [*project, "--help"],
        [*project, "--all", "--emission-contract", "contract.json"],
    )

    def printed():
        texts = [(cli.main(arguments), capsysbinary.readouterr()) for arguments in runs]
        return texts, compiler.compile_all_sql(
            root, dialect="postgres", emission_contract="contract.json"
        )

    current = printed()
    monkeypatch.setattr(_dispatch, "_PYTHON_ONLY", ROUTES)
    assert printed() == current
    assert [code for code, _ in current[0]] == [2, 0, 0]
    assert current[1].status == "VERIFIED"


# The Python modules the extension reads lie on the glue that survives the
# removal of the Python implementation (R-L5-2): pietto.execution, the modules
# owning its public names, and the standard-library-only extras' checks.
GLUE = frozenset(
    {"pietto", "pietto._extras", "pietto.execution", "pietto.execution._access"}
    | {
        "pietto.execution." + owner
        for owner in {
            *execution._COMPILER_OWNERS.values(),
            *execution._SAVED_RESULT_OWNERS.values(),
        }
    }
)
# The glue the extension calls into or raises from, whose imports are glue
# already; the other owners' imports serve their Python implementations,
# which the switch replaces. `_dispatch` itself retires at the switch.
PURE = (
    "pietto._extras",
    "pietto.execution._access",
    "pietto.execution._errors",
)


def _source(name: str) -> Path | None:
    path = PACKAGE.parent.joinpath(*name.split("."))
    path = path / "__init__.py" if path.is_dir() else path.with_suffix(".py")
    return path if path.is_file() else None


def _imports(name: str) -> set[str]:
    """The pietto modules `name` imports when run, lazily or not; an import
    under `if TYPE_CHECKING:` never runs."""
    path = _source(name)
    assert path is not None, name
    tree = ast.parse(path.read_bytes())
    for node in ast.walk(tree):
        if isinstance(node, ast.If) and getattr(node.test, "id", "") == "TYPE_CHECKING":
            node.body = []
    package = name if path.name == "__init__.py" else name.rpartition(".")[0]
    found = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            targets = [alias.name for alias in node.names]
        elif isinstance(node, ast.ImportFrom):
            base = package.split(".")[: len(package.split(".")) - node.level + 1]
            module = ".".join(base + [node.module or ""]).strip(".")
            module = node.module if not node.level else module
            targets = [module] + [module + "." + alias.name for alias in node.names]
        else:
            continue
        for target in targets:
            parts = (target or "").split(".")
            for i in range(1, len(parts) + 1):
                prefix = ".".join(parts[:i])
                if prefix.startswith("pietto") and _source(prefix) is not None:
                    found.add(prefix)
    return found - {name}


def test_the_shell_reads_only_glue_and_the_glue_it_calls_imports_only_glue():
    """Every Python module named in the extension's source is glue, and the
    glue it calls or raises from reaches no implementation module when run."""
    named = {
        match
        for path in (ROOT / "rust/crates/pietto-native/src").glob("*.rs")
        for match in re.findall(r'"(pietto(?:\.\w+)+)"', path.read_text("utf-8"))
    } - {"pietto._native"}
    assert named and named <= GLUE, sorted(named - GLUE)
    # The compiler's dispatch reads the extras' checks too: outside
    # pietto.execution, so that importing pietto.compiler never loads it (0.2.3).
    assert not _imports("pietto._extras")
    seen, todo = set(), ["pietto", "pietto.execution", *PURE]
    while todo:
        name = todo.pop()
        if name not in seen:
            seen.add(name)
            todo.extend(_imports(name) - {"pietto._dispatch", "pietto._native"})
    assert seen <= GLUE, sorted(seen - GLUE)


def test_a_checkout_without_the_extension_fails_closed_at_import(tmp_path) -> None:
    # R-L5-2: no Python implementation is left to fall back to.
    package = ROOT / "src" / "pietto"
    shutil.copytree(
        package,
        tmp_path / "pietto",
        ignore=shutil.ignore_patterns("_native.*", "__pycache__"),
    )
    probe = "import sys; sys.path.insert(0, sys.argv[1]); import pietto.cli"
    result = subprocess.run(
        [sys.executable, "-I", "-c", probe, str(tmp_path)],
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 1
    assert result.stdout == ""
    assert result.stderr.endswith(
        "ImportError: pietto needs its native extension pietto._native, which is"
        " missing or cannot be loaded; install a pietto wheel, or build the extension"
        " in a checkout with maturin\n"
    )
