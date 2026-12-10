"""Synthetic data-only corruption tests; none are claimed as native evidence."""

import pytest


@pytest.mark.parametrize("remaining", ([1, 0], [1] * 20))
def test_native_close_waits_for_actual_session_terminal(monkeypatch, remaining):
    from types import SimpleNamespace
    import _pietto_execution_source_assurance_probe as prior
    from _pietto_execution_source_assurance_probe import session_gone

    observations = iter(remaining)
    monkeypatch.setattr(prior, "manager", lambda *args: [(next(observations),)])
    monkeypatch.setattr(prior.time, "sleep", lambda seconds: None)
    resource = SimpleNamespace(target="postgres")
    if remaining[-1] == 0:
        assert session_gone(resource, 123) == remaining
    else:
        with pytest.raises(ValueError, match="owned native session did not close"):
            session_gone(resource, 123)


@pytest.mark.parametrize("group", ("attempts", "control_attempts"))
def test_worker_denominator_rejects_omitted_case_or_control(group):
    from _pietto_execution_guard_check import check_worker_denominator

    record = dict(
        attempts=[dict(case="bag_one")], control_attempts=[dict(control="pre_cancel")]
    )
    check_worker_denominator(record, ["bag_one"], ["pre_cancel"])
    record[group].clear()
    with pytest.raises(ValueError, match="S07_RECORD_WORKER_"):
        check_worker_denominator(record, ["bag_one"], ["pre_cancel"])


@pytest.mark.parametrize("history", ([], [1]))
def test_tie_reference_requires_observed_session_absence(history):
    from _pietto_execution_guard_check import check_tie_contrast

    with pytest.raises(ValueError, match="TIE_SESSION_CLOSE"):
        check_tie_contrast(
            dict(closed=True, session_close_observations=history), "postgres_adbc"
        )
