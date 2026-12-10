from __future__ import annotations

from pathlib import Path

import _pietto_project_explain_contract as slice1


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT
    / "docs/spec/phase58-slice3-project-explain-package-requirement-provenance-v1.md"
)


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_spec_route_and_slice4_handoff_are_exact() -> None:
    document = _read(SPEC)
    assert slice1._headings(document) == (
        "Answer And Authority",
        "Exact Private Authorities",
        "No Re-resolution Boundary",
        "Private Python Surface",
        "Closed Vocabularies",
        "Immutable Model Shapes",
        "Package Coordinate And Digest Contract",
        "Package Ordering And Root Position",
        "Package Paths Assets And Dependencies",
        "Requirement Collection Contract",
        "Detached Capability Key",
        "Requirement REQUEST Contract",
        "Bounded Provenance Semantics",
        "Projection Integrity",
        "Canonical Construction",
        "Privacy And Detachment",
        "Retained Later Ownership",
        "Compatibility",
        "Lifecycle And Slice 4 Handoff",
    )
    assert "PHASE58_SLICE3_SELF_OWNED_OPEN = 0" in document
    normalized_document = " ".join(document.split())
    for required in (
        "Public requirement/target compatibility matrix",
        "explicit evaluated targets",
        "`UNDECLARED`/`BLOCKED`/`CHECKED`",
        "`SATISFIED`/`UNSUPPORTED`/`ABSENT`/`UNKNOWN`/`CONFLICT`",
        "Slice 4 remains `UNSTARTED / NOT AUTHORIZED`",
    ):
        assert required in normalized_document
