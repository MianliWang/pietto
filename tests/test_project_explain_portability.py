from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT / "docs/spec/phase58-slice6-project-explain-portability-derivation-v1.md"
)


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_spec_and_handoff_are_exact() -> None:
    document = _read(SPEC)
    normalized = " ".join(document.split())
    for required in (
        "PHASE58_SLICE6_SELF_OWNED_OPEN = 0",
        "ProjectExplainRequirementTargetMatrix",
        "NO_EVALUATED_TARGETS",
        "zero requirements is `PORTABLE`",
        "Slice 5 remains explanatory catalog evidence",
        "Slice 7 remains `UNSTARTED / NOT AUTHORIZED`",
    ):
        assert required in normalized
