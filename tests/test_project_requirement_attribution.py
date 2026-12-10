from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase59-slice4-requirement-selector-attribution-v1.md"


def test_slice4_spec_freezes_exact_states_identity_order_and_lifecycle() -> None:
    normalized = " ".join(SPEC.read_text(encoding="utf-8").split())
    for required in (
        "Binding absent | `UNDECLARED`",
        "Binding present with empty collection | `DECLARED`",
        "snapshot scope + owning package ref + package-local requirement position",
        "selector requirement refs to use `witness.requirement_position`",
        "Schema-v2 `EXTENSION_SIGNATURE` requirements remain valid",
        "Slice 4 current",
        "Slice 5 next/unstarted",
        "Add Phase 59 requirement selector attribution",
    ):
        assert required in normalized
