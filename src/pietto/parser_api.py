"""Parsing: ``parse_source(source)`` and the ``.diagnostics`` of its result
(R-L5-2).

The parse is the native extension's. This module holds the records of
0.2.3's ``pietto.errors`` that a result's diagnostics are, with the same
fields, ``repr``, equality and hash.
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import StrEnum
from pathlib import Path

from pietto import _native


class Severity(StrEnum):
    """Severity levels exposed by parser diagnostics."""

    ERROR = "error"
    WARNING = "warning"


@dataclass(frozen=True, slots=True)
class SourceLocation:
    """A one-based source location with optional half-open end coordinates."""

    path: str | None
    line: int
    column: int
    end_line: int | None = None
    end_column: int | None = None


@dataclass(frozen=True, slots=True)
class Diagnostic:
    """A structured, user-facing parser diagnostic."""

    code: str
    severity: Severity
    message: str
    location: SourceLocation
    suggestion: str | None = None


@dataclass(frozen=True, slots=True)
class ParseResult:
    """The structured diagnostics of a parse attempt."""

    diagnostics: tuple[Diagnostic, ...]


def parse_source(source: str, *, path: str | Path | None = None) -> ParseResult:
    """Parse modern source; diagnostics come by line, column and code."""

    return ParseResult(
        tuple(
            Diagnostic(
                code,
                Severity(severity),
                message,
                SourceLocation(filename, line, column, end_line, end_column),
                suggestion,
            )
            for (
                code,
                severity,
                message,
                filename,
                line,
                column,
                end_line,
                end_column,
                suggestion,
            ) in _native.parse_source(source, None if path is None else str(path))
        )
    )
