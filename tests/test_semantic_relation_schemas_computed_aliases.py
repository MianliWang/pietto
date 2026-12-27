from __future__ import annotations

from unittest.mock import ANY

from _pietto_semantic_expressions import diagnostics, emitted_sql, run_json

SOURCE_PREFIX = (
    "shape Row:\n"
    "    id: UUID\n"
    "    text: Text | None\n"
    "    count: Int\n"
    "    amount: Float | None\n"
    "    active: Bool\n"
    'source rows: Row = postgres.table("rows")\n'
    'source mysql_rows: Row = mysql.table("rows")\n'
)


def test_mixed_relation_chain_preserves_semantic_and_ir_row_schema() -> None:
    source = (
        SOURCE_PREFIX + "table selected:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        text = rows.text\n"
        "        value = count + 1\n"
        "        score = count + amount\n"
        "        label = lower(text)\n"
        "        active_value = active and True\n"
        "        negative_count = -count\n"
        "query normalized:\n"
        "    from selected\n"
        "    where value > 1 and active_value == True\n"
        "    select:\n"
        "        selected.id\n"
        "        label = label\n"
        "        value\n"
        "        score\n"
        "        active_value\n"
        "        negative_count\n"
        "table final:\n"
        "    from normalized\n"
        "    where value > 2\n"
        "    select:\n"
        "        normalized.id\n"
        "        output_label = label\n"
        "        next_value = value + 1\n"
        "        score\n"
        "        active_value\n"
        "        negative_count\n"
    )

    # A WHERE that is no Bool is a check error.
    assert diagnostics(source) == ()
    assert _schema_facts(source, "final") == [
        ("id", "UUID", "builtin", "non_null"),
        ("output_label", "Text", "builtin", "nullable"),
        ("next_value", "Int", "builtin", "non_null"),
        ("score", "Float", "builtin", "nullable"),
        ("active_value", "Bool", "builtin", "non_null"),
        ("negative_count", "Int", "builtin", "non_null"),
    ]
    sql = emitted_sql(source)
    # Each qualified read keeps its qualifier.
    assert 'SELECT\n    "selected"."id" AS "id",' in sql["normalized"]
    assert 'SELECT\n    "normalized"."id" AS "id",' in sql["final"]


def test_unknown_and_invalid_computed_aliases_do_not_fake_downstream_precision() -> (
    None
):
    found = diagnostics(
        SOURCE_PREFIX + "table first:\n"
        "    from rows\n"
        "    select:\n"
        "        value = missing + 1\n"
        "        bad = text + 1\n"
        "        kept = count\n"
        "table second:\n"
        "    from first\n"
        "    select:\n"
        "        next_value = value + 1\n"
        "        next_bad = bad + 1\n"
        "        kept\n"
    )

    # `second` reads the unknown `value` and `bad` without a diagnostic.
    assert _located(found) == [
        ("PIE-S2102", "error", "Unknown field: missing"),
        ("PIE-S2105", "error", ANY),
    ]


def test_duplicate_projection_combinations_keep_first_field_and_s2305() -> None:
    found = diagnostics(
        SOURCE_PREFIX + "table projected:\n"
        "    from rows\n"
        "    select:\n"
        "        value = rows.count\n"
        "        value = count + 1.5\n"
        "        count\n"
        "        count = lower(text)\n"
        "        label = lower(text)\n"
        "        label = rows.count\n"
    )

    assert _located(found) == [
        ("PIE-S2305", "error", "Duplicate projection field: value"),
        ("PIE-S2305", "error", "Duplicate projection field: count"),
        ("PIE-S2305", "error", "Duplicate projection field: label"),
    ]


def test_computed_alias_cycles_fail_closed_without_diagnostic_cascade() -> None:
    found = diagnostics(
        "table first:\n"
        "    from second\n"
        "    where missing_where and True\n"
        "    select:\n"
        "        value = missing_first + 1\n"
        "table second:\n"
        "    from first\n"
        "    select:\n"
        "        next_value = value + 1\n"
    )

    assert _located(found) == [
        (
            "PIE-S2302",
            "error",
            "Relation cycle detected: first -> second -> first",
        )
    ]


def test_diagnostics_keep_source_order_and_refinement_diagnostics_are_not_duplicated() -> (
    None
):
    found = diagnostics(
        SOURCE_PREFIX + "table projected:\n"
        "    from rows\n"
        "    where missing_where and True\n"
        "    select:\n"
        "        count + 1\n"
        "        value = text + 1\n"
        "        value = count + 1\n"
    )

    assert [
        (diagnostic.location.line, diagnostic.code, diagnostic.message)
        for diagnostic in found
    ] == [
        (11, "PIE-S2102", "Unknown field: missing_where"),
        (13, "PIE-S2304", "Computed projection requires an explicit alias"),
        (14, "PIE-S2105", ANY),
        (15, "PIE-S2305", "Duplicate projection field: value"),
    ]


def test_representative_postgres_and_mysql_sql_bytes_remain_exact() -> None:
    postgres = emitted_sql(
        SOURCE_PREFIX + "table selected:\n"
        "    from rows\n"
        "    where rows.active == True\n"
        "    select:\n"
        "        rows.text\n"
        "        value = count + 1\n"
    )
    mysql = emitted_sql(
        SOURCE_PREFIX + "table selected:\n"
        "    from mysql_rows\n"
        "    where mysql_rows.active == True\n"
        "    select:\n"
        "        mysql_rows.text\n"
        "        value = count + 1\n",
        "mysql",
    )

    assert postgres["selected"] == (
        "SELECT\n"
        '    "rows"."text" AS "text",\n'
        '    CAST("count" AS bigint) + 1 AS "value"\n'
        'FROM "rows" AS "rows"\n'
        'WHERE "rows"."active" = TRUE'
    )
    assert mysql["selected"] == (
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
        "    `mysql_rows`.`text` AS `text`,\n"
        "    `count` + 1 AS `value`\n"
        "FROM `rows` AS `mysql_rows`\n"
        "WHERE `mysql_rows`.`active` = TRUE"
    )


def test_relationship_metadata_remains_outside_schema_ir_and_sql_behavior() -> None:
    source = (
        SOURCE_PREFIX + "relationship membership(member: Row, group: Row):\n"
        "    member.id == group.id\n"
        "table selected:\n"
        "    from rows\n"
        "    select:\n"
        "        rows.id\n"
        "        value = count + 1\n"
    )
    metadata = run_json("explain", source)["metadata"]

    assert diagnostics(source) == ()
    assert [(item["name"], item["kind"]) for item in metadata["definitions"]] == [
        ("Row", "shape"),
        ("rows", "source"),
        ("mysql_rows", "source"),
        ("selected", "table"),
    ]
    assert _schema_facts(source, "selected") == [
        ("id", "UUID", "builtin", "non_null"),
        ("value", "Int", "builtin", "non_null"),
    ]
    assert emitted_sql(source)["selected"] == (
        "SELECT\n"
        '    "rows"."id" AS "id",\n'
        '    CAST("count" AS bigint) + 1 AS "value"\n'
        'FROM "rows" AS "rows"'
    )


def _schema_facts(source: str, name: str) -> list[tuple[str, str, str, str]]:
    """A relation's output fields as `explain` prints them."""
    (relation,) = (
        item
        for item in run_json("explain", source)["metadata"]["relations"]
        if item["name"] == name
    )
    return [
        (
            field["name"],
            field["type"]["name"],
            field["type"]["kind"],
            field["nullability"],
        )
        for field in relation["output_schema"]["fields"]
    ]


def _located(found: tuple) -> list[tuple[str, str, str]]:
    return [(item.code, item.severity, item.message) for item in found]
