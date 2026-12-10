from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT
    / "docs/spec/phase57-extension-catalog-construction-completeness-canonical-v1.md"
)


def test_slice5_spec_and_slice6_boundary_are_exact() -> None:
    spec = SPEC.read_text(encoding="utf-8")
    for heading in (
        "Constructed Catalog",
        "Structural Failures",
        "Exact Entry Grouping",
        "Cataloged-unmodeled Declarations",
        "Scoped Completeness",
        "Canonical Bytes And SHA-256",
        "Privacy And Non-scope",
        "Slice 6 Handoff",
    ):
        assert f"## {heading}\n" in spec
    for term in (
        "UNIQUE",
        "CONSISTENT_DUPLICATE",
        "EVIDENCE_CONFLICT",
        "COMPLETE",
        "INCOMPLETE",
        "CONFLICT",
        "NO_AUTHORITY",
        "8-byte big-endian",
        "UTF-8",
        "SHA-256(canonical catalog bytes)",
    ):
        assert term in spec
    assert "Slice 6 remains unstarted and unauthorized" in spec
