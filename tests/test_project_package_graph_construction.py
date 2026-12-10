from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase59-slice3-canonical-package-graph-construction-v1.md"


def test_slice3_spec_freezes_exact_authority_outcomes_and_lifecycle() -> None:
    document = SPEC.read_text(encoding="utf-8")
    normalized = " ".join(document.split())

    for required in (
        "PackageInspectionFactSet -> PackageGraphResult",
        "dependency.edge.occurrence",
        "target only `target_package_position`",
        "Parallel equal-endpoint declarations remain separate",
        "Slice 3 adds no canonical bytes",
        "Slice 4 remains unimplemented and unauthorized",
        "Construct canonical Phase 59 package graph",
    ):
        assert required in normalized
    assert "Slice 3 current" in normalized
    assert "Slice 4 next/unstarted" in normalized
