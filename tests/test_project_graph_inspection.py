from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT
    / "docs/spec/phase59-slice9-private-graph-integrity-inspection-query-canonical-pure-boundary-v1.md"
)


def test_slice9_package_inventory_spec_and_lifecycle_are_private_and_exact() -> None:
    normalized = " ".join(SPEC.read_text(encoding="utf-8").split())
    for required in (
        "comprehensive referential integrity",
        "runtime snapshot scope",
        "typed local coordinates",
        "authoritative ordering and multiplicity",
        "direct upstream",
        "direct downstream",
        "all authoritative why paths",
        "no reverse index",
        "pure evaluator",
        "no canonical parser or reconstruction",
        "Project Explain v1 and CLI remain zero-delta",
        "Slice 9 current",
        "Slice 10 next/unstarted",
        "Add Phase 59 private graph inspection",
    ):
        assert required in normalized
