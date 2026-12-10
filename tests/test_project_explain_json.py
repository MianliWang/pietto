from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase58-slice8-project-explain-json-v1.md"


def test_spec_and_golden_policy_are_exact() -> None:
    spec = " ".join(SPEC.read_text(encoding="utf-8").split())
    for required in (
        "pietto.project-explain.v1",
        "format ok diagnostics payload",
        "49 serialized dataclass carriers",
        "ensure_ascii=False",
        "allow_nan=False",
        "sort_keys=False",
        'separators=(",", ":")',
        "one final LF",
        "UTF-8",
        "null",
        "MODEL_JSON_FIXTURES",
        "PHASE58_SLICE8_SELF_OWNED_OPEN = 0",
        "Slice 9 remains unstarted and retains CLI integration",
    ):
        assert required in spec
