"""The extras' checks of the execution routes: which installed distribution
owns imported code, a route's pinned driver modules, the PyArrow of the
``duckdb_arrow`` route and the driver library of ``postgres_adbc``.

Standard library only: the native extension runs these in this interpreter,
as the Python routes do, so their refusals are the same. Outside
``pietto.execution``: the compiler's dispatch reads ``owner_versions``, and
importing ``pietto.compiler`` loads no ``pietto.execution``.
"""

from __future__ import annotations

from functools import lru_cache
import importlib
import importlib.metadata
import importlib.util
import os
from pathlib import Path
import sys

__all__: tuple[str, ...] = ()


class ExecutionError(ValueError):
    pass


def _record_paths(record):
    """Parse a wheel RECORD as importlib.metadata does, including field validation.
    Paths have no associated distribution, location or existence result.
    """
    import csv
    from importlib.metadata import FileHash, PackagePath

    def entry(name, digest=None, size=None):
        path = PackagePath(name)
        if digest:
            FileHash(digest)
        if size:
            int(size)
        return path

    return tuple(entry(*row) for row in csv.reader(record.splitlines()))


def _files(candidate, name, records):
    if type(candidate) is importlib.metadata.PathDistribution:
        record = candidate.read_text("RECORD")
        if record:
            # Distribution.files looks whether each of its files exists: the caller asks that of
            # the few of this name, and PyArrow has 750 files.
            return [path for path in records(record) if path.name == name]
    return candidate.files or ()


def owner_versions(distribution, module, *, records=_record_paths) -> frozenset:
    """Versions of the installed distributions named `distribution` whose
    recorded files include the file `module` was imported from.

    Metadata lookup and import each search sys.path on their own, so a
    shadowing entry (PYTHONPATH, or the working directory under `python -c`)
    could pair one distribution's version with another's code. Exactly one
    version means one owner; none or several leave the code's origin open.
    """
    from importlib.metadata import distributions

    target = module if type(module) is str else getattr(module, "__file__", None)
    if type(target) is not str or not os.path.isfile(target):
        return frozenset()
    name = os.path.basename(target)
    owners = set()
    for candidate in distributions(name=distribution):
        for recorded in _files(candidate, name, records):
            if recorded.name != name:
                continue
            path = str(candidate.locate_file(recorded))
            if os.path.isfile(path) and os.path.samefile(path, target):
                owners.add(candidate.version)
    return frozenset(owners)


def pinned_modules(pins, version_error, *, required_origins=(), records=_record_paths):
    """Import one selected route's own pinned (distribution, version, module or
    None) drivers, without I/O and never another route's. Every distribution is
    checked before any import: an absent one, or an absent module, is
    EXECUTION_DEPENDENCY_MISSING and another installed version is the route's own
    version refusal; any other import failure (a broken transitive dependency or
    native library) propagates unchanged. An imported module whose file is not
    recorded by exactly the pinned distribution and version (a shadowing copy
    on PYTHONPATH or in the working directory) is the version refusal too, so
    no access value ever reaches it, and so is a module that the process loaded
    before an upgrade replaced its files. `required_origins` performs the same check
    before any import for a module that must be loaded by another pinned module."""
    for distribution, version, _module in pins:
        try:
            installed = importlib.metadata.version(distribution)
        except importlib.metadata.PackageNotFoundError:
            raise ExecutionError("EXECUTION_DEPENDENCY_MISSING") from None
        if installed != version:
            raise ExecutionError(version_error)
    for distribution, version, module in required_origins:
        found = importlib.util.find_spec(module)
        if found is None or type(found.origin) is not str:
            raise ExecutionError("EXECUTION_DEPENDENCY_MISSING")
        if owner_versions(distribution, found.origin) != {version}:
            raise ExecutionError(version_error)
    modules = []
    for distribution, version, module in pins:
        if module is None:
            continue
        try:
            imported = importlib.import_module(module)
        except ModuleNotFoundError as error:
            if error.name is None or not (module + ".").startswith(error.name + "."):
                raise
            raise ExecutionError("EXECUTION_DEPENDENCY_MISSING") from error
        loaded = getattr(imported, "__version__", version)
        owners = owner_versions(distribution, imported, records=records)
        if loaded != version or owners != {version}:
            raise ExecutionError(version_error)
        modules.append(imported)
    return modules


PYARROW = ("pyarrow", "27.0.0", "pyarrow")
# Check 12 (the owner's choice of 2026-11-11): the codes of the other Arrow
# routes, with this route's own details, raised from execute() as
# RequestRejected. A PyArrow whose distribution is not installed is
# PIE-R2001; one of another version, not that distribution's own files or
# that cannot be loaded is PIE-R2002.
PYARROW_REFUSALS = {
    "EXECUTION_DEPENDENCY_MISSING": ("PIE-R2001", "ARROW_DEPENDENCY_MISSING"),
    "ARROW_DEPENDENCY_VERSION": ("PIE-R2002", "ARROW_DEPENDENCY_VERSION"),
}


def _owned(name, records):
    """A loaded module of the pinned PyArrow distribution, or the version
    refusal; ``name`` is imported only when it is not loaded yet."""
    module = sys.modules.get(name)
    if module is None:
        module = importlib.import_module(name)
    if owner_versions(PYARROW[0], module, records=records) != {PYARROW[1]}:
        raise ExecutionError("ARROW_DEPENDENCY_VERSION")
    return module


def pyarrow():
    """Check 12: the (pyarrow, pyarrow.compute) modules of the pinned
    distribution, or the (code, detail) of its refusal."""
    try:
        # Only identical RECORD text can reuse parsing, only in this call.
        records = lru_cache(maxsize=1)(_record_paths)
        (pa,) = pinned_modules((PYARROW,), "ARROW_DEPENDENCY_VERSION", records=records)
        for name in ("pyarrow.lib", "pyarrow.compute", "pyarrow._compute"):
            _owned(name, records)
        return (pa, sys.modules["pyarrow.compute"]), None
    except ExecutionError as error:
        word = error.args[0] if error.args else ""
    except Exception:
        # A PyArrow that cannot be loaded is not the pinned one either.
        word = ""
    return None, PYARROW_REFUSALS.get(
        word, PYARROW_REFUSALS["ARROW_DEPENDENCY_VERSION"]
    )


# The pins the ADBC route checks: the driver distribution, whose library the
# extension loads (its package is found and never imported: it would import
# adbc-driver-manager, whose part pietto-adbc plays), and PyArrow.
ADBC_DRIVERS = (
    ("adbc-driver-postgresql", "1.13.0", None),
    PYARROW,
)
ADBC_ORIGINS = (("adbc-driver-postgresql", "1.13.0", "adbc_driver_postgresql"),)


def _replaced(name):
    """Whether the process has loaded a library of this file name whose file is gone, as
    an upgrade or a new installation in the running process leaves it. The loader gives
    that library again for its old path, whatever file is there now. Only the name is
    compared: pip moves a package aside before it removes it."""
    # shortcut: no answer without /proc, or where a network file system keeps the removed
    # file under another name; upgrade once a loaded library can be compared with RECORD.
    try:
        with open("/proc/self/maps", encoding="utf-8", errors="replace") as mapped:
            return any(line.endswith(f"/{name} (deleted)\n") for line in mapped)
    except OSError:
        return False


def adbc_drivers():
    """The pinned Arrow module and the driver's own library."""
    (pa,) = pinned_modules(
        ADBC_DRIVERS, "POSTGRES_ADBC_DRIVER_PROFILE", required_origins=ADBC_ORIGINS
    )
    # pinned_modules found this origin; a later lookup that does not is the same refusal.
    found = importlib.util.find_spec(ADBC_ORIGINS[0][2])
    if found is None or type(found.origin) is not str:
        raise ExecutionError("EXECUTION_DEPENDENCY_MISSING")
    library = Path(found.origin).resolve().parent / "libadbc_driver_postgresql.so"
    if not library.is_file() or library.resolve().parent != library.parent:
        raise ExecutionError("POSTGRES_ADBC_DRIVER_LIBRARY")
    if _replaced(library.name):
        raise ExecutionError("POSTGRES_ADBC_DRIVER_PROFILE")
    return pa, library
