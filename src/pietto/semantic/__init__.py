"""Internal semantic analysis; its names may change in any release.

Within ``0.2.x``, ``analyze(script)`` and the ``script``, ``model`` and
``diagnostics`` of its result are frozen as part of the path to
``pietto.sql.emit_postgres_sql``, but not ``mode_override``, whose
``CheckMode`` is internal; the analyzed script, with every ``def`` call
inlined, and the model are values the caller passes on, as
``pietto.ir.build_ir(result.script, result.model)``.
"""

from pietto.semantic.analyzer import analyze
from pietto.semantic.model import (
    CheckMode,
    EffectiveNullability,
    ResolvedType,
    RowField,
    RowSchema,
    SemanticModel,
    SemanticResult,
    TypeKind,
    ValueType,
    ValueTypeKind,
)

__all__ = [
    "CheckMode",
    "EffectiveNullability",
    "ResolvedType",
    "RowField",
    "RowSchema",
    "SemanticModel",
    "SemanticResult",
    "TypeKind",
    "ValueType",
    "ValueTypeKind",
    "analyze",
]
