from __future__ import annotations

from _pietto_semantic_expressions import diagnostics, expression_facts, value_facts


def test_unary_numeric_matrix_preserves_current_behavior() -> None:
    for field, type_name, nullability in (
        ("amount", "Int", "non_null"),
        ("optional_amount", "Int", "nullable"),
        ("score", "Float", "non_null"),
        ("weight", "Float", "nullable"),
        ("price", "Decimal", "non_null"),
        ("discount", "Decimal", "nullable"),
    ):
        for operator in ("+", "-"):
            value, diagnostics = expression_facts(operator + field)
            assert value.kind == "known"
            assert value.resolved_type.kind == "builtin"
            assert value.resolved_type.name == type_name
            assert value.nullability == nullability
            assert diagnostics == ()

    for operator in ("+", "-"):
        for field in ("status", "active"):
            value, diagnostics = expression_facts(operator + field)
            assert value.kind == "unknown"
            assert value.nullability == "unknown"
            detail = "expected numeric operand"
            assert diagnostics == (
                ("PIE-S2105", f"Invalid operands for operator {operator}: {detail}"),
            )
        value, diagnostics = expression_facts(operator + "None")
        assert value.kind == "unknown"
        # Check passes it; PostgreSQL cannot type `-NULL` (PIE-S2385).
        assert diagnostics == (
            (
                (
                    "PIE-S2385",
                    "Single-file SQL emission is unavailable because PostgreSQL "
                    "cannot type operator - when every operand is None; this "
                    "warning does not change check's exit status, but emit-sql "
                    "will refuse this relation.",
                ),
            )
            if operator == "-"
            else ()
        )


def test_binary_numeric_decimal_modulo_and_division_matrix_preserves_behavior() -> None:
    for left, right, type_name, operators in (
        ("amount", "tax", "Int", ("+", "-", "*")),
        ("score", "weight", "Float", ("+", "-", "*")),
        ("amount", "score", "Float", ("+", "-", "*")),
        ("score", "amount", "Float", ("+", "-", "*")),
        ("price", "discount", "Decimal", ("+", "-", "*")),
        ("price", "amount", "Decimal", ("+", "-", "*")),
        ("amount", "price", "Decimal", ("+", "-", "*")),
    ):
        for operator in operators:
            value, diagnostics = expression_facts(f"{left} {operator} {right}")
            assert value.kind == "known"
            assert value.resolved_type.kind == "builtin"
            assert value.resolved_type.name == type_name
            assert value.nullability == (
                "nullable" if right in ("weight", "discount") else "non_null"
            )
            assert diagnostics == ()

    for expression, type_name in (
        ("amount % tax", "Int"),
        ("price % discount", "Decimal"),
        ("price % amount", "Decimal"),
        ("amount % price", "Decimal"),
    ):
        value, diagnostics = expression_facts(expression)
        assert value.kind == "known"
        assert value.resolved_type.name == type_name
        assert value.nullability == "nullable"
        assert diagnostics == ()

    for expression, operator, detail in (
        ("score + price", "+", f"{_FLOAT_DECIMAL}; write score + Float(price)"),
        ("price - score", "-", f"{_DECIMAL_FLOAT}; write Float(price) - score"),
        ("price * score", "*", f"{_DECIMAL_FLOAT}; write Float(price) * score"),
        (
            "status + status",
            "+",
            "expected numeric operands; use `concat(...)` to join Text values",
        ),
        (
            "status + amount",
            "+",
            "expected numeric operands; use `concat(...)` with `Text(n)` to join "
            "Text values",
        ),
        (
            "amount + status",
            "+",
            "expected numeric operands; use `concat(...)` with `Text(n)` to join "
            "Text values",
        ),
        # A Decimal beside a Text is not a numeric pair.
        ("price * 2 + status", "+", "expected numeric operands"),
        ("status + price", "+", "expected numeric operands"),
        ("active * amount", "*", "expected numeric operands"),
        ("score % amount", "%", "expected Int operands"),
        ("amount % score", "%", "expected Int operands"),
        (
            "price % score",
            "%",
            _QUOTIENT_FLOAT.format("Decimal", "Float", "Float(price) % score"),
        ),
    ):
        value, diagnostics = expression_facts(expression)
        assert value.kind == "unknown"
        assert diagnostics == (
            ("PIE-S2105", f"Invalid operands for operator {operator}: {detail}"),
        )

    for left in ("amount", "score", "price", "status", "active"):
        for right in ("amount", "score", "price", "status", "active"):
            value, diagnostics = expression_facts(f"{left} / {right}")
            # By a field, which can be 0.
            assert value.nullability == (
                "nullable" if value.kind == "known" else "unknown"
            )
            if {left, right} <= {"amount", "score"}:
                # SQL division: Int / Int truncates to Int; a Float gives Float.
                assert value.kind == "known"
                assert value.resolved_type.name == (
                    "Int" if left == right == "amount" else "Float"
                )
                assert diagnostics == (
                    (_INT_DIVISION,) if left == right == "amount" else ()
                )
            elif {left, right} <= {"amount", "score", "price"}:
                # Exact Decimal division takes no Float.
                if "score" in (left, right):
                    names = (
                        ("Decimal", "Float", "Float(price) / score")
                        if left == "price"
                        else ("Float", "Decimal", "score / Float(price)")
                    )
                    detail = _QUOTIENT_FLOAT.format(*names)
                    assert value.kind == "unknown"
                    assert diagnostics == (
                        ("PIE-S2105", f"Invalid operands for operator /: {detail}"),
                    )
                else:
                    assert value.resolved_type.name == "Decimal"
                    assert [code for code, _ in diagnostics] == ["PIE-S2114"]
            else:
                assert value.kind == "unknown"
                assert diagnostics == (
                    (
                        "PIE-S2105",
                        "Invalid operands for operator /: expected numeric operands",
                    ),
                )


_DECIMAL_FLOAT = (
    "a Decimal does not mix with a Float in `+`, `-` or `*`, here Decimal and Float"
)
_FLOAT_DECIMAL = (
    "a Decimal does not mix with a Float in `+`, `-` or `*`, here Float and Decimal"
)
_QUOTIENT_FLOAT = (
    "a Decimal does not mix with a Float in `/` or `%`, here {} and {}; write {}"
)
_INT_DIVISION = (
    "PIE-S2106",
    "`/` of two Int values truncates in SQL (`7 / 2` is 3, not 3.5); "
    "write `Float(x) / y`, or `Decimal(x) / y` except on SQLite, for a fractional result",
)
_NONE_OPTION = (
    "PIE-S2107",
    "A `None` option never matches: SQL tests `x == None`, which is never true; "
    'to match None too, write `x == "a" or x is None`',
)
_NONE_NOT_IN_OPTION = (
    "PIE-S2107",
    "A `None` option makes `not in` never true: SQL tests `x != None`, which is "
    'never true; write `x != "a" and x is not None`',
)


def test_bool_operator_matrix_preserves_current_behavior() -> None:
    for operator in ("and", "or"):
        value, diagnostics = expression_facts(f"active {operator} active")
        assert value.kind == "known"
        assert value.resolved_type.name == "Bool"
        assert value.nullability == "non_null"
        assert diagnostics == ()
        for left, right in (("active", "amount"), ("amount", "active")):
            value, diagnostics = expression_facts(f"{left} {operator} {right}")
            assert value.kind == "unknown"
            assert diagnostics == (
                (
                    "PIE-S2105",
                    f"Invalid operands for operator {operator}: expected Bool operands; "
                    "a condition is a test: write `amount != 0` for `amount`",
                ),
            )
        for left, right in (
            ("active", "None"),
            ("None", "active"),
        ):
            value, diagnostics = expression_facts(f"{left} {operator} {right}")
            assert value.kind == "unknown"
            assert diagnostics == ()


def test_comparison_between_and_is_null_boundaries_preserve_behavior() -> None:
    for expression in (
        "amount == tax",
        "amount < score",
        "price >= amount",
        "price > score",
        'status == "x"',
        "active != active",
        "order_date <= created_at",
        'created_at >= "2024-01-01"',
        "tax <= amount <= score",
    ):
        value, diagnostics = expression_facts(expression)
        assert value.resolved_type.name == "Bool"
        assert value.nullability == (
            "nullable" if "order_date" in expression else "non_null"
        )
        assert diagnostics == ()

    number = "compare a number with a number, such as an unquoted literal"
    for expression, operator, got in (
        ('amount == "x"', "==", f"Int and Text; {number}"),
        (
            "active < amount",
            "<",
            "Bool and Int; compare two values of one type; in a JOIN `on`, match "
            "keys of one type",
        ),
        (
            "created_at != 1",
            "!=",
            "Timestamp and Int; write the literal in the other operand's type",
        ),
        ('1 <= amount <= "z"', "between", f"Int and Text; {number}"),
    ):
        value, diagnostics = expression_facts(expression)
        assert value.kind == "unknown"
        assert diagnostics == (
            (
                "PIE-S2105",
                f"Invalid operands for operator {operator}: expected comparable "
                f"operands, got {got}",
            ),
        )

    for expression, operator, remedy in (
        ("None == status", "==", "; write `is None` instead"),
        ("None <= amount <= None", "between", ""),
    ):
        value, diagnostics = expression_facts(expression)
        assert value.kind == "unknown"
        assert diagnostics == (
            (
                "PIE-S2105",
                f"Invalid operands for operator {operator}: "
                f"comparison with null is never true{remedy}",
            ),
        )

    # One null bound may be FALSE: the test is a Bool the other bound decides.
    value, diagnostics = expression_facts("None <= amount <= 5")
    assert value.resolved_type.name == "Bool"
    assert value.nullability == "nullable"
    assert diagnostics == ()
    value, diagnostics = expression_facts("created_at is None")
    assert value.resolved_type.name == "Bool"
    assert value.nullability == "non_null"
    assert diagnostics == ()


def test_a_null_arithmetic_operand_takes_the_type_of_the_other_operand() -> None:
    """A null operand of `+`, `-`, `*`, `/` or `%` takes the other operand's
    type, which the operator must take, and the expression, always null, is
    of the type the operator gives two operands of that type. Before, a null operand switched the operand
    check off, so `status + null` passed and emitted SQL that PostgreSQL
    rejects; and the expression stayed of unknown type, so `trim(null % f)`
    passed too."""
    for expression, type_name in (
        ("amount + None", "Int"),
        ("None - score", "Float"),
        ("price * None", "Decimal"),
        ("None / price", "Decimal"),
        ("price % None", "Decimal"),
        ("amount % None", "Int"),
    ):
        value, diagnostics = expression_facts(expression)
        assert (value.kind, value.resolved_type.name, value.nullability) == (
            "known",
            type_name,
            "nullable",
        ), expression
        assert diagnostics == (), expression
    for expression, operator in (
        ("None + None", "+"),
        ("-None", "-"),
    ):
        value, diagnostics = expression_facts(expression)
        assert value.kind == "unknown"
        # Check passes an operator over None only; PostgreSQL cannot type it.
        assert diagnostics == (
            (
                "PIE-S2385",
                "Single-file SQL emission is unavailable because PostgreSQL "
                f"cannot type operator {operator} when every operand is None; "
                "this warning does not change check's exit status, but "
                "emit-sql will refuse this relation.",
            ),
        ), expression

    for expression, operator, expected in (
        (
            "status + None",
            "+",
            "numeric operands; use `concat(...)` to join Text values",
        ),
        ("None - active", "-", "numeric operands"),
        (
            "order_date * None",
            "*",
            "a Date takes only `+` and `-` of whole days, and `-` of another Date; "
            "write `d + days(n)` to move it, add_months to move it by months, or read "
            "its parts with year, quarter, month, day, weekday, day_of_year, iso_year, "
            "iso_week or date_trunc",
        ),
        ("None / status", "/", "numeric operands"),
    ):
        value, diagnostics = expression_facts(expression)
        assert value.kind == "unknown"
        assert diagnostics == (
            (
                "PIE-S2105",
                f"Invalid operands for operator {operator}: "
                + (
                    expected
                    if expected.startswith("a Date")
                    else f"expected {expected}"
                ),
            ),
        ), expression


def test_membership_mixes_decimal_with_int_as_its_comparisons_do() -> None:
    # `v in (a, b)` tests `v == a` and `v == b`: one canonical type, or Decimal
    # with Int (a null option then reads as Decimal); every other mix is refused.
    for expression, nullability, warnings in (
        ("price in (1, 2)", "non_null", ()),
        ("price not in (amount, -2)", "non_null", ()),
        ("amount in (price, discount)", "nullable", ()),
        ("discount in (1)", "nullable", ()),
        ("price in (1, None)", "nullable", (_NONE_OPTION,)),
        (
            "amount not in (None, price)",
            "nullable",
            (_NONE_NOT_IN_OPTION,),
        ),
        ("price in (amount + 1)", "non_null", ()),
        # A number constant takes the type of the value it is compared with.
        ("price in (2.5)", "non_null", ()),
        ("amount in (2.5, 1)", "non_null", ()),
        ("score not in (1)", "non_null", ()),
    ):
        value, diagnostics = expression_facts(expression)
        assert value.kind == "known", expression
        assert value.resolved_type.name == "Bool"
        assert value.nullability == nullability, expression
        assert diagnostics == warnings, expression

    one_type = "expected same canonical membership operands"
    mixed = "a Decimal does not mix with a Float, here {}; write Float(price) for price"
    for expression, operator, rule in (
        ("score in (price)", "in", mixed.format("Float and Decimal")),
        ('price in (1, "x")', "in", one_type),
        ("score not in (amount)", "not in", one_type),
        ("price in (amount, score)", "in", mixed.format("Decimal and Float")),
    ):
        value, diagnostics = expression_facts(expression)
        assert value.kind == "unknown"
        assert diagnostics == (
            (
                "PIE-S2105",
                f"Invalid operands for operator {operator}: {rule}",
            ),
        ), expression


def test_a_null_option_hides_no_option_the_value_does_not_compare_with() -> None:
    # Before: a null that operands of two types left untyped made the whole
    # list of unknown type, so these passed `check` and PostgreSQL rejected
    # `"id" IN (1, 'x', NULL)` (invalid input syntax for type bigint: "x").
    # An option the value does not compare with is now refused beside such a
    # null; one of the value's family that only the list rule refuses keeps
    # the list of unknown type, as PostgreSQL runs `"amount" IN (2.5, NULL)`,
    # and a null among options of one type is still typed by them.
    source = (
        "shape Row:\n    id: Int\n    amount: Decimal(12, 2)\n"
        "    ratio: Float | None\n    label: Text | None\n"
        'source rows: Row = postgres.table("rows")\n'
        "query q:\n    from rows\n    let k = None\n"
        '    where id in ("x", None)\n'
        "    select:\n"
        '        a = id in (1, "x", None)\n'
        "        b = amount in (2.5, None)\n"
        "        c = ratio not in (1, None, None)\n"
        '        d = id in ("x", k)\n'
        '        e = label in ("a", None)\n'
        "        f = amount in (1, None)\n"
        "        g = id in (k, 2)\n"
    )
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in diagnostics(source)
    ] == [
        (
            *(
                (
                    "PIE-S2105",
                    "Invalid operands for operator in: "
                    "expected same canonical membership operands",
                )
                if warning is None
                else warning
            ),
            line,
            column,
        )
        # A list refused for its types does not warn of its None as well.
        for warning, line, column in (
            (None, 10, 11),
            (None, 12, 13),
            (_NONE_OPTION, 13, 13),
            (_NONE_NOT_IN_OPTION, 14, 13),
            (None, 15, 13),
            (_NONE_OPTION, 16, 13),
            (_NONE_OPTION, 17, 13),
        )
    ]


def test_a_text_literal_option_is_the_enum_label_or_constant_it_compares_as() -> None:
    # `status in ("paid", "shipped")` tests `status == "paid"` and
    # `status == "shipped"`, which compare an enum with its labels, and a Text
    # literal is the only constant form of a Date. Before, the list rule typed
    # each literal as Text and refused the list, while the same list with a
    # None option passed. A literal that is not a label, a Text field and a
    # Text literal against a number are still refused.
    source = (
        "enum Status: paid, shipped\n"
        "type St = Status\n"
        "shape Row:\n    id: Int\n    status: Status\n    maybe: St | None\n"
        "    born: Date\n    label: Text\n"
        'source rows: Row = postgres.table("rows")\n'
        'query q:\n    from rows\n    let p = "paid"\n'
        "    select:\n"
        '        a = status in ("paid", "shipped")\n'
        "        b = status not in (p)\n"
        '        c = maybe in ("shipped", None)\n'
        '        d = "paid" in (status, maybe)\n'
        '        e = born in ("2020-01-01", "2021-01-01")\n'
        '        f = maybe in ("paid")\n'
        '        g = status in ("paid", "gone")\n'
        '        h = status in ("paid", label)\n'
        '        i = id in ("1")\n'
    )
    # Explain types a program without errors: the source without the refused g, h, i.
    accepted = "".join(source.splitlines(keepends=True)[:-3])
    types = {alias: value_facts(accepted, "q", alias) for alias in "abcdef"}

    assert {
        alias: (value.resolved_type.name, value.nullability)
        for alias, value in types.items()
        if value.kind == "known"
    } == {
        "a": ("Bool", "non_null"),
        "b": ("Bool", "non_null"),
        "c": ("Bool", "nullable"),
        "d": ("Bool", "nullable"),
        "e": ("Bool", "non_null"),
        "f": ("Bool", "nullable"),
    }
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in diagnostics(source)
    ] == [
        (*_NONE_OPTION, 16, 13),
        *(
            (
                "PIE-S2105",
                "Invalid operands for operator in: "
                "expected same canonical membership operands",
                line,
                13,
            )
            for line in (20, 21, 22)
        ),
    ]


def test_a_division_of_two_ints_warns_that_it_truncates() -> None:
    # `/` of two Int values is Int, as in PostgreSQL, so `7 / 2` is 3 where
    # Python gives 3.5. It warns where it is written, also in a def body, and
    # not at a call of that def or a read of a `let` name bound to it.
    source = (
        "type Cents = Int\n"
        "def per(c: Int, q: Int) -> Int | None: return c / q\n"
        "shape Row:\n    id: Int\n    cents: Cents\n    qty: Int | None\n"
        "    price: Decimal(12, 2)\n    ratio: Float\n"
        'source rows: Row = postgres.table("rows")\n'
        "query q:\n    from rows\n    let unit = cents / qty\n"
        "    where id / 2 > 1\n"
        "    select:\n"
        "        id\n"
        "        a = unit\n"
        "        b = Float(cents) / qty\n"
        "        c = price / qty\n"
        "        d = ratio / 2\n"
        "        e = per(id, 3)\n"
        "        f = qty / None\n"
        "    order by:\n        id / 3\n"
    )
    assert [
        (d.code, d.severity, d.message, d.location.line, d.location.column)
        for d in diagnostics(source)
    ] == [
        (
            "PIE-S2106",
            "warning",
            "`/` of two Int values truncates in SQL (`7 / 2` is 3, not 3.5); "
            "write `Float(x) / y`, or `Decimal(x) / y` except on SQLite, for a fractional result",
            line,
            column,
        )
        for line, column in ((2, 47), (12, 16), (13, 11), (23, 9))
    ]


def test_a_none_option_of_an_in_list_warns_that_it_never_matches() -> None:
    # `status in ("open", None)` tests `status == None`, never true in SQL,
    # so a None status is not found, and a None option makes `not in` never
    # true. A list that is refused for its types does not warn as well.
    source = (
        "def open_or_none(s: Text | None) -> Bool | None:\n"
        '    return s in ("open", None)\n'
        "shape Row:\n    id: Int\n    status: Text | None\n"
        'source rows: Row = postgres.table("rows")\n'
        "query q:\n    from rows\n"
        '    where status in ("open", None)\n'
        "    select:\n"
        "        id\n"
        '        a = status not in ("x", None, None)\n'
        '        b = status == "open" or status is None\n'
        '        c = id in (1, "x", None)\n'
        "        d = open_or_none(status)\n"
    )
    never_matches = (
        "A `None` option never matches: SQL tests `x == None`, which is never "
        'true; to match None too, write `x == "a" or x is None`'
    )

    assert [
        (d.code, d.severity, d.message, d.location.line, d.location.column)
        for d in diagnostics(source)
    ] == [
        ("PIE-S2107", "warning", never_matches, 2, 12),
        ("PIE-S2107", "warning", never_matches, 9, 11),
        (
            "PIE-S2107",
            "warning",
            "A `None` option makes `not in` never true: SQL tests `x != None`, "
            'which is never true; write `x != "a" and x is not None`',
            12,
            13,
        ),
        (
            "PIE-S2105",
            "error",
            "Invalid operands for operator in: "
            "expected same canonical membership operands",
            14,
            13,
        ),
    ]


_ALIAS_TYPES = (
    "type Age = Int\n"
    "type Money = Decimal(12, 2)\n"
    "type Cash = Money\n"
    "type Ratio = Float\n"
    "type Flag = Bool\n"
    "type Doc = Json\n"
)
_ALIAS_FIELDS = (
    ("age", "Age", "Int"),
    ("bonus", "Age", "Int"),
    ("amount", "Money", "Decimal(12, 2)"),
    ("fee", "Money", "Decimal(12, 2)"),
    ("cash", "Cash", "Decimal(12, 2)"),
    ("ratio", "Ratio", "Float"),
    ("flag", "Flag", "Bool"),
    ("doc", "Doc", "Json"),
)


def _alias_operand_facts(
    expression: str, *, aliased: bool
) -> tuple[tuple[str, str, str], tuple[tuple[str, str, int | None, int | None], ...]]:
    # The base-typed program keeps the alias lines blank, so both programs
    # report at the same line and column.
    source = (
        (_ALIAS_TYPES if aliased else "\n" * _ALIAS_TYPES.count("\n"))
        + "shape Row:\n"
        + "".join(
            f"    {name}: {alias if aliased else base}\n"
            for name, alias, base in _ALIAS_FIELDS
        )
        + 'source rows: Row = postgres.table("rows")\n'
        + "table projected:\n    from rows\n    select:\n"
        + f"        value = {expression}\n"
    )
    value = value_facts(source, "projected", "value")
    return (
        (
            value.kind,
            value.resolved_type.name,
            value.nullability,
        ),
        tuple(
            (d.code, d.message, d.location.line, d.location.column)
            for d in diagnostics(source)
        ),
    )


def test_type_alias_operands_read_as_their_base_type() -> None:
    # Arithmetic, unary +/-, and/or and in read an alias (alias chains included)
    # as the builtin type it expands to; the result is that base type (Bool for
    # in), and every pair the base types refuse stays refused alike.
    non_null = "non_null"
    for expression, expected in (
        ("age + 1", ("known", "Int", non_null)),
        ("1 + age", ("known", "Int", non_null)),
        ("age - bonus", ("known", "Int", non_null)),
        ("age * 2", ("known", "Int", non_null)),
        ("age % 7", ("known", "Int", non_null)),
        ("-age", ("known", "Int", non_null)),
        ("+age", ("known", "Int", non_null)),
        ("amount + fee", ("known", "Decimal", non_null)),
        ("amount - 1", ("known", "Decimal", non_null)),
        ("1 + amount", ("known", "Decimal", non_null)),
        ("amount * fee", ("known", "Decimal", non_null)),
        ("amount * 2", ("known", "Decimal", non_null)),
        ("amount / fee", ("known", "Decimal", "nullable")),
        ("amount % 2", ("known", "Decimal", non_null)),
        ("-amount", ("known", "Decimal", non_null)),
        ("cash + amount", ("known", "Decimal", non_null)),
        ("ratio * 2.5", ("known", "Float", non_null)),
        ("age + ratio", ("known", "Float", non_null)),
        ("flag and flag", ("known", "Bool", non_null)),
        ("flag or flag", ("known", "Bool", non_null)),
        ("amount in (age, 1)", ("known", "Bool", non_null)),
        ("cash not in (bonus)", ("known", "Bool", non_null)),
        ("age in (fee, cash)", ("known", "Bool", non_null)),
        ("amount in (age, None)", ("known", "Bool", "nullable")),
    ):
        facts = _alias_operand_facts(expression, aliased=True)
        warnings = ((*_NONE_OPTION, 20, 17),) if "None" in expression else ()
        assert facts == (expected, warnings), expression
        assert facts == _alias_operand_facts(expression, aliased=False), expression

    refused = ("unknown", "<unknown>", "unknown")
    for expression, operator, detail in (
        (
            "amount % ratio",
            "%",
            _QUOTIENT_FLOAT.format("Decimal", "Float", "Float(amount) % ratio"),
        ),
        ("ratio + amount", "+", f"{_FLOAT_DECIMAL}; write ratio + Float(amount)"),
        ("doc + 1", "+", "expected numeric operands"),
        ("flag + 1", "+", "expected numeric operands"),
        (
            "age and flag",
            "and",
            "expected Bool operands; a condition is a test: write `age != 0` for `age`",
        ),
        ("age % ratio", "%", "expected Int operands"),
        ("ratio in (age)", "in", "expected same canonical membership operands"),
        (
            "amount not in (ratio)",
            "not in",
            "a Decimal does not mix with a Float, here Decimal and Float; write "
            "Float(amount) for amount",
        ),
    ):
        facts = _alias_operand_facts(expression, aliased=True)
        assert facts == (
            refused,
            (
                (
                    "PIE-S2105",
                    f"Invalid operands for operator {operator}: {detail}",
                    20,
                    17,
                ),
            ),
        ), expression
        assert facts == _alias_operand_facts(expression, aliased=False), expression
