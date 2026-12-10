from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT
    / "docs/spec/phase58-slice4-project-explain-requirement-target-matrix-v1.md"
)


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_spec_and_slice5_handoff_are_exact() -> None:
    document = _read(SPEC)
    assert "PHASE58_SLICE4_SELF_OWNED_OPEN = 0" in document
    normalized = " ".join(document.split())
    for required in (
        "PackageCapabilityCheckingMatrix",
        "no second checker",
        "explicitly empty evaluated target denominator",
        "UNDECLARED",
        "BLOCKED",
        "CHECKED",
        "SATISFIED",
        "UNSUPPORTED",
        "ABSENT",
        "UNKNOWN",
        "CONFLICT",
        "Slice 5 remains `UNSTARTED / NOT AUTHORIZED`",
    ):
        assert required in normalized
