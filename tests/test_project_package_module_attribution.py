from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase59-slice7-package-to-module-attribution-bridge-v1.md"


def test_slice7_spec_freezes_package_qualification_islands_and_lifecycle() -> None:
    normalized = " ".join(SPEC.read_text(encoding="utf-8").split())
    for required in (
        "ownership and occurrence attribution only",
        "PackageGraphModuleRef",
        "PackageGraphDeclarationRef",
        "same `main.pietto` module",
        "does not expose, import, re-export, resolve, or bind",
        "Slice 6 direct-step union",
        "do not traverse module/declaration occurrences",
        "Project Explain v1 and existing CLI remain zero-delta",
        "Slice 7 current",
        "Slice 8 next/unstarted",
        "Add Phase 59 package-to-module attribution",
    ):
        assert required in normalized
