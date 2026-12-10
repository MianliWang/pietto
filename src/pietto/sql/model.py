"""Immutable models for generated SQL artifacts: the three types are public
through ``pietto.sql``, and this module path is internal."""

from __future__ import annotations

from dataclasses import dataclass
from enum import StrEnum
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    # pietto.errors.Diagnostic retired with the Python compiler (PL.109 (7)); the annotation
    # text stays 0.2.3's.
    Diagnostic = object


class SqlArtifactKind(StrEnum):
    """Kinds of SQL artifacts produced by backend emitters."""

    RELATION = "relation"


@dataclass(frozen=True, slots=True)
class SqlArtifact:
    """One named SQL artifact emitted for a compiler definition."""

    name: str
    kind: SqlArtifactKind
    sql: str


@dataclass(frozen=True, slots=True)
class SqlResult:
    """Generated SQL artifacts and ordered backend diagnostics."""

    artifacts: tuple[SqlArtifact, ...]
    diagnostics: tuple[Diagnostic, ...]
