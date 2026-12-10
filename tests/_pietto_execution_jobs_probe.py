"""The storage-class gate of tests that open a job workspace; import acquires nothing."""

from __future__ import annotations

from pathlib import Path
import os

ROOT = Path(__file__).resolve().parents[1]
STORAGE_CLASS_VARIABLE = "PIETTO_STORAGE_CLASS"
STORAGE_CLASSES = ("hosted-refusal", "qualified", "report")
# This session's --pietto-storage-class value, set by tests/conftest.py.
STORAGE_CLASS_OPTION = None
# The job store's smallest workspace budget.
MIN_BUDGET = 8 * 1024 * 1024


def storage_class(environ=None, option=None):
    """The declared storage class; a declaration wins, and without one hosted
    CI keeps the refusal branch while any other run reports not-run positives.
    A class never grants qualification: the observed profile still decides."""
    environ = os.environ if environ is None else environ
    declared = environ.get(STORAGE_CLASS_VARIABLE)
    if option is not None and declared is not None and declared != option:
        raise ValueError("PIETTO_STORAGE_CLASS_CONFLICT")
    value = option if option is not None else declared
    if value is None:
        return "hosted-refusal" if environ.get("GITHUB_ACTIONS") == "true" else "report"
    if value not in STORAGE_CLASSES:
        raise ValueError("PIETTO_STORAGE_CLASS_UNKNOWN")
    return value


def qualified(path):
    """True on the allowlisted profile. Otherwise assert the explicit refusal,
    then act by the storage class: hosted-refusal returns False, qualified
    fails and report skips as a counted not-run storage positive."""
    import shutil

    from pietto import execution

    declared = storage_class(option=STORAGE_CLASS_OPTION)
    refused = Path(path) / "refused-workspace"
    try:
        execution.create_workspace(refused, budget_bytes=MIN_BUDGET)
    except execution.RequestRejected as error:
        detail = str(error.detail)
        if not detail.startswith("WORKSPACE_PROFILE_"):
            raise
        assert detail in (
            "WORKSPACE_PROFILE_PLATFORM",
            "WORKSPACE_PROFILE_SQLITE",
            "WORKSPACE_PROFILE_FILESYSTEM",
        )
        assert not refused.exists()
        if declared == "hosted-refusal":
            return False
        import pytest

        if declared == "qualified":
            pytest.fail("PIETTO_STORAGE_REQUIRED " + detail, pytrace=False)
        pytest.skip("PIETTO_NOT_RUN storage-positive " + detail)
    shutil.rmtree(refused)
    return True
