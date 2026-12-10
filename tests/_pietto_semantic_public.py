"""The semantic area's reads of one single-file ``pietto`` command's JSON document.

The source is written as ``name`` in a fresh directory that the command runs
from (``_pietto_cli_public.run``), so every ``path`` in the document is
``name`` itself.
"""

from __future__ import annotations

from pathlib import Path
import tempfile
from typing import NamedTuple

import _pietto_cli_public as cli_public


class Location(NamedTuple):
    path: str
    line: int
    column: int
    end_line: int | None
    end_column: int | None


class Diagnostic(NamedTuple):
    """One diagnostic of the CLI JSON document; ``severity`` is its text."""

    code: str
    severity: str
    message: str
    location: Location | None
    suggestion: str | None

    @property
    def located(self) -> Location:
        """The location, for a test whose diagnostics all have one."""

        assert self.location is not None, self
        return self.location


def run(
    command: str, source: str, *flags: str, name: str = "main.pietto"
) -> tuple[int, dict]:
    """Exit code and JSON document of ``pietto COMMAND --format json [FLAGS] NAME``."""

    with tempfile.TemporaryDirectory() as root:
        (Path(root) / name).write_text(source, encoding="utf-8")
        result = cli_public.run(command, "--format", "json", *flags, name, cwd=root)
    return result.code, result.json


def diagnostics_of(document: dict) -> tuple[Diagnostic, ...]:
    return tuple(
        Diagnostic(
            item["code"],
            item["severity"],
            item["message"],
            None if item["location"] is None else Location(**item["location"]),
            item["suggestion"],
        )
        for item in document["diagnostics"]
    )


def check(
    source: str, *flags: str, name: str = "main.pietto"
) -> tuple[Diagnostic, ...]:
    """The diagnostics ``check`` reports, parser ones included, in its order."""

    return diagnostics_of(run("check", source, *flags, name=name)[1])


class Checked(NamedTuple):
    """A source and the diagnostics ``check`` reports for it."""

    source: str
    diagnostics: tuple[Diagnostic, ...]


def checked(source: str, *flags: str) -> Checked:
    return Checked(source, check(source, *flags))


def codes(source: str, severity: str | None = "error") -> list[str]:
    """The codes of ``check``'s diagnostics of one severity (``None``: all)."""

    return [item.code for item in check(source) if severity in (None, item.severity)]


def emission(source: str, dialect: str = "postgres") -> tuple[Diagnostic, ...]:
    """The diagnostics ``emit-sql`` reports after ``check``'s own: the emitter's."""

    found = diagnostics_of(run("emit-sql", source, "--dialect", dialect)[1])
    checked = check(source)
    assert found[: len(checked)] == checked
    return found[len(checked) :]


def relation(source: str, name: str | None = None) -> dict:
    """One relation of ``explain``'s semantic metadata (``None``: the last); the file must check."""

    code, document = run("explain", source)
    assert code == 0, document["diagnostics"]
    relations = document["metadata"]["relations"]
    if name is None:
        return relations[-1]
    (found,) = (item for item in relations if item["name"] == name)
    return found


def output_types(
    source: str, name: str | None = None
) -> dict[str, tuple[str | None, str]]:
    """Each output field's canonical type name and nullability in ``explain``."""

    return {
        field["name"]: (field["type"].get("canonical_name"), field["nullability"])
        for field in relation(source, name)["output_schema"]["fields"]
    }


def sql(source: str, dialect: str = "postgres", *flags: str) -> dict[str, str]:
    """The SQL of each artifact ``emit-sql`` writes, by name; the file must emit."""

    code, document = run("emit-sql", source, "--dialect", dialect, *flags)
    assert code == 0, (document["diagnostics"], document["cli_errors"])
    return {artifact["name"]: artifact["sql"] for artifact in document["artifacts"]}
