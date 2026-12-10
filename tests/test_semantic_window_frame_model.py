"""The authored and resolved window frame model's specification.

Frame resolution has no public output; the crate test
`pietto-semantic/tests/window_semantics.rs::window_test_sources_match_the_oracle`
drives it on every window source the window tests parse.
"""

from __future__ import annotations

from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase60-slice2-authored-resolved-window-frame-model-v1.md"


def test_spec_freezes_slice2_scope_non_goals_lifecycle_and_subject() -> None:
    document = " ".join(SPEC.read_text(encoding="utf-8").split())
    for evidence in (
        "AuthoredWindowSpecification",
        "ResolvedWindowSpecification",
        "RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW",
        "The exact expression object is retained",
        "WindowFrameApplicability.NOT_APPLICABLE",
        "`INHERITED` requires local omission",
        "no semantic-equivalence key/API",
        "Phase 59 package/module/declaration/field/ current-window identities",
        "A2/M5/D0",
        "Slice 3 is neither implemented nor authorized",
        "Add Phase 60 authored window frame model",
    ):
        assert evidence in document
