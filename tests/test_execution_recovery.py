"""Offline checks for the public ordinary R2 entry."""

from __future__ import annotations


import pytest

from pietto._project import project_job_extraction as extraction
from pietto._project.project_job_workspace import JobStoreError


def test_r2_entry_refuses_an_ordinary_owner_before_capture_progress():
    class Owner:
        refined_request = None
        enumeration = None
        _payloads = None
        _closed = False

    with pytest.raises(JobStoreError, match="EXTRACTION_OWNER_STATE"):
        extraction._fresh(Owner())


# An R2 shape that is refused (D70.05): it groups by a key its let computes.


# R2 shapes that are refused (D70.05) whose lets with capture lines read the
# header: an EXISTS read and a LATERAL join.
