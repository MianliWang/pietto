from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase57-pgvector-v086-postgresql18-catalog-v1.md"
EXPECTED_SOURCE_REVISION = "8ee86c96f0fd72390f890aa8a336fda6d3ab4c6c"
EXPECTED_CONTENT_SHA256 = (
    "686e68fe9d60c20cb276e2b26007d310ff8877a5b4a8274e5c9194116fa74654"
)


def test_spec_and_upstream_inventory_are_exact() -> None:
    spec = SPEC.read_text(encoding="utf-8")
    for value in (
        EXPECTED_SOURCE_REVISION,
        "02e761f5e06ef1f951418d405bdadc78963146ae",
        "9b955419f06891536da3c067e747951f70463bb2",
        "a7d4855c4f35cc3722b0248570f5f0cbc9936ce4",
        "7fc36712b31dc3b58d6c0c5caa8fa6097f30471d",
        "114",
        "184",
        "131",
        "53",
        "993469",
        EXPECTED_CONTENT_SHA256,
    ):
        assert value in spec
    for excluded in (
        "24 operator classes",
        "2 access methods",
        "2 COMMENT statements",
        "psql load guard",
    ):
        assert excluded in spec
