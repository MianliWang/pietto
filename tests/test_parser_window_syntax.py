from __future__ import annotations

import textwrap


import pytest

from pietto.parser_api import parse_source


WINDOW_FUNCTION_NAMES = (
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
    "lag",
    "lead",
)


def _window_query(
    body: str,
    *,
    projection: str = "rn = row_number()",
    before: tuple[str, ...] = (),
    after: tuple[str, ...] = (),
) -> str:
    body_text = textwrap.dedent(body).strip("\n") + "\n"
    return (
        "query ranked:\n"
        "    from rows\n"
        "    select:\n"
        + "".join(f"        {item}\n" for item in before)
        + f"        {projection} window(\n"
        + textwrap.indent(body_text, "            ")
        + "        )\n"
        + "".join(f"        {item}\n" for item in after)
    )


RAW_POSITIVE_CASES = (
    ("order_only_omitted_direction", _window_query("order by observed_at"), 1),
    (
        "one_partition_one_ascending_order",
        _window_query("partition by account_id order by observed_at asc"),
        1,
    ),
    (
        "multiple_partition_mixed_order",
        _window_query(
            "partition by account_id, region\n"
            "order by observed_at desc, sequence_id asc"
        ),
        1,
    ),
    (
        "blank_lines",
        _window_query("""
            partition by

                account_id

            order by

                observed_at
        """),
        1,
    ),
    (
        "qualified_call",
        _window_query("order by observed_at", projection="rn = analytics.row_number()"),
        1,
    ),
    (
        "arguments_and_trailing_comma",
        _window_query("order by observed_at", projection="previous = lag(value, 1,)"),
        1,
    ),
    (
        "unrelated_function",
        _window_query(
            "partition by account_id", projection="custom_value = custom(value)"
        ),
        1,
    ),
    (
        "two_independent_windows",
        "query ranked:\n    from rows\n    select:\n"
        "        rn = row_number() window(order by observed_at)\n"
        "        previous = lag(value, 1) window(partition by account_id order by observed_at desc)\n",
        2,
    ),
    (
        "surrounding_ordinary_items",
        _window_query("order by observed_at", before=("account_id",), after=("value",)),
        1,
    ),
    ("empty_window", _window_query(""), 1),
    (
        "nulls_first_and_last",
        _window_query(
            "order by a nulls first, b desc nulls last, nulls nulls first\n"
            "rows between 1 preceding and current row"
        ),
        1,
    ),
    (
        "continuation_at_select_indentation",
        "query ranked:\n    from rows\n    select:\n"
        "        rn = row_number() window(\n"
        "        order by observed_at\n        )\n",
        1,
    ),
    (
        "continuation_indentation",
        "query ranked:\n    from rows\n    select:\n"
        "        rn = row_number() window(\n"
        "            order by observed_at,\n"
        "              sequence_id\n        )\n",
        1,
    ),
    (
        "qualify",
        _window_query("order by observed_at") + "    qualify rn == 1\n",
        1,
    ),
)

GENERIC_EXPRESSION_CASES = (
    ("qualified", "account.id", "events.observed_at"),
    ("arithmetic", "account_id + region_id", "observed_at + 1"),
    ("calls", "lower(region)", "coalesce(observed_at, fallback_at)"),
    ("parenthesized", "(account_id == owner_id)", "(observed_at + offset)"),
)

RAW_NEGATIVE_CASES = (
    (
        "missing_select_indent",
        _window_query("order by observed_at").replace("        rn =", "    rn =", 1),
    ),
    (
        "tab_continuation",
        _window_query("order by observed_at").replace(
            "            order", "\torder", 1
        ),
    ),
    ("empty_partition", _window_query("partition by order by observed_at")),
    ("empty_order", _window_query("order by")),
    (
        "duplicate_partition",
        _window_query(
            "partition by account_id partition by region order by observed_at"
        ),
    ),
    ("duplicate_order", _window_query("order by observed_at order by sequence_id")),
    (
        "partition_after_order",
        _window_query("order by observed_at partition by account_id"),
    ),
    ("unknown_subclause", _window_query("cluster by account_id")),
    ("nulls_without_a_place", _window_query("order by observed_at nulls")),
    ("nulls_before_the_direction", _window_query("order by a nulls first desc")),
    ("two_places", _window_query("order by a nulls first nulls last")),
    ("place_without_nulls", _window_query("order by observed_at first")),
    (
        "multiple_window_suffixes",
        _window_query("order by observed_at")
        + "        window(order by sequence_id)\n",
    ),
    (
        "suffix_on_non_call_shape",
        _window_query("order by observed_at", projection="rn = (row_number())"),
    ),
    ("malformed_order_item", _window_query("order by observed_at +")),
    (
        "malformed_partition_item",
        _window_query("partition by account_id + order by observed_at"),
    ),
)

FAIL_CLOSED_CASES = (
    (
        "qualified",
        _window_query(
            """
            order by observed_at
            """,
            projection="rn = analytics.row_number()",
        ),
        37,
    ),
    (
        "arguments",
        _window_query(
            """
            order by observed_at
            """,
            projection="previous = lag(value, 1)",
        ),
        34,
    ),
    (
        "unrelated",
        _window_query(
            """
            partition by account_id
            """,
            projection="custom_value = custom(value)",
        ),
        38,
    ),
)

LOWERCASE_WINDOW_IDENTIFIER_CASES = (
    ("query_name", "query window:\n    from rows\n    select:\n        id\n"),
    ("source_name", 'source window = postgres.table("rows")\n'),
    ("table_name", "table window:\n    from rows\n    select:\n        id\n"),
    ("from_relation", "query q:\n    from window\n    select:\n        id\n"),
    ("shape_field", "shape Row:\n    window: Int\n"),
    (
        "selected_alias",
        "query q:\n    from rows\n    select:\n        window = value\n",
    ),
    (
        "let_name",
        "query q:\n    from rows\n    let window = value\n    select:\n        value\n",
    ),
    ("derive_parameter", "derive f(window: Int) -> Int:\n    return window\n"),
    ("dotted_part", 'source s = postgres.window("rows")\n'),
    ("function_name", "source s = window()\n"),
    (
        "relationship_name",
        "relationship window(left: Row, right: Row):\n    left.id == right.id\n",
    ),
    (
        "relationship_parameter",
        "relationship r(window: Row, right: Row):\n    window.id == right.id\n",
    ),
)

CASE_VARIANT_IDENTIFIERS = ("Window", "WINDOW")
CONTEXTUAL_IDENTIFIERS = ("partition", "over")
HISTORICAL_NEGATIVE_SOURCES = (
    (
        "window_clause",
        (
            "query projected:\n"
            "    from input_relation\n"
            "    window recent\n"
            "    select:\n"
            "        id\n"
        ),
    ),
    (
        "sql_over_shape",
        (
            "query projected:\n"
            "    from input_relation\n"
            "    select:\n"
            "        total = sum(amount) over (region)\n"
        ),
    ),
)


@pytest.mark.parametrize(
    ("name", "partition_expression", "order_expression"),
    GENERIC_EXPRESSION_CASES,
    ids=[case[0] for case in GENERIC_EXPRESSION_CASES],
)
def test_partition_and_order_items_accept_generic_expression_shapes(
    name: str,
    partition_expression: str,
    order_expression: str,
) -> None:
    source = _window_query(
        f"""
        partition by {partition_expression}
        order by {order_expression}
        """
    )
    assert parse_source(source).diagnostics == (), name


@pytest.mark.parametrize(
    ("position", "source"),
    LOWERCASE_WINDOW_IDENTIFIER_CASES,
    ids=[case[0] for case in LOWERCASE_WINDOW_IDENTIFIER_CASES],
)
def test_lowercase_window_is_rejected_in_every_identifier_position(
    position: str,
    source: str,
) -> None:
    result = parse_source(source, path=f"window-{position}.pietto")
    assert result.diagnostics
    assert all(
        diagnostic.code == "PIE-P1000"
        and diagnostic.severity.value == "error"
        and diagnostic.location.path == f"window-{position}.pietto"
        for diagnostic in result.diagnostics
    )


@pytest.mark.parametrize(
    ("name", "source"),
    HISTORICAL_NEGATIVE_SOURCES,
    ids=[case[0] for case in HISTORICAL_NEGATIVE_SOURCES],
)
def test_historical_unsupported_window_samples_remain_negative(
    name: str,
    source: str,
) -> None:
    result = parse_source(source, path=f"historical-{name}.pietto")
    assert result.diagnostics
    assert any(diagnostic.code == "PIE-P1000" for diagnostic in result.diagnostics)


@pytest.mark.parametrize(
    "item",
    [
        "bumped = row_number() window(order by id) + 1",
        "first = row_number() window(order by id) == 1",
        "slot = 1 if id <= 2 else dense_rank() window(order by id)",
        "known = coalesce(lag(x) window(order by id), 0) - x",
        "share = x / sum(x) window by_id * 100",
    ],
)
def test_a_window_value_is_an_operand_of_a_select_item(item: str) -> None:
    source = f"query q:\n    from rows\n    select:\n        id\n        {item}\n"
    assert parse_source(source).diagnostics == ()


def test_a_window_value_is_an_operand_in_qualify_and_on_the_select_line() -> None:
    source = (
        "query q:\n    from rows\n    select id, n = row_number() window(order by id)\n"
        "    qualify x > avg(x) window() * 1.5\n"
    )
    assert parse_source(source).diagnostics == ()


OUTSIDE = (
    "A window call stands in `select:` or `qualify`: name it in `select:`, and use "
    "that name in a query that reads this one with `from`."
)


@pytest.mark.parametrize(
    ("clauses", "line", "column", "message"),
    [
        (
            "    where rank() window(order by id) == 1\n    select id\n",
            3,
            18,
            f"Unexpected 'window'; expected end of line. {OUTSIDE}",
        ),
        (
            "    let r = rank() window(order by id) + 1\n    select r\n",
            3,
            20,
            f"Unexpected 'window'; expected end of line. {OUTSIDE}",
        ),
        (
            "    group by id\n    select id\n    having rank() window(order by id) == 1\n",
            5,
            19,
            f"Unexpected 'window'; expected end of line. {OUTSIDE}",
        ),
        (
            "    select id\n    order by rank() window(order by id)\n",
            4,
            21,
            f"Unexpected 'window'; expected ',' or end of line. {OUTSIDE}",
        ),
        (
            "    select r = sum(lag(x) window(order by id)) window(order by id)\n",
            3,
            27,
            "A window call cannot stand in another window call: name the inner one in a "
            "query, and use that name in a query that reads the first with `from`.",
        ),
    ],
    ids=["where", "let", "having", "order by", "a window call"],
)
def test_a_window_value_elsewhere_names_where_it_stands(
    clauses: str, line: int, column: int, message: str
) -> None:
    parsed = parse_source("query q:\n    from rows\n" + clauses)
    assert [
        (d.code, d.location.line, d.location.column, d.message)
        for d in parsed.diagnostics
    ] == [("PIE-P1000", line, column, message)]


# Phase 53 Slice 13 reader migration.


def test_window_list_clauses_may_follow_their_header_on_one_line() -> None:
    short = parse_source(
        "query q:\n    from rows\n"
        "    let by_time = window(order by observed_at)\n"
        "    select:\n"
        "        rn = row_number() window(partition by account_id, region order by observed_at desc, id)\n"
    )
    long = parse_source(
        "query q:\n    from rows\n"
        "    let by_time = window(\n        order by observed_at)\n"
        "    select:\n"
        "        rn = row_number() window(\n"
        "            partition by account_id,\n                region\n"
        "            order by observed_at desc,\n                id)\n"
    )
    assert short.diagnostics == long.diagnostics == ()


@pytest.mark.parametrize(
    ("body", "line", "column", "suggestion"),
    (
        (
            "    select:\n        rn = row_number() window: order by id\n",
            4,
            33,
            "Use 'window(partition by ... order by ...)' with parentheses.",
        ),
        (
            "    let w = window(order by id)\n"
            "    select:\n        rn = row_number() window w: order by id\n",
            5,
            35,
            "Use 'window(partition by ... order by ...)' with parentheses.",
        ),
        (
            "    select id\n    window w: partition by id\n",
            4,
            5,
            "Name the window with 'let name = window(...)' among the lets after FROM and every JOIN, before 'where', 'group by' and 'select'.",
        ),
        (
            "    select id\n    window w = base: order by id\n",
            4,
            5,
            "Name the window with 'let name = window(...)' among the lets after FROM and every JOIN, before 'where', 'group by' and 'select'.",
        ),
        (
            "    window w: partition by id\n    select id\n",
            3,
            5,
            "Name the window with 'let name = window(...)' among the lets after FROM and every JOIN, before 'where', 'group by' and 'select'.",
        ),
    ),
)
def test_legacy_window_blocks_have_located_modern_rewrites(
    body: str, line: int, column: int, suggestion: str
) -> None:
    result = parse_source("query q:\n    from rows\n" + body)
    assert [
        (
            item.code,
            item.message,
            item.location.line,
            item.location.column,
            item.suggestion,
        )
        for item in result.diagnostics
    ] == [
        (
            "PIE-P1000",
            "This spelling is not accepted by the modern syntax. " + suggestion,
            line,
            column,
            suggestion,
        )
    ]


MOVE_WINDOW = (
    "Move the window before 'select', among the lets after FROM and every JOIN, "
    "before 'where' and 'group by'."
)
WINDOW_LET_HINT = (
    "A named window is a `let` among the lets after FROM and every JOIN, "
    "before `where`, `group by` and `select`."
)
CLAUSE_ORDER = (
    "a relation body lists from, joins, let, where, group by, select, having, "
    "qualify, order by and limit in that order."
)


def test_named_windows_after_select_are_located_retired_spellings() -> None:
    result = parse_source(
        "query q:\n"
        "    from rows\n"
        "    select:\n"
        "        rn = row_number() window alias\n"
        "    let ordered = window(order by observed_at)\n"
        "    let alias = window ordered\n",
        path="late.pietto",
    )
    assert [
        (
            item.code,
            item.message,
            item.location.path,
            item.location.line,
            item.location.column,
            item.suggestion,
        )
        for item in result.diagnostics
    ] == [
        (
            "PIE-P1000",
            "This spelling is not accepted by the modern syntax. " + MOVE_WINDOW,
            "late.pietto",
            line,
            5,
            MOVE_WINDOW,
        )
        for line in (5, 6)
    ]


@pytest.mark.parametrize(
    ("body", "line", "column", "message"),
    (
        (
            "    let ordered = window(order by id)\n"
            "    from rows\n"
            "    select:\n"
            "        rn = row_number() window ordered\n",
            2,
            19,
            "Unexpected 'window'; expected an expression. " + WINDOW_LET_HINT,
        ),
        (
            "    from rows\n"
            "    where id > 0\n"
            "    let ordered = window(order by id)\n"
            "    select:\n"
            "        rn = row_number() window ordered\n",
            4,
            5,
            "Clause `let` is out of order or repeated; " + CLAUSE_ORDER,
        ),
        (
            "    from rows\n"
            "    let ordered = window(order by id)\n"
            "    inner join others on rows.id == others.id\n"
            "    select:\n"
            "        rn = row_number() window ordered\n",
            4,
            5,
            "Clause `join` is out of order or repeated; " + CLAUSE_ORDER,
        ),
    ),
    ids=("before_from", "after_where", "before_a_join"),
)
def test_named_windows_outside_the_lets_are_syntax_errors(
    body: str, line: int, column: int, message: str
) -> None:
    result = parse_source("query q:\n" + body, path="misplaced.pietto")
    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for item in result.diagnostics
    ] == [("PIE-P1000", message, line, column)]
