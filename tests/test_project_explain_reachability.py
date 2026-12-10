from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT
    / "docs/spec/phase58-slice15-reachability-aware-multi-target-end-to-end-assurance-v1.md"
)


def test_spec_records_reachability_ledger_boundaries_and_future_readiness() -> None:
    document = SPEC.read_text(encoding="utf-8")
    normalized = " ".join(document.split())
    for required in (
        "PRODUCTION_REACHABLE_E2E",
        "STRUCTURALLY_UNREACHABLE_CURRENT_RUNTIME",
        "INVALID_INPUT_REJECTED_BEFORE_PROJECT_EXPLAIN",
        "compatibility `BLOCKED`",
        "catalog `AMBIGUOUS`",
        "catalog `CONFLICT`",
        "PackageCapabilityRequirementsBlocked",
        "Project and package authored inputs cannot append or replace compiler catalog availability",
        "Availability is not selection, and selection is not extension installation",
        "Multi-source/generated catalog expansion remains later Phase 69 readiness",
        "PHASE58_SLICE15_SELF_OWNED_OPEN = 0",
    ):
        assert required in normalized
