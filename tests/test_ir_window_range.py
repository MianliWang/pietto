from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase60-slice5-range-semantics-lowering-v1.md"


def test_slice5_spec_locks_lowering_and_cross_slice_ownership() -> None:
    document = " ".join(SPEC.read_text(encoding="utf-8").split())
    for evidence in (
        "RANGE <bound>",
        "RANGE BETWEEN <start> AND <end>",
        "ASC PRECEDING -> LOWER_ORDERING_VALUES",
        "DESC PRECEDING -> HIGHER_ORDERING_VALUES",
        "An offset RANGE requires exactly one resolved ordering key",
        "Slice 6 owns real peer computation and GROUPS semantics",
        "Phase 64 owns RANGE type, coercion, comparison, and arithmetic evidence",
        "Slice 9 owns the first legal frame-sensitive callers and SQL activation",
        "No successful explicit-frame SQL occurrence is required before Slice 9",
        "A2/M17/D0",
        "Slice 6 is neither implemented nor authorized",
        "Add Phase 60 RANGE semantics infrastructure",
    ):
        assert evidence in document
