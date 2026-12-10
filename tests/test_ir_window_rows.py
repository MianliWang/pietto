from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase60-slice4-rows-semantics-lowering-v1.md"


def test_slice4_spec_locks_canonical_lowering_and_activation_sequence() -> None:
    document = " ".join(SPEC.read_text(encoding="utf-8").split())
    for evidence in (
        "ROWS <bound>",
        "ROWS BETWEEN <start> AND <end>",
        "UNBOUNDED PRECEDING",
        "<expression SQL> PRECEDING",
        "CURRENT ROW",
        "<expression SQL> FOLLOWING",
        "UNBOUNDED FOLLOWING",
        "13-slice route unchanged",
        "Slices 4-7 establish frame semantics and canonical lowering contracts",
        "Slice 9 introduces the first legal frame-sensitive value-function callers",
        "Slice 10 owns backend capability gating",
        "Slice 11 owns broad real authored advanced-window E2E",
        "No successful explicit-frame SQL occurrence is required before Slice 9",
        "A2/M20/D0",
        "Slice 5 is neither implemented nor authorized",
        "Add Phase 60 ROWS semantics infrastructure",
    ):
        assert evidence in document
