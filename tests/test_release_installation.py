"""S18 installable route selections and the selected-dependency boundary.

Core (no Arrow, no database, no network): exact extras, lock and per-selection
closures, artifact METADATA with requirement extras, the pinned-driver decision
table (CONTROLLED: the distribution/version, module and recorded-owner lookups
are replaced per case), the runtime refusing an unavailable selected route before any admission
or worker, a direct owner refusing before it connects, and lazy imports.
"""

from __future__ import annotations

import ast
import importlib
import importlib.metadata
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib
from types import ModuleType

import pytest

import _pietto_release_consumer as consumer
from _pietto_repo_package import REPO_ROOT, metadata_bytes as _metadata_bytes, smoke
from _pietto_repo_arrow import (
    EXTRAS_DIFFER,
    REQUIREMENTS_DIFFER,
    _artifact,
    _inspect,
)
from pietto import _extras as extras

# The selections chosen by the S18 dispatch, stated independently of pyproject.
EXTRAS = {
    "arrow": ["pyarrow==27.0.0"],
    # The row routes' clients, the ADBC driver manager and the DuckDB engine are
    # compiled in (l5pgdeps, l5depsdrop): PyArrow, and the ADBC driver whose
    # library the route loads.
    "execute-postgres": ["pyarrow==27.0.0"],
    "execute-mysql": ["pyarrow==27.0.0"],
    "execute-postgres-adbc": ["pyarrow==27.0.0", "adbc-driver-postgresql==1.13.0"],
    # D79.02 and D80.05: each interop extra pins only its target library.
    "execute-duckdb": ["pyarrow==27.0.0"],
    "interop-pandas": ["pandas==3.1.2"],
    "interop-polars": ["polars==2.2.0"],
    "interop-numpy": ["numpy==2.5.5"],
    "interop-scipy": ["scipy==1.18.1"],
    "interop-matplotlib": ["matplotlib==3.11.2"],
}
INTEROP = tuple(extra for extra in EXTRAS if extra.startswith("interop-"))
EXTRAS["analytics"] = [pin for extra in ("arrow", *INTEROP) for pin in EXTRAS[extra]]
ROUTES = ("execute-postgres", "execute-mysql", "execute-postgres-adbc")
# The wheel depends on nothing; the ANTLR runtime is development-only (R-L5-5).
CORE: set[str] = set()
ARROW = CORE | {"pyarrow==27.0.0"}
POSTGRES = ARROW
MYSQL = ARROW
# The driver's own dependency keeps the manager in the locked closure.
ADBC = ARROW | {
    "adbc-driver-manager==1.13.0",
    "adbc-driver-postgresql==1.13.0",
    "typing-extensions==4.16.0",
}
CLOSURES = {
    (): CORE,
    ("arrow",): ARROW,
    ("execute-postgres",): POSTGRES,
    ("execute-mysql",): MYSQL,
    ("execute-postgres-adbc",): ADBC,
    ROUTES: POSTGRES | MYSQL | ADBC,
}
DRIVER_MODULES = (
    "psycopg",
    "psycopg_binary",
    "mysql",
    "adbc_driver_manager",
    "adbc_driver_postgresql",
    "pyarrow",
)


def test_selections_are_exactly_the_dispatch_extras_and_core_is_unchanged():
    document = tomllib.loads((REPO_ROOT / "pyproject.toml").read_text())
    project = document["project"]
    assert (project["name"], project["requires-python"]) == ("pietto", ">=3.13")
    assert project["dependencies"] == []
    assert project["optional-dependencies"] == EXTRAS
    assert project["scripts"] == {"pietto": "pietto.cli:main"}
    lock = tomllib.loads((REPO_ROOT / "uv.lock").read_text())
    packages = {p["name"]: p for p in lock["package"]}
    package = packages["pietto"]
    assert package["version"] == project["version"]
    assert "dependencies" not in package
    assert package["optional-dependencies"] == {
        extra: [{"name": name} for name in sorted(_pins(requirements))]
        for extra, requirements in EXTRAS.items()
    }
    assert package["metadata"]["provides-extras"] == list(EXTRAS)
    # The engine oracle runs in the ordinary development environment.
    assert {"name": "duckdb"} in package["dev-dependencies"]["dev"]
    # Ruff follows the development lock independently of the runtime pins.
    assert {"name": "ruff"} in package["dev-dependencies"]["dev"]
    assert packages["ruff"]["version"]
    assert {
        name: packages[name]["version"]
        for name in (
            "adbc-driver-manager",
            "adbc-driver-postgresql",
            "antlr4-python3-runtime",
            "duckdb",
            "matplotlib",
            "mysql-connector-python",
            "numpy",
            "pandas",
            "polars",
            "polars-runtime-32",
            "psycopg",
            "psycopg-binary",
            "pyarrow",
            "scipy",
            "typing-extensions",
        )
    } == {
        "adbc-driver-manager": "1.13.0",
        "adbc-driver-postgresql": "1.13.0",
        "antlr4-python3-runtime": "4.13.2",
        "duckdb": "2.0.1",
        "matplotlib": "3.11.2",
        "mysql-connector-python": "26.10.0",
        "numpy": "2.5.5",
        "pandas": "3.1.2",
        "polars": "2.2.0",
        "polars-runtime-32": "2.2.0",
        "psycopg": "3.3.11",
        "psycopg-binary": "3.3.11",
        "pyarrow": "27.0.0",
        "scipy": "1.18.1",
        "typing-extensions": "4.16.0",
    }
    edges = {
        name: [d["name"] for d in packages[name].get("dependencies", ())]
        for name in ("adbc-driver-manager", "adbc-driver-postgresql")
    }
    assert edges == {
        "adbc-driver-manager": ["typing-extensions"],
        "adbc-driver-postgresql": ["adbc-driver-manager"],
    }
    # The tested ADBC Linux wheels keep their recorded S01 URL/hash provenance.
    premise = (REPO_ROOT / "ci/phase68-executor-premise-requirements.txt").read_text()
    for name in ("adbc-driver-postgresql", "adbc-driver-manager"):
        found = re.search(
            rf"^{name} @ (\S+)#sha256=([0-9a-f]{{64}})$", premise, re.MULTILINE
        )
        assert found is not None
        (wheel,) = [w for w in packages[name]["wheels"] if w["url"] == found[1]]
        assert wheel["hash"] == "sha256:" + found[2]


def _locked_closure(extras):
    command = [
        "uv",
        "export",
        "--locked",
        "--no-dev",
        "--no-emit-project",
        "--no-header",
        "--no-hashes",
        "--format",
        "requirements-txt",
    ]
    for extra in extras:
        command += ["--extra", extra]
    result = subprocess.run(
        command,
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        env={
            **os.environ,
            "UV_PYTHON": sys.executable,
            "UV_NO_SYNC": "1",
            "UV_OFFLINE": "1",
        },
    )
    assert result.returncode == 0, result.stderr
    return {line.strip() for line in result.stdout.splitlines() if line[:1].isalpha()}


@pytest.mark.parametrize("extras", list(CLOSURES))
def test_locked_closure_of_each_selection(extras):
    assert _locked_closure(extras) == CLOSURES[extras]


def test_analytics_installs_arrow_and_each_interop_closure_without_adbc():
    combined = _locked_closure(("analytics",))
    assert combined == _locked_closure(("arrow", *INTEROP))
    assert set(EXTRAS["analytics"]) <= combined
    assert not any(pin.startswith("adbc-") for pin in combined)


def test_extra_env_cells_and_allowlists_cover_each_new_extra_pin():
    assert smoke.INTEROP_EXTRAS == INTEROP
    assert smoke.EXTRA_CELLS == {
        "arrow": ("arrow",),
        "execute-duckdb": ("arrow", "execute-duckdb"),
        **{extra: ("arrow", extra) for extra in INTEROP},
    }
    allowed = smoke._allowlist_blocks()
    for extra in ("execute-duckdb", *INTEROP, "analytics"):
        for name, version in _pins(EXTRAS[extra]).items():
            assert allowed[name][0] == version
    # polars pins its runtime exactly itself (D80.05).
    assert allowed["polars-runtime-32"][0] == "2.2.0"


def test_extra_env_values_name_one_new_path_per_cell(tmp_path: Path):
    ready, numpy = tmp_path / "arrow-ready", tmp_path / "numpy"
    assert smoke._extra_cells([str(ready), f"interop-numpy={numpy}"]) == [
        ("execute-duckdb", ready),
        ("interop-numpy", numpy),
    ]
    for values in (
        [str(ready), str(ready)],
        [str(ready), f"interop-numpy={ready}"],
        [f"interop-numpy={numpy}", f"interop-numpy={ready}"],
    ):
        with pytest.raises(smoke.SmokeFailure, match="its own path"):
            smoke._extra_cells(values)
    with pytest.raises(smoke.SmokeFailure, match="new owned path"):
        smoke._extra_cells([f"interop-numpy={tmp_path}"])
    for name in ("interop-pandsa", "execute-duckdb", "arrow"):
        with pytest.raises(smoke.SmokeFailure, match="unknown extra environment cell"):
            smoke._extra_cells([f"{name}={numpy}"])


def _cell_closure(tmp_path, monkeypatch, cell, closure):
    core = tmp_path / "core-requirements.txt"
    core.write_text("antlr4-python3-runtime==4.13.2 \\\n    --hash=sha256:" + "0" * 64)
    commands = []

    def run(stage, command, **kwargs):
        commands.append(command)
        stdout = "antlr4-python3-runtime==4.13.2\n" + closure
        return subprocess.CompletedProcess(command, 0, stdout=stdout.encode())

    monkeypatch.setattr(smoke, "_run_command", run)
    path = smoke._cell_requirements(tmp_path, cell, core)
    (command,) = commands
    assert command[:3] == ("uv", "export", "--locked")
    selected = [command[i + 1] for i, a in enumerate(command) if a == "--extra"]
    assert selected == list(smoke.EXTRA_CELLS[cell])
    return smoke._pins(path.read_text(), "cell")


@pytest.mark.parametrize(
    "cell,closure",
    (
        ("execute-duckdb", "pyarrow==27.0.0\n"),
        ("interop-numpy", "numpy==2.5.5\npyarrow==27.0.0\n"),
    ),
)
def test_each_cell_is_pre_seeded_with_only_its_locked_closure(
    tmp_path, monkeypatch, cell, closure
):
    assert _cell_closure(tmp_path, monkeypatch, cell, closure) == smoke._pins(
        closure, "closure"
    )


@pytest.mark.parametrize(
    "closure,message",
    (
        ("pyarrow==27.0.0\nsix==1.17.0\n", "lacks a hash allowlist entry: six"),
        ("pyarrow==27.0.0\ntzdata==2026.4\n", "differs from the lock: tzdata"),
        (
            "pyarrow==27.0.0\npyarrow==27.0.0 ; sys_platform == 'win32'\n",
            "duplicate requirement pyarrow",
        ),
    ),
)
def test_a_cell_closure_outside_the_allowlists_fails_closed(
    tmp_path, monkeypatch, closure, message
):
    with pytest.raises(smoke.SmokeFailure, match=message):
        _cell_closure(tmp_path, monkeypatch, "interop-pandas", closure)


def _qualified_wheel(url: str) -> bool:
    """Whether CPython 3.13-3.14 on Linux glibc x86-64 may install this wheel."""
    *_, abi, platforms = url.rsplit("/", 1)[1].removesuffix(".whl").split("-")
    return abi in {"cp313", "cp314", "abi3", "none"} and any(
        tag == "any" or re.fullmatch(r"manylinux\w*_x86_64", tag)
        for tag in platforms.split(".")
    )


@pytest.mark.parametrize("cell", list(smoke.EXTRA_CELLS))
def test_each_cell_locked_closure_agrees_with_the_allowlists(
    tmp_path, monkeypatch, cell
):
    # The real lock, not a stub: each pre-seeded pin is the locked version, and
    # every wheel of it that a qualified interpreter may install is allowlisted.
    for name, value in (
        ("UV_PYTHON", sys.executable),
        ("UV_NO_SYNC", "1"),
        ("UV_OFFLINE", "1"),
    ):
        monkeypatch.setenv(name, value)
    core = tmp_path / "core-requirements.txt"
    core.write_text("".join(f"{pin}\n" for pin in CORE))
    path = smoke._cell_requirements(tmp_path, cell, core)
    lock = tomllib.loads((REPO_ROOT / "uv.lock").read_text())
    packages = {p["name"]: p for p in lock["package"]}
    allowed = smoke._allowlist_blocks()
    for name, version in smoke._pins(path.read_text(), "cell").items():
        hashes = set(re.findall(r"sha256:([0-9a-f]{64})", allowed[name][1]))
        if name == "pillow":
            assert cell == "interop-matplotlib"
            assert packages[name]["source"] == {"url": version}
            assert {packages[name]["sdist"]["hash"]} == {f"sha256:{h}" for h in hashes}
            continue
        assert packages[name]["version"] == version
        wheels = {
            wheel["hash"].removeprefix("sha256:")
            for wheel in packages[name]["wheels"]
            if _qualified_wheel(wheel["url"])
        }
        assert wheels and wheels <= hashes, name


def test_plot_cell_requires_the_approved_archive(tmp_path, monkeypatch):
    url, block = smoke._allowlist_blocks()["pillow"]
    cell = "interop-matplotlib"
    for wrong in (url.replace("/Pillow/", "/other/"), url.replace(".tar.gz", ".zip")):
        with pytest.raises(smoke.SmokeFailure, match="unsupported requirement"):
            _cell_closure(tmp_path, monkeypatch, cell, f"pillow @ {wrong}\n")
    with pytest.raises(smoke.SmokeFailure, match="differs from the lock"):
        _cell_closure(tmp_path, monkeypatch, cell, "pillow==13.0.0\n")
    damaged = tmp_path / "allowlist"
    monkeypatch.setattr(smoke, "ALLOWLISTS", (damaged,))
    for bad in (
        re.sub(r"[0-9a-f]{40}\.tar", "0" * 40 + ".tar", block),
        re.sub(r"sha256:[0-9a-f]{64}", "sha256:" + "0" * 64, block),
        block + " \\\n    --hash=sha256:" + "0" * 64,
    ):
        damaged.write_text(bad)
        with pytest.raises(smoke.SmokeFailure, match="unapproved Pillow"):
            smoke._allowlist_blocks()


def test_plot_cell_requires_one_pillow_constraint(tmp_path, monkeypatch):
    url, block = smoke._allowlist_blocks()["pillow"]
    digest = block.split("--hash=sha256:")[1]
    pin = f"pillow @ {url}#sha256={digest}"
    allowlist = tmp_path / "allowlist"
    allowlist.write_text(block)
    monkeypatch.setattr(smoke, "REPO_ROOT", tmp_path)
    monkeypatch.setattr(smoke, "ALLOWLISTS", (allowlist,))
    manifest = tmp_path / "pyproject.toml"
    for pins in (f"['{pin}', 'Pillow==13.0.0']", f"'{pin}'", "[]"):
        manifest.write_text(f"[tool.uv]\nconstraint-dependencies = {pins}\n")
        with pytest.raises(smoke.SmokeFailure, match="unapproved Pillow"):
            smoke._allowlist_blocks()
    manifest.write_text("[project]\n")
    with pytest.raises(smoke.SmokeFailure, match="unapproved Pillow"):
        smoke._allowlist_blocks()


@pytest.mark.parametrize(
    "text",
    (
        "psycopg[binary]==3.3.9; extra == 'execute-postgres'",
        'psycopg [ binary ] == 3.3.9 ; (extra=="execute-postgres")',
        "Psycopg[Binary]==3.3.9;extra=='execute-postgres'",
    ),
)
def test_artifact_requirement_extras_are_parsed_and_kept(text):
    assert smoke._dependency(text) == (
        "psycopg",
        ("binary",),
        "==",
        "3.3.9",
        "execute-postgres",
    )


def test_dropped_or_malformed_requirement_extras_never_match():
    assert smoke._dependency("psycopg==3.3.9; extra == 'execute-postgres'")[1] == ()
    for bad in (
        "psycopg[,binary]==3.3.9",
        "psycopg[binary,]==3.3.9",
        "psycopg[bin ary]==3.3.9",
        "psycopg[binary]]==3.3.9",
        "psycopg[binary==3.3.9",
    ):
        with pytest.raises(smoke.SmokeFailure, match="unsupported artifact"):
            smoke._dependency(bad)


# Each (before, after) route damage and the package_smoke failure that must
# reject it.
ROUTE_DAMAGE = {
    # A required route dependency is removed.
    (
        b"Requires-Dist: adbc-driver-postgresql==1.13.0; extra == 'execute-postgres-adbc'\n",
        b"",
    ): REQUIREMENTS_DIFFER,
    # An optional dependency is moved into the unconditional core.
    (
        b"Requires-Dist: pyarrow==27.0.0; extra == 'execute-mysql'\n",
        b"Requires-Dist: pyarrow==27.0.0\n",
    ): REQUIREMENTS_DIFFER,
    (
        b"Requires-Dist: adbc-driver-postgresql==1.13.0;",
        b"Requires-Dist: adbc-driver-postgresql==1.12.0;",
    ): REQUIREMENTS_DIFFER,
    (
        b"adbc-driver-postgresql==1.13.0; extra == 'execute-postgres-adbc'",
        b"adbc-driver-postgresql==1.13.0; extra == 'execute-postgres'",
    ): REQUIREMENTS_DIFFER,
    (b"Provides-Extra: execute-postgres-adbc\n", b""): EXTRAS_DIFFER,
    (
        b"Requires-Dist: pyarrow==27.0.0; extra == 'analytics'\n",
        b"Requires-Dist: adbc-driver-postgresql==1.13.0; extra == 'analytics'\n",
    ): REQUIREMENTS_DIFFER,
    (
        b"Provides-Extra: execute-mysql\n",
        b"Provides-Extra: execute-mysql\nProvides-Extra: execute-all\n",
    ): EXTRAS_DIFFER,
}


@pytest.mark.parametrize("kind", ("wheel",))
@pytest.mark.parametrize("before,after", tuple(ROUTE_DAMAGE))
def test_route_extra_metadata_damage_fails_each_artifact(tmp_path, kind, before, after):
    original = _metadata_bytes()
    assert original.count(before) == 1
    with pytest.raises(smoke.SmokeFailure, match=ROUTE_DAMAGE[before, after]):
        _inspect(_artifact(tmp_path, kind, original.replace(before, after)), kind)


def _controlled(monkeypatch, versions, modules, owners=None):
    """CONTROLLED distribution/version, module and recorded-owner lookups for
    one case; by default each imported module is recorded by its own pin."""

    def version(name):
        if name not in versions:
            raise importlib.metadata.PackageNotFoundError(name)
        return versions[name]

    def load(name):
        found = modules[name]
        if isinstance(found, BaseException):
            raise found
        return found

    def recorded(distribution, module, *, records=None):
        if owners is not None and distribution in owners:
            return frozenset(owners[distribution])
        return frozenset({versions[distribution]})

    monkeypatch.setattr(importlib.metadata, "version", version)
    monkeypatch.setattr(importlib, "import_module", load)
    monkeypatch.setattr(extras, "owner_versions", recorded)


@pytest.mark.parametrize(
    "change", ["none", "record", "root", "version", "removed", "malformed"]
)
def test_arrow_rechecks_the_current_installation_at_each_import(
    tmp_path, monkeypatch, change
):
    name, version, _ = extras.PYARROW
    modules = {}
    for suffix in ("", ".lib", ".compute", "._compute"):
        module = ModuleType(name + suffix)
        file = tmp_path / f"{module.__name__},test.py"
        file.touch()
        module.__file__ = str(file)
        modules[module.__name__] = module
        monkeypatch.delitem(sys.modules, module.__name__, raising=False)
    lines = [f'"{Path(m.__file__).name}",,0\n' for m in modules.values()]
    info = tmp_path / "pyarrow.dist-info"
    info.mkdir()
    record = info / "RECORD"
    record.write_text("".join(lines), encoding="utf-8")
    metadata = info / "METADATA"
    metadata.write_text(f"Version: {version}\n", encoding="utf-8")
    current = importlib.metadata.PathDistribution(info)
    monkeypatch.setattr(importlib.metadata, "version", lambda dist: version)
    monkeypatch.setattr(importlib.metadata, "distributions", lambda **kw: [current])
    order = []

    def load(key):
        nonlocal current
        order.append(key)
        if key == "pyarrow.compute":
            if change == "record":
                record.write_text("".join(lines[:2]), encoding="utf-8")
            elif change == "root":
                other = tmp_path / "other" / info.name
                other.mkdir(parents=True)
                (other / "RECORD").write_bytes(record.read_bytes())
                (other / "METADATA").write_bytes(metadata.read_bytes())
                current = importlib.metadata.PathDistribution(other)
            elif change == "version":
                metadata.write_text("Version: 0\n", encoding="utf-8")
            elif change == "removed":
                Path(modules[key].__file__).unlink()
            elif change == "malformed":
                record.write_text("".join(lines) + "other,,bad\n", encoding="utf-8")
        monkeypatch.setitem(sys.modules, key, modules[key])
        return modules[key]

    monkeypatch.setattr(importlib, "import_module", load)
    refused = (None, ("PIE-R2002", "ARROW_DEPENDENCY_VERSION"))
    if change == "none":
        assert extras.pyarrow() == ((modules[name], modules["pyarrow.compute"]), None)
        assert order == list(modules)
        record.write_text("".join(lines[1:]), encoding="utf-8")
        assert extras.pyarrow() == refused
    else:
        assert extras.pyarrow() == refused
        assert order == list(modules)[:3]


def test_the_owner_of_a_module_is_found_by_its_own_file_alone(tmp_path, monkeypatch):
    # PyArrow records 750 files, and each attempt asks for the owners of four modules.
    info = tmp_path / "dist.dist-info"
    info.mkdir()
    (tmp_path / "a.py").touch()
    names = ["a.py", *(f"data/{number}.h" for number in range(20))]
    (info / "RECORD").write_text("".join(f"{name},,\n" for name in names))
    (info / "METADATA").write_text("Version: 1.0\n")
    current, located = importlib.metadata.PathDistribution(info), []

    def locate(self, path):
        located.append(str(path))
        return tmp_path / path

    monkeypatch.setattr(importlib.metadata.PathDistribution, "locate_file", locate)
    monkeypatch.setattr(importlib.metadata, "distributions", lambda **kw: [current])
    assert extras.owner_versions("dist", str(tmp_path / "a.py")) == {"1.0"}
    assert located == ["a.py"]


PINS = (
    ("dist-a", "1.0", "pkg_a"),
    ("dist-b", "2.0", None),
    ("dist-c", "3.0", "pkg_c.sub.mod"),
)


def test_pinned_modules_returns_exactly_the_selected_modules(monkeypatch):
    a, e = object(), object()
    _controlled(
        monkeypatch,
        {"dist-a": "1.0", "dist-b": "2.0", "dist-c": "3.0"},
        {"pkg_a": a, "pkg_c.sub.mod": e},
    )
    assert extras.pinned_modules(PINS, "VERSION_CODE") == [a, e]


@pytest.mark.parametrize(
    "versions,failure,code",
    (
        ({"dist-a": "1.0", "dist-c": "3.0"}, None, "EXECUTION_DEPENDENCY_MISSING"),
        ({"dist-a": "1.0", "dist-b": "2.1", "dist-c": "3.0"}, None, "VERSION_CODE"),
        (
            {"dist-a": "1.0", "dist-b": "2.0", "dist-c": "3.0"},
            ModuleNotFoundError("absent", name="pkg_c.sub.mod"),
            "EXECUTION_DEPENDENCY_MISSING",
        ),
        (
            {"dist-a": "1.0", "dist-b": "2.0", "dist-c": "3.0"},
            ModuleNotFoundError("absent", name="pkg_c"),
            "EXECUTION_DEPENDENCY_MISSING",
        ),
    ),
)
def test_absent_or_other_version_is_a_named_refusal(
    monkeypatch, versions, failure, code
):
    _controlled(
        monkeypatch,
        versions,
        {
            "pkg_a": object(),
            "pkg_c.sub.mod": failure if failure is not None else object(),
        },
    )
    with pytest.raises(extras.ExecutionError, match="^" + code + "$"):
        extras.pinned_modules(PINS, "VERSION_CODE")


@pytest.mark.parametrize("owners", ((), ("3.1",), ("3.0", "2.9")))
def test_a_module_not_recorded_by_exactly_its_pin_is_the_version_refusal(
    monkeypatch, owners
):
    """A shadowing copy (PYTHONPATH, working directory) whose file no installed
    pinned distribution records, or records under another or a second version,
    is refused before the route can hand it any connection value."""
    _controlled(
        monkeypatch,
        {"dist-a": "1.0", "dist-b": "2.0", "dist-c": "3.0"},
        {"pkg_a": object(), "pkg_c.sub.mod": object()},
        owners={"dist-c": owners},
    )
    with pytest.raises(extras.ExecutionError, match="^VERSION_CODE$"):
        extras.pinned_modules(PINS, "VERSION_CODE")


def test_a_module_loaded_before_an_upgrade_is_the_version_refusal(monkeypatch):
    """An upgrade in the running process replaces the installed files, which are
    then the pinned ones, and leaves the module that the process has loaded."""
    modules = {name: ModuleType(name) for name in ("pkg_a", "pkg_c.sub.mod")}
    versions = {"dist-a": "1.0", "dist-b": "2.0", "dist-c": "3.0"}
    _controlled(monkeypatch, versions, modules)
    loaded = modules["pkg_c.sub.mod"]
    monkeypatch.setattr(loaded, "__version__", "2.9", raising=False)
    with pytest.raises(extras.ExecutionError, match="^VERSION_CODE$"):
        extras.pinned_modules(PINS, "VERSION_CODE")
    monkeypatch.setattr(loaded, "__version__", "3.0")
    assert extras.pinned_modules(PINS, "VERSION_CODE") == list(modules.values())


def test_every_distribution_is_checked_before_any_import(monkeypatch):
    """psycopg without psycopg-binary under a forced binary implementation would
    otherwise fail inside the first import instead of being named missing."""
    _controlled(
        monkeypatch,
        {"dist-a": "1.0", "dist-c": "3.0"},
        {"pkg_a": ImportError("requested binary implementation unavailable")},
    )
    with pytest.raises(extras.ExecutionError, match="^EXECUTION_DEPENDENCY_MISSING$"):
        extras.pinned_modules(PINS, "VERSION_CODE")


@pytest.mark.parametrize(
    "failure",
    (
        ModuleNotFoundError("transitive", name="dns"),
        ModuleNotFoundError("inside the package", name="pkg_c.sub.mod.part"),
        ModuleNotFoundError("string prefix, not a parent", name="pkg"),
        ModuleNotFoundError("unnamed"),
        ImportError("libexample.so: cannot open shared object file"),
    ),
)
def test_broken_transitive_or_native_import_is_never_called_missing(
    monkeypatch, failure
):
    _controlled(
        monkeypatch,
        {"dist-a": "1.0", "dist-b": "2.0", "dist-c": "3.0"},
        {"pkg_a": object(), "pkg_c.sub.mod": failure},
    )
    with pytest.raises(type(failure)) as raised:
        extras.pinned_modules(PINS, "VERSION_CODE")
    assert raised.value is failure


def _pins(requirements):
    out = {}
    for text in requirements:
        found = re.fullmatch(r"([a-z0-9-]+)(?:\[binary\])?==(.+)", text)
        assert found is not None
        out[found[1]] = found[2]
    return out


def _rust_drivers(name):
    """The `DRIVERS` pins a route module of pietto-exec declares, as
    (distribution, version, module or None)."""
    path = REPO_ROOT / "rust/crates/pietto-exec/src/_project" / name
    found = re.search(
        r"pub const DRIVERS: [^=]*= &\[(.*?)\];", path.read_text("utf-8"), re.S
    )
    assert found is not None, name
    pin = r'\(\s*"([^"]+)",\s*"([^"]+)",\s*(?:Some\("([^"]+)"\)|None),?\s*\)'
    return tuple((d, v, m or None) for d, v, m in re.findall(pin, found[1]))


def test_each_route_checks_exactly_its_declared_selection():
    declared = {extra: _pins(EXTRAS[extra]) for extra in ROUTES}
    # The row routes' clients are compiled in: each checks only its Arrow owner's
    # PyArrow (pietto-exec tests/postgres_driver_selection.rs).
    assert (
        declared["execute-postgres"]
        == declared["execute-mysql"]
        == {"pyarrow": "27.0.0"}
    )
    assert extras.PYARROW == ("pyarrow", "27.0.0", "pyarrow")
    # The ADBC route checks its extra: the driver, whose library the extension
    # checks against RECORD and loads (found, never imported), and PyArrow.
    pins = _rust_drivers("project_execution_postgres_adbc_native.rs")
    assert pins == extras.ADBC_DRIVERS
    assert {d: v for d, v, _m in pins} == declared["execute-postgres-adbc"]
    assert [m for _d, _v, m in pins] == [None, "pyarrow"]
    assert extras.ADBC_ORIGINS == (
        ("adbc-driver-postgresql", "1.13.0", "adbc_driver_postgresql"),
    )


def test_shipped_modules_import_no_driver_or_arrow(tmp_path: Path):
    """Importing every module the wheel ships (the execution glue's saved,
    metadata and route modules included) loads no database driver and no
    PyArrow: a route loads them only when it runs."""
    code = """
import importlib, pkgutil, sys
import pietto
for module in pkgutil.walk_packages(pietto.__path__, "pietto."):
    importlib.import_module(module.name)
loaded = sorted(n for n in sys.modules if n.split(".")[0] in %r)
assert loaded == [], loaded
""" % (DRIVER_MODULES,)
    result = subprocess.run(
        [sys.executable, "-I", "-c", code],
        cwd=tmp_path,
        capture_output=True,
        text=True,
    )
    assert result.returncode == 0, result.stderr


def test_the_consumer_sample_reads_public_names_and_passes_on_the_checkout(
    capsys: pytest.CaptureFixture[str],
) -> None:
    """R10: the sample that scripts/package_smoke.py runs with `python -I` in
    each installed cell imports only public Pietto modules and passes here."""
    tree = ast.parse(Path(consumer.__file__).read_text(encoding="utf-8"))
    modules = {
        alias.name
        for node in ast.walk(tree)
        if isinstance(node, ast.Import)
        for alias in node.names
    } | {node.module for node in ast.walk(tree) if isinstance(node, ast.ImportFrom)}
    pietto = sorted(m for m in modules if m and m.split(".")[0] == "pietto")
    assert pietto and all(
        not part.startswith("_") for m in pietto for part in m.split(".")
    ), pietto
    assert consumer.main() == 0
    assert capsys.readouterr().out.startswith("[consumer-sample] {")
