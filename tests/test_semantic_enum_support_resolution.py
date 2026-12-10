from __future__ import annotations

from _pietto_semantic_public import Checked, checked, emission, run, sql

ENUM_SOURCE_HEADER = (
    "enum Status:\n"
    "    active\n"
    "    paused\n"
    "shape EnumOrder:\n"
    "    status: Status\n"
    "    optional_status: Status | None\n"
    "    amount: Int\n"
)


def test_count_enum_field_fails_semantic_validation_with_pie_s2314() -> None:
    for connector in ("postgres.table", "mysql.table"):
        result = checked(_source(connector, "known_statuses = count(status)"))

        assert _error_codes(result) == ["PIE-S2314"]


def test_count_enum_field_no_longer_reaches_backend_pie_b1000_path() -> None:
    for connector, dialect in (
        ("postgres.table", "postgres"),
        ("mysql.table", "mysql"),
    ):
        source = _source(connector, "known_statuses = count(status)")

        assert _error_codes(checked(source)) == ["PIE-S2314"]
        assert emission(source, dialect) == ()


def test_other_enum_aggregate_boundaries_remain_rejected() -> None:
    for projection in (
        "value = count_distinct(status)",
        "value = min(status)",
        "value = max(status)",
        "value = sum(status)",
        "value = avg(status)",
    ):
        result = checked(_source("postgres.table", projection))

        assert _error_codes(result) == ["PIE-S2314"]


def test_enum_metadata_readiness_remains_intact() -> None:
    source = _source("postgres.table", "status\n        optional_status")
    code, document = run("explain", source)
    (status_counts,) = document["metadata"]["relations"]
    fields = status_counts["output_schema"]["fields"]

    assert code == 0
    assert [
        (
            field["name"],
            field["type"]["kind"],
            field["type"]["name"],
            field["nullability"],
        )
        for field in fields
    ] == [
        ("status", "enum", "Status", "non_null"),
        ("optional_status", "enum", "Status", "nullable"),
    ]
    assert sql(source)  # the IR, enum included, lowers
    enum_type = next(
        type_ref
        for type_ref in document["metadata"]["types"]
        if type_ref["kind"] == "enum" and type_ref["name"] == "Status"
    )
    assert enum_type["canonical_kind"] == "enum"
    assert enum_type["support_posture"] == "metadata_only"


def test_enum_literal_cast_native_runtime_surfaces_remain_absent() -> None:
    for projection, expected_code in (
        ("value = active", "PIE-S2102"),
        ("value = Status.active", "PIE-S2102"),
        ('value = Status("active")', "PIE-S2103"),
        ("value = cast(status)", "PIE-S2103"),
    ):
        result = checked(_source("postgres.table", projection))

        assert _error_codes(result) == [expected_code]


def test_json_metadata_schema_expansion_is_not_authorized() -> None:
    code, document = run("explain", _source("postgres.table", "status"))
    enum_type = next(
        type_ref
        for type_ref in document["metadata"]["types"]
        if type_ref["name"] == "Status"
    )

    assert code == 0
    assert set(enum_type) == {
        "status",
        "name",
        "kind",
        "canonical_name",
        "canonical_kind",
        "nullability",
        "support_posture",
    }


def _source(connector: str, projections: str) -> str:
    return (
        ENUM_SOURCE_HEADER
        + f'source orders: EnumOrder = {connector}("orders")\n'
        + "table status_counts:\n"
        + "    from orders\n"
        + "    select:\n"
        + f"        {projections}\n"
    )


def _error_codes(result: Checked) -> list[str]:
    return [
        diagnostic.code
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]
