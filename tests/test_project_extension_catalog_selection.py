from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT
    / "docs/spec/phase57-extension-catalog-declaration-availability-selection-v1.md"
)


def test_slice6_spec_and_slice7_boundary_are_exact() -> None:
    spec = SPEC.read_text(encoding="utf-8")
    for heading in (
        "Declaration Authority",
        "Project Applicability",
        "Exact Candidate Identity",
        "Selection Algebra",
        "No-winner And Separation Boundaries",
        "Revised Slice 8 Provider Handoff",
    ):
        assert f"## {heading}\n" in spec
    for term in (
        "COMPILER",
        "PROJECT",
        "UNDECLARED",
        "SELECTED",
        "AMBIGUOUS",
        "CONFLICT",
        "ExtensionCatalogReference",
        "ExtensionCatalogTarget",
        "content_sha256",
        "ProjectRoot",
    ):
        assert term in spec
    assert "Revised Slice 8 remains unstarted and unauthorized" in " ".join(
        spec.split()
    )
