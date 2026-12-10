"""Ordinary Arrow-free tests: real authored roots and independent boundary damage."""

from pathlib import Path

import pytest

import _pietto_results_product as probe


def test_ci_requires_separate_installed_product_evidence(monkeypatch):
    from scripts import ci_validation as ci

    with pytest.raises(ValueError, match="missing required installed product"):
        ci.check_product(None, {})
    # Only the native context's product is checked as a native install's.
    checked = []
    monkeypatch.setattr(ci, "read_report", lambda path: {})
    monkeypatch.setattr(
        probe,
        "verify_report",
        lambda report, context, inputs, native: checked.append(
            (context["python"], native)
        ),
    )
    for runtime in ("3.13", "3.13-native"):
        ci.check_product(Path("product.json"), {"python": runtime})
    assert checked == [("3.13", False), ("3.13", True)]
    workflows = Path(__file__).resolve().parents[1] / ".github/workflows"
    # Package and completion of each Python, and of the native context, which
    # runs each day and on the release commit (SW-19).
    for name, count in (("ci.yml", 3), ("windows.yml", 1)):
        workflow = (workflows / name).read_text()
        assert workflow.count("Run installed result product consumer") == count
        assert (
            workflow.count("Download required installed result product evidence")
            == count
        )
        assert workflow.count('--product "$RUNNER_TEMP/product-reports/') == count
