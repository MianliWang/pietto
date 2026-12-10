from __future__ import annotations

from _pietto_semantic_public import check, output_types, sql


def test_count_star_and_count_field_semantics_are_documented() -> None:
    source = _source("value: Int | None")
    assert check(source) == ()
    types = output_types(source, "totals")
    assert types["rows"] == ("Int", "non_null")
    assert types["values"] == ("Int", "non_null")

    (emitted,) = sql(source).values()
    assert 'COUNT(*) AS "rows"' in emitted
    assert 'COUNT("value") AS "values"' in emitted


def test_sql_null_and_json_null_distinction_is_documented() -> None:
    assert check(_source("value: Json | None")) == ()


def _source(field: str) -> str:
    return (
        "shape Row:\n"
        f"    {field}\n"
        'source rows: Row = postgres.table("rows")\n'
        "table totals:\n"
        "    from rows\n"
        "    select:\n"
        "        rows = count()\n"
        "        values = count(value)\n"
    )
