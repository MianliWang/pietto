from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase57-extension-signature-requirement-selector-v1.md"


def test_revised_slice7_spec_route_and_slice8_boundary_are_exact() -> None:
    spec = SPEC.read_text(encoding="utf-8")
    for heading in (
        "Semantic Key And Typed Selector",
        "Closed PostgreSQL Dialect-family Bridge",
        "Requirement Binding And Coverage",
        "Five-family Selector Authority",
        "Extension-owner Consistency",
        "Revised Slice 8 Handoff",
    ):
        assert f"## {heading}\n" in spec
    for term in (
        "postgresql",
        "PostgreSQL",
        "NATIVE_TYPE",
        "SCALAR_FUNCTION",
        "AGGREGATE",
        "OPERATOR",
        "CAST",
        "Unknown(NOT_EVIDENCED)",
        "13",
    ):
        assert term in spec
