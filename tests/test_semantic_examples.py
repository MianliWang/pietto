from pathlib import Path

import pytest

from _pietto_semantic_public import Diagnostic, check


EXAMPLE_PATHS = tuple(sorted(Path("examples").rglob("*.pietto")))
assert EXAMPLE_PATHS, "Expected at least one committed Pietto example."

EXPECTED_WARNINGS = {
    Path("examples/sources/users.pietto"): (
        (
            "PIE-S2303",
            "warning",
            6,
            1,
            "Source raw_events has no bound shape; row schema is unknown",
        ),
    ),
}


@pytest.mark.parametrize("path", EXAMPLE_PATHS, ids=str)
def test_committed_example_parses_and_analyzes_with_only_its_expected_warnings(
    path: Path,
) -> None:
    diagnostics = check(path.read_text(encoding="utf-8"), name=path.name)
    errors = tuple(
        diagnostic for diagnostic in diagnostics if diagnostic.severity == "error"
    )
    warnings = tuple(
        (
            diagnostic.code,
            diagnostic.severity,
            diagnostic.location.line,
            diagnostic.location.column,
            diagnostic.message,
        )
        for diagnostic in diagnostics
        if diagnostic.severity == "warning"
    )

    assert errors == (), _format_diagnostics(path, "check", errors)
    assert warnings == EXPECTED_WARNINGS.get(path, ())


def test_every_expected_example_warning_names_a_committed_example() -> None:
    assert set(EXPECTED_WARNINGS) <= set(EXAMPLE_PATHS)
    assert all(EXPECTED_WARNINGS.values())


def _format_diagnostics(
    path: Path,
    stage: str,
    diagnostics: tuple[Diagnostic, ...],
) -> str:
    """Format example failures with paths and structured diagnostic details."""

    details = "\n".join(
        (
            f"{diagnostic.severity} {diagnostic.code} "
            f"{diagnostic.location.line}:{diagnostic.location.column} "
            f"{diagnostic.message}"
        )
        for diagnostic in diagnostics
    )
    return f"{path} produced {stage} diagnostics:\n{details}"
