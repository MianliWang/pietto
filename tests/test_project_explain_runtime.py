from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]


def test_spec_inventory_and_slice14_handoff_are_exact() -> None:
    spec_path = (
        REPO_ROOT / "docs/spec/phase58-slice13-project-explain-runtime-builder-v1.md"
    )
    spec = spec_path.read_text(encoding="utf-8")
    for required in (
        "_build_project_explain_runtime(project_root)",
        "PackageInspectionFactSet",
        "ProjectCapabilityEnvironmentAuthority",
        "ProjectExplainEnvelope[ProjectExplainPayload]",
        "undeclared binding",
        "declared-empty binding",
        "declared non-empty binding",
        "Availability is not\nselection",
        "Slice 14 remains next and unstarted",
        "PHASE58_SLICE13_SELF_OWNED_OPEN = 0",
    ):
        assert required in spec
