from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT
    / "docs/spec/phase62-slice7-existing-operator-key-fd-grain-transfer-grain-comparison-v1.md"
)


def test_contract_locks_transfer_comparison_and_handoff() -> None:
    normalized = " ".join(SPEC.read_text(encoding="utf-8").split())
    for evidence in (
        "88dbfb51a35504b0b753e299c6c90b6303a8e450",
        "724f2b8ce113bf01072e83f7cd4792cae4a9d8be",
        "33491899112",
        "A3/M5/D0",
        "ProjectIRAnalysisBundle.topological_order",
        "LIMIT 1 does not create GLOBAL grain",
        "ProjectIRProvidedLocalGrainEvidence remains unchanged",
        "Phase 62 Slice 8 = NEXT / NOT IMPLEMENTED",
        "Add Phase 62 key FD grain transfer and comparison",
    ):
        assert evidence in normalized
