"""PIE-S2385 warns only for completed single-file emission blockers."""

from __future__ import annotations

import re
from pathlib import Path

import pytest

from _pietto_cli_public import emit_sql
from _pietto_semantic_public import checked, emission, sql


_PREFIX = """shape Row:
    id: Int
    value: Int | None
    text: Text | None
    label: Text | None
    id_key = unique(id)
source rows: Row = postgres.table("rows")
"""


@pytest.mark.parametrize(
    "body",
    [
        "first = first_value(value) window(order by id, value range 2 preceding)",
        "previous = lag(value) ignore nulls window(order by id)",
        "last = nth_value(value, 1) from last window(order by id)",
    ],
)
def test_window_emission_blockers_warn_without_failing_check(body: str) -> None:
    result = _analyze(_PREFIX + "query q:\n    from rows\n    select " + body + "\n")

    assert [(item.code, item.severity) for item in result] == [("PIE-S2385", "warning")]


@pytest.mark.parametrize("key", ["id", "id desc", "value", "value desc nulls first"])
def test_a_range_offset_over_one_int_key_has_no_warning(key: str) -> None:
    window = f"window(order by {key} range between 1 preceding and 2 following)"
    body = f"query q:\n    from rows\n    select s = sum(id) {window}\n"
    assert _analyze(_PREFIX + body) == ()


def test_selected_aggregate_range_offset_warns() -> None:
    result = _analyze(
        _PREFIX
        + """query q:
    from rows
    select value = sum(id) window(order by id, text range 1 preceding)
"""
    )

    assert [(item.code, item.severity) for item in result] == [("PIE-S2385", "warning")]


def test_hidden_qualify_aggregate_range_offset_warns() -> None:
    result = _analyze(
        _PREFIX
        + """query q:
    from rows
    select id
    qualify sum(id) window(order by id, text range 1 preceding) > 0
"""
    )

    assert [(item.code, item.severity) for item in result] == [("PIE-S2385", "warning")]


def test_mixed_window_families_keep_every_range_warning_in_source_order() -> None:
    result = _analyze(
        _PREFIX
        + """query q:
    from rows
    select:
        old = first_value(value) window(order by id, text range 1 preceding)
        first = sum(id) window(order by id, text range 2 preceding)
        second = avg(id) window(order by id, text range 3 preceding)
"""
    )

    warnings = [item for item in result if item.code == "PIE-S2385"]
    assert len(warnings) == 3
    assert [(item.located.line, item.located.column) for item in warnings] == sorted(
        (item.located.line, item.located.column) for item in warnings
    )


def test_invalid_hidden_aggregate_range_preserves_its_error_without_a_warning() -> None:
    result = _analyze(
        _PREFIX
        + """query q:
    from rows
    select id
    qualify sum(id) window(order by id range 9223372036854775808 preceding) > 0
"""
    )

    assert [item.code for item in result] == ["PIE-S2104"]


def test_full_join_text_equality_warns_but_other_join_errors_remain_errors() -> None:
    source = (
        _PREFIX
        + """query q:
    from rows
    let other = rows
    full join other on rows.text == other.text
    select id = rows.id
"""
    )

    result = _analyze(source)

    assert [(item.code, item.severity) for item in result] == [("PIE-S2385", "warning")]


def test_full_join_warns_for_each_noncanonical_equality_in_a_positive_and() -> None:
    result = _analyze(
        _PREFIX
        + """query q:
    from rows
    let other = rows
    full join other on rows.id == other.id and rows.text == other.text and rows.label == other.label
    select id = rows.id
"""
    )

    assert [item.code for item in result] == ["PIE-S2385", "PIE-S2385"]


@pytest.mark.parametrize(
    ("alias", "field_type"),
    (
        ("Key = Int", "Key"),
        ("Key = Int", "Key | None"),
        ("Middle = Key", "Middle"),
    ),
)
def test_full_join_canonical_int_alias_does_not_warn(
    alias: str, field_type: str
) -> None:
    aliases = "type Key = Int\n" if alias == "Middle = Key" else ""
    result = _analyze(
        aliases
        + f"type {alias}\n"
        + f"""shape AliasRow:
    id: {field_type}
source left: AliasRow = postgres.table("left")
source right: AliasRow = postgres.table("right")
query q:
    from left
    let other = right
    full join other on left.id == other.id
    select id = left.id
"""
    )

    assert not [item for item in result if item.code == "PIE-S2385"]


_FULL_FORM = (
    "this FULL JOIN condition is not an equality between Int fields of its two sides"
)
_FULL_TYPES = "this FULL JOIN equality is not between canonical Int fields"


# PostgreSQL emits a FULL JOIN only when each `and` conjunct of its `on`
# equates, by `==` or `same_value`, an Int field of the target with an Int
# field of an earlier input.
@pytest.mark.parametrize(
    ("condition", "expected"),
    (
        ("True", [(24, _FULL_FORM)]),
        ("rows.text == other.text or True", [(24, _FULL_FORM)]),
        ("rows.id == rows.id", [(24, _FULL_FORM)]),
        ("other.id == other.id", [(24, _FULL_FORM)]),
        ("rows.id < other.id", [(24, _FULL_FORM)]),
        ("rows.id + 1 == other.id", [(24, _FULL_FORM)]),
        ("not (rows.id != other.id)", [(24, _FULL_FORM)]),
        ("rows.id == other.id and rows.value > 3", [(48, _FULL_FORM)]),
        ('rows.id == other.id and other.text == "x"', [(48, _FULL_FORM)]),
        ("rows.text == other.text and rows.id == other.id", [(24, _FULL_TYPES)]),
        ("rows.id == other.id", []),
        ("other.value == rows.id and rows.id == other.id", []),
        ("same_value(rows.id, other.id)", []),
        ("same_value(rows.id, 1)", [(24, _FULL_FORM)]),
        ("same_value(rows.text, other.text)", [(24, _FULL_TYPES)]),
    ),
)
def test_full_join_warns_for_each_conjunct_postgresql_cannot_join_on(
    condition: str, expected: list[tuple[int, str]]
) -> None:
    result = _analyze(
        _PREFIX
        + f"""query q:
    from rows
    let other = rows
    full join other on {condition}
    select id = rows.id
"""
    )

    assert [
        (item.code, item.located.line, item.located.column, item.message)
        for item in result
    ] == [("PIE-S2385", 11, column, _message(detail)) for column, detail in expected]


@pytest.mark.parametrize(
    ("before", "expected"),
    (
        ("    where any(s.id == rows.id for s in rows)\n", True),
        ("    where not any(s.id == rows.id for s in rows)\n", True),
        # A RIGHT JOIN takes the pending filter into its ON.
        (
            "    where any(s.id == rows.id for s in rows)\n"
            "    let r = rows\n    right join r on r.id == rows.id\n",
            False,
        ),
    ),
)
def test_full_join_after_a_pending_any_filter_warns(
    before: str, expected: bool
) -> None:
    source = (
        _PREFIX
        + "query q:\n    from rows\n"
        + before
        + "    let other = rows\n    full join other on rows.id == other.id\n"
        + "    select id = rows.id\n"
    )
    line = source.splitlines().index("    full join other on rows.id == other.id") + 1

    assert [
        (item.code, item.located.line, item.located.column, item.message)
        for item in _analyze(source)
    ] == (
        [
            (
                "PIE-S2385",
                line,
                5,
                _message(
                    "a `where any(...)` or `where not any(...)` filter comes before "
                    "this FULL JOIN"
                ),
            )
        ]
        if expected
        else []
    )


def test_full_join_reads_a_relationship_call_as_its_body() -> None:
    source = (
        "shape Row:\n    id: Int\n    text: Text\n"
        'source rows: Row = postgres.table("rows")\n'
        "relationship Same(a: Row, b: Row):\n    a.id == b.id\n"
        'relationship Tagged(a: Row, b: Row):\n    a.id == b.id and b.text == "x"\n'
        "query native:\n    from rows\n    let other = rows\n"
        "    full join other on Same(rows, other)\n    select id = rows.id\n"
        "query filtered:\n    from rows\n    let other = rows\n"
        "    full join other on Tagged(rows, other)\n    select id = rows.id\n"
    )

    assert [
        (item.code, item.located.line, item.located.column, item.message)
        for item in _analyze(source)
    ] == [("PIE-S2385", 17, 24, _message(_FULL_FORM))]


_FULL_KEYS = "this FULL JOIN condition is not `==` between fields of its two sides"
_WAREHOUSES = ("snowflake", "bigquery", "trino", "redshift")


# A warehouse joins by `==` on fields of any type. Redshift takes nothing beside it,
# the others any test beside one such equality.
@pytest.mark.parametrize("dialect", _WAREHOUSES)
@pytest.mark.parametrize(
    ("condition", "column", "refused"),
    (
        ("rows.text == other.text and rows.id == other.id", None, ()),
        ("rows.text == other.text and other.value > 3", 52, ("redshift",)),
        ("Tagged(rows, other)", 24, ("redshift",)),
        ("rows.id < other.id", 24, _WAREHOUSES),
        ("rows.id == other.id or other.value == 3", 24, _WAREHOUSES),
        ("same_value(rows.text, other.text)", 24, _WAREHOUSES),
    ),
)
def test_a_full_join_of_warehouse_tables_warns_where_their_sql_refuses_it(
    tmp_path: Path,
    dialect: str,
    condition: str,
    column: int | None,
    refused: tuple[str, ...],
) -> None:
    source = (
        _PREFIX.replace("postgres.", f"{dialect}.")
        + "relationship Tagged(a: Row, b: Row):\n    a.id == b.id and b.value > 3\n"
        + f"query q:\n    from rows\n    let other = rows\n    full join other on {condition}\n"
        + "    select id = rows.id\n"
    )

    assert [
        (item.code, item.located.line, item.located.column, item.message)
        for item in _analyze(source)
    ] == (
        [("PIE-S2385", 13, column, _message(_FULL_KEYS))] if dialect in refused else []
    )
    result = emit_sql(tmp_path, source, dialect)
    codes = re.findall(rb"PIE-\w+", result.err)
    assert (result.code, codes) == (
        (1, [b"PIE-S2385", b"PIE-B1000"]) if dialect in refused else (0, [])
    )


_CODES = "    let codes:\n        values(id: Int):\n            1\n"
_FROM_CODES = _CODES + "    from codes\n"


# Literal rows take the rule of the first table that a JOIN reads.
@pytest.mark.parametrize("dialect", ("postgres", "mysql", "sqlite", *_WAREHOUSES))
@pytest.mark.parametrize(
    ("body", "redshift"),
    (
        (
            _FROM_CODES
            + "    full join rows on codes.id == rows.id and rows.value > 3\n",
            False,
        ),
        ("    from step\n    full join rows on step.text == rows.text\n", True),
        (
            _CODES
            + "    from step\n    full join codes on step.id == codes.id and codes.id > 3\n",
            False,
        ),
    ),
    ids=("a JOIN", "a JOIN of an earlier relation", "literal rows on both sides"),
)
def test_a_full_join_from_literal_rows_warns_by_the_table_that_it_reads(
    tmp_path: Path, dialect: str, body: str, redshift: bool
) -> None:
    source = (
        _PREFIX.replace("postgres.", f"{dialect}.")
        + f"table step:\n{_FROM_CODES}    inner join rows on codes.id == rows.id\n"
        + "    select id = rows.id, text = rows.text\n"
        + f"query q:\n{body}    select n = 1\n"
    )
    result = emit_sql(tmp_path, source, dialect)
    codes = re.findall(rb"PIE-\w+", result.err)
    takes = redshift if dialect == "redshift" else dialect in _WAREHOUSES
    assert (result.code, codes) == (
        (0, []) if takes else (1, [b"PIE-S2385", b"PIE-B1000"])
    )


def test_a_full_join_of_literal_rows_alone_warns_where_every_dialect_refuses_it(
    tmp_path: Path,
) -> None:
    dialects = ("postgres", "mysql", "sqlite", *_WAREHOUSES)
    for condition, takes, detail in (
        (
            "codes.id == more.id and more.id > 3",
            ("snowflake", "bigquery", "trino"),
            None,
        ),
        ("same_value(codes.id, more.id)", ("postgres", "mysql", "sqlite"), None),
        ("codes.id < more.id", (), _FULL_FORM),
    ):
        source = (
            f"query q:\n{_CODES}{_CODES.replace('codes', 'more')}    from codes\n"
            f"    full join more on {condition}\n    select id = codes.id\n"
        )
        assert [item.message for item in _analyze(source)] == (
            [_message(detail)] if detail else []
        )
        made = [item for item in dialects if not emit_sql(tmp_path, source, item).code]
        assert tuple(made) == takes


def test_an_expression_over_literal_rows_warns_by_the_table_that_a_join_reads() -> None:
    """MySQL takes a `substr` index beyond 32 bits, PostgreSQL does not."""
    body = (
        f"query q:\n{_FROM_CODES}    inner join rows on codes.id == rows.id\n"
        "    select part = substr(rows.text, 3000000000, 2)\n"
    )
    for dialect in ("postgres", "mysql"):
        source = _PREFIX.replace("postgres.", f"{dialect}.") + body
        refused = dialect == "postgres"
        assert [item.code for item in _analyze(source)] == ["PIE-S2385"] * refused
        assert [item.code for item in emission(source, dialect)] == (
            ["PIE-B1000"] * refused
        )


_NULLS = """shape Row:
    id: Int
    text: Text
source rows: Row = postgres.table("rows")
query q:
    from rows
    let z = None
    let y = z
    let unread = None + None
    select:
"""
_TEXT_NULL = "PostgreSQL types a CASE, coalesce or nullif of only None values as text"


# Each expression the SQL renders, a `let:` name read as its value; line 11.
@pytest.mark.parametrize(
    ("item", "column", "detail"),
    (
        (
            "x = None + None",
            13,
            "PostgreSQL cannot type operator + when every operand is None",
        ),
        ("x = -y", 13, "PostgreSQL cannot type operator - when every operand is None"),
        (
            "x = z * y",
            13,
            "PostgreSQL cannot type operator * when every operand is None",
        ),
        (
            "x = id + (None - None)",
            19,
            "PostgreSQL cannot type operator - when every operand is None",
        ),
        (
            "x = coalesce(None, None) + 1",
            13,
            f"{_TEXT_NULL}, which operator + does not take",
        ),
        (
            "x = not coalesce(None, None)",
            13,
            f"{_TEXT_NULL}, which operator not does not take",
        ),
        (
            "x = abs(nullif(None, None))",
            13,
            f"{_TEXT_NULL}, which function abs does not take",
        ),
        (
            "x = 1 if coalesce(None, None) else 2",
            13,
            f"{_TEXT_NULL}, which a condition does not take",
        ),
        (
            "x = 1 if id > 0 else coalesce(None, None)",
            13,
            f"{_TEXT_NULL}, and a conditional has no common type for text and Int",
        ),
        (
            "x = id == coalesce(None, None)",
            13,
            f"{_TEXT_NULL}, and operator == has no common type for text and Int",
        ),
        (
            "x = id in (coalesce(None, None), 2)",
            13,
            f"{_TEXT_NULL}, and operator in has no common type for text and Int",
        ),
        (
            "x = same_value(coalesce(None, None), id)",
            13,
            f"{_TEXT_NULL}, and same_value has no common type for text and Int",
        ),
        (
            "x = coalesce(coalesce(None, None), 1)",
            13,
            f"{_TEXT_NULL}, and coalesce has no common type for text and Int",
        ),
        (
            "x = any(o.id == None + None for o in rows)",
            25,
            "PostgreSQL cannot type operator + when every operand is None",
        ),
        (
            "x = substr(text, 3000000000, 2)",
            13,
            "this substr index is outside PostgreSQL's 32-bit integer range",
        ),
        (
            "x = lag(id, 3000000000) window(order by id)",
            13,
            "this lag integer argument is outside PostgreSQL's 32-bit integer range",
        ),
        (
            "x = ntile(3000000000) window(order by id)",
            13,
            "this ntile integer argument is outside PostgreSQL's 32-bit integer range",
        ),
        (
            "x = Float(id if (None or id > 0) else id)",
            13,
            "PostgreSQL emission converts only a value known to be Int or Decimal to Float",
        ),
        ("x = Float(id if id > 0 else None)", None, None),
        ("x = text == coalesce(None, None)", None, None),
        ("x = same_value(text, coalesce(None, None))", None, None),
        ("x = None and None", None, None),
        ("x = id + None", None, None),
        ("x = substr(text, 2147483647, 2)", None, None),
        (
            'x = lpad(text, coalesce(None, None), "0")',
            13,
            f"{_TEXT_NULL}, which function lpad does not take",
        ),
        (
            "x = add_months(nullif(None, None), 1)",
            13,
            f"{_TEXT_NULL}, which function add_months does not take",
        ),
        (
            "x = quarter(coalesce(None, None))",
            13,
            f"{_TEXT_NULL}, which function quarter does not take",
        ),
        (
            "x = months_between(None, nullif(None, None))",
            13,
            f"{_TEXT_NULL}, which function months_between does not take",
        ),
        (
            'x = lpad(text, -3000000000, "0")',
            13,
            "this lpad width is outside PostgreSQL's 32-bit integer range",
        ),
        ('x = lpad(coalesce(None, None), -2147483648, "0")', None, None),
    ),
)
def test_expressions_postgresql_cannot_type_warn(
    item: str, column: int | None, detail: str | None
) -> None:
    for dialect in ("postgres", "mysql"):
        source = _NULLS.replace("postgres.", f"{dialect}.") + f"        {item}\n"

        assert [
            (found.code, found.located.line, found.located.column, found.message)
            for found in _analyze(source)
        ] == (
            [("PIE-S2385", 11, column, _message(detail))]
            if dialect == "postgres" and detail is not None
            else []
        )


def test_null_conditions_warn_where_they_filter() -> None:
    result = _analyze(
        _NULLS.replace("    select:\n", "")
        + "    where coalesce(None, None)\n    select id\n"
    )

    assert [
        (item.code, item.located.line, item.located.column, item.message)
        for item in result
    ] == [
        (
            "PIE-S2385",
            10,
            11,
            _message(f"{_TEXT_NULL}, which a condition does not take"),
        )
    ]


_QUALIFY_READ = "`n` is an untyped all-None output that its QUALIFY stage reads"
_QUALIFY_REFUSED = (
    "PostgreSQL types a NULL output that its QUALIFY stage reads as text, "
    "which Pietto leaves untyped"
)
_CONDITION_REFUSED = (
    "PostgreSQL types a CASE, COALESCE or NULLIF of only NULL values as text, "
    "which a condition does not take"
)


# QUALIFY reads the SELECT outputs through a derived table, whose NULL outputs
# PostgreSQL types as text, as it does a CTE's, and its predicate is a
# condition. Before: check was silent and PostgreSQL emission returned SQL
# that PostgreSQL rejects (`WHERE "n" = 1`, `WHERE COALESCE(NULL, NULL)`).
@pytest.mark.parametrize(
    ("item", "predicate", "location", "detail", "refusal"),
    (
        ("n = None", "n == 1", (11, 13), _QUALIFY_READ, _QUALIFY_REFUSED),
        (
            "n = None if id > 0 else None",
            "n + 1 > 2 and id > 0",
            (11, 13),
            _QUALIFY_READ,
            _QUALIFY_REFUSED,
        ),
        ("n = coalesce(None, None)", "n", (11, 13), _QUALIFY_READ, _QUALIFY_REFUSED),
        (
            "n = id",
            "coalesce(None, None)",
            (13, 9),
            f"{_TEXT_NULL}, which a condition does not take",
            _CONDITION_REFUSED,
        ),
        (
            "n = id",
            "nullif(z, y)",
            (13, 9),
            f"{_TEXT_NULL}, which a condition does not take",
            _CONDITION_REFUSED,
        ),
    ),
)
def test_qualify_reads_of_null_values_warn_where_postgresql_refuses(
    item: str,
    predicate: str,
    location: tuple[int, int],
    detail: str,
    refusal: str,
) -> None:
    for dialect in ("postgres", "mysql"):
        source = _NULLS.replace("postgres.", f"{dialect}.") + (
            f"        {item}\n    qualify:\n        {predicate}\n"
        )
        result = checked(source)

        assert [
            (found.code, found.located.line, found.located.column, found.message)
            for found in result.diagnostics
        ] == (
            [("PIE-S2385", *location, _message(detail))]
            if dialect == "postgres"
            else []
        )
        if dialect == "postgres":
            assert [(found.code, found.message) for found in emission(source)] == [
                (
                    "PIE-B1000",
                    "PostgreSQL SQL emission is not implemented for RelationIR: q. "
                    + refusal,
                )
            ]
        else:
            assert emission(source, "mysql") == ()
            assert len(sql(source, "mysql")) == 1


# SQLite has integers of 64 bits and types no value.
@pytest.mark.parametrize(
    "value",
    (
        "substr(text, 3000000000, 2)",
        "ntile(3000000000) window(order by id)",
        "lag(id, 3000000000) window(order by id)",
        "lead(id, 3000000000, 0) window(order by id)",
        "nth_value(id, 3000000000) window(order by id)",
        "coalesce(coalesce(None, None), id)",
        "nullif(id, coalesce(None, None))",
        "id if id > 1 else coalesce(None, None)",
        "id in (coalesce(None, None), 2)",
    ),
)
def test_a_sqlite_file_takes_expressions_that_postgresql_refuses(value: str) -> None:
    source = _PREFIX + f"query q:\n    from rows\n    select value = {value}\n"
    for dialect in ("postgres", "sqlite"):
        text = source.replace("postgres.", f"{dialect}.")
        refused = dialect == "postgres"
        assert [item.code for item in _analyze(text)] == ["PIE-S2385"] * refused
        assert [item.code for item in emission(text, dialect)] == (
            ["PIE-B1000"] * refused
        )


@pytest.mark.parametrize("dialect", ("sqlite", *_WAREHOUSES))
@pytest.mark.parametrize(
    "value",
    ('lpad(text, 3000000000, "0")', "None + None", "abs(coalesce(None, None))"),
)
def test_another_target_warns_without_a_rule_of_postgresql(
    dialect: str, value: str
) -> None:
    source = _PREFIX.replace("postgres.", f"{dialect}.") + (
        f"query q:\n    from rows\n    select value = {value}\n"
    )
    assert [(item.code, item.message) for item in _analyze(source)] == [
        ("PIE-S2385", _message("its target has no SQL for this expression"))
    ]
    assert [item.code for item in emission(source, dialect)] == ["PIE-B1000"]


def test_each_relation_of_a_file_has_the_reason_of_its_own_target() -> None:
    source = _PREFIX + 'source others: Row = sqlite.table("others")\n'
    for name, read in (("p", "rows"), ("q", "others"), ("r", "rows")):
        source += f"query {name}:\n    from {read}\n    select value = None + None\n"
    postgres = "PostgreSQL cannot type operator + when every operand is None"
    other = "its target has no SQL for this expression"
    assert [item.message for item in _analyze(source)] == [
        _message(reason) for reason in (postgres, other, postgres)
    ]


# A statement defines each relation it reads as a CTE, which takes the place
# of a table named without a schema in the CTEs after it and the main SELECT.
@pytest.mark.parametrize(
    ("table", "warned"),
    (("items", True), ("public.items", False), ("Items", False)),
)
def test_a_cte_that_would_hide_a_table_read_warns(table: str, warned: bool) -> None:
    source = (
        "shape Row:\n    id: Int\n"
        'source raw: Row = postgres.table("raw")\n'
        f'source listed: Row = postgres.table("{table}")\n'
        "table items:\n    from raw\n    select:\n        id\n"
        "query reader:\n    from listed\n"
        "    where any(i.id == listed.id for i in items)\n    select:\n        id\n"
        "query own:\n    from items\n    select:\n        id\n"
    )

    assert [
        (item.code, item.located.line, item.located.column, item.message)
        for item in _analyze(source)
    ] == (
        [
            (
                "PIE-S2385",
                9,
                1,
                _message(
                    "its SQL defines relation items as a CTE, which would hide table "
                    "items read in the same SQL"
                ),
            )
        ]
        if warned
        else []
    )


# SQLite's SQL gives such a CTE another name, and a warehouse's SQL numbers its own.
@pytest.mark.parametrize(
    "read", ("    from listed\n", _FROM_CODES), ids=("a table", "literal rows")
)
@pytest.mark.parametrize("dialect", ("postgres", "sqlite", *_WAREHOUSES))
def test_only_sql_that_keeps_the_name_of_a_relation_can_hide_a_table(
    tmp_path: Path, dialect: str, read: str
) -> None:
    if "codes" in read:
        read += "    inner join listed on codes.id == listed.id\n"
    source = (
        "shape Row:\n    id: Int\n"
        f'source raw: Row = {dialect}.table("raw")\n'
        f'source listed: Row = {dialect}.table("items")\n'
        "table items:\n    from raw\n    select:\n        id\n"
        f"query reader:\n{read}    inner join items on items.id == listed.id\n"
        "    select:\n        id = listed.id\n"
    )
    result = emit_sql(tmp_path, source, dialect)
    codes = re.findall(rb"PIE-\w+", result.err)
    assert (result.code, codes) == (
        (1, [b"PIE-S2385", b"PIE-B1000"]) if dialect == "postgres" else (0, [])
    )


def test_a_relation_with_an_error_gets_no_cte_warning() -> None:
    source = (
        "shape Row:\n    id: Int\n"
        'source raw: Row = postgres.table("raw")\n'
        'source listed: Row = postgres.table("items")\n'
        "table items:\n    from raw\n    select:\n        id\n"
        "query reader:\n    from listed\n"
        "    where any(i.id == listed.id for i in items)\n    select:\n"
        "        x = nosuch\n"
    )

    assert [
        (item.code, item.located.line, item.located.column, item.message)
        for item in _analyze(source)
    ] == [("PIE-S2102", 13, 13, "Unknown field: nosuch")]


# PostgreSQL emission counts a field of a built-in type only; a field typed by
# a shape, also through an alias or a `let` name, passes check and warns.
@pytest.mark.parametrize(
    ("call", "warned"),
    (
        ("count(home)", True),
        ("count(h)", True),
        ("count(place)", True),
        ("count(id)", False),
        ("count()", False),
    ),
)
def test_a_count_of_a_shape_typed_field_warns(call: str, warned: bool) -> None:
    for dialect in ("postgres", "mysql"):
        source = (
            "shape Address:\n    city: Text\ntype Place = Address\n"
            "shape Row:\n    id: Int\n    home: Address | None\n    place: Place\n"
            f'source rows: Row = {dialect}.table("rows")\n'
            "query q:\n    from rows\n    let h = home\n    select:\n"
            f"        n = {call}\n"
        )
        result = checked(source)
        assert [
            (item.code, item.located.line, item.located.column, item.message)
            for item in result.diagnostics
        ] == (
            [
                (
                    "PIE-S2385",
                    13,
                    13,
                    _message(
                        "PostgreSQL emission counts only a field of a built-in "
                        "type, not one of a shape"
                    ),
                )
            ]
            if warned and dialect == "postgres"
            else []
        )
        if dialect == "postgres":
            assert [item.code for item in emission(source)] == (
                ["PIE-B1000"] if warned else []
            )


def _message(detail: str) -> str:
    return (
        f"Single-file SQL emission is unavailable because {detail}; this warning "
        "does not change check's exit status, but emit-sql will refuse this relation."
    )


@pytest.mark.parametrize(
    "value",
    ("None", "None if id > 0 else None", "coalesce(None, None)", "nullif(None, None)"),
)
def test_downstream_relation_read_of_all_null_output_warns(value: str) -> None:
    source = (
        _PREFIX
        + f"""table produced:
    from rows
    select value = {value}
query read:
    from produced
    select value
"""
    )

    result = _analyze(source)

    assert [(item.code, item.severity) for item in result] == [("PIE-S2385", "warning")]


@pytest.mark.parametrize(
    ("connector", "warned"), [("postgres.table", True), ("mysql.table", False)]
)
def test_only_a_postgresql_file_warns_for_a_read_of_an_all_null_output(
    connector: str, warned: bool
) -> None:
    """MySQL emission keeps an untyped NULL output; PostgreSQL types it as text."""

    source = _PREFIX.replace("postgres.table", connector) + (
        "table produced:\n    from rows\n    select value = None\n"
        "query read:\n    from produced\n    select value\n"
    )

    result = _analyze(source)

    assert [(item.code, item.severity) for item in result] == (
        [("PIE-S2385", "warning")] if warned else []
    )


_SET = (
    "let p:\n        from produced\n        select id, w = value is None\n"
    "    let s:\n        from rows\n        select id, w = value > 1\n"
)


@pytest.mark.parametrize(
    ("reader", "refused"),
    (
        ("from produced\n    select id", False),
        ("from produced\n    let k = value is None\n    select id", False),
        ("from produced\n    select value = id + 1", False),
        (
            "from rows\n    inner join produced on rows.id == produced.id\n    select rows.value",
            False,
        ),
        (
            "let p:\n        from produced\n        select id, value\n    from p\n    select id",
            False,
        ),
        # A name of another relation, and a value that nothing reads.
        (
            "from produced\n    where any(r.value == produced.id for r in rows)\n    select id",
            False,
        ),
        (
            "from rows\n    inner join produced on rows.id == produced.id\n"
            "    let w = produced.value\n    let z = w\n    select rows.id",
            False,
        ),
        (
            "let p:\n        from produced\n        select id, w = value is None\n"
            "    let s:\n        from p\n        select id, v = w\n    from s\n    select id",
            False,
        ),
        (f"{_SET}    let u:\n        union all p, s\n    from u\n    select id", False),
        (f"{_SET}    let u:\n        union all p, s\n    from u\n    select w", True),
        (
            f"{_SET}    let u:\n        union distinct p, s\n    from u\n    select id",
            True,
        ),
        (
            "let p:\n        from produced\n        select id, value\n    from p\n"
            "    select id, value",
            True,
        ),
        (
            "let p:\n        from produced\n        select id, w = value is None\n"
            "    from p\n    where w\n    select id",
            True,
        ),
        (
            "let p:\n        from produced\n        where value is None\n        select id\n"
            "    from p\n    select id",
            True,
        ),
        (
            "let p:\n        from produced\n        select id, w = value is None\n"
            "        order by w, id\n        limit 3\n    from p\n    select id",
            True,
        ),
        (
            "let p:\n        from produced\n"
            "        select id, w = value, n = row_number() window(order by id)\n"
            "        qualify n == 1 and w == 1\n    from p\n    select id",
            True,
        ),
        (
            "let p:\n        from produced\n        select id, value\n    from rows\n"
            "    left join p on p.id == rows.id\n    let w = p.value\n    let z = w\n"
            "    select rows.id, z",
            True,
        ),
        ("from produced\n    select id, value", True),
        ("from produced\n    select id, v = produced.value", True),
        ("from produced\n    let k = value is None\n    select id, k", True),
        ("from produced\n    where value is None\n    select id", True),
        ("from produced\n    select id\n    order by value, id", True),
        (
            "from rows\n    inner join produced on rows.id == produced.id\n    select produced.value",
            True,
        ),
    ),
)
def test_a_sqlite_file_warns_for_an_all_null_output_that_a_reader_uses(
    tmp_path: Path, reader: str, refused: bool
) -> None:
    """SQLite types no column: `emit-sql` refuses the read of the value alone."""

    source = _PREFIX.replace("postgres.table", "sqlite.table") + (
        "table produced:\n    from rows\n    select id, value = None\n"
        f"query read:\n    {reader}\n"
    )
    result = emit_sql(tmp_path, source, "sqlite")
    codes = re.findall(rb"PIE-\w+", result.err)
    assert (result.code, codes) == (
        (1, [b"PIE-S2385", b"PIE-B1000"]) if refused else (0, [])
    )


@pytest.mark.parametrize(
    ("test", "refused"),
    (
        ("none is None", False),
        ("not (none is None) or n > 1", False),
        ("none", False),
        ("not (none == none) or n > 1", False),
        ("none in (none, none) or same_value(none, none2)", False),
        ("none in (none, 1)", True),
        ("coalesce(none, none) is None", True),
        ("none == none or none2 > n", True),
        ("none == 1", True),
        ("coalesce(none, 1) == 1", True),
    ),
)
def test_a_sqlite_file_tests_an_all_null_output_in_its_qualify(
    tmp_path: Path, test: str, refused: bool
) -> None:
    source = _PREFIX.replace("postgres.table", "sqlite.table") + (
        "query read:\n    from rows\n"
        "    select id, none = None, none2 = None, n = row_number() window(order by id)\n"
        f"    qualify {test}\n"
    )
    result = emit_sql(tmp_path, source, "sqlite")
    codes = re.findall(rb"PIE-\w+", result.err)
    assert (result.code, codes) == (
        (1, [b"PIE-S2385", b"PIE-B1000"]) if refused else (0, [])
    )


def test_all_null_output_warns_for_join_target_and_multi_hop_reader() -> None:
    source = (
        _PREFIX
        + """table produced:
    from rows
    select value = None
table bridge:
    from produced
    select value
query joined:
    from rows
    let p = produced
    cross join p
    select id = rows.id
query final:
    from bridge
    select value
"""
    )

    result = _analyze(source)

    assert [(item.code, item.severity) for item in result] == [("PIE-S2385", "warning")]


def test_all_null_outputs_follow_admitted_lets_and_implicit_names() -> None:
    source = (
        _PREFIX
        + """table produced:
    from rows
    let absent = None
    let nested = nullif(None, None)
    select:
        out = absent
        nested_out = nested if id > 0 else coalesce(None, None)
table implicit:
    from rows
    let empty = None
    select empty
query reader:
    from produced
    select out, nested_out
query implicit_reader:
    from implicit
    select empty
"""
    )

    result = _analyze(source)

    assert [(item.code, item.severity) for item in result] == [
        ("PIE-S2385", "warning"),
        ("PIE-S2385", "warning"),
        ("PIE-S2385", "warning"),
    ]


@pytest.mark.parametrize(
    "bindings, output",
    (
        ("    let empty = None\n", "coalesce(empty, empty)"),
        ("    let empty = None\n", "empty if id > 0 else empty"),
        (
            "    let empty = None\n    let left = empty\n    let right = empty\n",
            "coalesce(left, right)",
        ),
    ),
)
def test_all_null_output_keeps_repeated_and_diamond_let_reads(
    bindings: str, output: str
) -> None:
    result = _analyze(
        _PREFIX
        + "table produced:\n    from rows\n"
        + bindings
        + f"    select out = {output}\n"
        + "query reader:\n    from produced\n    select out\n"
    )

    assert [(item.code, item.severity) for item in result] == [("PIE-S2385", "warning")]


def test_all_null_warning_keeps_an_independent_error_and_ignores_typed_or_unread() -> (
    None
):
    source = (
        _PREFIX
        + """table produced:
    from rows
    select:
        value = None
        bad = missing
table typed:
    from rows
    select value = None if id > 0 else id
table unread:
    from rows
    select value = None
query reader:
    from produced
    select value
query typed_reader:
    from typed
    select value
"""
    )

    result = _analyze(source)

    assert [item.code for item in result] == ["PIE-S2385", "PIE-S2102"]


def test_all_null_warning_does_not_follow_an_erroneous_let_dependency() -> None:
    source = (
        _PREFIX
        + """table produced:
    from rows
    let broken = missing
    select out = None if broken else None
query reader:
    from produced
    select out
"""
    )

    result = _analyze(source)

    assert [item.code for item in result] == ["PIE-S2102"]


def test_reserved_user_nullif_name_never_becomes_an_emission_warning() -> None:
    result = _analyze(
        _PREFIX
        + """def nullif(value: Int) -> Int: return value
query q:
    from rows
    select value = nullif(id)
"""
    )

    assert [item.code for item in result] == ["PIE-S2398"]


def _analyze(source: str):
    parsed = checked(source)
    return parsed.diagnostics
