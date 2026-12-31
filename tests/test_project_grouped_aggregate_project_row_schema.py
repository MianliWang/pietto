from __future__ import annotations

import json

import pytest
from _pietto_semantic_messages import aggregate_argument


_STRING_AGG_HEAD = """shape Customer:
    id: Int
    name: Text
    customer_key = unique(id)
shape Order:
    id: Int
    customer_id: Int
    status: Text
    id_key = unique(id)
source customers: Customer = postgres.table("shop.customers")
source orders: Order = postgres.table("shop.orders")
"""
_UNORDERED = "Invalid arguments for aggregate string_agg: expected ORDER BY key"
_TWO_TEXT = "Invalid arguments for aggregate string_agg: expected two Text arguments"
_JOINED_NOTES = (
    "query q:\n    from orders\n    let c = customers\n"
    "    inner join c on c.id == orders.customer_id\n    select notes = "
)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "query q:\n    from orders\n    group by customer_id\n"
            '    select customer_id, notes = string_agg(status, ", ")\n',
            [("PIE-S2104", _UNORDERED, 15, 33)],
        ),
        (
            'query q:\n    from orders\n    select notes = string_agg(status, ", ")\n',
            [("PIE-S2104", _UNORDERED, 14, 20)],
        ),
        (
            "query q:\n    from orders\n    let c = customers\n"
            "    inner join c on c.id == orders.customer_id\n    group by c.name\n"
            '    select name = c.name, notes = string_agg(orders.status, ", ")\n',
            [("PIE-S2104", _UNORDERED, 17, 35)],
        ),
        (_JOINED_NOTES + "string_agg(orders.status, c.name, order by orders.id)\n", []),
        (
            _JOINED_NOTES
            + "lower(string_agg(orders.status, c.name, order by orders.id, c.id desc))\n",
            [],
        ),
        (
            _JOINED_NOTES + "string_agg(orders.id, c.name, order by orders.id)\n",
            [("PIE-S2104", _TWO_TEXT, 16, 20)],
        ),
        (
            _JOINED_NOTES
            + "lower(string_agg(orders.status, c.id, order by orders.id))\n",
            [("PIE-S2104", _TWO_TEXT, 16, 26)],
        ),
        (
            _JOINED_NOTES + "string_agg(orders.status, None, order by orders.id)\n",
            [("PIE-S2104", _TWO_TEXT, 16, 20)],
        ),
        (
            _JOINED_NOTES + "string_agg(orders.status, missing, order by orders.id)\n",
            [("PIE-S2102", "Unknown field: missing", 16, 46)],
        ),
        (
            _JOINED_NOTES + "string_agg(orders.status, missing, order by no_key)\n",
            [
                ("PIE-S2102", "Unknown field: missing", 16, 46),
                ("PIE-S2102", "Unknown field: no_key", 16, 64),
            ],
        ),
        (
            _JOINED_NOTES
            + "string_agg(orders.status, c.name, order by None, orders.id)\n",
            [],
        ),
        (
            "query q:\n    from orders\n    group by customer_id\n"
            "    select customer_id, n = count(status, order by id)\n",
            [
                (
                    "PIE-S2104",
                    "Internal ORDER BY is only supported by string_agg, first and last",
                    15,
                    29,
                )
            ],
        ),
        (
            "query q:\n    from orders\n    group by customer_id\n"
            '    select customer_id, notes = string_agg(status, ", ", order by id)\n',
            [],
        ),
        (
            "query q:\n    from customers\n    let first_id = id\n    let k = first_id\n"
            "    group by name\n    select:\n        name\n"
            '        notes = string_agg(name, ", ", order by k)\n'
            "        oldest = first(name, order by k)\n"
            "        newest = last(name, order by k desc)\n",
            [],
        ),
        (
            "query q:\n    from orders\n    let c = customers\n"
            "    inner join c on c.id == orders.customer_id\n    group by c.name\n"
            "    select name = c.name, q = quantile(orders.id, 1.5)\n",
            [
                (
                    "PIE-S2104",
                    "Invalid arguments for aggregate quantile: q 1.5 is outside "
                    "0.0 to 1.0; write a fraction such as 0.9 for the 90th "
                    "percentile",
                    17,
                    51,
                )
            ],
        ),
    ],
    ids=[
        "grouped",
        "ungrouped",
        "joined",
        "column_delimiter",
        "composed_ordered",
        "integer_value",
        "composed_integer_delimiter",
        "null_delimiter",
        "missing_delimiter",
        "missing_delimiter_and_key",
        "null_order_key",
        "other_aggregate",
        "ordered",
        "ordered_by_a_let",
        "joined_quantile_fraction",
    ],
)
def test_project_check_requires_the_string_agg_internal_order_as_a_file_does(
    tmp_path, capsys, body, expected
):
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(_STRING_AGG_HEAD + body)
    found = []
    for argv in (
        ["check", "--project", str(tmp_path), "--format", "json"],
        ["check", str(tmp_path / "main.pietto"), "--format", "json"],
    ):
        code = cli.main(argv)
        found.append(
            (
                code,
                [
                    (
                        d["code"],
                        d["message"],
                        d["location"]["line"],
                        d["location"]["column"],
                    )
                    for d in json.loads(capsys.readouterr().out)["diagnostics"]
                ],
            )
        )
    assert found == [(1 if expected else 0, expected)] * 2


_TWICE = (
    "Invalid arguments for aggregate count_distinct: {name} is written twice; "
    "write `count_distinct({name})`"
)
_TUPLE_FIELDS = (
    "Aggregate function count_distinct of several columns requires a direct "
    "field for each argument; expression arguments are not supported"
)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "query q:\n    from orders\n    let s = status\n    group by customer_id\n"
            "    select customer_id, n = count_distinct(s, id)\n",
            [],
        ),
        (
            "query q:\n    from orders\n    select n = count_distinct(status, id)\n",
            [],
        ),
        (
            "query q:\n    from orders\n    let c = customers\n"
            "    inner join c on c.id == orders.customer_id\n    group by c.name\n"
            "    select name = c.name, n = count_distinct(orders.status, c.id)\n",
            [],
        ),
        (
            "query q:\n    from orders\n    group by customer_id\n"
            "    select customer_id, n = count_distinct(status, status)\n",
            [("PIE-S2104", _TWICE.format(name="status"), 15, 52)],
        ),
        (
            "query q:\n    from orders\n    select n = count_distinct(status, "
            "orders.status)\n",
            [("PIE-S2104", _TWICE.format(name="status"), 14, 39)],
        ),
        (
            "query q:\n    from orders\n    group by customer_id\n"
            "    select customer_id, n = count_distinct(lower(status), id)\n",
            [("PIE-S2315", _TUPLE_FIELDS, 15, 44)],
        ),
        (
            "query q:\n    from orders\n    let c = customers\n"
            "    inner join c on c.id == orders.customer_id\n    group by c.name\n"
            "    select name = c.name, n = count_distinct(orders.id, orders.id)\n",
            [("PIE-S2104", _TWICE.format(name="orders.id"), 17, 57)],
        ),
        (
            "query q:\n    from orders\n    let c = customers\n"
            "    inner join c on c.id == orders.customer_id\n    group by c.name\n"
            "    select name = c.name, n = count_distinct(lower(c.name), c.id)\n",
            [("PIE-S2315", _TUPLE_FIELDS, 17, 46)],
        ),
        (
            "query q:\n    from orders\n    let s = status\n"
            "    select n = count_distinct(s, status)\n",
            [("PIE-S2104", _TWICE.format(name="status"), 15, 34)],
        ),
        (
            "query q:\n    from orders\n    let s = lower(status)\n"
            "    group by customer_id\n"
            "    select customer_id, n = count_distinct(id, s)\n",
            [("PIE-S2315", _TUPLE_FIELDS, 16, 48)],
        ),
    ],
    ids=[
        "grouped_let",
        "ungrouped",
        "joined",
        "repeated",
        "qualified_repeated",
        "expression",
        "joined_repeated",
        "joined_expression",
        "let_repeated",
        "computed_let",
    ],
)
def test_project_check_refuses_a_count_distinct_tuple_as_a_file_does(
    tmp_path, capsys, body, expected
):
    """`count_distinct(a, b, ...)` of two or more different direct fields
    checks alike in a project and a single file, also over JOIN rows and
    through a `let:` name, which reads its value."""
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(_STRING_AGG_HEAD + body)
    found = []
    for argv in (
        ["check", "--project", str(tmp_path), "--format", "json"],
        ["check", str(tmp_path / "main.pietto"), "--format", "json"],
    ):
        code = cli.main(argv)
        found.append(
            (
                code,
                [
                    (
                        d["code"],
                        d["message"],
                        d["location"]["line"],
                        d["location"]["column"],
                    )
                    for d in json.loads(capsys.readouterr().out)["diagnostics"]
                ],
            )
        )
    assert found == [(1 if expected else 0, expected)] * 2


def test_a_legacy_flat_project_refuses_a_count_distinct_tuple(tmp_path, capsys):
    """A schema_version = 1 project has no `count_distinct` of several
    columns: PIE-S2334 at the call, with the schema_version = 2 remedy."""
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(
        _STRING_AGG_HEAD + "query q:\n    from orders\n    group by customer_id\n"
        "    select customer_id, n = count_distinct(status, status)\n"
    )
    assert cli.main(["check", "--project", str(tmp_path), "--format", "json"]) == 1
    assert [
        (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
        for d in json.loads(capsys.readouterr().out)["diagnostics"]
    ] == [
        (
            "PIE-S2334",
            "count_distinct(a, b, ...): a schema_version = 1 project has no "
            "count_distinct of several columns in the current syntax; set "
            "schema_version = 2 to check it.",
            15,
            29,
        )
    ]


_BAD_LIMIT = "Limit must be a static integer from 0 to 9223372036854775807"
_GROUPING_HEAD = """shape Item:
    id: Int
    label: Text
    qty: Int
source items: Item = postgres.table("items")
query q:
    from items
"""
_FLOAT_CAST = "Invalid cast from Float to Float: Float takes an Int or a Decimal"
_LABEL_SUM = (
    "Invalid operands for operator +: expected numeric operands; use `concat(...)` with "
    "`Text(n)` to join Text values"
)
_STAGED_SUM = aggregate_argument("sum")
_QUANTILE_FRACTION = (
    "Invalid arguments for aggregate quantile: q must be a number with a dot from "
    "0.0 to 1.0, or a `let` of one, such as quantile(x, 0.9)"
)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    group by label\n    select:\n        label\n        qty\n",
            [
                (
                    "PIE-S2318",
                    "Grouped projection is not a GROUP BY key: qty; add qty to `group by`, or select an aggregate of it, such as `max(qty)`",
                    11,
                    9,
                )
            ],
        ),
        (
            "    select:\n        id\n        n = count()\n",
            [
                (
                    "PIE-S2312",
                    "Aggregate projections cannot be mixed with non-aggregate "
                    "projections without GROUP BY; group by the other fields, or select only aggregates here and add the other columns in another query that reads this one with `from`",
                    10,
                    13,
                )
            ],
        ),
        (
            "    group by label\n    select:\n        label\n        n = count()\n"
            "    order by qty\n",
            [
                (
                    "PIE-S2321",
                    "Unsupported grouped ORDER BY item; expected a supported select "
                    "output name",
                    12,
                    14,
                )
            ],
        ),
        (
            "    select m = sum(label)\n",
            [
                (
                    "PIE-S2314",
                    "Aggregate function sum expects Int, Float, Decimal, or Duration field "
                    "argument, got Text",
                    8,
                    16,
                )
            ],
        ),
        (
            "    select m = max(qty % 1)\n",
            [
                (
                    "PIE-S2315",
                    aggregate_argument("max"),
                    8,
                    16,
                )
            ],
        ),
        (
            "    select m = stddev(label)\n",
            [
                (
                    "PIE-S2314",
                    "Aggregate function stddev expects Int or Float field "
                    "argument, got Text",
                    8,
                    16,
                )
            ],
        ),
        # Lane F: `stddev` takes no `let` name, in a project as in a file.
        (
            "    let w = qty\n    select m = stddev(w)\n",
            [
                (
                    "PIE-S2315",
                    aggregate_argument("stddev"),
                    9,
                    16,
                )
            ],
        ),
        # Nor do `variance`, `pvariance` and `pstdev`.
        (
            "    let w = qty\n    select m = pvariance(w)\n",
            [
                (
                    "PIE-S2315",
                    aggregate_argument("pvariance"),
                    9,
                    16,
                )
            ],
        ),
        # A `quantile` fraction that reads the name of no constant is reported at it.
        (
            "    let f = Float(qty)\n    select m = quantile(qty, f)\n",
            [("PIE-S2104", _QUANTILE_FRACTION, 9, 30)],
        ),
        (
            "    let f = Float(qty)\n    group by label\n    select:\n        label\n"
            "        m = quantile(qty, f + 0.0)\n",
            [("PIE-S2104", _QUANTILE_FRACTION, 12, 27)],
        ),
        (
            "    select m = max(count())\n",
            [("PIE-S2311", "Nested aggregate count() is not supported", 8, 20)],
        ),
        (
            "    group by qty\n    select:\n        qty\n        h = qty + 1\n",
            [
                (
                    "PIE-S2320",
                    "Grouped output without an aggregate is not supported yet",
                    8,
                    5,
                )
            ],
        ),
        (
            "    group by label\n    select:\n        label\n        n = count()\n"
            "    having qty > 1\n",
            [
                (
                    "PIE-S2325",
                    "Having reference must use select output name, not input "
                    "field: qty",
                    12,
                    12,
                )
            ],
        ),
        (
            '    select s = string_agg(qty, ",", order by qty)\n',
            [
                (
                    "PIE-S2104",
                    "Invalid arguments for aggregate string_agg: expected two Text "
                    "arguments",
                    8,
                    16,
                )
            ],
        ),
        (
            "    group by label\n    select:\n        label\n",
            [
                (
                    "PIE-S2320",
                    "Grouped output without an aggregate is not supported yet",
                    8,
                    5,
                )
            ],
        ),
        (
            "    group by label\n    select:\n        label\n        n = count()\n"
            "    having count(qty) > 1\n",
            [],
        ),
        (
            "    group by label\n    select:\n        label\n        n = count()\n"
            "    having n\n",
            [
                (
                    "PIE-S2202",
                    "Expected Bool expression in having clause; a condition is a test: write `n != 0`",
                    12,
                    12,
                )
            ],
        ),
        (
            "    group by label\n    select:\n        label\n        n = count()\n"
            '    having n > "x"\n',
            [
                (
                    "PIE-S2105",
                    "Invalid operands for operator >: expected comparable operands, "
                    "got Int and Text; compare a number with a number, such as an "
                    "unquoted literal",
                    12,
                    12,
                )
            ],
        ),
        (
            # A selected window result is a grouped ORDER BY key; only the
            # other error is reported.
            "    group by label\n    select:\n        label\n        qty\n"
            "        n = count()\n        w = rank() window(order by n)\n"
            "    order by w\n",
            [
                (
                    "PIE-S2318",
                    "Grouped projection is not a GROUP BY key: qty; add qty to `group by`, or select an aggregate of it, such as `max(qty)`",
                    11,
                    9,
                )
            ],
        ),
        (
            # A composed aggregate admits a window over the group's key too.
            "    group by label\n    select:\n        label\n"
            "        t = coalesce(sum(qty), 0)\n"
            "        w = rank() window(order by label)\n",
            [],
        ),
        (
            "    group by label\n    select:\n        label\n        t = sum(nosuch)\n",
            [("PIE-S2102", "Unknown field: nosuch", 11, 17)],
        ),
        (
            "    select t = max(items.nosuch)\n",
            [("PIE-S2102", "Unknown field: items.nosuch", 8, 20)],
        ),
        (
            "    group by nosuch\n    select n = count()\n",
            [("PIE-S2102", "Unknown field: nosuch", 8, 14)],
        ),
        (
            "    select t = sum(id, None)\n",
            [
                (
                    "PIE-S2309",
                    "Aggregate function sum expects 1 arguments, got 2",
                    8,
                    16,
                )
            ],
        ),
        (
            # Only the unknown field; its operand errors are not reported.
            "    select t = avg(nosuch - label)\n",
            [("PIE-S2102", "Unknown field: nosuch", 8, 20)],
        ),
        (
            "    select t = sum(qty) + nosuch\n",
            [("PIE-S2102", "Unknown field: nosuch", 8, 27)],
        ),
        (
            "    group by label\n    select:\n        label\n        n = count()\n"
            "    limit -1\n",
            [("PIE-S2307", _BAD_LIMIT, 12, 11)],
        ),
        (
            "    select n = count()\n    limit 9223372036854775808\n",
            [("PIE-S2307", _BAD_LIMIT, 9, 11)],
        ),
        (
            "    group by label\n    select:\n        label\n        qty\n"
            "        n = count()\n    limit -1\n",
            [
                (
                    "PIE-S2318",
                    "Grouped projection is not a GROUP BY key: qty; add qty to `group by`, or select an aggregate of it, such as `max(qty)`",
                    11,
                    9,
                ),
                ("PIE-S2307", _BAD_LIMIT, 13, 11),
            ],
        ),
        (
            # The relation reports its own error, not a PIE-S2333 beside it.
            "    group by label\n    select:\n        label\n        x = nosuch\n"
            "        n = count()\n",
            [("PIE-S2102", "Unknown field: nosuch", 11, 13)],
        ),
        (
            # A misspelled GROUP BY key that is also selected is reported
            # once, at the key.
            "    group by labl\n    select:\n        labl\n        n = count()\n",
            [("PIE-S2102", "Unknown field: labl; did you mean `label`?", 8, 14)],
        ),
        (
            # An error around an aggregate, whichever other error stands beside it.
            "    select a = Float(avg(qty)) / 2.0\n",
            [("PIE-S2105", _FLOAT_CAST, 8, 16)],
        ),
        (
            "    group by label\n    select label, a = Text(sum(qty / 2.0))\n",
            [("PIE-S2315", _STAGED_SUM, 9, 28)],
        ),
        (
            "    group by label\n    select label, a = round(Float(avg(qty)), 2)\n",
            [
                ("PIE-S2104", "Invalid arguments for function round", 9, 23),
                ("PIE-S2105", _FLOAT_CAST, 9, 29),
            ],
        ),
        (
            "    select a = median(Float(qty * 2)) + Float(max(label))\n",
            [
                (
                    "PIE-S2314",
                    "Aggregate function max expects Int, Float, Decimal, Date, Timestamp, Duration, or Instant field argument, got Text; write `first(label, order by label desc, ...)` (not on MySQL); the order has to end in a unique key",
                    8,
                    47,
                )
            ],
        ),
        (
            "    select a = nosuch(sum(qty))\n",
            [("PIE-S2103", "Unknown function: nosuch", 8, 16)],
        ),
        (
            # That of its own argument is one error, at the call.
            "    select a = stddev(Float(Float(qty)))\n",
            [
                (
                    "PIE-S2315",
                    "Aggregate function stddev takes a field or `Float(...)`; no "
                    "conversion from Float to Float exists, and no stddev of it exists yet",
                    8,
                    16,
                )
            ],
        ),
        # An error inside a direct call that is not refused itself: a test of the group, a joined
        # text, a wrong number of arguments; and beside a refusal of one argument.
        (
            "    select a = any(o.label + o.qty > 1 for o in group), b = count()\n",
            [("PIE-S2105", _LABEL_SUM, 8, 20)],
        ),
        (
            "    group by label\n    select label, a = all(nosuch(o.qty) > 1 for o in group)\n",
            [("PIE-S2103", "Unknown function: nosuch", 9, 27)],
        ),
        (
            '    select a = string_agg(Text(Float(qty)), ",", order by id)\n',
            [
                (
                    "PIE-S2105",
                    "Invalid cast from Float to Text: only Int-to-Text conversion is supported; `Text(n)` writes an Int only; select another value and let your program write it",
                    8,
                    27,
                )
            ],
        ),
        (
            "    select a = median(Float(Float(qty)), 0.5), b = max(label)\n",
            [
                ("PIE-S2105", _FLOAT_CAST, 8, 23),
                (
                    "PIE-S2314",
                    "Aggregate function max expects Int, Float, Decimal, Date, Timestamp, Duration, or Instant field argument, got Text; write `first(label, order by label desc, ...)` (not on MySQL); the order has to end in a unique key",
                    8,
                    52,
                ),
            ],
        ),
        (
            "    select a = any(o.nope > o.label + o.qty for o in group)\n",
            [
                ("PIE-S2102", "Unknown field: nope", 8, 20),
                ("PIE-S2105", _LABEL_SUM, 8, 29),
            ],
        ),
    ],
    ids=[
        "non_key",
        "mixed",
        "grouped_order",
        "argument_type",
        "argument_expression",
        "stddev_argument_type",
        "stddev_let_argument",
        "pvariance_let_argument",
        "quantile_let_fraction",
        "quantile_grouped_let_fraction_expression",
        "nested",
        "grouped_expression",
        "having_input_field",
        "string_agg_types",
        "no_aggregate",
        "having_aggregate",
        "having_not_bool",
        "having_operands",
        "window_order_key",
        "window_beside_a_composition",
        "aggregate_unknown_field",
        "aggregate_qualified_unknown_field",
        "unknown_group_key",
        "aggregate_arity",
        "aggregate_unknown_operand",
        "aggregate_composition_unknown",
        "grouped_limit",
        "aggregate_limit_range",
        "grouped_error_and_limit",
        "grouped_select_unknown",
        "selected_unknown_group_key",
        "cast_around",
        "argument_in_a_cast",
        "cast_in_a_call",
        "cast_beside_an_argument",
        "unknown_function_around",
        "cast_in_an_argument",
        "operator_in_a_group_test",
        "unknown_function_in_a_group_test",
        "cast_in_a_joined_text",
        "cast_in_a_call_of_two",
        "operator_beside_an_unknown_field",
    ],
)
def test_project_check_reports_grouping_errors_without_joins_as_a_file_does(
    tmp_path, capsys, body, expected
):
    # A relation without JOIN inputs reports each aggregate and grouping error
    # at its call or item, as a single file does and as one with JOIN inputs
    # does; before, a bare PIE-S2333 at the query.
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(_GROUPING_HEAD + body)
    found = []
    for argv in (
        ["check", "--project", str(tmp_path), "--format", "json"],
        ["check", str(tmp_path / "main.pietto"), "--format", "json"],
    ):
        code = cli.main(argv)
        found.append(
            (
                code,
                [
                    (
                        d["code"],
                        d["message"],
                        d["location"]["line"],
                        d["location"]["column"],
                    )
                    for d in json.loads(capsys.readouterr().out)["diagnostics"]
                ],
            )
        )
    assert found == [(1 if expected else 0, expected)] * 2


def test_project_check_names_an_aggregate_field_argument_by_its_declared_type(
    tmp_path, capsys
):
    # A single file names the alias a field is declared with; the project
    # row holds the type it expands to, and the message keeps the alias.
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(
        "type Whatever = Any\ntype Blob = Bytes\nshape Order:\n"
        "    anything: Whatever\n    raw: Blob\n    plain: Json\n"
        'source orders: Order = postgres.table("orders")\n'
        "table counted:\n    from orders\n    select:\n"
        "        n = count(anything)\n        u = count_distinct(raw)\n"
        "        m = max(plain)\n"
    )
    found = []
    for argv in (
        ["check", "--project", str(tmp_path), "--format", "json"],
        ["check", str(tmp_path / "main.pietto"), "--format", "json"],
    ):
        assert cli.main(argv) == 1
        found.append(
            [
                (d["code"], d["message"].rpartition(", got ")[2])
                for d in json.loads(capsys.readouterr().out)["diagnostics"]
            ]
        )
    assert (
        found
        == [
            [
                ("PIE-S2314", "Whatever (Any)"),
                ("PIE-S2314", "Blob (Bytes)"),
                ("PIE-S2314", "Json"),
            ]
        ]
        * 2
    )


def test_a_decimal_alias_argument_names_its_precision_as_a_single_file_does(
    tmp_path, capsys
):
    # The alias with the type its definition writes, also over JOIN rows, through a
    # `let` name bound to the field and with the alias declared in another module.
    from pietto import cli

    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (root / "money.pietto").write_text(
        "export type Money\ntype Money = Decimal(15, 2)\n"
    )
    body = (
        "shape Order:\n    id: Int\n    segment: Text\n    total: Money\n"
        "    order_key = unique(id)\n"
        'source orders: Order = postgres.table("orders")\n'
        "query plain:\n    from orders\n    group by segment\n"
        "    select segment, m = stddev(total)\n"
        "query joined:\n    from orders\n    let o = orders\n"
        "    inner join o on o.id == orders.id\n    group by o.segment\n"
        "    select segment = o.segment, m = stddev(orders.total)\n"
        "query spread:\n    from orders\n    group by segment\n"
        "    select segment, q = variance(total)\n"
        "query named:\n    from orders\n    let t = total\n    group by segment\n"
        "    select segment, m = stddev(t)\n"
        "query named_spread:\n    from orders\n    let t = orders.total\n"
        "    let u = t\n    group by segment\n    select segment, q = variance(u)\n"
    )
    (root / "main.pietto").write_text('from "money.pietto" import type Money\n' + body)
    single = tmp_path / "main.pietto"
    single.write_text("type Money = Decimal(15, 2)\n" + body)
    found = []
    for argv in (
        ["check", "--project", str(root), "--format", "json"],
        ["check", str(single), "--format", "json"],
    ):
        assert cli.main(argv) == 1
        found.append(
            [
                (d["code"], d["message"].rpartition(", got ")[2])
                for d in json.loads(capsys.readouterr().out)["diagnostics"]
            ]
        )
    hints = [
        f"Money (Decimal(15, 2)); compute it in Float with `{call})`"
        for call in (
            "stddev(Float(total)",
            "stddev(Float(orders.total)",
            "variance(Float(total)",
            "stddev(Float(t)",
            "variance(Float(u)",
        )
    ]
    assert found == [[("PIE-S2314", hint) for hint in hints]] * 2


def _project_and_file_diagnostics(root, capsys, schema_version, body):
    from pietto import cli

    (root / "pietto.toml").write_text(
        f'schema_version = {schema_version}\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (root / "main.pietto").write_text(_GROUPING_HEAD + body)
    found = []
    for argv in (
        ["check", "--project", str(root), "--format", "json"],
        ["check", str(root / "main.pietto"), "--format", "json"],
    ):
        code = cli.main(argv)
        found.append(
            (
                code,
                [
                    (
                        d["code"],
                        d["message"],
                        d["location"]["line"],
                        d["location"]["column"],
                        d["suggestion"],
                    )
                    for d in json.loads(capsys.readouterr().out)["diagnostics"]
                ],
            )
        )
    return found


_CONDITIONAL = (
    "    select:\n        label\n"
    "        n = sum(1 for o in group if o.qty > 1)\n"
    '        s = sum(o.qty for o in group if o.label == "a" or o.id > 2)\n'
)


@pytest.mark.parametrize(
    "body",
    (
        "    group by label\n" + _CONDITIONAL + "    having n > 0\n    order by s\n",
        "    select:\n        n = sum(1 for o in group if o.qty > 1)\n"
        "        s = sum(o.qty for o in group if o.id > 2)\n",
    ),
    ids=("grouped", "no_group_by"),
)
def test_a_schema_version_2_project_checks_the_conditional_count_and_sum(
    tmp_path, capsys, body
):
    """As in a single file, a project admits the conditional count and sum of
    a group, grouped or with no GROUP BY."""
    assert _project_and_file_diagnostics(tmp_path, capsys, 2, body) == [(0, [])] * 2


def test_a_schema_version_1_project_has_no_generator(tmp_path, capsys):
    hint = "set schema_version = 2 to check it"
    message = (
        "sum(... for ...): a schema_version = 1 project has no generator in the "
        f"current syntax; {hint}"
    )
    assert _project_and_file_diagnostics(
        tmp_path, capsys, 1, "    group by label\n" + _CONDITIONAL
    ) == [
        (
            1,
            [
                ("PIE-S2334", message, 11, 13, hint),
                ("PIE-S2334", message, 12, 13, hint),
            ],
        ),
        (0, []),
    ]


@pytest.mark.parametrize(
    ("item", "expected"),
    (
        (
            "s = sum(o.label for o in group if o.qty > 1)",
            (
                "PIE-S2314",
                "Aggregate function sum of a generator adds an Int field of o, "
                "got Text",
                13,
                None,
            ),
        ),
        (
            "s = sum(1 for o in group if o.qty)",
            (
                "PIE-S2202",
                "Expected Bool expression in generator test; a condition is a test: write "
                "`o.qty != 0`",
                37,
                "a condition is a test: write `o.qty != 0`",
            ),
        ),
        (
            "s = sum(1 for o in group if o.nope)",
            ("PIE-S2102", "Unknown field: nope", 37, None),
        ),
        (
            "s = sum(1 for o in group if o.label > 1)",
            (
                "PIE-S2105",
                "Invalid operands for operator >: expected comparable operands, got "
                "Text and Int; compare a Text with a Text, such as a quoted literal",
                37,
                "compare a Text with a Text, such as a quoted literal",
            ),
        ),
        (
            "s = sum(o.qty for o in group if o.label == None)",
            (
                "PIE-S2105",
                "Invalid operands for operator ==: comparison with null is never "
                "true; write `is None` instead",
                41,
                None,
            ),
        ),
        (
            # The aggregate's own error is the item's only one.
            "s = sum(o.label for o in group if o.label > 1)",
            (
                "PIE-S2314",
                "Aggregate function sum of a generator adds an Int field of o, "
                "got Text",
                13,
                None,
            ),
        ),
        (
            "s = sum(1 for o in items if o.qty > 1)",
            (
                "PIE-S2334",
                "Generator over items in sum: items is the whole relation, not "
                "this group; for this group's rows write `for o in group`",
                28,
                "for this group's rows write `for o in group`",
            ),
        ),
        (
            "s = sum(1 for o in group if qty > 1)",
            (
                "PIE-S2334",
                "Generator reads qty outside its member; write `o.qty`",
                37,
                "write `o.qty`",
            ),
        ),
        (
            # In a group an unknown source is a misspelled `group`, never a
            # row's collected list.
            "s = sum(1 for o in grp if o.qty > 1)",
            (
                "PIE-S2301",
                "Unknown or unavailable generator source: grp; for this "
                "group's rows write `for o in group`",
                28,
                "for this group's rows write `for o in group`",
            ),
        ),
    ),
    ids=(
        "text_body",
        "int_test",
        "unknown_field",
        "test_operator",
        "test_none_comparison",
        "text_body_and_test_operator",
        "whole_relation",
        "bare_read",
        "unknown_source",
    ),
)
def test_a_project_refuses_a_generator_as_a_single_file_does(
    tmp_path, capsys, item, expected
):
    code, message, column, hint = expected
    body = f"    group by label\n    select:\n        label\n        {item}\n"
    assert (
        _project_and_file_diagnostics(tmp_path, capsys, 2, body)
        == [(1, [(code, message, 11, column, hint)])] * 2
    )


@pytest.mark.parametrize(
    ("items", "expected"),
    (
        (
            "        s = sum(1 for o in group if o.label > 1)\n        t = sum(label)\n"
            "        u = sum(o.qty for o in group if not o.label)\n",
            [("PIE-S2105", 11), ("PIE-S2314", 12), ("PIE-S2105", 13)],
        ),
        (
            # An aggregate's unknown field before the test, an aggregate's
            # own error after it.
            "        t = sum(nope)\n        s = sum(1 for o in group if o.label > 1)\n"
            "        u = sum(label)\n",
            [("PIE-S2102", 11), ("PIE-S2105", 12), ("PIE-S2314", 13)],
        ),
    ),
    ids=("tests_around_an_aggregate", "unknown_field_before_a_test"),
)
def test_a_project_reports_generator_test_errors_in_source_order(
    tmp_path, capsys, items, expected
):
    body = "    group by label\n    select:\n        label\n" + items
    project, single = _project_and_file_diagnostics(tmp_path, capsys, 2, body)
    assert project == single
    assert [(code, line) for code, _, line, _, _ in project[1]] == expected


_TEST_HINT = "compare a Text with a Text, such as a quoted literal"
_TEST_OPERATOR = (
    "PIE-S2105",
    "Invalid operands for operator >: expected comparable operands, got Text and "
    "Int; " + _TEST_HINT,
)


@pytest.mark.parametrize(
    ("body", "line"),
    (
        (
            "    let q2 = qty * 2\n    group by label\n    select:\n        label\n"
            "        m = sum(q2)\n        n = sum(1 for o in group if o.label > 1)\n",
            13,
        ),
        (
            "    let q2 = qty * 2\n    select:\n        m = sum(q2)\n"
            "        n = sum(1 for o in group if o.label > 1)\n",
            11,
        ),
        (
            "    let big = qty > 1\n    group by big\n    select:\n        k = count()\n"
            "        n = sum(1 for o in group if o.label > 1)\n",
            12,
        ),
    ),
    ids=("let_in_select", "let_without_group_by", "computed_let_key"),
)
def test_a_generator_test_error_is_reported_whatever_the_relation_reads(
    tmp_path, capsys, body, line
):
    """A relation that reads a let still reports its generator test's error at
    the test, not PIE-S2333; a single file reports it too."""
    expected = (*_TEST_OPERATOR, line, 37, _TEST_HINT)
    project, single = _project_and_file_diagnostics(tmp_path, capsys, 2, body)
    assert project == (1, [expected])
    assert expected in single[1]
    valid = body.replace("o.label > 1", "o.qty > 1")
    assert _project_and_file_diagnostics(tmp_path, capsys, 2, valid)[0] == (0, [])


_LET_Q2 = "    let q2 = qty * 2\n"
_SUM_Q2 = "    group by label\n    select:\n        label\n        m = sum(q2)\n"
_REFUSED_W = "    group by label\n    select:\n        label\n        w = count()\n"
_FAILING_TEST = "        n = sum(1 for o in group if o.label > 1)\n"


@pytest.mark.parametrize(
    ("body", "codes"),
    (
        (_LET_Q2 + _SUM_Q2 + "        c = count(nope)\n", ["PIE-S2102"]),
        (
            _LET_Q2 + _SUM_Q2 + "        c = sum(nope)\n" + _FAILING_TEST,
            ["PIE-S2102", "PIE-S2105"],
        ),
        (
            _LET_Q2
            + _SUM_Q2
            + "        s = sum(o.nope for o in group if o.label > 1)\n",
            ["PIE-S2102", "PIE-S2105"],
        ),
        (_LET_Q2 + _SUM_Q2 + "        c = sum(label)\n", ["PIE-S2314"]),
        (
            _LET_Q2
            + "    select:\n        m = sum(q2)\n"
            + _FAILING_TEST
            + "    limit -1\n",
            ["PIE-S2105", "PIE-S2307"],
        ),
        (
            _LET_Q2 + "    group by nope\n    select:\n        m = sum(q2)\n",
            ["PIE-S2102"],
        ),
        (_LET_Q2 + _SUM_Q2 + "    order by nope\n", ["PIE-S2321"]),
        (_LET_Q2 + _SUM_Q2 + "    having nope > 1\n", ["PIE-S2324"]),
        # A computed or aliased `let` GROUP BY key is read as its value too.
        (
            "    let big = qty > 1\n    group by big\n    select:\n"
            "        k = count()\n        c = sum(nope)\n" + _FAILING_TEST,
            ["PIE-S2102", "PIE-S2105"],
        ),
        (
            "    let k = label\n    group by k\n    select:\n        m = count()\n"
            "    having nope > 1\n",
            ["PIE-S2324"],
        ),
        # Beside a let/projection name conflict, a read of the refused `let`
        # is not reported again; another `let` keeps its own type.
        ("    let w = qty\n" + _REFUSED_W + "        m = stddev(w)\n", ["PIE-S2329"]),
        (
            "    let w = qty\n    select:\n        w = count()\n"
            "        m = variance(w)\n",
            ["PIE-S2329"],
        ),
        (
            "    let w = qty\n" + _REFUSED_W + "        m = quantile(w, 0.5)\n",
            ["PIE-S2329"],
        ),
        (
            "    let w = qty + 1\n"
            + _REFUSED_W
            + "        m = count_distinct(w, id)\n",
            ["PIE-S2329"],
        ),
        (
            "    let k = qty\n    let w = id\n" + _REFUSED_W + "        m = sum(k)\n",
            ["PIE-S2329"],
        ),
        (
            "    let k = label\n    let w = id\n" + _REFUSED_W + "        m = sum(k)\n",
            ["PIE-S2329", "PIE-S2314"],
        ),
        # A `let` with an error of its own reports that error alone.
        (
            "    let v = nosuch\n    group by label\n    select:\n        label\n"
            "        m = stddev(v)\n",
            ["PIE-S2102"],
        ),
        # The relation's errors come in source order, with or without a `let`.
        (
            "    group by label\n    select:\n        label\n        t = sum(nope)\n"
            "        u = sum(label)\n",
            ["PIE-S2102", "PIE-S2314"],
        ),
        (
            _LET_Q2 + _SUM_Q2 + "        t = sum(nope)\n        u = sum(label)\n",
            ["PIE-S2102", "PIE-S2314"],
        ),
        # A `let` name of a type that `min` and `max` refuse is read as its
        # value, with or without GROUP BY.
        ("    let k = label\n    select:\n        m = max(k)\n", ["PIE-S2314"]),
        (
            "    let b = qty > 1\n    group by label\n    select:\n        label\n"
            "        m = min(b)\n",
            ["PIE-S2314"],
        ),
        (
            "    let k = lower(label)\n    select:\n        m = max(k)\n",
            ["PIE-S2314"],
        ),
        # A refused aggregate in `round` is the error, with no PIE-S2104.
        (
            "    group by label\n    select:\n        label\n"
            "        m = round(avg(label), 2)\n",
            ["PIE-S2314"],
        ),
        (
            "    group by label\n    select:\n        label\n"
            "        m = round(avg(qty), 2) if count() > 1 else 0\n",
            ["PIE-S2104"],
        ),
        ("    where round(avg(qty), 2) > 1\n    select:\n        id\n", ["PIE-S2308"]),
        # A `let` name in an aggregate's expression argument is read as its
        # value, as in a single file (before: the bare PIE-S2333).
        (
            "    let k = label\n"
            + _REFUSED_W.replace("w = count()", "m = count(k + 1)"),
            ["PIE-S2315"],
        ),
        (
            _LET_Q2
            + _REFUSED_W.replace("w = count()", "m = sum(q2 + 1)")
            + "        c = sum(nope)\n",
            ["PIE-S2102"],
        ),
        (_LET_Q2 + _REFUSED_W.replace("w = count()", "m = min(q2 % 1)"), ["PIE-S2315"]),
        # A grouped `let` that renames the key's field, selected or projected,
        # which a file reads as that key (H3 (4)).
        (
            "    let k = qty\n    group by k\n    select:\n        k\n"
            "        m = count()\n        c = sum(nope)\n",
            ["PIE-S2102"],
        ),
        (
            "    let k = qty\n    group by qty\n    select:\n        x = k\n"
            "        m = count()\n        c = sum(nope)\n",
            ["PIE-S2102"],
        ),
        (
            "    let k = qty\n    group by label\n    select:\n        label\n"
            "        m = max(k)\n        c = sum(nope)\n",
            ["PIE-S2102"],
        ),
    ),
    ids=(
        "count_unknown_field",
        "sum_unknown_field_beside_a_test",
        "generator_unknown_member",
        "sum_of_text",
        "limit_without_group_by",
        "group_key_unknown_field",
        "grouped_order_key",
        "having_unknown_output",
        "computed_let_key",
        "aliased_let_key",
        "stddev_of_a_refused_let",
        "variance_of_a_refused_let",
        "quantile_of_a_refused_let",
        "count_distinct_of_a_refused_let",
        "sum_beside_a_refused_let",
        "sum_of_text_beside_a_refused_let",
        "stddev_of_a_failing_let",
        "source_order",
        "source_order_beside_a_let",
        "max_of_a_text_let",
        "min_of_a_bool_let",
        "max_of_a_computed_text_let",
        "round_of_a_refused_argument",
        "round_in_a_conditional",
        "round_in_where",
        "expression_argument",
        "expression_argument_beside_an_error",
        "min_expression_argument",
        "selected_let_key",
        "projected_let_of_a_field_key",
        "max_of_a_let_beside_an_error",
    ),
)
def test_a_relation_with_aggregates_reports_what_a_file_does(
    tmp_path, capsys, body, codes
):
    """A relation with aggregates, also one that reads a `let` name, reports
    the single file's diagnostics in its order, not the bare PIE-S2333."""
    project, single = _project_and_file_diagnostics(tmp_path, capsys, 2, body)
    assert project == single
    assert [row[0] for row in project[1]] == codes


_BY_LABEL = "    group by label\n    select:\n        label\n"
_NOPE = "        c = sum(nope)\n"


@pytest.mark.parametrize(
    "body",
    (
        # A grouped `let` name selected or projected that is no key, which a
        # file refuses (PIE-S2329, PIE-S2102).
        "    let k = qty\n    group by label\n    select:\n        k\n"
        "        m = count()\n" + _NOPE,
        "    let k = qty\n    group by label\n    select:\n        x = k\n"
        "        m = count()\n" + _NOPE,
    ),
    ids=(
        "selected_non_key_let",
        "projected_non_key_let",
    ),
)
def test_a_grouped_let_that_is_no_key_is_the_error_that_a_file_reports_first(
    tmp_path, capsys, body
):
    """The error of the aggregate beside it follows once this one is repaired."""
    project, single = _project_and_file_diagnostics(tmp_path, capsys, 2, body)
    assert project[1] == single[1][:1]
    assert "k is not a GROUP BY key" in project[1][0][1]


@pytest.mark.parametrize("schema_version", (1, 2))
@pytest.mark.parametrize(
    ("body", "codes"),
    (
        ("    select:\n        m = round(nosuch, 2)\n", ["PIE-S2102"]),
        (
            "    let bad = nosuch + 1\n    select:\n        m = round(bad, 2)\n",
            ["PIE-S2102"],
        ),
        (_BY_LABEL + "        m = round(sum(nosuch), 2)\n", ["PIE-S2102"]),
        # A value of unknown type with no error of its own keeps PIE-S2104.
        ("    select:\n        m = round(None, 2)\n", ["PIE-S2104"]),
        ("    let n = None\n    select:\n        m = round(n, 2)\n", ["PIE-S2104"]),
    ),
    ids=(
        "unknown_name",
        "let_with_an_error",
        "aggregate_of_an_unknown_name",
        "null",
        "let_of_null",
    ),
)
def test_round_of_a_missing_name_reports_its_error_alone(
    tmp_path, capsys, schema_version, body, codes
):
    """`round` adds no bare PIE-S2104 to a name that is no field, directly,
    through a `let` with an error of its own or in an aggregate, as in a
    single file."""
    project, single = _project_and_file_diagnostics(
        tmp_path, capsys, schema_version, body
    )
    assert project == single
    assert [row[0] for row in project[1]] == codes


def test_a_generator_test_error_is_reported_beside_a_parameter(tmp_path, capsys):
    """A query parameter read in HAVING, which a single file has not, leaves the
    test's own error to the project."""
    from pietto import cli

    body = (
        "query q(lim: Int):\n    from items\n    group by label\n    select:\n"
        "        label\n        n = sum(1 for o in group if o.label > 1)\n"
        "    having n > lim\n"
    )
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    for test, expected in (
        ("o.label > 1", (1, [(*_TEST_OPERATOR, 11, 37)])),
        ("o.qty > 1", (0, [])),
    ):
        (tmp_path / "main.pietto").write_text(
            _GROUPING_HEAD.partition("query q:\n")[0]
            + body.replace("o.label > 1", test)
        )
        code = cli.main(["check", "--project", str(tmp_path), "--format", "json"])
        found = [
            (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
            for d in json.loads(capsys.readouterr().out)["diagnostics"]
        ]
        assert (code, found) == expected


def test_a_project_refuses_a_group_test_over_join_rows_with_a_hint(tmp_path, capsys):
    hint = "join in one query, then group it in another that reads it with `from`"
    body = (
        "    let other = items\n    inner join other on other.id == items.id\n"
        "    group by items.label\n    select:\n        label = items.label\n"
        "        n = any(o.qty > 1 for o in group)\n"
    )
    assert (
        _project_and_file_diagnostics(tmp_path, capsys, 2, body)
        == [
            (
                1,
                [
                    (
                        "PIE-S2334",
                        "any(... for o in group ...) over JOIN rows is not available "
                        f"yet; {hint}",
                        13,
                        13,
                        hint,
                    )
                ],
            )
        ]
        * 2
    )


_BEFORE_GROUPS = (
    "a group's rows exist only after `group by`; test a row's own fields directly"
)


@pytest.mark.parametrize(
    ("body", "expected", "hint"),
    (
        (
            "    where any(o.qty > 1 for o in group)\n    select id\n",
            ("PIE-S2301", "Unknown relation: group", 8, 11),
            _BEFORE_GROUPS,
        ),
        (
            "    group by label\n    select label, n = count()\n"
            "    having any(o.qty > 1 for o in group)\n",
            ("PIE-S2334", "ANY is not supported in this context", 10, 12),
            "select `has_paid = any(o.paid for o in group)` and read `has_paid` in "
            "`having` or `order by`",
        ),
        (
            "    group by label\n    select label, n = count()\n"
            "    order by all(o.qty > 1 for o in group)\n",
            (
                "PIE-S2308",
                "Aggregate all() is not allowed in order by; use it only as a direct "
                "aliased select projection; select `all_paid = all(o.paid for o in "
                "group)` and read `all_paid` in `having` or `order by`",
                10,
                14,
            ),
            "select `all_paid = all(o.paid for o in group)` and read `all_paid` in "
            "`having` or `order by`",
        ),
        (
            "    select id\n    qualify any(o.qty > 1 for o in group)\n",
            ("PIE-S2334", "ANY is not supported in this context", 9, 13),
            None,
        ),
    ),
    ids=("where", "having", "order_by_all", "qualify"),
)
def test_a_project_any_over_group_outside_a_select_item_says_where_it_goes(
    tmp_path, capsys, body, expected, hint
):
    """A project keeps its own text and span and, as a single file, says that
    a group exists only after GROUP BY, or that a later clause reads the
    selected test."""
    project, single_file = _project_and_file_diagnostics(tmp_path, capsys, 2, body)
    assert project == (1, [(*expected, hint)])
    assert [item[-1] for item in single_file[1]] == [hint]


_GROUP_TESTS = (
    "    select:\n        label\n"
    "        a = all(o.qty > 1 for o in group)\n"
    '        b = any(o.label == "a" or o.id > 2 for o in group)\n'
)


@pytest.mark.parametrize(
    "body",
    (
        "    group by label\n" + _GROUP_TESTS + "    having a or b\n    order by b\n",
        "    select:\n        a = all(o.qty > 1 for o in group)\n"
        "        b = any(o.id > 2 for o in group)\n",
        "    group by label\n"
        + _GROUP_TESTS
        + "        w = rank() window(order by label)\n",
    ),
    ids=("grouped", "no_group_by", "beside_a_window"),
)
def test_a_schema_version_2_project_checks_the_test_of_a_group(tmp_path, capsys, body):
    assert _project_and_file_diagnostics(tmp_path, capsys, 2, body) == [(0, [])] * 2


def test_a_schema_version_1_project_has_no_test_of_a_group(tmp_path, capsys):
    hint = "set schema_version = 2 to check it"
    assert _project_and_file_diagnostics(
        tmp_path, capsys, 1, "    group by label\n" + _GROUP_TESTS
    ) == [
        (
            1,
            [
                (
                    "PIE-S2334",
                    f"{name}(... for ...): a schema_version = 1 project has no "
                    f"generator in the current syntax; {hint}",
                    line,
                    13,
                    hint,
                )
                for name, line in (("all", 11), ("any", 12))
            ],
        ),
        (0, []),
    ]


@pytest.mark.parametrize(
    ("item", "expected"),
    (
        (
            "a = all(o.qty for o in group)",
            (
                "PIE-S2202",
                "Expected Bool expression in ALL predicate",
                17,
                "write the body as a test, such as `o.qty > 0`",
            ),
        ),
        (
            "a = any(o.label for o in group)",
            (
                "PIE-S2202",
                "Expected Bool expression in ANY predicate",
                17,
                "write the body as a test, such as a comparison",
            ),
        ),
        (
            "a = all(o.qty > 1 for o in group if o.id > 2)",
            (
                "PIE-S2334",
                "all takes its test in the body; count the exceptions: `n = sum(1 "
                "for o in group if q and not p)`, then `having n == 0`",
                13,
                "count the exceptions: `n = sum(1 for o in group if q and not p)`, "
                "then `having n == 0`",
            ),
        ),
        (
            "a = all(o.qty > 1 for o in items)",
            (
                "PIE-S2334",
                "Generator over items in all: items is the whole relation, not this "
                "group; for this group's rows write `for o in group`; all over a "
                "whole relation is not available",
                36,
                "for this group's rows write `for o in group`; all over a whole "
                "relation is not available",
            ),
        ),
        (
            "a = any(qty > 1 for o in group)",
            (
                "PIE-S2334",
                "Generator reads qty outside its member; write `o.qty`",
                17,
                "write `o.qty`",
            ),
        ),
        (
            "a = any(missing(o.qty) for o in group)",
            ("PIE-S2103", "Unknown function: missing", 17, None),
        ),
    ),
    ids=("all_int", "any_text", "all_if", "whole_relation", "bare_read", "unknown"),
)
def test_a_project_refuses_a_test_of_a_group_as_a_single_file_does(
    tmp_path, capsys, item, expected
):
    code, message, column, hint = expected
    body = f"    group by label\n    select:\n        label\n        {item}\n"
    assert (
        _project_and_file_diagnostics(tmp_path, capsys, 2, body)
        == [(1, [(code, message, 11, column, hint)])] * 2
    )


def test_a_project_refuses_a_test_of_a_group_over_a_let_named_group(tmp_path, capsys):
    hint = "rename the let group to read this group's rows"
    body = (
        "    let group = items\n    group by label\n    select:\n        label\n"
        "        b = any(o.qty > 1 for o in group)\n"
    )
    assert (
        _project_and_file_diagnostics(tmp_path, capsys, 2, body)
        == [
            (
                1,
                [
                    (
                        "PIE-S2334",
                        "Generator over group in any: group is the let group, not "
                        f"this group; {hint}",
                        12,
                        36,
                        hint,
                    )
                ],
            )
        ]
        * 2
    )


@pytest.mark.parametrize(
    "lets",
    (
        "    let k = id + 1\n    group by k\n",
        "    let k = qty * 2\n    group by label\n",
    ),
    ids=("computed_key", "row_let"),
)
def test_a_generator_test_reads_no_let(tmp_path, capsys, lets):
    """An aggregate argument reads a let only as the whole argument, a computed
    GROUP BY key included, and `o.k` is no member field: the hint writes the
    let's expression over member fields, which is admitted."""
    hint = "write the let's expression over fields of o, such as `o.f`"
    body = "    select:\n        n = sum(1 for o in group if k > 2)\n"
    assert (
        _project_and_file_diagnostics(tmp_path, capsys, 2, lets + body)
        == [
            (
                1,
                [
                    (
                        "PIE-S2334",
                        f"Generator reads the let k outside its member; {hint}",
                        11,
                        37,
                        hint,
                    )
                ],
            )
        ]
        * 2
    )
    written = "    select:\n        n = sum(1 for o in group if o.id + 1 > 2)\n"
    assert _project_and_file_diagnostics(
        tmp_path, capsys, 2, "    let k = id + 1\n    group by k\n" + written
    )[0] == (0, [])
