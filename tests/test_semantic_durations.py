"""`Duration`: exact signed microseconds, its constructors, operators and aggregates."""

from __future__ import annotations

import pytest

from _pietto_semantic_check import check, projections
from _pietto_semantic_time import CIVIL_TEXT, program, refused, typed

DAYS = "write `days(n)` or `weeks(n)`"
NUMBER = (
    "write `seconds(n)` for the Duration of a number, or `total_seconds(d)` for the "
    "number of a Duration"
)
RATIO = "write `total_seconds(a) / total_seconds(b)` for the ratio of two Durations"
SMALLER = "write a fraction in a smaller unit, such as `minutes(90)` for 1.5 hours"
FRACTION = "write a fraction with Int values, such as `d * 2 / 3` for `d / 1.5`"
SECONDS = "write `total_seconds(d)`, the exact seconds of a Duration as a Decimal"
MOVES = "a Date takes only `+` and `-` of whole days, and `-` of another Date"
PARTS = (
    "write `d + days(n)` to move it, add_months to move it by months, or read its parts with "
    "year, quarter, month, day, weekday, day_of_year, iso_year, iso_week or date_trunc"
)


@pytest.mark.parametrize(
    ("item", "type_name"),
    (
        ("b - a", "Duration"),
        ("d - d", "Duration"),
        ("a + minutes(30)", "Timestamp"),
        ("minutes(30) + a", "Timestamp"),
        ("a - (b - a)", "Timestamp"),
        ("d + days(n)", "Date"),
        ("weeks(1) + d", "Date"),
        ("d - weeks(n)", "Date"),
        ("hours(1) + minutes(30)", "Duration"),
        ("hours(1) - f", "Duration"),
        ("f * n", "Duration"),
        ("n * f", "Duration"),
        ("f / n", "Duration"),
        ("total_seconds(f) / total_seconds(b - a)", "Decimal"),
        ("a - None", "Duration"),
    ),
)
def test_an_operator_types_times_and_durations(item: str, type_name: str) -> None:
    assert typed(item)[0] == type_name


@pytest.mark.parametrize(
    ("item", "expected"),
    (
        ("microseconds(n)", ("Duration", "non_null")),
        ("milliseconds(n)", ("Duration", "non_null")),
        ("seconds(-90)", ("Duration", "non_null")),
        ("minutes(m)", ("Duration", "nullable")),
        ("hours(n + 1)", ("Duration", "non_null")),
        ("days(None)", ("Duration", "nullable")),
        ("weeks(1)", ("Duration", "non_null")),
        ("total_seconds(f)", ("Decimal", "non_null")),
        ("abs(f)", ("Duration", "non_null")),
        ("-f", ("Duration", "non_null")),
        ("+f", ("Duration", "non_null")),
        ("f if n > 1 else None", ("Duration", "nullable")),
        ("coalesce(minutes(m), hours(0))", ("Duration", "non_null")),
        ("nullif(f, hours(0))", ("Duration", "nullable")),
        ("max(f, hours(1))", ("Duration", "non_null")),
        ("f > minutes(30)", ("Bool", "non_null")),
        ("minutes(1) < f <= hours(1)", ("Bool", "non_null")),
        ("f in (minutes(1), hours(1))", ("Bool", "non_null")),
        ("same_value(f, hours(1))", ("Bool", "non_null")),
        # Aggregates and windows, in the argument forms that a number has.
        ("sum(f)", ("Duration", "non_null")),
        ("sum(b - a)", ("Duration", "non_null")),
        ("avg(b - a)", ("Duration", "nullable")),
        ("min(f)", ("Duration", "nullable")),
        ("max(b - a)", ("Duration", "nullable")),
        ("count_distinct(f)", ("Int", "non_null")),
        ("sum(f) window(order by id)", ("Duration", "non_null")),
        ("lag(f) window(order by id)", ("Duration", "nullable")),
        ("row_number() window(partition by f order by f, id)", ("Int", "non_null")),
    ),
)
def test_a_duration_keeps_its_type_and_none(
    item: str, expected: tuple[str, str]
) -> None:
    assert typed(item) == expected


def test_total_seconds_keeps_six_decimal_places() -> None:
    assert typed("Decimal(total_seconds(f), 18, 6)")[0] == "Decimal"
    ((code, message, _),) = refused("Decimal(total_seconds(f), 18, 5)")
    assert (code, "the value has 6 decimal places" in message) == ("PIE-S2104", True)


def test_a_date_moves_by_a_let_that_is_written_in_days() -> None:
    assert typed("d + week", "    let week = days(7)\n")[0] == "Date"


@pytest.mark.parametrize(
    ("item", "operator", "rule", "hint"),
    (
        ("d + hours(24)", "+", "a Date moves by whole days", DAYS),
        ("d + days(1.5)", "+", "a Date moves by whole days", DAYS),
        ("d - f", "-", "a Date moves by whole days", DAYS),
        ("d + (days(1) + days(1))", "+", "a Date moves by whole days", DAYS),
        ("f + 1", "+", "a Duration does not mix with an Int in `+`", NUMBER),
        ("ratio - f", "-", "a Duration does not mix with a Float in `-`", NUMBER),
        ("f * f", "*", "a Duration is multiplied by an Int", SMALLER),
        ("f * ratio", "*", "a Duration is multiplied by an Int", SMALLER),
        ("f / f", "/", "a Duration is divided by an Int", RATIO),
        ("n / f", "/", "a Duration is divided by an Int", SECONDS),
        ("f / 0.5", "/", "a Duration is divided by an Int", FRACTION),
        ("f / ratio", "/", "a Duration is divided by an Int", FRACTION),
        ("f % 2", "%", "a Duration takes no `%`", SECONDS),
        (
            "f - a",
            "-",
            "a Duration is taken from a Duration, a Timestamp, an Instant or a Date",
            "write `ts - d` with the Duration on the right",
        ),
        (
            "d - a",
            "-",
            "a Date does not mix with a Timestamp in `-`",
            "write `date_of(ts)` for the Date of a Timestamp",
        ),
        (
            'a - "2024-01-31 00:00:00"',
            "-",
            "a Timestamp does not mix with a Text in `-`",
            'write the literal as a constant, such as `start: Timestamp = "2024-01-31 00:00:00"`',
        ),
        (
            'd - "2024-01-31"',
            "-",
            "a Date does not mix with a Text in `-`",
            'write the literal as a constant, such as `start: Date = "2024-01-31"`',
        ),
        (
            'i - "2024-01-31 00:00:00"',
            "-",
            "an Instant does not mix with a Text in `-`",
            'write the literal as an Instant, such as `instant("2024-01-31 00:00:00", "UTC")`',
        ),
        (
            "f < 60",
            "<",
            "expected comparable operands, got Duration and Int",
            NUMBER,
        ),
    ),
)
def test_a_refused_operator_names_the_rule_and_the_way(
    item: str, operator: str, rule: str, hint: str
) -> None:
    message = f"Invalid operands for operator {operator}: {rule}; {hint}"
    assert refused(item) == [("PIE-S2105", message, hint)]


@pytest.mark.parametrize(
    ("name", "argument", "cause", "way"),
    (
        ("min", "d + f", "a Date moves by whole days", DAYS),
        ("max", "f / 0.5", "a Duration is divided by an Int", FRACTION),
        ("sum", "f * 1.5", "a Duration is multiplied by an Int", SMALLER),
        ("avg", "f + 1", "a Duration does not mix with an Int in `+`", NUMBER),
        # No total of a Date and no deviation of a Duration exists.
        ("sum", "d + f", "a Date moves by whole days", None),
        # The way moves the time.
        ("sum", "d - n", MOVES, None),
        ("avg", "d * 2", MOVES, None),
        ("max", "d - n", MOVES, PARTS),
        (
            "sum",
            "d - a",
            "a Date does not mix with a Timestamp in `-`",
            "write `date_of(ts)` for the Date of a Timestamp",
        ),
        ("stddev", "f * 1.5", "a Duration is multiplied by an Int", None),
    ),
)
def test_an_aggregate_over_a_refused_operator_names_the_way(
    name: str, argument: str, cause: str, way: str | None
) -> None:
    # The way is a call, which no aggregate takes in its argument.
    ((code, message, suggestion),) = refused(f"{name}({argument})")
    assert (code, message.endswith(f"; {suggestion}")) == ("PIE-S2315", True)
    assert suggestion == (
        f"{cause}, and no {name} of it exists yet"
        if way is None
        else f"{cause}; {way} and select the expression under a name in one query and "
        f"`{name}` that name in another that reads it with `from`"
    )


RANGE = "a Duration holds at most 999999999999.999999 seconds, about 31,688 years"
WHOLE = (
    "a Duration holds whole microseconds, and this number has a part of one; write "
    "`microseconds(n)` with a whole number"
)


@pytest.mark.parametrize(
    ("item", "message"),
    (
        (
            "microseconds(1.5)",
            f"Invalid arguments for function microseconds: {WHOLE}",
        ),
        (
            "seconds(0.0000001)",
            f"Invalid arguments for function seconds: {WHOLE}",
        ),
        # A third has no last digit, so the number is not a whole 1,200,000,000 microseconds.
        ("hours(1.0 / 3)", f"Invalid arguments for function hours: {WHOLE}"),
        (
            "seconds(-9999999999999.5)",
            f"Invalid arguments for function seconds: {RANGE}",
        ),
        ("days(11574075.0)", f"Invalid arguments for function days: {RANGE}"),
        (
            f"days({'9' * 64}.0)",
            f"Invalid arguments for function days: {RANGE}",
        ),
        (
            "minutes()",
            "Invalid arguments for function minutes: expected 1, got 0",
        ),
        (
            "total_seconds(n)",
            "Invalid argument type for function total_seconds at position 1: expected "
            "Duration, got Int",
        ),
        ("days(11574075)", f"Invalid arguments for function days: {RANGE}"),
        (
            "microseconds(-1000000000000000000)",
            f"Invalid arguments for function microseconds: {RANGE}",
        ),
    ),
)
def test_a_refused_constructor_says_why(item: str, message: str) -> None:
    way = WHOLE.partition("; ")[2] if message.endswith(WHOLE) else None
    assert refused(item) == [("PIE-S2104", message, way)]


@pytest.mark.parametrize(
    ("count", "type_name"),
    (
        ("ratio", "Float"),
        ("Float(1.5)", "Float"),
        ("Decimal(n, 10, 1)", "Decimal"),
        ("1.5 * n", "Decimal"),
        ("1.5 if n > 1 else 0.5", "Decimal"),
    ),
)
def test_a_unit_counts_a_computed_number_as_an_int(count: str, type_name: str) -> None:
    hint = (
        "only a number that the query writes may have decimal places, such as "
        "`hours(1.5)`"
    )
    message = "Invalid argument type for function hours at position 1: expected Int, "
    assert refused(f"hours({count})") == [
        ("PIE-S2104", f"{message}got {type_name}; {hint}", hint)
    ]


@pytest.mark.parametrize(
    ("item", "lets", "type_name"),
    (
        ("seconds(1.5)", "", "Duration"),
        ("seconds(-0.000001)", "", "Duration"),
        ("microseconds(2.0)", "", "Duration"),
        ("minutes(0.5 + 1)", "", "Duration"),
        ("hours(half)", "    let half = 0.5\n", "Duration"),
        ("seconds(999999999999.999999)", "", "Duration"),
        ("d + days(2.0)", "", "Date"),
        ("date_bin(minutes(7.5), a)", "", "Timestamp"),
    ),
)
def test_a_unit_takes_a_number_with_decimal_places(
    item: str, lets: str, type_name: str
) -> None:
    assert typed(item, lets)[0] == type_name


def test_a_unit_takes_a_decimal_constant() -> None:
    constant = "HALF: Decimal(2, 1) = 0.5\n"
    assert check(constant + program("hours(HALF)")).diagnostics == ()


def test_the_ends_of_the_range_are_durations() -> None:
    for item in ("days(11574074)", "microseconds(-999999999999999999)"):
        assert typed(item) == ("Duration", "non_null")


@pytest.mark.parametrize(
    ("call", "unit"),
    (("second(5)", "seconds"), ("minute(30)", "minutes"), ("hour(n)", "hours")),
)
def test_a_part_of_a_number_names_the_constructor(call: str, unit: str) -> None:
    hint = f"write `{unit}(n)` for a Duration"
    ((code, message, suggestion),) = refused(call)
    assert (code, suggestion) == ("PIE-S2104", hint)
    assert message.endswith(f"expected Timestamp, got Int; {hint}")


@pytest.mark.parametrize(
    ("call", "written"),
    (
        ("datediff(a, b)", "`total_seconds(b - a)`"),
        ("dateadd(a, 1)", "`ts + hours(n)`"),
        ("timedelta(1)", "`days(n)`"),
        ("unix_timestamp(a)", "`total_seconds(ts - start)`"),
        ("time_bucket(days(1), a)", "`date_bin(width, ts)`"),
        ("months(1)", "`add_months(x, n)`"),
    ),
)
def test_a_habit_names_the_duration_form(call: str, written: str) -> None:
    ((code, message, suggestion),) = refused(call)
    assert (code, suggestion) == ("PIE-S2103", message.partition("; ")[2])
    assert suggestion is not None and written in suggestion


@pytest.mark.parametrize("key", ("f", "i"))
def test_the_new_types_are_keys_of_each_clause(key: str) -> None:
    fields = program("f").partition("query result:")[0]
    queries = (
        f"query grouped:\n    from trips\n    group by {key}\n    select {key}, n = count()\n"
        f"query sorted:\n    from trips\n    select id, {key}\n    order by {key}, id\n"
        "query joined:\n    from trips\n    let other = trips\n"
        f"    inner join other on other.{key} == trips.{key}\n"
        "    select id = trips.id\n"
    )
    assert check(fields + queries).diagnostics == ()


# `date_bin` counts buckets of one written width from one written origin.
@pytest.mark.parametrize(
    ("item", "nullability"),
    (
        ("date_bin(minutes(15), a)", "non_null"),
        ("date_bin(minutes(15), b)", "nullable"),
        ("date_bin(hours(1) + minutes(30), a)", "non_null"),
        ('date_bin(weeks(1), a, "2024-01-01 00:00:00")', "non_null"),
    ),
)
def test_date_bin_gives_a_timestamp(item: str, nullability: str) -> None:
    assert typed(item) == ("Timestamp", nullability)


WIDTH = (
    "the width is a positive Duration that the query writes, such as days(7) or "
    "hours(1) + minutes(30)"
)


@pytest.mark.parametrize(
    ("item", "reason"),
    (
        ("date_bin(minutes(0), a)", WIDTH),
        ("date_bin(minutes(1) + minutes(-2), a)", WIDTH),
        ("date_bin(minutes(n), a)", WIDTH),
        ("date_bin(f, a)", WIDTH),
        (
            "date_bin(days(1), a, a)",
            'the origin is a Timestamp that the query writes, such as "2024-01-01 '
            '00:00:00"',
        ),
        (
            'date_bin(days(1), a, "2024-01-01")',
            f"the Text literal at position 3 is no Timestamp; {CIVIL_TEXT}",
        ),
        (
            'date_bin(days(1), a, "0999-12-31 23:59:59")',
            f"the Text literal at position 3 is no Timestamp; {CIVIL_TEXT}",
        ),
        ("date_bin(days(1))", "expected 2 or 3, got 1"),
    ),
)
def test_date_bin_refuses_what_is_not_written(item: str, reason: str) -> None:
    message = f"Invalid arguments for function date_bin: {reason}"
    way = CIVIL_TEXT if CIVIL_TEXT in reason else None
    assert refused(item) == [("PIE-S2104", message, way)]


def test_date_bin_reads_a_text_only_as_its_origin() -> None:
    message = (
        "Invalid argument type for function date_bin at position 2: expected Timestamp, "
        "got Text"
    )
    assert refused('date_bin(days(1), "2024-01-01 00:00:00")') == [
        ("PIE-S2104", message, None)
    ]


def test_a_sum_that_doubles_at_each_let_is_no_width() -> None:
    # Forty names write 2**40 units; the check stops long before.
    lets = "    let w0 = minutes(1)\n" + "".join(
        f"    let w{last + 1} = w{last} + w{last}\n" for last in range(40)
    )
    # The limit on expanded names is an error of its own behind it.
    (code, message, _), (limit, *_) = refused("date_bin(w40, a)", lets)
    assert limit == "PIE-S2328"
    assert (code, message.endswith(WIDTH)) == ("PIE-S2104", True)


@pytest.mark.parametrize("name", ("Duration", "Instant"))
def test_a_type_that_a_file_declares_wins_over_the_built_in_one(name: str) -> None:
    # Before it was built in, the name could be an Int, and it still is.
    reads = (
        f"shape Trip:\n    took: {name}\n"
        'source trips: Trip = postgres.table("trips")\n'
        "query result:\n    from trips\n    select:\n        v = took + 1\n"
    )
    alias = f"type {name} = Int\n{reads}"
    assert check(alias).diagnostics == ()
    assert projections(alias)["result"]["v"].type.name == "Int"
    # Without the declaration the same program is an error of the built-in type.
    assert [d.code for d in check(reads).diagnostics] == ["PIE-S2105"]
    # A declared Date never won, and does not now.
    date = f"type Date = Int\n{reads.replace(name, 'Date')}"
    assert [d.code for d in check(date).diagnostics] == ["PIE-S2105"]
    # An enum and a shape win too.
    enum = f"enum {name}: short, long\n" + reads.replace("took + 1", "took")
    assert check(enum).diagnostics == ()
    assert projections(enum)["result"]["v"].type.kind == "enum"
    shape = (
        f"shape {name}:\n    n: Int\n"
        f'source trips: {name} = postgres.table("trips")\n'
        "query result:\n    from trips\n    select:\n        v = n\n"
    )
    assert check(shape).diagnostics == ()


@pytest.mark.parametrize(
    ("declared", "admitted"),
    (
        ("type Duration = Int\n", True),
        ("type Duration = Int:\n    ensure self > 0\n", False),
        ("enum Duration:\n    short\n    long\n", False),
        ("shape Duration:\n    id: Int\n", False),
        ("type Span = Duration\nenum Duration:\n    short\n    long\n", False),
    ),
)
def test_a_def_reads_the_type_that_the_file_declares(
    declared: str, admitted: bool
) -> None:
    name = "Span" if "Span" in declared else "Duration"
    source = f"{declared}def longer(x: {name}) -> Int:\n    return x + 1\n"
    codes = [d.code for d in check(source).diagnostics]
    assert codes == ([] if admitted else ["PIE-S2397"])
