"""Offline S09 constructor and sibling authority boundaries."""

import pytest

from _pietto_execution_rows_cases import build


@pytest.fixture(scope="module")
def artifact(tmp_path_factory):
    return build(
        tmp_path_factory.mktemp("s09-ordinary"),
        "postgres",
        "G_emission_table_bag",
        "bag",
    ).artifact


def test_supplementary_oracle_checks_whole_values_not_just_count(artifact):
    import json
    import copy
    from _pietto_execution_adbc_check import check_fixture_values
    from _pietto_execution_rows_cases import expected
    from _pietto_execution_rows_probe import oracle_values
    from pietto._project.project_sql_emission import (
        EmissionOutcome,
        serialize_project_sql_emission,
    )

    public = json.loads(
        serialize_project_sql_emission(EmissionOutcome("VERIFIED", (), artifact))
    )
    raw, _ = expected("postgres", "G_emission_table_bag", "bag")
    record = {"public": public, "rows": oracle_values(raw, public["columns"])}
    check_fixture_values(record)
    changed = copy.deepcopy(record)
    changed["rows"][0][0] = {"kind": "text", "value": "wrong but same row count"}
    with pytest.raises(ValueError, match="FIXTURE_FULL_VALUES"):
        check_fixture_values(changed)
    with pytest.raises(ValueError, match="FIXTURE_FULL_VALUES"):
        check_fixture_values(changed, partial=True)
