from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase59-slice6-direct-transitive-why-not-provenance-v1.md"


def test_slice6_spec_freezes_all_path_why_not_and_lifecycle_boundaries() -> None:
    normalized = " ".join(SPEC.read_text(encoding="utf-8").split())
    for required in (
        "Direct links remain authority",
        "Transitive paths are pure derived results",
        "positive provenance path + exact typed terminal non-success evidence",
        "Every complete authoritative path is returned",
        "A direct shorter route does not suppress a longer route",
        "No sorting or deduplication occurs",
        "Missing positive edges",
        "PackageGraphSnapshot` gains no field",
        "Slice 7 owns package-to-module attribution",
        "Slice 9 owns general private queries",
        "Project Explain v1 and existing CLI remain zero-delta",
        "Slice 6 current",
        "Slice 7 next/unstarted",
        "Add Phase 59 direct and why-not provenance",
    ):
        assert required in normalized
