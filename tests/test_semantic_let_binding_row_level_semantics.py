from __future__ import annotations

import pytest

from _pietto_semantic_expressions import Analysis, analysis, diagnostics


SOURCE_PREFIX = (
    "shape Order:\n"
    "    id: Int\n"
    "    amount: Int\n"
    "    tax: Int | None\n"
    "    status: Text\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize("keyword", ["table", "query"])
def test_valid_table_and_query_let_validate_row_scope_and_succeed(
    keyword: str,
) -> None:
    semantic = _analyze_relation(
        f"{keyword} enriched_orders:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    where gross > 0\n"
        "    select:\n"
        "        gross_value = gross\n"
        "    order by:\n"
        "        gross\n"
    )

    # WHERE and ORDER BY read the binding too; a WHERE that is no Bool is an error.
    assert semantic.diagnostics == ()
    assert _value_type_name(semantic, "gross_value") == "Int"


def test_source_qualified_input_fields_work_inside_let_expression() -> None:
    semantic = _analyze_relation(
        "query enriched_orders:\n"
        "    from orders\n"
        "    let gross = orders.amount + orders.tax\n"
        "    select:\n"
        "        gross_value = gross\n"
    )

    assert semantic.diagnostics == ()
    assert _value_type_name(semantic, "gross_value") == "Int"


def test_function_calls_and_earlier_let_references_type_in_binding_order() -> None:
    semantic = _analyze_relation(
        "query enriched_orders:\n"
        "    from orders\n"
        "    let normalized = lower(trim(status))\n"
        "    let status_len = len(normalized)\n"
        "    select:\n"
        "        normalized_value = normalized\n"
        "        status_length = status_len\n"
    )

    assert semantic.diagnostics == ()
    assert _value_type_name(semantic, "normalized_value") == "Text"
    assert _value_type_name(semantic, "status_length") == "Int"


def test_unary_binary_comparison_and_is_null_value_types_are_preserved() -> None:
    semantic = _analyze_relation(
        "query enriched_orders:\n"
        "    from orders\n"
        "    let negative = -amount\n"
        "    let gross = amount + tax\n"
        "    let is_large = gross > 10\n"
        "    let tax_missing = tax is None\n"
        "    select:\n"
        "        negative_value = negative\n"
        "        gross_value = gross\n"
        "        large_value = is_large\n"
        "        missing_value = tax_missing\n"
    )

    assert semantic.diagnostics == ()
    assert _value_type_name(semantic, "negative_value") == "Int"
    assert _value_type_name(semantic, "gross_value") == "Int"
    assert _value_type_name(semantic, "large_value") == "Bool"
    assert _value_type_name(semantic, "missing_value") == "Bool"


@pytest.mark.parametrize(
    ("body", "expected_code"),
    [
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    let gross = amount - tax\n"
            "    select:\n"
            "        amount\n",
            # The query's local names are checked first.
            "PIE-S2604",
        ),
        (
            "    from orders\n    let amount = tax\n    select:\n        amount\n",
            "PIE-S2329",
        ),
        (
            "    from orders\n    let orders = amount\n    select:\n        amount\n",
            "PIE-S2329",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        gross = amount\n",
            "PIE-S2329",
        ),
        (
            "    from orders\n"
            "    let gross = net + tax\n"
            "    let net = amount\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
        ),
        (
            "    from orders\n"
            "    let gross = amount if True else net\n"
            "    let net = amount\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
        ),
        (
            "    from orders\n"
            "    let gross = amount in (net,)\n"
            "    let net = amount\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
        ),
        (
            "    from orders\n"
            "    let gross = Float(net)\n"
            "    let net = amount\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
        ),
        (
            "    from orders\n"
            "    let gross = gross + tax\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
        ),
        (
            "    from orders\n"
            "    let gross = net\n"
            "    let net = gross\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
        ),
        (
            "    from orders\n"
            "    let gross = sum(amount)\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2308",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    let net = orders.gross\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2102",
        ),
        (
            "    from orders\n"
            "    let flagged = total > 0\n"
            "    select:\n"
            "        total = amount\n",
            "PIE-S2102",
        ),
    ],
)
def test_invalid_let_binding_cases_fail_closed(
    body: str,
    expected_code: str,
) -> None:
    semantic = _analyze_relation("query enriched_orders:\n" + body)

    codes = _error_codes(semantic)
    assert expected_code in codes


@pytest.mark.parametrize(
    "body",
    [
        # Before: `gross` selected alone was the refused output; it is now
        # the binding's own output (see the test below), so another value
        # takes the name.
        (
            "    let gross = amount + tax\n"
            "    where gross > 0\n"
            "    select:\n"
            "        id\n"
            "        gross = amount\n"
            "        twice = gross * 2\n"
            "    order by:\n"
            "        gross asc\n"
        ),
        (
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
            "        gross\n"
            "        n = count()\n"
        ),
        # Before: each window read below also reported PIE-S2102, and
        # `gross` selected alone was the refused output.
        (
            "    let gross = amount + tax\n"
            "    let w = window(partition by gross order by id)\n"
            "    select:\n"
            "        id\n"
            "        gross = amount\n"
            "        p = row_number() window(partition by gross order by id)\n"
            "        o = row_number() window(order by gross)\n"
            "        f = first_value(gross) window(order by id)\n"
            "        v = lag(gross) window(order by id)\n"
            "        d = lag(id, 1, gross) window(order by id)\n"
            "        n = row_number() window w\n"
        ),
    ],
)
def test_reads_of_a_refused_let_name_report_only_the_refusal(body: str) -> None:
    source = "query enriched_orders:\n    from orders\n" + body
    semantic = _analyze_relation(source)

    # In the grouped body `gross` is selected by its own name but no key.
    hint = "; gross is not a GROUP BY key" if "group by" in body else ""
    assert [(d.code, d.message) for d in semantic.diagnostics] == [
        ("PIE-S2329", "Let binding conflicts with projection output name: gross" + hint)
    ]
    location = semantic.diagnostics[0].location
    assert (location.line, location.column) == _position(
        source, "let gross = amount + tax"
    )


def test_a_let_name_selected_alone_is_the_binding_output() -> None:
    """Without GROUP BY, a `let` name selected alone is an output of the
    binding's value that WHERE, later outputs and ORDER BY read (before:
    PIE-S2329 `Let binding conflicts with projection output name: gross`)."""
    semantic = _analyze_relation(
        "query enriched_orders:\n    from orders\n"
        "    let gross = amount + tax\n"
        "    where gross > 0\n"
        "    select:\n"
        "        id\n"
        "        gross\n"
        "        twice = gross * 2\n"
        "    order by:\n"
        "        gross asc\n"
    )

    assert semantic.diagnostics == ()
    schema = semantic.schema()
    assert list(schema) == ["id", "gross", "twice"]
    assert schema["gross"].resolved_type.name == "Int"
    assert _value_type_name(semantic, "gross") == "Int"


def _let_chain(count: int, step: str) -> str:
    lines = [
        f"    let v{i} = {step.format(previous=f'v{i - 1}')}" for i in range(1, count)
    ]
    return "\n".join(("    let v0 = amount", *lines)) + "\n"


@pytest.mark.parametrize(
    ("count", "step", "select", "culprit", "limit"),
    [
        # One level for the `+` and one for each let substitution.
        (384, "{previous} + 1", "y = v383", None, None),
        (385, "{previous} + 1", "y = v384", "v384", "768 nested levels"),
        (500, "{previous} + 1", "y = v499", "v384", "768 nested levels"),
        # Emission inlines only what a relation expression reads.
        (500, "{previous} + 1", "y = v100", None, None),
        # A plain alias adds no operator, but each substitution is a level.
        (767, "{previous}", "y = v766", None, None),
        (1000, "{previous}", "y = v999", "v767", "768 nested levels"),
        # A function call counts three levels.
        (192, "coalesce({previous}, 0)", "y = v191", None, None),
        (193, "coalesce({previous}, 0)", "y = v192", "v192", "768 nested levels"),
        (16, "{previous} + {previous}", "y = v15", None, None),
        (17, "{previous} + {previous}", "y = v16", "v16", "100000 expression nodes"),
        (24, "{previous} + {previous}", "y = v23", "v16", "100000 expression nodes"),
        (16, "{previous} + {previous}", "y = v15 + v15", "", "100000 expression nodes"),
    ],
)
def test_let_inline_expansion_is_bounded_on_read_paths(
    count: int, step: str, select: str, culprit: str | None, limit: str | None
) -> None:
    source = (
        "query chained:\n    from orders\n"
        + _let_chain(count, step)
        + f"    select:\n        {select}\n"
    )
    semantic = _analyze_relation(source)

    messages = [(d.code, d.message) for d in semantic.diagnostics]
    if culprit is None:
        assert messages == []
        return
    suffix = f" (first at let binding {culprit})" if culprit else ""
    assert messages == [
        (
            "PIE-S2328",
            "Expression exceeds the single-file let inline expansion limit of "
            f"{limit} after inlining the let bindings it reads{suffix}",
        )
    ]
    location = semantic.diagnostics[0].location
    assert (location.line, location.column) == _position(source, select[4:])


@pytest.mark.parametrize(
    ("count", "test", "culprits"),
    [
        (13, "v{0} and v{0}", None),
        # The first test that is too long is told, not each one that reads it.
        (14, "v{0} and v{0}", [""]),
        (40, "v{0} and v{0}", [""]),
        # A test is a query of its own, whose nesting the server limits.
        (330, "v{0}", None),
    ],
)
def test_let_inline_expansion_counts_the_test_of_an_any(
    count: int, test: str, culprits: list[str] | None
) -> None:
    # Before, no `any(...)` counted: `check` accepted the query, and emission
    # wrote each binding again for each read, with 18 of them out of memory.
    lets = "".join(
        f"    let v{k} = any(o.id == 1 and {test.format(k - 1)} for o in others)\n"
        for k in range(1, count + 1)
    )
    source = (
        'source others: Order = postgres.table("others")\n\n'
        "query chained:\n    from orders\n    let v0 = amount > 0\n"
        + lets
        + f"    select id, x = v{count}\n"
    )
    semantic = _analyze_relation(source)

    assert [(d.code, d.message) for d in semantic.diagnostics] == [
        (
            "PIE-S2328",
            "Expression exceeds the single-file let inline expansion limit of "
            "100000 expression nodes after inlining the let bindings it reads"
            + (f" (first at let binding {culprit})" if culprit else ""),
        )
        for culprit in culprits or ()
    ]


def test_each_any_that_is_too_long_by_itself_has_its_error() -> None:
    lets = _let_chain(17, "{previous} + {previous}")
    source = (
        'source others: Order = postgres.table("others")\n\n'
        f"query chained:\n    from orders\n{lets}"
        "    let first = any(o.id == v16 for o in others)\n"
        "    let second = any(o.id == v16 + 1 for o in others)\n"
        "    let third = any(o.id == 1 and first and second for o in others)\n"
        "    select id, first, third, last = v16, "
        "own = any(o.id == v16 and third for o in others)\n"
    )
    semantic = _analyze_relation(source)

    assert [(d.code, d.location.line) for d in semantic.diagnostics] == [
        ("PIE-S2328", _position(source, text)[0])
        for text in ("o.id == v16 for", "o.id == v16 + 1", "last = v16")
    ]


@pytest.mark.parametrize("count", [61, 62, 63, 64, 127, 200])
def test_let_inline_expansion_count_does_not_wrap(count: int) -> None:
    # Each binding reads the one before twice, so the inlined size doubles
    # and passes 2**63 at the 62nd. A count that wrapped below the limit let
    # `check` accept the query, and emission then ran out of memory.
    lets = "".join(
        f"    let v{k} = v{k - 1} and v{k - 1}\n" for k in range(1, count + 1)
    )
    source = (
        "query chained:\n    from orders\n    let v0 = amount > 0\n"
        + lets
        + f"    where v{count}\n    select:\n        id\n"
    )
    semantic = _analyze_relation(source)

    assert [(d.code, d.message) for d in semantic.diagnostics] == [
        (
            "PIE-S2328",
            "Expression exceeds the single-file let inline expansion limit of "
            "100000 expression nodes after inlining the let bindings it reads "
            "(first at let binding v15)",
        )
    ]
    location = semantic.diagnostics[0].location
    assert (location.line, location.column) == _position(
        source, f"v{count}\n    select"
    )


@pytest.mark.parametrize("read", ["last", "first"])
def test_let_inline_expansion_count_does_not_wrap_in_a_def_argument(read: str) -> None:
    # When a def argument reads a binding, a second walk writes every binding
    # and adds up the counts of its reads. That sum passed 2**63 too, also when
    # the argument read only the first binding of the chain. A build with
    # overflow checks stopped there; the crate's test holds that case.
    count = 62
    lets = "".join(
        f"    let v{k} = v{k - 1} and v{k - 1}\n" for k in range(1, count + 1)
    )
    name = f"v{count}" if read == "last" else "v0"
    source = (
        "def keep(flag: Bool | None) -> Bool | None:\n    return flag\n\n"
        "query chained:\n    from orders\n    let v0 = amount > 0\n"
        + lets
        + f"    where keep({name})\n    select:\n        id\n"
    )
    semantic = _analyze_relation(source)

    found = [(d.code, d.message) for d in semantic.diagnostics]
    if read == "first":
        assert found == []
        return
    assert found == [
        (
            "PIE-S2328",
            "Expression exceeds the single-file let inline expansion limit of "
            "100000 expression nodes after inlining the let bindings it reads "
            "(first at let binding v15)",
        )
    ]
    location = semantic.diagnostics[0].location
    assert (location.line, location.column) == _position(source, f"{name})\n    select")


def test_let_inline_expansion_count_of_a_def_argument_does_not_pass_wrapped() -> None:
    # The second walk's count of v63 is 1 + (2**63 - 1) + (2**63 - 1). Wrapped,
    # it is below the limit, and the NULL argument was then checked as written:
    # `PIE-S2395` came after `PIE-S2328`, or alone.
    lets = "".join(f"    let v{k} = v{k - 1} + v{k - 1}\n" for k in range(1, 64))
    source = (
        "def keep(flag: Int) -> Bool:\n    return flag > 0\n\n"
        "query chained:\n    from orders\n    let v0 = None\n"
        + lets
        + "    where keep(v63)\n    select:\n        id\n"
    )
    semantic = _analyze_relation(source)

    assert [(d.code, d.message) for d in semantic.diagnostics] == [
        (
            "PIE-S2328",
            "Expression exceeds the single-file let inline expansion limit of "
            "100000 expression nodes after inlining the let bindings it reads "
            "(first at let binding v16)",
        )
    ]


def test_qualify_reads_let_bindings_under_the_existing_expansion_limit() -> None:
    source = (
        "query chained:\n    from orders\n"
        + _let_chain(17, "{previous} + {previous}")
        + "    select:\n        rn = row_number() window(order by id)\n"
        + "    qualify:\n        lag(v16) window(order by id) > 0\n"
    )
    semantic = _analyze_relation(source)

    diagnostic = next(item for item in semantic.diagnostics if item.code == "PIE-S2328")
    assert diagnostic.message == (
        "Expression exceeds the single-file let inline expansion limit of "
        "100000 expression nodes after inlining the let bindings it reads "
        "(first at let binding v16)"
    )
    assert diagnostic.location.line == _position(source, "lag(v16)")[0]


@pytest.mark.parametrize("ones", [314, 315])
def test_an_aggregate_argument_reads_bindings_inlined_up_to_the_limit(
    ones: int,
) -> None:
    # Before, checking the inlined argument met Python's recursion limit near
    # 495 levels, so `check` refused it with PIE-S2006 while text `emit-sql`,
    # one frame shallower, could still write SQL for it.
    terms = " + ".join(["amount"] * 449)
    source = (
        "query totals:\n    from orders\n"
        f"    let v0 = {terms}\n    let v1 = v0{' + 1' * ones}\n"
        "    group by:\n        status\n"
        "    select:\n        status\n        total = sum(v1)\n"
    )
    semantic = _analyze_relation(source)
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in semantic.diagnostics
    ] == (
        []
        if ones == 314
        else [
            (
                "PIE-S2328",
                "Expression exceeds the single-file let inline expansion limit "
                "of 768 nested levels after inlining the let bindings it reads",
                *_position(source, "sum(v1)"),
            )
        ]
    )


def test_let_inline_expansion_names_a_binding_past_the_limit_by_itself() -> None:
    # A binding that reads no other one passes the node limit by itself: 5264
    # arguments of 19 nodes each.
    chain = " + ".join(["amount"] * 10)
    found = diagnostics(
        SOURCE_PREFIX + "query chained:\n    from orders\n"
        f"    let c = coalesce({', '.join([chain] * 5264)})\n"
        "    let d = c + 1\n"
        "    select:\n        y = d\n"
    )

    # Before: the message named d, which is past the limit only because it
    # reads c.
    assert [(d.code, d.message) for d in found] == [
        (
            "PIE-S2328",
            "Expression exceeds the single-file let inline expansion limit of "
            "100000 expression nodes after inlining the let bindings it reads "
            "(first at let binding c)",
        )
    ]


@pytest.mark.parametrize(
    ("body", "expected_code"),
    [
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        gross\n"
            "    select:\n"
            "        status\n"
            "        total_amount = sum(amount)\n",
            "PIE-S2318",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        total_amount = min(gross % 1)\n",
            "PIE-S2315",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total_amount = sum(amount)\n"
            "    having:\n"
            "        gross > 0\n",
            "PIE-S2324",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total_amount = sum(amount)\n"
            "    order by:\n"
            "        gross\n",
            "PIE-S2321",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        amount\n"
            "    limit gross\n",
            "PIE-S2307",
        ),
    ],
)
def test_non_row_level_consumers_do_not_see_let_names(
    body: str,
    expected_code: str,
) -> None:
    semantic = _analyze_relation("query enriched_orders:\n" + body)

    codes = _error_codes(semantic)
    assert expected_code in codes


def test_a_let_name_bound_through_null_is_typed_as_its_value_written_there() -> None:
    """A `let` name whose value is `None` takes its type from where it is
    read, as `None` does, so each binding and read has the type and errors
    of its value written by hand, at their own positions (before: `j`, `c`
    and every read of them were unknown and none of these was reported)."""
    semantic = _analyze_relation(
        "table t:\n    from orders\n    let k = None\n"
        "    let j = coalesce(k, 1)\n    let d = len(j) + len(j)\n"
        '    let c = status if k else "x"\n    select:\n        v = lower(j)\n'
        "        w = c == 1\n        q = j / 2\n"
    )
    len_of_int = (
        "Invalid argument type for function len at position 1: expected Text, got Int"
    )
    assert _errors(semantic) == [
        ("PIE-S2104", 11, 13, len_of_int),
        ("PIE-S2104", 11, 22, len_of_int),
        (
            "PIE-S2104",
            14,
            13,
            "Invalid argument type for function lower at position 1: "
            "expected Text, got Int",
        ),
        (
            "PIE-S2105",
            15,
            13,
            "Invalid operands for operator ==: expected comparable operands, got Text and Int; compare a Text with a Text, such as a quoted literal",
        ),
        # `q` divides two Int values, so it warns that it truncates.
        (
            "PIE-S2106",
            16,
            13,
            "`/` of two Int values truncates in SQL (`7 / 2` is 3, not 3.5); "
            "write `Float(x) / y`, or `Decimal(x) / y` except on SQLite, for a fractional result",
        ),
    ]
    # `q`'s PIE-S2106 above reads `j` as Int; explain prints no types with errors.


def test_a_let_name_over_an_unknown_row_is_typed_as_its_binding() -> None:
    """Over a source without a shape, a `let` name is read as its value, as
    emission inlines it, with the binding's type (before: unknown, so `-w`
    and `coalesce(w, 0)` passed and emission wrote them)."""
    semantic = _analyze_relation(
        'source raw = postgres.table("raw")\n'
        "table c:\n    from raw\n    let w = n is None\n    let u = 7\n"
        "    select:\n        id\n        o = -w\n        p = coalesce(w, 0)\n"
        "        q = u / 2\n"
    )
    assert _errors(semantic) == [
        ("PIE-S2303", 7, 1, "Source raw has no bound shape; row schema is unknown"),
        (
            "PIE-S2105",
            14,
            13,
            "Invalid operands for operator -: expected numeric operand",
        ),
        (
            "PIE-S2104",
            15,
            13,
            "Invalid argument types for function coalesce: "
            "expected same canonical type",
        ),
        # `q` divides two Int values, so it warns that it truncates.
        (
            "PIE-S2106",
            16,
            13,
            "`/` of two Int values truncates in SQL (`7 / 2` is 3, not 3.5); "
            "write `Float(x) / y`, or `Decimal(x) / y` except on SQLite, for a fractional result",
        ),
    ]
    # `q`'s PIE-S2106 above reads `u` as Int; explain prints no types with errors.


def test_a_cast_of_a_let_with_an_error_of_its_own_adds_nothing() -> None:
    """A cast whose operand reads a `let` binding with an error of its own is
    explained by that error, as the value written by hand in its place is
    (before: also PIE-S2105 `cast(unknown as ...)` at each cast). `Float(...)`
    is the one modern conversion; `cast(... as T)` is a parser refusal."""
    semantic = _analyze_relation(
        "table t:\n    from orders\n    let w = status like tax\n"
        "    let w2 = Float(w)\n    select:\n        o = Float(w)\n"
        "        f = Float(w2)\n"
    )
    assert _errors(semantic) == [
        (
            "PIE-S2105",
            9,
            13,
            "Invalid operands for operator like: expected Text operands",
        ),
    ]


def _analyze_relation(source: str) -> Analysis:
    return analysis(SOURCE_PREFIX + source)


def _position(source: str, text: str) -> tuple[int, int]:
    """Line and column of the last `text` in the analyzed source."""
    full = SOURCE_PREFIX + source
    index = full.rindex(text)
    return full.count("\n", 0, index) + 1, index - full.rfind("\n", 0, index)


def _errors(semantic: Analysis) -> list[tuple[str, int | None, int | None, str]]:
    return [
        (d.code, d.location.line, d.location.column, d.message)
        for d in semantic.diagnostics
    ]


def _error_codes(semantic: Analysis) -> list[str]:
    return [
        diagnostic.code
        for diagnostic in semantic.diagnostics
        if diagnostic.severity == "error"
    ]


def _value_type_name(semantic: Analysis, projection: str) -> str:
    value = semantic.projection(projection)
    assert value.kind == "known"
    return value.resolved_type.name
