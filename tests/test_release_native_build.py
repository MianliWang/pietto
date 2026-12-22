"""The installed native extension (r19 2.2, PL.109 (3); R-L5-2).

The extension is the file its RECORD lists and keeps fd 2 clean after a panic;
the shell reads only glue; a checkout without it, or a process with AWS-LC's
CPU capability override set, fails closed at import.
"""

from __future__ import annotations

import ast
import csv
from importlib.metadata import distribution
import inspect
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

import _pietto_sql_emission as emission
import pietto
from pietto import _native, cli, compiler, execution

PACKAGE = Path(pietto.__file__).resolve().parent
ROOT = Path(__file__).resolve().parents[1]


def test_the_installed_artifact_names_its_extension():
    record = distribution("pietto").read_text("RECORD") or ""
    native = sorted(
        row[0]
        for row in csv.reader(record.splitlines())
        if row and row[0].startswith("pietto/_native.")
    )
    file = _native.__file__
    assert file is not None
    # The loaded extension, its stub and the implementation marker are the
    # RECORD's files.
    assert Path(file).resolve().parent == PACKAGE
    assert native == sorted(
        ("pietto/_native.marker", "pietto/_native.pyi", "pietto/" + Path(file).name)
    )


def test_native_stub_matches_extension_exports_and_call_signatures():
    from pietto import interop

    declarations = ast.parse((PACKAGE / "_native.pyi").read_bytes()).body
    # The extension builds its job store and saved-result readers only on Unix.
    for node in tuple(declarations):
        if isinstance(node, ast.If) and sys.platform != "win32":
            declarations.extend(node.body)
    functions = {n.name: n.args for n in declarations if isinstance(n, ast.FunctionDef)}
    classes = {n.name for n in declarations if isinstance(n, ast.ClassDef)}
    reused = {
        a.name
        for n in declarations
        if isinstance(n, ast.ImportFrom)
        for a in n.names
        if a.name == a.asname
    }
    assert set(vars(_native)["__all__"]) == functions.keys() | classes | reused
    for name, function in inspect.getmembers(_native, inspect.isbuiltin):
        actual = tuple(inspect.signature(function).parameters.values())
        if name in reused:
            params = inspect.signature(getattr(interop, name)).parameters
            expected = tuple((p.name, p.kind, p.default) for p in params.values())
        else:
            args = functions[name]
            assert not (
                args.posonlyargs or args.kwonlyargs or args.vararg or args.kwarg
            )
            defaults = [inspect.Parameter.empty] * (len(args.args) - len(args.defaults))
            defaults.extend(ast.literal_eval(value) for value in args.defaults)
            expected = tuple(
                (arg.arg, inspect.Parameter.POSITIONAL_OR_KEYWORD, default)
                for arg, default in zip(args.args, defaults, strict=True)
            )
        assert tuple((p.name, p.kind, p.default) for p in actual) == expected, name


PANIC = """import threading
from pietto import _native as native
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


def test_a_terminal_width_past_i64_prints_what_python_prints(
    tmp_path, monkeypatch, capsysbinary
):
    """COLUMNS of 2**63 or more (L2's review, finding R-5): project emit-sql's
    usage error, help and batch, and the compile API, print what Python
    prints there, which is what any terminal wider than their lines prints."""
    root = tmp_path / "postgres"
    root.mkdir()
    item = emission.fixture("postgres")
    (root / "pietto.toml").write_text(emission.CONFIG, encoding="utf-8")
    for name, text in emission.source_files(item["source"]).items():
        (root / name).write_text(text, encoding="utf-8")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    project = ["emit-sql", "--project", str(root), "--dialect", "postgres"]
    runs = (
        project,
        [*project, "--help"],
        [*project, "--all", "--emission-contract", "contract.json"],
    )

    def printed(columns):
        monkeypatch.setenv("COLUMNS", columns)
        texts = [(cli.main(arguments), capsysbinary.readouterr()) for arguments in runs]
        return texts, compiler.compile_all_sql(
            root, dialect="postgres", emission_contract="contract.json"
        )

    current = printed(str(10**20))
    assert printed("10000") == current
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
            module = (node.module or "") if not node.level else module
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


def test_a_cpu_capability_override_fails_closed_before_the_extension_loads(
    tmp_path,
) -> None:
    # AWS-LC reads OPENSSL_ia32cap on x86-64 and OPENSSL_armcap on ARM64 as the
    # extension loads, and aborts when the value asks for a capability the CPU
    # lacks, as all bits do, or is empty (it then reads stack garbage); the glue
    # refuses both on every platform.
    def run(env: dict[str, str]) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, "-I", "-c", "import pietto.cli"],
            capture_output=True,
            text=True,
            check=False,
            cwd=tmp_path,
            env=env,
        )

    for name in ("OPENSSL_ia32cap", "OPENSSL_armcap"):
        for value in ("0xffffffffffffffff", ""):
            result = run({**os.environ, name: value})
            assert result.returncode == 1, (name, value, result.stderr)
            assert result.stdout == ""
            assert result.stderr.endswith(
                "ImportError: pietto does not load its native extension"
                f" pietto._native while {name} is set: AWS-LC, the extension's TLS"
                " library, reads OPENSSL_ia32cap on x86-64 and OPENSSL_armcap on"
                " ARM64 as a CPU capability override, which can abort the process,"
                f" and pietto refuses both on every platform; unset {name}\n"
            )
    # Unset, as in this process, the import stays silent.
    control = run(dict(os.environ))
    assert (control.returncode, control.stdout, control.stderr) == (0, "", "")
