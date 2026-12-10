"""Single-file JOIN facts for semantic tests of the fan-out rule.

They are read from the public `pietto check` of one file: a relation's
fan-out diagnostics are those of the rule's codes inside its definition.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any

from _pietto_semantic_check import check

FANOUT_CODES = frozenset({"PIE-S2318", "PIE-S2320", "PIE-S2381"})


@dataclass(frozen=True, slots=True)
class JoinScript:
    """One checked single file."""

    source: str
    diagnostics: tuple[Any, ...]

    def fanout(self, query: str) -> tuple[Any, ...]:
        """The fan-out diagnostics of the table or query `query`."""

        lines = self.source.split("\n")
        start = next(
            number
            for number, line in enumerate(lines, 1)
            if line.split(":")[0] in (f"query {query}", f"table {query}")
        )
        end = next(
            (
                number
                for number, line in enumerate(lines[start:], start + 1)
                if line and not line[0].isspace()
            ),
            len(lines) + 1,
        )
        return tuple(
            item
            for item in self.diagnostics
            if item.code in FANOUT_CODES and start <= item.location.line < end
        )


def join_script(source: str, *, path: str = "joins.pietto") -> JoinScript:
    """Check `source`."""

    return JoinScript(source=source, diagnostics=check(source, path).diagnostics)


def located(diagnostics: tuple[Any, ...]) -> list[tuple[str, str, int, int]]:
    return [
        (item.code, item.message, item.location.line, item.location.column)
        for item in diagnostics
    ]
