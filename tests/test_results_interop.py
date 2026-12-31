"""pietto.interop without its target libraries: lazy import, signatures, the
first TypeError, NumPy installed after PyArrow was imported and the installed
consumer's report checker."""

from __future__ import annotations

import ast
import inspect
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tomllib
from types import ModuleType
from typing import Any

import pytest

from _pietto_ci_workflow import job
import pietto.interop as interop

adapters: Any = interop

ROOT = Path(__file__).resolve().parents[1]
HEAVY = ("pyarrow", "pandas", "polars", "numpy", "scipy", "matplotlib")
SIGNATURES = {
    "plot_line": "(batch: 'ResultBatch', x: 'int', y: 'int', *,"
    " ax: 'matplotlib.axes.Axes') -> 'matplotlib.lines.Line2D'",
    "plot_scatter": "(batch: 'ResultBatch', x: 'int', y: 'int', *,"
    " ax: 'matplotlib.axes.Axes') -> 'matplotlib.collections.PathCollection'",
    "to_numpy": "(batch: 'ResultBatch', column: 'int') -> 'numpy.ndarray'",
    "to_pandas": "(batch: 'ResultBatch') -> 'pandas.DataFrame'",
    "to_polars": "(batch: 'ResultBatch') -> 'polars.DataFrame'",
    "to_scipy_coo": "(batch: 'ResultBatch', row: 'int', column: 'int',"
    " value: 'int', shape: 'tuple[int, int]') -> 'scipy.sparse.coo_array'",
    "to_scipy_csr": "(batch: 'ResultBatch', row: 'int', column: 'int',"
    " value: 'int', shape: 'tuple[int, int]') -> 'scipy.sparse.csr_array'",
}


def test_interop_imports_only_the_public_batch_and_nothing_upstream_imports_it() -> (
    None
):
    def imported(path: Path) -> set[str]:
        names: set[str] = set()
        for node in ast.walk(ast.parse(path.read_text(encoding="utf-8"))):
            if isinstance(node, ast.Import):
                names |= {alias.name for alias in node.names}
            elif isinstance(node, ast.ImportFrom) and node.module is not None:
                names.add(node.module)
        return names

    package = ROOT / "src/pietto/interop"
    inside = set().union(*(imported(path) for path in package.glob("*.py")))
    # pietto: the entry to the extension; pietto.interop: a shared adapter
    # module, where the package has one.
    assert {n for n in inside if n.startswith("pietto")} - {"pietto.interop"} == {
        "pietto",
        "pietto.execution",
    }
    outside = [
        path.relative_to(ROOT)
        for path in (ROOT / "src/pietto").rglob("*.py")
        if package not in path.parents
        and any(n.startswith("pietto.interop") for n in imported(path))
    ]
    assert outside == []


def test_a_fresh_import_loads_no_arrow_target_or_execution_owner() -> None:
    probe = "import json, sys\nimport pietto.interop\nprint(json.dumps(sorted(sys.modules)))\n"
    loaded = json.loads(
        subprocess.run(
            [sys.executable, "-I", "-B", "-c", probe],
            check=True,
            capture_output=True,
            text=True,
            # Python's subprocess documentation asks for SYSTEMROOT on Windows.
            env={k: os.environ[k] for k in ("PATH", "SYSTEMROOT") if k in os.environ},
        ).stdout
    )
    assert [m for m in loaded if m.partition(".")[0] in HEAVY] == []
    assert [m for m in loaded if m.startswith("pietto.execution")] == []


def test_the_seven_functions_keep_their_names_and_signatures() -> None:
    assert interop.__all__ == sorted(SIGNATURES)
    assert {
        name: str(inspect.signature(getattr(interop, name))) for name in SIGNATURES
    } == SIGNATURES


@pytest.mark.parametrize(
    ("call", "message"),
    (
        (lambda: adapters.to_pandas(None), "to_pandas: batch must be a"),
        (lambda: adapters.to_polars(object()), "to_polars: batch must be a"),
        (lambda: adapters.to_numpy({}, True), "to_numpy: batch must be a"),
        (
            lambda: adapters.to_scipy_csr(1, 0.0, 1, 2, None),
            "to_scipy_csr: batch must be",
        ),
        (
            lambda: adapters.to_scipy_coo(1, 0.0, 1, 2, None),
            "to_scipy_coo: batch must be",
        ),
        (lambda: adapters.plot_line([], "0", 1, ax=None), "plot_line: batch must be a"),
        (lambda: adapters.plot_scatter("", 0, 1, ax=None), "plot_scatter: batch must"),
    ),
)
def test_a_non_batch_is_the_first_type_error_and_imports_nothing(call, message) -> None:
    before = {m for m in sys.modules if m.partition(".")[0] in HEAVY}
    with pytest.raises(TypeError, match="^" + message) as raised:
        call()
    assert raised.value.__context__ is None
    assert {m for m in sys.modules if m.partition(".")[0] in HEAVY} == before


def test_numpy_installed_after_pyarrow_was_imported_asks_for_a_restart(
    monkeypatch,
) -> None:
    """As in a notebook that installs the extra which the first call asks for:
    PyArrow looks for NumPy only as it is imported, and its `to_pandas` then ends
    the process. Polars reads the batch without NumPy."""
    pa = pytest.importorskip("pyarrow", reason="a batch holds PyArrow's data")
    from pietto import _native

    fields = [pa.field(name, pa.int64(), nullable=False) for name in "abc"]
    rows = pa.record_batch([pa.array([0, 1])] * 3, schema=pa.schema(fields))
    batch = _native._result_batch(rows, False)

    class Axes:
        pass

    class Reached(Exception):
        pass

    def reached(*_arguments):
        raise Reached

    calls = {
        "to_pandas": lambda: adapters.to_pandas(batch),
        "to_numpy": lambda: adapters.to_numpy(batch, 0),
        "to_scipy_csr": lambda: adapters.to_scipy_csr(batch, 0, 1, 2, (2, 2)),
        "to_scipy_coo": lambda: adapters.to_scipy_coo(batch, 0, 1, 2, (2, 2)),
        "plot_line": lambda: adapters.plot_line(batch, 0, 1, ax=Axes()),
        "plot_scatter": lambda: adapters.plot_scatter(batch, 0, 1, ax=Axes()),
    }
    monkeypatch.setattr(pa.lib, "np", None)
    targets = ("pandas", "polars", "numpy", "scipy", "matplotlib")
    for name in (*targets, "scipy.sparse", "matplotlib.axes"):
        module: Any = ModuleType(name)
        module.Axes, module.from_arrow = Axes, reached
        monkeypatch.setitem(sys.modules, name, module)
    for name, call in calls.items():
        with pytest.raises(ImportError) as refused:
            call()
        assert (type(refused.value), str(refused.value)) == (
            ImportError,
            f"{name}: this process imported PyArrow before NumPy was installed;"
            " restart it",
        )
    with pytest.raises(Reached):
        adapters.to_polars(batch)
    assert not batch.closed
    # A library that is not there is still named first.
    monkeypatch.setitem(sys.modules, "pandas", None)
    with pytest.raises(ModuleNotFoundError, match="^to_pandas needs pandas: install"):
        calls["to_pandas"]()


@pytest.mark.skipif(
    (platform.system(), platform.machine()) != ("Linux", "x86_64"),
    reason="the installed consumer runs only on Linux x86-64",
)
def test_a_consumer_without_its_target_fails_and_writes_no_report(tmp_path) -> None:
    import _pietto_results_interop as consumer

    report = tmp_path / "pandas.json"
    with pytest.raises(SystemExit, match="cell pandas holds targets"):
        consumer.main(["--cell", "pandas", "--report", str(report)])
    assert not report.exists()


def test_each_python_job_runs_every_interop_cell_at_its_extra_pin() -> None:
    import _pietto_results_interop as consumer

    extras = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))
    extras = extras["project"]["optional-dependencies"]
    targets = [cell for cell in consumer.CELLS if cell != "arrow"]
    for target in targets:
        assert extras[consumer.EXTRA[target]] == [f"{target}=={consumer.PINS[target]}"]
    workflow = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
    run = '/bin/python" -I tests/_pietto_results_interop.py --cell '
    for python, word in (
        ("3.13", "thirteen"),
        ("3.14", "fourteen"),
    ):
        package = job(workflow, "package_" + word)
        for target in targets:
            extra = consumer.EXTRA[target]
            assert f'--extra-env "{extra}=$RUNNER_TEMP/{extra}"' in package
        step = package.split("- name: Run real isolated interop consumers\n")[1]
        step = step.split("\n      - name: ")[0]
        assert f'"$RUNNER_TEMP/arrow-ready{run}arrow ' in step
        assert f"for cell in {' '.join(targets)}; do" in step
        assert f'"$RUNNER_TEMP/interop-$cell{run}"$cell" ' in step
        assert step.count(f"-{python}.json") == 2
