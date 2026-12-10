from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT / "docs/spec/phase58-slice7-project-explain-composition-references-v1.md"
)


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_spec_package_inventory_and_retained_later_handoff_are_exact() -> None:
    document = _read(SPEC)
    normalized = " ".join(document.split())
    for required in (
        "PHASE58_SLICE7_SELF_OWNED_OPEN = 0",
        "REQUEST -> RESOLUTION -> RESULT",
        "deterministic artifact-local coordinates",
        "reference-level deduplication",
        "Slice 8 remains `UNSTARTED / NOT AUTHORIZED`",
        "Phase 59 retains the provenance and lineage graph",
    ):
        assert required in normalized
