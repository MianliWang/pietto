"""Public project SQL compile entry (frozen from 0.2.3): the bytes of
``pietto emit-sql --project ... --format json`` without a subprocess.

    emission = compile_sql(project, module="models/queries.pietto",
                           kind="query", name="orders", dialect="postgres",
                           emission_contract="contract.json")
    if emission.status == "VERIFIED":
        document = json.loads(emission.document)

compile_all_sql() is the ``--all`` batch. Each call returns the status and the
exact stdout bytes of that command with the same arguments. lineage() returns
the bytes of ``pietto explain --lineage ... --format json`` (alpha,
docs/spec/lineage-v1.md). A wrong Python
argument type raises TypeError and a document that cannot be encoded raises
UnicodeEncodeError; every other outcome is a returned document, and an
unexpected internal error propagates unchanged. A call reads
the project afresh, writes no file and opens no database; execution stays in
pietto.execution. See docs/spec/python-compile-api-v1.md.
"""

from __future__ import annotations

import os
import shutil
from collections.abc import Mapping
from dataclasses import dataclass

from pietto import _native

__all__ = ("SqlEmission", "compile_all_sql", "compile_sql", "lineage")

# The command's exit codes (docs/spec/python-compile-api-v1.md).
_STATUSES = {0: "VERIFIED", 1: "BLOCKED", 2: "INPUT_REJECTED"}


@dataclass(frozen=True, slots=True)
class SqlEmission:
    """One emission: ``VERIFIED``, ``BLOCKED`` or ``INPUT_REJECTED``, and the
    complete JSON document the command prints, final newline included."""

    status: str
    document: bytes


def compile_sql(
    project: str | os.PathLike[str],
    *,
    module: str,
    kind: str,
    name: str,
    dialect: str,
    emission_contract: str,
    literal_policy: str = "preserve",
    rewrite_rules: str = "off",
    constants: Mapping[str, str] | None = None,
) -> SqlEmission:
    """Compile one ``table`` or ``query``, as ``emit-sql --project`` does.
    ``constants`` holds the ``--set`` value of each top-level constant to
    change, as that option's text."""
    return _emit(
        project,
        *_settings(constants),
        module=module,
        kind=kind,
        name=name,
        dialect=dialect,
        emission_contract=emission_contract,
        literal_policy=literal_policy,
        rewrite_rules=rewrite_rules,
    )


def compile_all_sql(
    project: str | os.PathLike[str],
    *,
    dialect: str,
    emission_contract: str,
    module: str | None = None,
    kind: str | None = None,
    name: str | None = None,
    literal_policy: str = "preserve",
    rewrite_rules: str = "off",
    constants: Mapping[str, str] | None = None,
) -> SqlEmission:
    """Compile every module-level table and query, exported or not, that the
    given exact selectors match, as ``emit-sql --project ... --all`` does.
    ``constants`` is compile_sql()'s."""
    selectors = {"module": module, "kind": kind, "name": name}
    return _emit(
        project,
        "--all",
        *_settings(constants),
        **{key: value for key, value in selectors.items() if value is not None},
        dialect=dialect,
        emission_contract=emission_contract,
        literal_policy=literal_policy,
        rewrite_rules=rewrite_rules,
    )


def _settings(constants: Mapping[str, str] | None) -> list[str]:
    if constants is None:
        return []
    if not isinstance(constants, Mapping):
        raise TypeError("constants must map str names to str values")
    settings = []
    for name, value in constants.items():
        if not isinstance(name, str) or not isinstance(value, str):
            raise TypeError("constants must map str names to str values")
        # "=" ends the name in the option's text.
        if not name or "=" in name:
            raise ValueError(f"{name!r} is not the name of a constant")
        settings.append(f"--set={str.__str__(name)}=" + str.__str__(value))
    return settings


def _emit(project: str | os.PathLike[str], *flags: str, **options: str) -> SqlEmission:
    root = os.fspath(project)
    if not isinstance(root, str):
        raise TypeError("project must be a str or os.PathLike[str] path")
    # The --option=value form keeps a value such as "-h", "--" or "--all" a value;
    # str.__str__ passes a str subclass as its string value, not its __format__.
    arguments = ["--project=" + str.__str__(root), *flags]
    for key, value in options.items():
        if not isinstance(value, str):
            raise TypeError(f"{key} must be a str")
        arguments.append(f"--{key.replace('_', '-')}=" + str.__str__(value))
    arguments.append("--format=json")
    exit_code, stdout, _, _ = _native.run_project_emit_sql(
        arguments, shutil.get_terminal_size().columns
    )
    return SqlEmission(_STATUSES[exit_code], stdout)


def lineage(
    path: str | os.PathLike[str] | None = None,
    *,
    project: str | os.PathLike[str] | None = None,
    module: str | None = None,
    uses: str | None = None,
    emission_contract: str | None = None,
) -> bytes:
    """The ``pietto.lineage.v1`` document of one file or one project, as
    ``pietto explain --lineage ... --format json`` prints it, final newline
    included; ``uses`` (``SOURCE.FIELD``) reports that field's readers, and a
    project's ``emission_contract`` names the physical columns."""
    if (path is None) == (project is None):
        raise TypeError("lineage() takes exactly one of path and project")
    options = {"module": module, "emission_contract": emission_contract}
    for key, value in options.items():
        if value is not None and project is None:
            raise TypeError(f"{key} needs project")
    arguments = ["explain", "--lineage", "--format=json"]
    for key, value in {"project": project, **options, "uses": uses}.items():
        if value is None:
            continue
        text = os.fspath(value) if key == "project" else value
        if not isinstance(text, str):
            raise TypeError(f"{key} must be a str")
        arguments.append(f"--{key.replace('_', '-')}=" + str.__str__(text))
    if path is not None:
        text = os.fspath(path)
        if not isinstance(text, str):
            raise TypeError("path must be a str or os.PathLike[str] path")
        arguments += ["--", str.__str__(text)]
    _, chunks = _native.cli_main(arguments, shutil.get_terminal_size().columns, None)
    return b"".join(data for kind, data, _ in chunks if kind != 2)
