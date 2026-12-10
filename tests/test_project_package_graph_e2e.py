from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT
    / "docs/spec/phase59-slice10-real-multi-package-provenance-lineage-e2e-v1.md"
)


def test_slice10_spec_and_lifecycle_freeze_real_e2e_without_later_behavior() -> None:
    normalized = " ".join(SPEC.read_text(encoding="utf-8").split())
    for required in (
        "real authored project/package/module inputs",
        "no final PackageGraphSnapshot is hand-built",
        "source, direct, renamed, computed, let, aggregate, and current-window",
        "real typed why-not",
        "package dependency grants no semantic visibility",
        "Project Explain v1 and CLI remain zero-delta",
        "Slice 10 current",
        "Slice 11 next/unstarted",
        "Add Phase 59 real multi-package E2E",
    ):
        assert required in normalized
