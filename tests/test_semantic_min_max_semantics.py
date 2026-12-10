from __future__ import annotations

import pytest

from _pietto_semantic_expressions import Analysis, ValueFacts, analysis

SOURCE_PREFIX = (
    "shape Order:\n"
    "    status: Text\n"
    "    active: Bool\n"
    "    amount: Int\n"
    "    score: Float\n"
    "    price: Decimal\n"
    "    order_date: Date | None\n"
    "    created_at: Timestamp\n"
    "    raw: Bytes\n"
    "    payload: Json\n"
    "    id: UUID\n"
    "    anything: Any | None\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize("relation_kind", ["table", "query"])
def test_no_group_direct_aliased_min_max_int_projections_are_accepted(
    relation_kind: str,
) -> None:
    result = analysis(
        SOURCE_PREFIX + f"{relation_kind} order_extremes:\n"
        "    from orders\n"
        "    select:\n"
        "        smallest_amount = min(amount)\n"
        "        largest_amount = max(amount)\n"
    )
    schema = result.schema()

    assert _errors(result) == []
    assert list(schema) == ["smallest_amount", "largest_amount"]
    _assert_field(schema["smallest_amount"], "Int", "nullable")
    _assert_field(schema["largest_amount"], "Int", "nullable")
    for name in schema:
        _assert_field_like_value(schema[name], result.projection(name))


def test_no_group_min_max_accept_date_and_timestamp_arguments() -> None:
    result = analysis(
        SOURCE_PREFIX + "table order_time_extremes:\n"
        "    from orders\n"
        "    select:\n"
        "        first_order_date = min(order_date)\n"
        "        latest_created_at = max(created_at)\n"
    )
    schema = result.schema()

    assert _errors(result) == []
    _assert_field(
        schema["first_order_date"],
        "Date",
        "nullable",
    )
    _assert_field(
        schema["latest_created_at"],
        "Timestamp",
        "nullable",
    )


def test_qualified_min_max_field_arguments_are_accepted() -> None:
    result = analysis(
        SOURCE_PREFIX + "table order_extremes:\n"
        "    from orders\n"
        "    select:\n"
        "        first_order_date = min(orders.order_date)\n"
        "        highest_score = max(orders.score)\n"
    )
    schema = result.schema()

    assert _errors(result) == []
    _assert_field(
        schema["first_order_date"],
        "Date",
        "nullable",
    )
    _assert_field(schema["highest_score"], "Float", "nullable")


def test_grouped_min_max_projections_are_accepted() -> None:
    result = analysis(
        SOURCE_PREFIX + "table grouped_order_extremes:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        smallest_amount = min(amount)\n"
        "        latest_created_at = max(created_at)\n"
    )
    schema = result.schema()

    assert _errors(result) == []
    assert list(schema) == [
        "status",
        "smallest_amount",
        "latest_created_at",
    ]
    _assert_field(schema["status"], "Text", "non_null")
    _assert_field(schema["smallest_amount"], "Int", "nullable")
    _assert_field(
        schema["latest_created_at"],
        "Timestamp",
        "nullable",
    )


@pytest.mark.parametrize(
    ("function_name", "field_name", "actual_type"),
    [
        ("min", "status", "Text"),
        ("max", "active", "Bool"),
        ("max", "raw", "Bytes"),
        ("min", "payload", "Json"),
        ("max", "id", "UUID"),
        ("min", "anything", "Any"),
    ],
)
def test_min_max_reject_unsupported_direct_field_argument_types(
    function_name: str,
    field_name: str,
    actual_type: str,
) -> None:
    result = analysis(
        SOURCE_PREFIX + "table order_extremes:\n"
        "    from orders\n"
        "    select:\n"
        f"        value = {function_name}({field_name})\n"
    )

    hint = (
        f"; for a test of the group write `any(o.{field_name} for o in group)`"
        if actual_type == "Bool"
        else ""
    )
    assert _errors(result) == [
        (
            "PIE-S2314",
            f"Aggregate function {function_name} expects Int, Float, Decimal, "
            f"Date, or Timestamp field argument, got {actual_type}{hint}",
        )
    ]


@pytest.mark.parametrize(
    ("projection", "expected"),
    [
        (
            "value = min()",
            ("PIE-S2309", "Aggregate function min expects 1 arguments, got 0"),
        ),
        (
            "value = max(amount, score, amount)",
            (
                "PIE-S2309",
                "Aggregate function max expects 1 arguments, got 3; for more "
                "values, nest two-argument calls: max(a, max(b, c))",
            ),
        ),
        (
            "value = min(amount + amount)",
            (
                "PIE-S2315",
                "Aggregate function min requires a direct field argument; "
                "expression arguments are not supported yet",
            ),
        ),
        (
            "value = min(max(amount))",
            ("PIE-S2311", "Nested aggregate max() is not supported"),
        ),
        (
            "min(amount)",
            ("PIE-S2313", "Aggregate min() projection requires an explicit alias"),
        ),
        (
            "value = min(amount) if True else 1",
            (
                "PIE-S2310",
                "Aggregate composition requires scalar calls or arithmetic over direct aggregates, group keys and literals; invalid composition around min(); select the min() under a name in one query, then compute with that name in another that reads it with `from`",
            ),
        ),
        (
            "value = lower(min(amount))",
            (
                "PIE-S2104",
                "Invalid argument type for function lower at position 1: expected Text, got Int",
            ),
        ),
    ],
)
def test_min_max_invalid_projection_shapes_use_existing_aggregate_diagnostics(
    projection: str,
    expected: tuple[str, str],
) -> None:
    result = analysis(
        SOURCE_PREFIX + "table order_extremes:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [expected]


def test_projection_alias_is_not_a_min_max_argument() -> None:
    result = analysis(
        SOURCE_PREFIX + "table order_extremes:\n"
        "    from orders\n"
        "    select:\n"
        "        subtotal = amount + amount\n"
        "        smallest_subtotal = min(subtotal)\n"
    )
    field = result.schema()["smallest_subtotal"]

    assert _errors(result) == [("PIE-S2102", "Unknown field: subtotal")]
    assert field.resolved_type.kind == "unknown"
    assert field.nullability == "unknown"


_DIRECT_FIELD_ONLY = (
    "requires a direct field argument; expression arguments are not supported yet"
)
_TEXT_EXTREMUM = (
    "expects Int, Float, Decimal, Date, or Timestamp field argument, got Text"
)


@pytest.mark.parametrize(
    ("binding", "projection", "grouped", "expected"),
    (
        pytest.param("w = amount", "o = max(w)", False, [], id="field_value"),
        pytest.param("w = amount * 2", "o = min(w)", False, [], id="numeric_value"),
        pytest.param("w = 3", "o = max(w)", False, [], id="literal_value"),
        pytest.param("w = order_date", "o = max(w)", False, [], id="date_value"),
        pytest.param("w = created_at", "o = min(w)", False, [], id="timestamp_value"),
        pytest.param(
            "w = None",
            "o = max(w)",
            False,
            [("PIE-S2315", 18, 13, f"Aggregate function max {_DIRECT_FIELD_ONLY}")],
            id="none_value",
        ),
        pytest.param(
            "w = amount",
            "o = max(not w)",
            False,
            [("PIE-S2315", 18, 13, f"Aggregate function max {_DIRECT_FIELD_ONLY}")],
            id="inside_an_expression",
        ),
        pytest.param(
            "w = amount",
            "o = min(w + 1)",
            False,
            [("PIE-S2315", 18, 13, f"Aggregate function min {_DIRECT_FIELD_ONLY}")],
            id="arithmetic",
        ),
        pytest.param(
            "w = status",
            "o = max(w)",
            False,
            [("PIE-S2314", 18, 13, f"Aggregate function max {_TEXT_EXTREMUM}")],
            id="unsupported_type",
        ),
        pytest.param(
            "w = lower(status)",
            "o = min(w)",
            False,
            [("PIE-S2314", 18, 13, f"Aggregate function min {_TEXT_EXTREMUM}")],
            id="computed_unsupported_type",
        ),
        pytest.param(
            "w = None",
            "o = max(w)",
            False,
            [("PIE-S2315", 18, 13, f"Aggregate function max {_DIRECT_FIELD_ONLY}")],
            id="null",
        ),
        pytest.param(
            "w = nosuch",
            "o = max(w)",
            False,
            [("PIE-S2102", 16, 13, "Unknown field: nosuch")],
            id="binding_error_alone",
        ),
        pytest.param(
            "w = w",
            "o = max(w)",
            False,
            [("PIE-S2330", 16, 13, "Let binding cannot reference itself: w")],
            id="cyclic_binding_error_alone",
        ),
        pytest.param("w = score", "o = max(w)", True, [], id="grouped"),
        pytest.param("w = order_date", "o = max(w)", True, [], id="grouped_date"),
        pytest.param(
            "w = None",
            "o = max(w)",
            True,
            [("PIE-S2315", 21, 13, f"Aggregate function max {_DIRECT_FIELD_ONLY}")],
            id="grouped_none",
        ),
    ),
)
def test_single_file_min_max_argument_reading_a_let_name_reports_its_value_written_in(
    binding: str,
    projection: str,
    grouped: bool,
    expected: list[tuple[str, int, int, str]],
) -> None:
    """A single file keeps the direct-field surface of `min` and `max`, so a
    `let` name in their argument is no direct field (PIE-S2315), except a
    whole argument that is a name of an `Int`, `Float`, `Decimal`, `Date` or
    `Timestamp` value, which it accepts as a project does (PL.48 (3)), also
    `max(w)` with `w = 3` though `max(3)` is PIE-S2315; otherwise the
    argument is checked as the binding's value written in its place:
    `max(w)` with `w = status` is PIE-S2314 as `max(status)` is, and a
    binding with an error of its own reports only that error. Before:
    PIE-S2102 `Unknown field: w` at the name, and then PIE-S2315 for each
    numeric, `Date` or `Timestamp` `let` name too."""

    result = analysis(
        SOURCE_PREFIX + "table order_extremes:\n"
        "    from orders\n"
        f"    let {binding}\n"
        + (
            "    group by:\n        status\n    select:\n        status\n"
            if grouped
            else "    select:\n"
        )
        + f"        {projection}\n"
    )

    assert [
        (d.code, d.location.line, d.location.column, d.message)
        for d in result.diagnostics
    ] == expected


def test_single_file_min_max_reads_a_let_name_by_the_shape_of_its_input_row() -> None:
    """Over a known input row, a min/max LET read is PIE-S2315 even when its
    value is a field of unknown type. Over an unknown input row, each local
    LET name is PIE-S2102. The direct field read `max(z)` stays accepted even
    when the field's type is unknown."""

    result = analysis(
        SOURCE_PREFIX + 'source raw = postgres.table("raw")\n'
        "table shapeless:\n"
        "    from raw\n"
        "    let w = 3\n"
        "    let v = x\n"
        "    select:\n        o = max(w)\n        p = min(v)\n"
        "table untyped:\n"
        "    from orders\n"
        "    select:\n        status\n        z = None\n"
        "table untyped_through_let:\n"
        "    from untyped\n"
        "    let w = z\n"
        "    select:\n        o = max(w)\n        p = max(z)\n"
    )

    assert [
        (d.code, d.location.line, d.location.column, d.message)
        for d in result.diagnostics
    ] == [
        ("PIE-S2303", 14, 1, "Source raw has no bound shape; row schema is unknown"),
        ("PIE-S2102", 20, 17, "Unknown field: w"),
        ("PIE-S2102", 21, 17, "Unknown field: v"),
        (
            "PIE-S2385",
            26,
            13,
            "Single-file SQL emission is unavailable because `z` is an untyped "
            "all-None output that another relation reads; this warning does not "
            "change check's exit status, but emit-sql will refuse this relation.",
        ),
        ("PIE-S2315", 31, 13, f"Aggregate function max {_DIRECT_FIELD_ONLY}"),
    ]


def test_single_file_grouped_window_input_reads_min_max_of_a_let_name_as_its_schema() -> (
    None
):
    """A grouped single-file window reads the `min` of a `let` name as the
    output schema does: of a numeric or `Date` one accepted, as
    `min(amount)` is (PL.48 (3)), and of a `None` one refused, so a relation
    reading it reports what it reports over `min(amount + 1)` written in
    place. Before: PIE-S2102 for the name and for `w0`; then PIE-S2103 in
    place of the `w0` PIE-S2102; then the numeric and `Date` ones refused
    too."""

    def diagnostics(
        let_clause: str, argument: str
    ) -> list[tuple[str, int | None, int | None, str]]:
        result = analysis(
            SOURCE_PREFIX + "table t1:\n"
            "    from orders\n"
            f"{let_clause}"
            "    group by:\n        status\n"
            "    select:\n"
            "        status\n"
            f"        a1 = min({argument})\n"
            "        w0 = rank() window(order by status)\n"
            "table t2:\n"
            "    from t1\n"
            "    select:\n"
            "        a1\n"
            "        r1 = percent_rank() window(partition by w0 order by a1 desc)\n"
        )
        return [
            (d.code, d.location.line, d.location.column, d.message)
            for d in result.diagnostics
        ]

    refused = f"Aggregate function min {_DIRECT_FIELD_ONLY}"
    assert (
        diagnostics("    let k2 = amount + 1\n", "k2")
        == diagnostics("    let k2 = order_date\n", "k2")
        == diagnostics("", "amount")
        == []
    )
    assert diagnostics("    let k2 = None\n", "k2") == [
        ("PIE-S2315", 21, 14, refused),
        ("PIE-S2102", 27, 49, "Unknown field: w0"),
    ]
    assert diagnostics("", "amount + 1") == [
        ("PIE-S2315", 20, 14, refused),
        ("PIE-S2102", 26, 49, "Unknown field: w0"),
    ]


def test_min_max_in_invalid_context_is_rejected() -> None:
    result = analysis(
        SOURCE_PREFIX + "table order_extremes:\n"
        "    from orders\n"
        "    where min(amount) > 0\n"
        "    select:\n"
        "        amount\n"
    )

    assert _errors(result) == [
        (
            "PIE-S2308",
            "Aggregate min() is not allowed in where clause; "
            "use it only as a direct aliased select projection",
        )
    ]


def test_invalid_min_max_projection_aliases_keep_unknown_schema() -> None:
    result = analysis(
        SOURCE_PREFIX + "table order_extremes:\n"
        "    from orders\n"
        "    select:\n"
        "        value = max(status)\n"
    )
    field = result.schema()["value"]

    assert _errors(result) == [
        (
            "PIE-S2314",
            "Aggregate function max expects Int, Float, Decimal, Date, or "
            "Timestamp field argument, got Text",
        )
    ]
    assert field.resolved_type.kind == "unknown"
    assert field.nullability == "unknown"


def test_count_sum_and_avg_semantics_remain_unchanged() -> None:
    result = analysis(
        SOURCE_PREFIX + "table order_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        total = count()\n"
        "        amount_total = sum(amount)\n"
        "        average_score = avg(score)\n"
    )
    schema = result.schema()

    assert _errors(result) == []
    _assert_field(schema["total"], "Int", "non_null")
    _assert_field(schema["amount_total"], "Int", "nullable")
    _assert_field(schema["average_score"], "Float", "nullable")


def test_min_max_results_are_nullable_same_logical_type() -> None:
    result = analysis(
        "shape Row:\n"
        "    amount: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "table extrema:\n"
        "    from rows\n"
        "    select:\n"
        "        smallest = min(amount)\n"
        "        largest = max(amount)\n"
    )
    schema = result.schema()

    assert result.diagnostics == ()
    for name in ("smallest", "largest"):
        assert schema[name].resolved_type.name == "Int"
        assert schema[name].nullability == "nullable"


def _errors(result: Analysis) -> list[tuple[str, str]]:
    return [
        (diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]


def _assert_field(
    field: ValueFacts,
    expected_type: str,
    expected_nullability: str,
) -> None:
    assert getattr(field, "resolved_type").kind == "builtin"
    assert getattr(field, "resolved_type").name == expected_type
    assert getattr(field, "nullability") == expected_nullability


def _assert_field_like_value(field: ValueFacts, value_type: ValueFacts) -> None:
    assert (
        getattr(field, "resolved_type").name
        == getattr(
            value_type,
            "resolved_type",
        ).name
    )
    assert getattr(field, "nullability") == getattr(value_type, "nullability")
