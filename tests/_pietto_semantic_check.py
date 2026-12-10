"""One source file's public `pietto check` and `pietto explain` JSON, read by attribute.

Semantic tests that called `analyze(parse_source(...))` read the same
diagnostics here: `check` prints the parser's and the analyzer's diagnostics in
that order, so `item.code`, `item.severity` ("error" or "warning"),
`item.message` and `item.location.line` keep their meaning. The types the
analyzer gave a relation's select items are `explain`'s projections
(Semantic Metadata Artifact v1), which it prints for a file without errors.
"""

from __future__ import annotations

import json
from pathlib import Path
import tempfile
from types import SimpleNamespace

from _pietto_cli_public import run, source


def _document(command: str, text: str, path: str, *options: str) -> SimpleNamespace:
    with tempfile.TemporaryDirectory() as directory:
        name = source(Path(directory), text, path).name
        result = run(command, name, "--format", "json", *options, cwd=directory)
    document = json.loads(result.out, object_hook=lambda item: SimpleNamespace(**item))
    assert result.err == b"", result
    errors = any(item.severity == "error" for item in document.diagnostics)
    assert result.code == int(errors and command == "check"), result
    document.diagnostics = tuple(document.diagnostics)
    return document


def check(text: str, path: str = "main.pietto", *options: str) -> SimpleNamespace:
    """`pietto check PATH --format json OPTIONS` on `text`; `.diagnostics` is a tuple."""
    document = _document("check", text, path, *options)
    assert document.cli_errors == [], document
    return document


def diagnostics(text: str, path: str = "main.pietto") -> tuple[SimpleNamespace, ...]:
    """The diagnostics of `check` on `text`."""
    return check(text, path).diagnostics


def projections(
    text: str, path: str = "main.pietto"
) -> dict[str, dict[str, SimpleNamespace]]:
    """Each relation's select items by name, from `explain` on a file without
    errors: `.type.name`, `.type.nullability`, `.type.status`, `.expression_kind`."""
    document = _document("explain", text, path)
    assert document.ok, document
    return {
        relation.name: {item.name: item for item in relation.projections}
        for relation in document.metadata.relations
    }


def types(text: str, path: str = "main.pietto") -> dict[str, dict[str, str]]:
    """Each relation's select item types by name, as `Name` or `Name | None`."""
    return {
        relation: {
            name: item.type.name
            + (" | None" if item.type.nullability == "nullable" else "")
            for name, item in items.items()
        }
        for relation, items in projections(text, path).items()
    }
