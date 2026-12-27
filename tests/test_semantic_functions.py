from __future__ import annotations

from unittest.mock import ANY

import pytest
from _pietto_semantic_check import check, projections

SOURCE = (
    "shape User:\n"
    "    email: Text | None\n"
    "    count: Int\n"
    'source users: User = postgres.table("users")\n'
)


@pytest.mark.parametrize("function_name", ["lower", "trim"])
def test_text_transform_function_returns_text(function_name: str) -> None:
    source = (
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        f"        value = {function_name}(email)\n"
    )

    assert check(source).diagnostics == ()
    value = projections(source)["projected"]["value"]
    assert (value.expression_kind, value.type.status) == ("call", "known")
    assert (value.type.kind, value.type.name) == ("builtin", "Text")
    assert value.type.nullability == "nullable"


def test_nested_lower_trim_returns_text_and_records_inner_call() -> None:
    source = (
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        value = lower(trim(email))\n"
        "        inner = trim(email)\n"
    )

    assert check(source).diagnostics == ()
    assert _types(source) == [("Text", "nullable"), ("Text", "nullable")]


def test_len_returns_int() -> None:
    source = (
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        length = len(email)\n"
    )

    assert check(source).diagnostics == ()
    assert [name for name, _ in _types(source)] == ["Int"]


def test_scalar_functions_keep_their_approved_types() -> None:
    source = (
        "shape Values:\n"
        "    id: Int\n"
        "    amount: Decimal\n"
        "    ratio: Float\n"
        "    opened_on: Date | None\n"
        "    opened_at: Timestamp\n"
        'source values: Values = postgres.table("values")\n'
        "table projected:\n"
        "    from values\n"
        "    let scale = 2\n"
        '    let unit = "month"\n'
        "    select:\n"
        "        decimal = round(amount, scale)\n"
        "        float = round(ratio)\n"
        "        day = date_trunc(unit, opened_on)\n"
        '        minute = date_trunc("minute", opened_at)\n'
        "        id_text = Text(id)\n"
    )

    assert check(source).diagnostics == ()
    types = _types(source)
    assert [name for name, _ in types] == [
        "Decimal",
        "Float",
        "Date",
        "Timestamp",
        "Text",
    ]
    assert types[2][1] == "nullable"


_DATE_TRUNC = (
    "Invalid arguments for function date_trunc: write "
    'date_trunc("month", value) with a Date or Timestamp value; the unit is a '
    'quoted "year", "quarter", "month", "week" or "day", or for a Timestamp also '
    '"hour", "minute" or "second"'
)


# Every refused unit and value names the one form to write.
@pytest.mark.parametrize(
    ("call", "expected"),
    [
        (
            "date_trunc(month, opened_at)",
            [("PIE-S2104", _DATE_TRUNC), ("PIE-S2102", "Unknown field: month")],
        ),
        ('date_trunc("MONTH", opened_at)', [("PIE-S2104", _DATE_TRUNC)]),
        ('date_trunc("weeks", opened_at)', [("PIE-S2104", _DATE_TRUNC)]),
        ('date_trunc("millisecond", opened_at)', [("PIE-S2104", _DATE_TRUNC)]),
        ('date_trunc("hour", opened_on)', [("PIE-S2104", _DATE_TRUNC)]),
        ('date_trunc("second", opened_on)', [("PIE-S2104", _DATE_TRUNC)]),
        ('date_trunc("week", opened_on)', []),
        ('date_trunc("quarter", opened_at)', []),
        ('date_trunc("month", id)', [("PIE-S2104", _DATE_TRUNC)]),
        ('date_trunc("month", opened_on)', []),
        (
            'date_trunc("month", min(opened_on))',
            [],
        ),
    ],
)
def test_date_trunc_refusals_name_the_quoted_unit(
    call: str, expected: list[tuple[str, str]]
) -> None:
    result = check(
        "shape Values:\n"
        "    id: Int\n"
        "    opened_on: Date\n"
        "    opened_at: Timestamp\n"
        'source values: Values = postgres.table("values")\n'
        "query q:\n"
        "    from values\n"
        f"    select cut = {call}\n"
    )

    assert [(d.code, d.message) for d in result.diagnostics] == expected


_CALENDAR = (
    "shape Values:\n"
    "    id: Int\n"
    "    opened_on: Date | None\n"
    "    opened_at: Timestamp\n"
    "    closed_at: Timestamp | None\n"
    'source values: Values = postgres.table("values")\n'
    "table projected:\n"
    "    from values\n"
    "    select:\n"
)


def test_calendar_parts_and_months_between_read_dates_and_timestamps() -> None:
    """Each calendar part is an Int of a Date or a Timestamp (`second` and
    `microsecond` of a Timestamp), `months_between` an Int of two Dates or two
    Timestamps, each as nullable as what it reads; the forms the habit hints
    give check too."""
    source = _CALENDAR + (
        "        q = quarter(opened_on)\n"
        "        wd = weekday(opened_at)\n"
        "        doy = day_of_year(opened_on)\n"
        "        iy = iso_year(opened_at)\n"
        "        iw = iso_week(opened_on)\n"
        "        s = second(opened_at)\n"
        "        us = microsecond(closed_at)\n"
        "        md = months_between(opened_on, opened_on)\n"
        "        mt = months_between(opened_at, closed_at)\n"
        "        ms = months_between(opened_at, opened_at)\n"
        "        sunday_one = (weekday(opened_at) + 1) % 7 + 1\n"
        "        monday_one = weekday(opened_on) + 1\n"
    )

    assert check(source).diagnostics == ()
    assert _types(source) == [
        ("Int", "nullable"),
        ("Int", "non_null"),
        ("Int", "nullable"),
        ("Int", "non_null"),
        ("Int", "nullable"),
        ("Int", "non_null"),
        ("Int", "nullable"),
        ("Int", "nullable"),
        ("Int", "nullable"),
        ("Int", "non_null"),
        # Arithmetic over them is None where they are, as `year(x) + 1` is.
        ("Int", "non_null"),
        ("Int", "nullable"),
    ]


@pytest.mark.parametrize(
    ("call", "message"),
    [
        (
            "second(opened_on)",
            "Invalid argument type for function second at position 1: expected "
            "Timestamp, got Date",
        ),
        (
            "microsecond(id)",
            "Invalid argument type for function microsecond at position 1: "
            "expected Timestamp, got Int; write `microseconds(n)` for a Duration",
        ),
        (
            "quarter(id)",
            "Invalid argument type for function quarter at position 1: expected "
            "Date or Timestamp, got Int",
        ),
        (
            "weekday(opened_at, opened_at)",
            "Invalid arguments for function weekday: expected 1, got 2",
        ),
        ("iso_week()", "Invalid arguments for function iso_week: expected 1, got 0"),
        (
            "months_between(opened_on)",
            "Invalid arguments for function months_between: expected 2, got 1",
        ),
        (
            "months_between(opened_on, 3)",
            "Invalid argument type for function months_between at position 2: "
            "expected Date or Timestamp, got Int",
        ),
        (
            "months_between(opened_on, opened_at)",
            "Invalid arguments for function months_between: expected two Dates or "
            "two Timestamps, got Date and Timestamp; date_of(ts) gives a "
            "Timestamp's Date",
        ),
    ],
)
def test_calendar_parts_and_months_between_refuse_other_arguments(
    call: str, message: str
) -> None:
    result = check(_CALENDAR + f"        value = {call}\n")
    hint = message[message.index("write `") :] if "; write `" in message else None

    assert [
        (d.code, d.location.line, d.location.column, d.message, d.suggestion)
        for d in result.diagnostics
    ] == [("PIE-S2104", 10, 17, message, hint)]


_WEEKDAY = "write `weekday(x)`, Monday 0 to Sunday 6"
_ISO_WEEK = "write `iso_week(x)`, the ISO week 1 to 53"
_DAY_OF_YEAR = "write `day_of_year(x)`, 1 to 366"


# A SQL or pandas calendar part names the Pietto part and how to count as
# the habit does; the hint is also the JSON suggestion.
@pytest.mark.parametrize(
    ("call", "hint"),
    [
        (
            "dayofweek(opened_at)",
            f"{_WEEKDAY} (pandas `dayofweek`, Python `weekday()`); MySQL "
            "`DAYOFWEEK`, Sunday 1 to Saturday 7, is `(weekday(x) + 1) % 7 + 1`",
        ),
        (
            "DAYOFWEEK(opened_on)",
            f"{_WEEKDAY} (pandas `dayofweek`, Python `weekday()`); MySQL "
            "`DAYOFWEEK`, Sunday 1 to Saturday 7, is `(weekday(x) + 1) % 7 + 1`",
        ),
        (
            "day_of_week(opened_at)",
            f"{_WEEKDAY} (pandas `day_of_week`, Python `weekday()`)",
        ),
        (
            "dow(opened_at)",
            f"{_WEEKDAY}; PostgreSQL `dow`, Sunday 0 to Saturday 6, is "
            "`(weekday(x) + 1) % 7`",
        ),
        (
            "isodow(opened_on)",
            "write `weekday(x) + 1` for the ISO day of the week, Monday 1 to Sunday "
            "7; `weekday(x)` is Monday 0 to Sunday 6",
        ),
        (
            "weekofyear(opened_on)",
            f"{_ISO_WEEK} (MySQL `WEEKOFYEAR`, pandas `weekofyear`), whose year is "
            "`iso_year(x)`",
        ),
        (
            "WEEKOFYEAR(opened_at)",
            f"{_ISO_WEEK} (MySQL `WEEKOFYEAR`, pandas `weekofyear`), whose year is "
            "`iso_year(x)`",
        ),
        (
            "week(opened_at)",
            f"{_ISO_WEEK} that starts on a Monday, whose year is `iso_year(x)`",
        ),
        ("dayofyear(opened_on)", _DAY_OF_YEAR),
        ("DAYOFYEAR(opened_at)", _DAY_OF_YEAR),
        ("doy(opened_at)", _DAY_OF_YEAR),
    ],
)
def test_a_calendar_part_habit_names_the_pietto_part(call: str, hint: str) -> None:
    result = check(_CALENDAR + f"        value = {call}\n")

    assert [
        (d.code, d.location.line, d.location.column, d.message, d.suggestion)
        for d in result.diagnostics
    ] == [
        ("PIE-S2103", 10, 17, f"Unknown function: {call.split('(')[0]}; {hint}", hint)
    ]


_ROUND = (
    "Invalid arguments for function round: write round(value) with a Decimal or "
    "Float value, or round(value, digits) with a Decimal value and digits an Int "
    "literal from -30 to 30"
)
_ROUND_FLOAT = (
    "write `round({} * 100.0) / 100.0` (not on SQLite), or declare the field a Decimal"
)


# Every refused value or digits names the forms to write; a Float takes none.
@pytest.mark.parametrize(
    ("call", "expected"),
    [
        (
            "round(ratio, 2)",
            [("PIE-S2104", f"{_ROUND}; {_ROUND_FLOAT.format('ratio')}")],
        ),
        (
            "round(id)",
            [
                (
                    "PIE-S2104",
                    _ROUND + "; `id` is an Int, which has nothing to round",
                )
            ],
        ),
        ("round(amount, 31)", [("PIE-S2104", _ROUND)]),
        ("round(amount, id)", [("PIE-S2104", _ROUND)]),
        ("round(ratio)", []),
        ("round(amount, 2)", []),
        (
            "round(avg(ratio), 2)",
            [("PIE-S2104", f"{_ROUND}; {_ROUND_FLOAT.format('x')}")],
        ),
        # An aggregate refused by its position or its own check is the error.
        (
            "round(avg(amount), 2) if any(o.amount > 0 for o in values) else 0",
            [("PIE-S2310", ANY)],
        ),
        ("round(avg(avg(amount)), 2)", [("PIE-S2311", ANY)]),
        ("round(avg(name), 2)", [("PIE-S2314", ANY)]),
    ],
)
def test_round_refusals_name_the_decimal_digits(
    call: str, expected: list[tuple[str, str]]
) -> None:
    result = check(
        "shape Values:\n"
        "    id: Int\n"
        "    ratio: Float\n"
        "    amount: Decimal(12, 4)\n"
        "    name: Text\n"
        'source values: Values = postgres.table("values")\n'
        "query q:\n"
        "    from values\n"
        f"    select cut = {call}\n"
    )

    assert [(d.code, d.message) for d in result.diagnostics] == expected


_NOSUCH = [("PIE-S2102", "Unknown field: nosuch")]
_BARE_ROUND = [("PIE-S2104", "Invalid arguments for function round")]


# A name that is no field, also in an aggregate, or a `let` with an error of
# its own is the error; a value of unknown type with none, as a field of a
# source without a shape, keeps PIE-S2104. Loose mode reports no such source.
@pytest.mark.parametrize(
    ("body", "expected"),
    [
        ("    from values\n    select cut = round(nosuch, 2)\n", _NOSUCH),
        (
            "    from values\n    select cut = round(values.nosuch, 2)\n",
            [("PIE-S2102", "Unknown field: values.nosuch")],
        ),
        (
            "    from values\n    let bad = nosuch + 1\n    select cut = round(bad, 2)\n",
            _NOSUCH,
        ),
        ("    from values\n    select cut = round(sum(nosuch), 2)\n", _NOSUCH),
        ("    from raw\n    select cut = round(x, 2)\n", _BARE_ROUND),
        ("    from raw\n    select cut = round(sum(x), 2)\n", _BARE_ROUND),
        ("    from values\n    select cut = round(None, 2)\n", _BARE_ROUND),
        (
            "    from values\n    let n = None\n    select cut = round(n, 2)\n",
            _BARE_ROUND,
        ),
    ],
)
def test_round_adds_nothing_to_a_missing_name(
    body: str, expected: list[tuple[str, str]]
) -> None:
    result = check(
        "shape Values:\n"
        "    amount: Decimal(12, 4)\n"
        'source values: Values = postgres.table("values")\n'
        'source raw = postgres.table("raw")\n'
        "query q:\n" + body,
        "main.pietto",
        "--check-mode",
        "loose",
    )

    assert [(d.code, d.message) for d in result.diagnostics] == expected


def test_string_agg_checks_a_known_bad_delimiter_beside_an_unknown_value() -> None:
    result = check(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        summary = string_agg(None, count, order by count)\n"
    )

    assert [(item.code, item.message) for item in result.diagnostics] == [
        (
            "PIE-S2104",
            "Invalid arguments for aggregate string_agg: expected two Text arguments",
        )
    ]


# string_agg takes two Text row expressions and orders them by its own keys.
@pytest.mark.parametrize(
    ("call", "expected"),
    (
        ('string_agg(None, ",", order by count)', "expected two Text arguments"),
        ("string_agg(email, None, order by count)", "expected two Text arguments"),
        ('string_agg(nothing, ",", order by count)', "expected two Text arguments"),
        ("string_agg(email, nothing, order by count)", "expected two Text arguments"),
        (
            'string_agg(coalesce(None, None), ",", order by count)',
            "expected two Text arguments",
        ),
        (
            "string_agg(email, coalesce(nothing, None), order by count)",
            "expected two Text arguments",
        ),
        ('string_agg(None + None, ",", order by count)', "expected two Text arguments"),
        ('string_agg(-nothing, ",", order by count)', "expected two Text arguments"),
        # A condition is no value of the conditional.
        (
            'string_agg(None if count > 1 else None, ",", order by count)',
            "expected two Text arguments",
        ),
        (
            "string_agg(email, coalesce(nothing if True else None, None), order by count)",
            "expected two Text arguments",
        ),
        ('string_agg(email, ",")', "expected ORDER BY key"),
    ),
)
def test_string_agg_refuses_a_null_argument_and_a_missing_order(
    call: str, expected: str
) -> None:
    result = check(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    let nothing = None\n"
        "    select:\n"
        f"        summary = {call}\n",
        "main.pietto",
    )

    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for item in result.diagnostics
    ] == [
        (
            "PIE-S2104",
            f"Invalid arguments for aggregate string_agg: {expected}",
            9,
            19,
        )
    ]


@pytest.mark.parametrize(
    "expression",
    [
        "lower(email, order by count)",
        "Text(count, order by missing)",
        "f(count, order by missing)",
        "sum(count, order by count)",
        "lag(count, order by count) window(order by count)",
    ],
)
def test_internal_order_is_refused_outside_ordinary_string_agg(expression: str) -> None:
    prefix = (
        "def f(value: Int) -> Int:\n    return value\n"
        if expression.startswith("f(")
        else ""
    )
    result = check(
        prefix + SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        f"        value = {expression}\n"
    )

    assert any(
        item.code == "PIE-S2104" and "Internal ORDER BY" in item.message
        for item in result.diagnostics
    )


def test_string_agg_remains_legal_beside_an_unrelated_def() -> None:
    result = check(
        "def f(value: Int) -> Int:\n    return value\n" + SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        '        summary = string_agg(email, ",", order by count desc, email)\n'
    )

    assert result.diagnostics == ()


def test_text_constructor_keeps_authored_def_priority_and_rejects_non_int() -> None:
    shadowed = (
        "def Text(value: Int) -> Int:\n    return value\n"
        + SOURCE
        + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        value = Text(count)\n"
    )

    assert check(shadowed).diagnostics == ()
    assert [name for name, _ in _types(shadowed)] == ["Int"]

    refused = check(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        value = Text(email)\n"
    )
    assert [(item.code, item.message) for item in refused.diagnostics] == [
        (
            "PIE-S2105",
            "Invalid cast from Text to Text: only Int-to-Text conversion is supported; `email` is a Text already",
        )
    ]


@pytest.mark.parametrize(
    ("value", "source"),
    (
        ("None", "null"),
        ("1.5", "Decimal"),
        ("Float(1.5)", "Float"),
    ),
)
def test_text_constructor_reports_its_own_conversion_hint(
    value: str, source: str
) -> None:
    result = check(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        f"        value = Text({value})\n"
    )

    assert [(item.code, item.message) for item in result.diagnostics] == [
        (
            "PIE-S2105",
            f"Invalid cast from {source} to Text: only Int-to-Text conversion is supported"
            + (
                ""
                if source == "null"
                else "; `Text(n)` writes an Int only; select another value and let your "
                "program write it"
            ),
        )
    ]


def test_matches_returns_bool_and_is_valid_where_predicate() -> None:
    source = (
        SOURCE + "table projected:\n"
        "    from users\n"
        '    where matches(email, "^[a-z]+$")\n'
        "    select:\n"
        "        email\n"
        '        matched = matches(email, "^[a-z]+$")\n'
    )

    assert check(source).diagnostics == ()
    assert _types(source)[1][0] == "Bool"


def test_unknown_function_reports_pie_s2103() -> None:
    result = check(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        value = normalize(email)\n"
    )

    assert [
        (diagnostic.code, diagnostic.severity, diagnostic.message)
        for diagnostic in result.diagnostics
    ] == [("PIE-S2103", "error", "Unknown function: normalize")]


_QUANTILE = (
    "write `quantile(x, q)`, the interpolated quantile (pandas `Series.quantile`) "
    "with q a Float literal from 0.0 to 1.0; "
)
# Each takes a Float on every target that has it, and `count` is an Int.
_SAMPLE = (
    "write `stddev(Float(count))` (not on SQLite), the sample standard deviation (Python "
    "`statistics.stdev`)"
)
# A name with a sample and a population meaning names both and picks neither.
_VAR = (
    "pandas `var()` is the sample variance: write `variance(Float(count))` (not on SQLite); "
    "numpy `var` is the population variance: write `pvariance(Float(count))` (not on SQLite)"
)
_VARIANCE = (
    "write lowercase `variance(Float(count))` (not on SQLite) for the sample variance "
    "(PostgreSQL `VARIANCE`, pandas `var()`); MySQL `VARIANCE` and numpy `var` are the "
    "population variance: write `pvariance(Float(count))` (not on SQLite)"
)
_STD = (
    "pandas `std()` is the sample deviation: write `stddev(Float(count))` (not on SQLite); "
    "numpy `std` and MySQL `STD` are the population deviation: write "
    "`pstdev(Float(count))` (not on SQLite)"
)
_STDDEV = (
    "write lowercase `stddev(Float(count))` (not on SQLite) for the sample deviation "
    "(PostgreSQL `STDDEV`, pandas `std()`); MySQL `STDDEV` and numpy `std` are the "
    "population deviation: write `pstdev(Float(count))` (not on SQLite)"
)
_SAMPLE_VARIANCE = (
    "write `variance(Float(count))` (not on SQLite), the sample variance (Python "
    "`statistics.variance`)"
)
_POPULATION_VARIANCE = (
    "write `pvariance(Float(count))` (not on SQLite), the population variance (Python "
    "`statistics.pvariance`)"
)
_POPULATION_DEVIATION = (
    "write `pstdev(Float(count))` (not on SQLite), the population standard deviation "
    "(Python `statistics.pstdev`)"
)
_SPREAD_HABITS = (
    ("var(count)", _VAR),
    ("VAR(count)", _VAR),
    ("VARIANCE(count)", _VARIANCE),
    ("Variance(count)", _VARIANCE),
    ("std(count)", _STD),
    ("STDDEV(count)", _STDDEV),
    ("Stddev(count)", _STDDEV),
    ("var_samp(count)", _SAMPLE_VARIANCE),
    ("statistics.variance(count)", _SAMPLE_VARIANCE),
    ("var_pop(count)", _POPULATION_VARIANCE),
    ("VAR_POP(count)", _POPULATION_VARIANCE),
    ("statistics.pvariance(count)", _POPULATION_VARIANCE),
    ("stddev_pop(count)", _POPULATION_DEVIATION),
    ("pstddev(count)", _POPULATION_DEVIATION),
    ("statistics.pstdev(count)", _POPULATION_DEVIATION),
    ("PVARIANCE(count)", "write lowercase `pvariance(Float(count))` (not on SQLite)"),
    ("PStdev(count)", "write lowercase `pstdev(Float(count))` (not on SQLite)"),
)
_COLLECT = (
    "a Collect read is the select item `name = collect relation` in an "
    "EXPLICIT_MODULES project"
)
_NOW = "write `now()` (not on SQLite), the UTC time when the query runs"
_TODAY = "write `date_of(now())` (not on SQLite), the UTC date when the query runs"


@pytest.mark.parametrize(
    ("call", "hint"),
    [
        ("length(email)", "use `len(Text)` instead"),
        ("char_length(email)", "use `len(Text)` instead"),
        (
            "generate_series(1, 3, 1)",
            "it is a table function, read with `from generate_series(start, stop, "
            "step) as n` in an EXPLICIT_MODULES project",
        ),
        ("mean(count)", "write `avg(count)`"),
        # Lane F: the sample spellings name `stddev`.
        ("stdev(count)", _SAMPLE),
        ("stddev_samp(count)", _SAMPLE),
        ("statistics.stdev(count)", _SAMPLE),
        # The variance and deviation habits name `variance`, `pvariance`,
        # `stddev` or `pstdev`, both where the name has both meanings.
        *_SPREAD_HABITS,
        # D71.01/D71.02: the nested-relation spellings are no calls.
        ("collect(email)", _COLLECT),
        ("list(email)", _COLLECT),
        (
            "unnest(email)",
            "an Unnest is `let o = unnest(binding.field)` that a later JOIN of the "
            "same body reads, in an EXPLICIT_MODULES project",
        ),
        # A name written with capitals gets the hint of its lowercase spelling.
        ("LENGTH(email)", "use `len(Text)` instead"),
        ("Median(count)", "did you mean `median`?"),
        ("QUANTILE(count, 0.5)", "write `quantile(...)` in lowercase"),
        # The SQL and numpy percentile spellings name `quantile`.
        *(
            (f"{name}(count)", _QUANTILE + "`median(x)` is `quantile(x, 0.5)`")
            for name in (
                "percentile",
                "percentile_approx",
                "PERCENTILE_CONT",
                "approx_percentile",
            )
        ),
        (
            "percentile_disc(count)",
            _QUANTILE + "a discrete percentile that picks one value is not available",
        ),
        # Lowercase `concat` is a builtin.
        ('CONCAT(email, "!")', "write `concat(...)` in lowercase"),
        ("Concat(email, email)", "write `concat(...)` in lowercase"),
        # SQL's GREATEST and LEAST skip a NULL; `max(a, b)` and `min(a, b)` do not.
        (
            "greatest(count, count)",
            "write `max(a, b)`, which is None when either value is None",
        ),
        (
            "LEAST(count, count)",
            "write `min(a, b)`, which is None when either value is None",
        ),
        # Phase72: the range spellings are comparison chains.
        (
            "in_range(count, count, count)",
            "write the half-open range `a <= ts < b`",
        ),
        (
            "ranges_overlap(count, count, count, count)",
            "write `a_start < b_stop and b_start < a_stop`",
        ),
        # The UTC time of the running query is `now()`, its date
        # `date_of(now())`; lowercase `now` is a builtin.
        ("current_timestamp()", _NOW),
        ("CURRENT_TIMESTAMP()", _NOW),
        ("utcnow()", _NOW),
        ("utc_now()", _NOW),
        ("datetime.now()", _NOW),
        ("datetime.utcnow()", _NOW),
        ("today()", _TODAY),
        ("date.today()", _TODAY),
        ("datetime.date.today()", _TODAY),
        ("NOW()", "write `now()` in lowercase (not on SQLite)"),
    ],
)
def test_unknown_function_of_a_sql_or_python_habit_names_the_pietto_form(
    call: str, hint: str
) -> None:
    result = check(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        f"        value = {call}\n"
    )

    assert [
        (d.code, d.location.line, d.location.column, d.message)
        for d in result.diagnostics
    ] == [("PIE-S2103", 8, 17, f"Unknown function: {call.split('(')[0]}; {hint}")]


@pytest.mark.parametrize(("call", "hint"), _SPREAD_HABITS)
def test_a_variance_habit_hint_is_also_the_json_suggestion(
    call: str, hint: str
) -> None:
    result = check(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        f"        value = {call}\n"
    )

    assert [(d.code, d.suggestion) for d in result.diagnostics] == [("PIE-S2103", hint)]


_EVENTS = (
    "shape Event:\n"
    "    id: Int\n"
    "    k: Int\n"
    "    start: Timestamp\n"
    "    stop: Timestamp | None\n"
    'source events: Event = postgres.table("events")\n'
)


def test_now_is_a_never_none_timestamp_in_select_items_and_where() -> None:
    """`now()` is the UTC Timestamp of the running query, never None; a
    WHERE reads it in a comparison chain and `date_of(now())` is its date."""
    source = (
        _EVENTS + "table projected:\n"
        "    from events\n"
        "    where start <= now() < stop\n"
        "    select:\n"
        "        seen = now()\n"
        "        day = date_of(now())\n"
    )

    assert check(source).diagnostics == ()
    assert _types(source) == [("Timestamp", "non_null"), ("Date", "non_null")]


def test_now_takes_no_argument() -> None:
    result = check(
        _EVENTS + "table projected:\n"
        "    from events\n"
        "    select:\n"
        "        seen = now(start)\n"
    )

    assert [(d.code, d.message) for d in result.diagnostics] == [
        ("PIE-S2104", "Invalid arguments for function now: expected 0, got 1")
    ]


_NOW_ONLY = "`now()` is available only in a SELECT item or a WHERE comparison"


@pytest.mark.parametrize(
    ("body", "column", "message"),
    [
        (
            "    let d = date_of(now())\n    group by d\n    select:\n        d = d\n",
            21,
            "`now()` cannot be in a GROUP BY key: every row has the same `now()`, "
            "so it never splits a group",
        ),
        (
            "    select:\n        id = id\n    order by now()\n",
            14,
            "`now()` cannot be in an ORDER BY key: every row has the same "
            "`now()`; order by a field",
        ),
        (
            "    let o = events\n    inner join o on o.start < now()\n"
            "    select:\n        id = id\n",
            31,
            "`now()` cannot be in a JOIN condition; compare it in WHERE",
        ),
        (
            "    select:\n        id = id\n        t = now()\n    order by t\n",
            13,
            "`now()` cannot be in an ORDER BY key: every row has the same "
            "`now()`; order by a field",
        ),
        ("    let t = now()\n    select:\n        t = t\n", 13, _NOW_ONLY),
        (
            "    group by k\n    select:\n        k = k\n        n = count()\n"
            "    having max(start) < now()\n",
            25,
            _NOW_ONLY,
        ),
        (
            "    select:\n        id = id\n"
            "        w = row_number() window(order by now())\n",
            42,
            _NOW_ONLY,
        ),
        (
            "    select:\n        id = id\n"
            "        w = row_number() window(order by id)\n    qualify start < now()\n",
            21,
            _NOW_ONLY,
        ),
    ],
    ids=[
        "group_key",
        "order_key",
        "join",
        "order_key_alias",
        "let",
        "having",
        "window",
        "qualify",
    ],
)
def test_now_outside_select_items_and_where_is_refused_where_it_stands(
    body: str, column: int, message: str
) -> None:
    lines = (_EVENTS + "table projected:\n    from events\n" + body).splitlines()
    line = next(n for n, text in enumerate(lines, 1) if "now()" in text)
    result = check("\n".join(lines) + "\n")

    assert [
        (d.code, d.location.line, d.location.column, d.message)
        for d in result.diagnostics
    ] == [("PIE-S2387", line, column, message)]


@pytest.mark.parametrize(
    ("source", "message"),
    [
        (
            "def stamp() -> Timestamp: return now()\n",
            _NOW_ONLY,
        ),
        (
            "shape Stamped:\n    stamp: Timestamp derive now()\n",
            "`now()` cannot be in a field derive, which reads one stored row; "
            "select `now()` in a query",
        ),
    ],
    ids=["def_body", "field_derive"],
)
def test_now_outside_a_relation_is_refused_where_it_stands(
    source: str, message: str
) -> None:
    result = check(source)

    assert [(d.code, d.message) for d in result.diagnostics] == [("PIE-S2387", message)]


def test_wrong_argument_count_reports_pie_s2104() -> None:
    result = check(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        value = lower(email, email)\n"
    )

    assert [
        (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
    ] == [
        (
            "PIE-S2104",
            "Invalid arguments for function lower: expected 1, got 2",
        )
    ]


def test_wrong_argument_type_reports_pie_s2104() -> None:
    result = check(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        value = lower(count)\n"
    )

    assert [
        (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
    ] == [
        (
            "PIE-S2104",
            "Invalid argument type for function lower at position 1: "
            "expected Text, got Int",
        )
    ]


def test_unknown_argument_suppresses_call_diagnostic() -> None:
    result = check(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        value = lower(missing)\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2102"]


def test_call_diagnostic_uses_call_span() -> None:
    result = check(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        value = normalize(email)\n",
        "functions.pietto",
    )
    diagnostic = result.diagnostics[0]

    assert diagnostic.code == "PIE-S2103"
    assert diagnostic.location.path == "functions.pietto"
    assert (
        diagnostic.location.line,
        diagnostic.location.column,
        diagnostic.location.end_line,
        diagnostic.location.end_column,
    ) == (8, 17, 8, 33)


def test_q1_closed_builtin_catalog_has_typed_nullable_results() -> None:
    source = (
        "shape User:\n"
        "    name: Text | None\n"
        "    amount: Decimal | None\n"
        "    count: Int | None\n"
        "    happened_at: Timestamp | None\n"
        'source users: User = postgres.table("users")\n'
        "table projected:\n"
        "    from users\n"
        "    select:\n"
        '        normalized = replace(upper(name), "A", "a")\n'
        "        fragment = substr(name, 1, 2)\n"
        '        present = contains(name, "a")\n'
        "        magnitude = abs(amount)\n"
        "        direction = sign(count)\n"
        "        day_number = day(happened_at)\n"
        "        civil_date = date_of(happened_at)\n"
    )

    assert check(source).diagnostics == ()
    assert _types(source) == [
        (name, "nullable")
        for name in ("Text", "Text", "Bool", "Decimal", "Int", "Int", "Date")
    ]


_SAME_VALUE_SOURCE = (
    "enum Status: open, closed\n"
    "type Code = Text\n"
    "shape Item:\n"
    "    id: Int\n"
    "    owner_id: Int | None\n"
    "    count: Int\n"
    "    amount: Decimal | None\n"
    "    ratio: Float | None\n"
    "    code: Code\n"
    "    note: Text | None\n"
    "    opened_on: Date | None\n"
    "    status: Status | None\n"
    "    pk = unique(id)\n"
    'source items: Item = postgres.table("items")\n'
    "shape Tag:\n"
    "    id: Int\n"
    "    item_id: Int | None\n"
    "    pk = unique(id)\n"
    'source tags: Tag = postgres.table("tags")\n'
)


def test_same_value_is_a_bool_that_is_never_none() -> None:
    # Each cell of the operands' nullability gives a non-null Bool, and the
    # operands compare as for `==`.
    source = (
        _SAME_VALUE_SOURCE + "table projected:\n"
        "    from items\n"
        "    where same_value(owner_id, count)\n"
        "    select:\n"
        "        both_values = same_value(count, id)\n"
        "        left_null = same_value(owner_id, count)\n"
        "        right_null = same_value(count, owner_id)\n"
        "        both_null = same_value(owner_id, owner_id)\n"
        "        numbers = same_value(amount, ratio)\n"
        '        texts = same_value(code, "x")\n'
        '        day = same_value(opened_on, "2024-01-02")\n'
        '        label = same_value(status, "open")\n'
        "        typed_null = same_value(count + None, owner_id)\n"
    )

    assert check(source).diagnostics == ()
    assert set(_types(source)) == {("Bool", "non_null")}


def test_same_value_in_join_on_matches_a_key_that_is_never_none() -> None:
    # NULL-safe equality may match many rows of a unique key that admits NULL,
    # so it is no key match and an aggregate over the JOIN is refused; `==` is one.
    source = _SAME_VALUE_SOURCE.replace(
        "    item_id: Int | None\n",
        "    item_id: Int | None\n    k = unique(item_id)\n",
    )

    def joined(predicate: str) -> list[tuple[str, int]]:
        result = check(
            f"{source}query joined:\n"
            "    from items\n"
            "    let tag = tags\n"
            f"    left join tag on {predicate}\n"
            "    group by items.id\n"
            "    select:\n"
            "        id = items.id\n"
            "        total = sum(items.count)\n"
        )
        return [(item.code, item.location.line) for item in result.diagnostics]

    assert joined("tag.id == items.owner_id") == []
    assert joined("same_value(tag.id, items.owner_id)") == []
    assert joined("tag.item_id == items.owner_id") == []
    assert joined("same_value(tag.item_id, items.owner_id)") == [("PIE-S2381", 28)]


def test_same_value_in_where_does_not_reject_unmatched_left_join_rows() -> None:
    # `same_value(tag.item_id, items.owner_id)` is True for an unmatched row
    # whose `owner_id` is None, so WHERE keeps it, as `==` would not.
    def warnings(predicate: str) -> list[str]:
        result = check(
            _SAME_VALUE_SOURCE + "query joined:\n"
            "    from items\n"
            "    let tag = tags\n"
            "    left join tag on tag.item_id == items.id\n"
            f"    where {predicate}\n"
            "    select:\n"
            "        id = items.id\n"
        )
        return [item.code for item in result.diagnostics]

    assert warnings("tag.id == items.owner_id") == ["PIE-S2383"]
    assert warnings("same_value(tag.id, items.owner_id)") == []


@pytest.mark.parametrize(
    ("call", "message"),
    [
        (
            "same_value(owner_id, None)",
            "Invalid argument type for function same_value at position 2: "
            "expected a non-None value, got None; write `x is None` instead",
        ),
        (
            "same_value(nothing, count)",
            "Invalid argument type for function same_value at position 1: "
            "expected a non-None value, got None; write `x is None` instead",
        ),
        (
            "same_value(None, None)",
            "Invalid argument type for function same_value at position 1: "
            "expected a non-None value, got None",
        ),
        (
            "same_value(count)",
            "Invalid arguments for function same_value: expected 2, got 1",
        ),
        (
            "same_value(count, count, count)",
            "Invalid arguments for function same_value: expected 2, got 3",
        ),
        (
            "same_value(count, code)",
            "Invalid argument types for function same_value: "
            "expected comparable operands",
        ),
        (
            "same_value(opened_on, count)",
            "Invalid argument types for function same_value: "
            "expected comparable operands",
        ),
        (
            'same_value(status, "gone")',
            "Invalid argument types for function same_value: "
            "expected comparable operands",
        ),
        (
            "same_value(amount * 2, code)",
            "Invalid argument types for function same_value: "
            "expected comparable operands",
        ),
    ],
)
def test_same_value_refuses_none_and_operands_that_do_not_compare(
    call: str, message: str
) -> None:
    result = check(
        _SAME_VALUE_SOURCE + "table projected:\n"
        "    from items\n"
        "    let nothing = None\n"
        "    select:\n"
        f"        value = {call}\n",
        "main.pietto",
    )

    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for item in result.diagnostics
    ] == [("PIE-S2104", message, 24, 17)]
    # Operands that `same_value` refuses for their types, `==` refuses too.
    if "comparable" in message:
        operands = call.removeprefix("same_value(").removesuffix(")")
        compared = check(
            _SAME_VALUE_SOURCE
            + "table projected:\n"
            "    from items\n"
            "    select:\n"
            "        value = {} == {}\n".format(*operands.split(", "))
        )
        assert [item.code for item in compared.diagnostics] == ["PIE-S2105"]


def test_same_value_refuses_none_reaching_it_through_a_def_argument() -> None:
    result = check(
        _SAME_VALUE_SOURCE + "def eqs(x: Int | None, y: Int | None) -> Bool:\n"
        "    return same_value(x, y)\n"
        "table projected:\n"
        "    from items\n"
        "    select:\n"
        "        value = eqs(None, count)\n",
        "main.pietto",
    )

    assert [(item.code, item.message) for item in result.diagnostics] == [
        (
            "PIE-S2104",
            "Invalid argument type for function same_value at position 1: "
            "expected a non-None value, got None; write `x is None` instead",
        )
    ]


_CONCAT_SOURCE = (
    "type Label = Text\n"
    "shape Item:\n"
    "    code: Text\n"
    "    note: Text | None\n"
    "    tag: Label\n"
    "    qty: Int\n"
    "    amount: Decimal\n"
    'source items: Item = postgres.table("items")\n'
    "table projected:\n"
    "    from items\n"
    "    select:\n"
)


def test_concat_joins_text_and_is_null_when_any_argument_is() -> None:
    source = (
        _CONCAT_SOURCE + '        pair = concat(code, "-")\n'
        "        triple = concat(code, note, tag)\n"
        "        nulled = concat(code, None)\n"
        '        framed = concat("[", tag, "]")\n'
    )

    # A None argument is read as a Text, as for the other Text builtins.
    assert check(source).diagnostics == ()
    assert _types(source) == [
        ("Text", "non_null"),
        ("Text", "nullable"),
        ("Text", "nullable"),
        ("Text", "non_null"),
    ]


@pytest.mark.parametrize(
    ("call", "message"),
    [
        (
            "concat(code)",
            "Invalid arguments for function concat: expected at least 2, got 1",
        ),
        (
            "concat()",
            "Invalid arguments for function concat: expected at least 2, got 0",
        ),
        (
            "concat(code, qty)",
            "Invalid argument type for function concat at position 2: "
            "expected Text, got Int",
        ),
        (
            "concat(code, tag, True)",
            "Invalid argument type for function concat at position 3: "
            "expected Text, got Bool",
        ),
        (
            "concat(code, amount * 2)",
            "Invalid argument type for function concat at position 2: "
            "expected Text, got Decimal",
        ),
    ],
)
def test_concat_refuses_one_argument_and_a_non_text_argument(
    call: str, message: str
) -> None:
    result = check(_CONCAT_SOURCE + f"        value = {call}\n")

    assert [(d.code, d.message) for d in result.diagnostics] == [("PIE-S2104", message)]


_PAD_SOURCE = (
    "type Label = Text\n"
    "shape Item:\n"
    "    code: Text\n"
    "    note: Text | None\n"
    "    tag: Label\n"
    "    qty: Int\n"
    "    due: Date | None\n"
    "    at: Timestamp\n"
    'source items: Item = postgres.table("items")\n'
    "table projected:\n"
    "    from items\n"
    "    select:\n"
)


def test_lpad_and_add_months_keep_their_types_and_none() -> None:
    source = (
        _PAD_SOURCE + '        padded = lpad(code, 5, "0")\n'
        '        tagged = lpad(tag, qty, " ")\n'
        '        noted = lpad(note, 3, "雪")\n'
        '        nulled = lpad(None, 3, "x")\n'
        "        later = add_months(due, 1)\n"
        "        stamped = add_months(date_of(at), qty)\n"
        "        unset = add_months(None, 1)\n"
        "        moved = add_months(at, qty)\n"
        "        unknown_months = add_months(at, None)\n"
    )

    assert check(source).diagnostics == ()
    assert _types(source) == [
        ("Text", "non_null"),
        ("Text", "non_null"),
        ("Text", "nullable"),
        ("Text", "nullable"),
        ("Date", "nullable"),
        ("Date", "non_null"),
        ("Date", "nullable"),
        ("Timestamp", "non_null"),
        ("Timestamp", "nullable"),
    ]


_FILL = 'fill must be a one-character Text literal, such as "0"'
_RJUST = (
    'write `lpad(code, 5, "0")`, which pads like Python `str.rjust` and never truncates'
)


@pytest.mark.parametrize(
    ("call", "code", "message"),
    [
        (
            "lpad(code, 5)",
            "PIE-S2104",
            f"Invalid arguments for function lpad: expected 3, got 2; {_FILL}",
        ),
        *(
            (
                f"lpad(code, 5, {fill})",
                "PIE-S2104",
                f"Invalid arguments for function lpad: {_FILL}",
            )
            for fill in ('"00"', '""', "None", "note", "tag")
        ),
        (
            "lpad(code, 5, 0)",
            "PIE-S2104",
            "Invalid argument type for function lpad at position 3: "
            "expected Text, got Int",
        ),
        ('rjust(code, 5, "0")', "PIE-S2103", f"Unknown function: rjust; {_RJUST}"),
        ('code.rjust(5, "0")', "PIE-S2103", f"Unknown function: code.rjust; {_RJUST}"),
        (
            "add_months(qty, 1)",
            "PIE-S2104",
            "Invalid argument type for function add_months at position 1: "
            "expected Date or Timestamp, got Int",
        ),
        (
            'add_months(at, "1")',
            "PIE-S2104",
            "Invalid argument type for function add_months at position 2: "
            "expected Int, got Text",
        ),
        (
            'add_months(due, "1")',
            "PIE-S2104",
            "Invalid argument type for function add_months at position 2: "
            "expected Int, got Text",
        ),
    ],
)
def test_lpad_and_add_months_refuse_their_variants(
    call: str, code: str, message: str
) -> None:
    result = check(_PAD_SOURCE + f"        value = {call}\n")

    assert [(d.code, d.message) for d in result.diagnostics] == [(code, message)]


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    select:\n        v = not concat(t, u)\n",
            (
                "PIE-S2105",
                'Invalid operands for operator not: expected Bool operand; a condition is a test: write `x != ""`',
            ),
        ),
        (
            "    where concat(t, u)\n    select:\n        t\n",
            (
                "PIE-S2202",
                'Expected Bool expression in where clause; a condition is a test: write `x != ""`',
            ),
        ),
    ],
)
def test_concat_is_text_in_a_condition_over_a_row_of_unknown_type(
    body: str, expected: tuple[str, str]
) -> None:
    result = check(
        'source items = postgres.table("items")\nquery q:\n    from items\n' + body
    )

    assert [
        (d.code, d.message) for d in result.diagnostics if d.severity == "error"
    ] == [expected]


_EXTREMA_SOURCE = (
    "shape Item:\n"
    "    a: Int\n"
    "    b: Int | None\n"
    "    x: Float\n"
    "    t: Text\n"
    "    u: Text | None\n"
    "    d: Date\n"
    "    ts: Timestamp\n"
    "    ts2: Timestamp | None\n"
    "    uu: UUID\n"
    "    flag: Bool\n"
    'source items: Item = postgres.table("items")\n'
    "table projected:\n"
    "    from items\n"
)


def test_max_and_min_of_two_values_keep_their_type_and_are_none_when_either_is() -> (
    None
):
    source = (
        _EXTREMA_SOURCE + "    select:\n"
        "        hi = max(a, b)\n"
        "        lo = min(a, 3)\n"
        "        tie = max(a, a)\n"
        "        word = min(t, u)\n"
        "        ratio = max(x, 1.5)\n"
        "        day = min(d, d)\n"
        "        nested = max(a, min(b, 3))\n"
        "        late = max(ts, ts2)\n"
        "        key = min(uu, uu)\n"
        "        both = max(flag, flag)\n"
        # 766 expression nodes, within the bound of 1000.
        "        five = max(a, max(a, max(a, max(a, a))))\n"
    )

    assert check(source).diagnostics == ()
    assert _types(source) == [
        ("Int", "nullable"),
        ("Int", "non_null"),
        ("Int", "non_null"),
        ("Text", "nullable"),
        ("Float", "non_null"),
        ("Date", "non_null"),
        ("Int", "nullable"),
        ("Timestamp", "nullable"),
        ("UUID", "non_null"),
        ("Bool", "non_null"),
        ("Int", "non_null"),
    ]


_NONE_AT = (
    "Invalid argument type for function {} at position {}: expected a non-None "
    "value, got None"
)
_NOT_ONE_TYPE = (
    "Invalid argument types for function {}: expected same canonical comparable type"
)
_NEST = (
    "Aggregate function {0} expects 1 arguments, got 3; for more values, nest "
    "two-argument calls: {0}(a, {0}(b, c))"
)


@pytest.mark.parametrize(
    ("lets", "call", "expected"),
    [
        ("", "max(a, None)", ("PIE-S2104", _NONE_AT.format("max", 2), 17)),
        ("", "min(None, a)", ("PIE-S2104", _NONE_AT.format("min", 1), 17)),
        (
            "    let k = None\n",
            "max(a, k)",
            ("PIE-S2104", _NONE_AT.format("max", 2), 17),
        ),
        ("", "max(t, 1)", ("PIE-S2104", _NOT_ONE_TYPE.format("max"), 17)),
        (
            "",
            'min(x, Decimal("1.5"))',
            (
                "PIE-S2105",
                "Invalid operands for function min: a Decimal does not mix with a "
                "Float, here Float and Decimal; write 1.5 for Decimal(1.5)",
                17,
            ),
        ),
        ("", "max(a, max(t, a))", ("PIE-S2104", _NOT_ONE_TYPE.format("max"), 24)),
        # An argument's own error is reported once, at the argument.
        ("", "max(nosuch, 1)", ("PIE-S2102", "Unknown field: nosuch", 21)),
        ("", "max(a, b, 1)", ("PIE-S2309", _NEST.format("max"), 17)),
        ("", "min(a, None, None)", ("PIE-S2309", _NEST.format("min"), 17)),
        # Each call writes its arguments out again, so a nest is bounded as a
        # def's expansion is.
        (
            "",
            "max(a, max(a, max(a, max(a, max(a, a)))))",
            (
                "PIE-S2399",
                "The expansion of max has 3070 expression nodes nested 16 deep; "
                "an expansion, with its arguments, has at most 1000 nodes nested "
                "at most 64 deep",
                17,
            ),
        ),
    ],
)
def test_max_and_min_refuse_none_values_that_do_not_compare_and_more_arguments(
    lets: str, call: str, expected: tuple[str, str, int]
) -> None:
    result = check(_EXTREMA_SOURCE + lets + f"    select:\n        value = {call}\n")
    code, message, column = expected

    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
        if d.severity == "error"
    ] == [(code, message, 16 + bool(lets), column)]


@pytest.mark.parametrize(
    ("body", "call", "expected"),
    [
        ("max(x, y)", "bigger(a, None)", ("PIE-S2104", _NONE_AT.format("max", 2), 17)),
        ("min(y, x)", "bigger(a, None)", ("PIE-S2104", _NONE_AT.format("min", 1), 17)),
        (
            "max(x + 1, y)",
            "bigger(a, None)",
            ("PIE-S2104", _NONE_AT.format("max", 2), 17),
        ),
        (
            "max(x, y)",
            "bigger(a, bigger(a, None))",
            ("PIE-S2104", _NONE_AT.format("max", 2), 27),
        ),
        # The def reports an argument that does not fit its parameter.
        (
            "max(x, y)",
            "bigger(a, t)",
            (
                "PIE-S2395",
                "Invalid argument for def bigger at position 2 (y): expected "
                "Int | None, got Text",
                17,
            ),
        ),
        # A hand-written conditional reports its own comparison.
        (
            "y if x < y else x",
            "bigger(a, None)",
            (
                "PIE-S2105",
                "Invalid operands for operator <: comparison with null is never true",
                17,
            ),
        ),
    ],
)
def test_a_none_that_reaches_max_or_min_through_a_def_is_reported_at_the_def_call(
    body: str, call: str, expected: tuple[str, str, int]
) -> None:
    result = check(
        "def bigger(x: Int, y: Int | None) -> Int | None: return "
        + body
        + "\n"
        + _EXTREMA_SOURCE
        + f"    select:\n        value = {call}\n"
    )
    code, message, column = expected

    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
        if d.severity == "error"
    ] == [(code, message, 17, column)]


def test_a_same_file_callable_named_max_or_min_keeps_the_meaning_it_had() -> None:
    """A constraint, derive or relationship named `max` leaves a two-argument
    `max` call to the aggregate's arity check, as before; a `def` of the name
    is refused as before."""

    shadowed = check(
        "constraint max(value: Int, other: Int) -> Bool: return value > other\n"
        + _EXTREMA_SOURCE
        + "    select:\n        value = max(a, a)\n"
    )
    defined = check(
        "def min(x: Int, y: Int) -> Int: return x if x < y else y\n"
        + _EXTREMA_SOURCE
        + "    select:\n        value = min(a, a)\n"
    )

    assert [(d.code, d.message) for d in shadowed.diagnostics] == [
        ("PIE-S2309", "Aggregate function max expects 1 arguments, got 2")
    ]
    assert [(d.code, d.message) for d in defined.diagnostics] == [
        (
            "PIE-S2398",
            "Def min has the name of a built-in function; a def cannot shadow one",
        )
    ]


def test_abs_keeps_its_argument_type_and_nullability() -> None:
    # A null argument is read as a Decimal.
    shapes = (
        "type Age = Int\n"
        "shape User:\n"
        "    count: Int\n"
        "    score: Float | None\n"
        "    age: Age\n"
        "    amount: Decimal | None\n"
        "    name: Text\n"
        'source users: User = postgres.table("users")\n'
        "table projected:\n"
        "    from users\n"
    )
    items = (
        "    select:\n"
        "        a = abs(count)\n"
        "        b = abs(score)\n"
        "        c = abs(age)\n"
        "        d = abs(-1.5)\n"
        "        e = abs(amount)\n"
        "        f = abs(None)\n"
        "        h = abs(Float(-1.5))\n"
    )
    assert _types(shapes + items) == [
        ("Int", "non_null"),
        ("Float", "nullable"),
        ("Int", "non_null"),
        ("Decimal", "non_null"),
        ("Decimal", "nullable"),
        ("Decimal", "nullable"),
        ("Float", "non_null"),
    ]
    result = check(
        shapes + "    where abs(count)\n" + items + "        g = abs(name)\n"
    )
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
    ] == [
        (
            "PIE-S2202",
            "Expected Bool expression in where clause; a condition is a test: write `x != 0`",
            11,
            11,
        ),
        (
            "PIE-S2104",
            "Invalid argument type for function abs at position 1: "
            "expected Int, Float, Decimal or Duration, got Text",
            20,
            13,
        ),
    ]

    # No signature fixes its type beside an argument of unknown type, such as
    # a field of a source without a shape; as a condition it is a number.
    result = check(
        'source items = postgres.table("items")\n'
        "table projected:\n"
        "    from items\n"
        "    where abs(t)\n"
        "    select:\n"
        "        a = abs(t) * 2\n"
        "        b = abs(t) in (1.5, 2.5)\n"
    )
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
    ] == [
        (
            "PIE-S2303",
            "Source items has no bound shape; row schema is unknown",
            1,
            1,
        ),
        (
            "PIE-S2202",
            "Expected Bool expression in where clause; a condition is a test: write `x != 0`",
            4,
            11,
        ),
    ]


def _types(source: str) -> list[tuple[str, str]]:
    """The select items' (type, nullability) of relation `projected`, from `explain`."""
    return [
        (item.type.name, item.type.nullability)
        for item in projections(source)["projected"].values()
    ]
