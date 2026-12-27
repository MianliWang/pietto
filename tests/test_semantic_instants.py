"""`Instant`, and the time zone names and policies of `local` and `instant`."""

from __future__ import annotations

import pytest

from _pietto_semantic_check import check
from _pietto_semantic_time import CIVIL_TEXT, program, refused, typed

OF_AN_INSTANT = 'write `local(i, "UTC")` for the Timestamp of an Instant'
BETWEEN = (
    'write `local(i, "UTC")` for the Timestamp of an Instant, or `instant(ts, "UTC")` '
    "for the Instant of a Timestamp"
)
STATIC_ZONE = (
    'the time zone is a Text literal that the query writes, such as "America/New_York"; '
    "a zone read from a field or a parameter is not available"
)
POLICY = 'the policy is one of the literals "earlier", "later" and "raise"'


@pytest.mark.parametrize(
    ("item", "expected"),
    (
        ("i", ("Instant", "non_null")),
        ("j - i", ("Duration", "nullable")),
        ("i + hours(1)", ("Instant", "non_null")),
        ("hours(1) + i", ("Instant", "non_null")),
        ("i - f", ("Instant", "non_null")),
        ("i < j", ("Bool", "nullable")),
        ("same_value(i, j)", ("Bool", "non_null")),
        ("i if n > 1 else j", ("Instant", "nullable")),
        ("max(i, i)", ("Instant", "non_null")),
        ("max(i)", ("Instant", "nullable")),
        # Arithmetic of fields that gives a time.
        ("min(i + f)", ("Instant", "nullable")),
        ("max(a - f)", ("Timestamp", "nullable")),
        ("count_distinct(j)", ("Int", "non_null")),
        ("lag(i) window(order by id)", ("Instant", "nullable")),
        ('local(i, "America/New_York")', ("Timestamp", "non_null")),
        ('local(j, "UTC")', ("Timestamp", "nullable")),
        ('instant(b, "Asia/Kolkata")', ("Instant", "nullable")),
        ('instant(a, "Europe/Paris", "earlier")', ("Instant", "non_null")),
        ('instant(a, "Europe/Paris", "later")', ("Instant", "non_null")),
        ('instant(a, "Europe/Paris", "raise")', ("Instant", "non_null")),
        ('instant("2024-01-31 00:00:00", "UTC")', ("Instant", "non_null")),
        ('instant(now(), "UTC")', ("Instant", "non_null")),
        ('i > instant("2024-01-31 00:00:00.5", "UTC")', ("Bool", "non_null")),
        ('weekday(local(i, "Etc/GMT-5"))', ("Int", "non_null")),
    ),
)
def test_an_instant_types_as_its_own_type(item: str, expected: tuple[str, str]) -> None:
    assert typed(item) == expected


def test_a_zone_and_a_policy_may_have_a_name() -> None:
    lets = '    let home = "Europe/Paris"\n    let late = "later"\n'
    assert typed("instant(a, home, late)", lets) == ("Instant", "non_null")
    constant = 'home: Text = "Europe/Paris"\n'
    assert check(constant + program("local(i, home)")).diagnostics == ()


@pytest.mark.parametrize(
    ("item", "operator", "rule", "hint"),
    (
        ("i - a", "-", "an Instant does not mix with a Timestamp in `-`", BETWEEN),
        ("d + i", "+", "an Instant does not mix with a Date in `+`", BETWEEN),
        (
            "i < a",
            "<",
            "expected comparable operands, got Instant and Timestamp",
            BETWEEN,
        ),
        (
            'i > "2024-01-31 00:00:00"',
            ">",
            "expected comparable operands, got Instant and Text",
            'write the literal as an Instant, such as `instant("2024-01-31 00:00:00", '
            '"UTC")`',
        ),
        (
            "i + j",
            "+",
            "an Instant takes only `+` and `-` of a Duration, and `-` of another Instant",
            "write `i + hours(1)` to move an Instant, or `local(i, zone)` for the "
            "Timestamp whose parts year, hour or date_trunc read",
        ),
    ),
)
def test_an_instant_does_not_mix_with_a_civil_time(
    item: str, operator: str, rule: str, hint: str
) -> None:
    message = f"Invalid operands for operator {operator}: {rule}; {hint}"
    assert refused(item) == [("PIE-S2105", message, hint)]


@pytest.mark.parametrize(
    ("item", "hint"),
    (
        ("year(i)", 'write `year(local(i, "Europe/Paris"))`'),
        ("second(i)", 'write `second(local(i, "Europe/Paris"))`'),
        ("date_of(i)", 'write `date_of(local(i, "Europe/Paris"))`'),
        ('date_trunc("day", i)', 'write `date_trunc("day", local(i, "UTC"))`'),
        ("date_bin(days(1), i)", 'write `date_bin(width, local(i, "UTC"))`'),
        (
            "date_bin(days(1), a, i)",
            'write the origin as a literal, such as "2024-01-01 00:00:00"',
        ),
        ("add_months(i, 1)", 'write `add_months(local(i, "UTC"), n)`'),
        ("months_between(i, j)", OF_AN_INSTANT),
        ("months_between(a, i)", OF_AN_INSTANT),
        ('local(a, "UTC")', 'write `local(instant(ts, "UTC"), zone)`'),
    ),
)
def test_a_calendar_call_of_an_instant_asks_for_its_zone(item: str, hint: str) -> None:
    ((code, message, suggestion),) = refused(item)
    assert (code, suggestion) == ("PIE-S2104", hint)
    assert message.endswith(f"; {hint}")


@pytest.mark.parametrize(
    ("zone", "meant"),
    (
        ("america/new_york", "America/New_York"),
        ("utc", "UTC"),
        ("Z", "UTC"),
        ("Europe/Pariss", "Europe/Paris"),
        ("Nowhere/Nowhere", None),
        ("", None),
    ),
)
def test_an_unknown_zone_names_the_listed_one(zone: str, meant: str | None) -> None:
    hint = None if meant is None else f"did you mean `{meant}`?"
    message = f'Invalid arguments for function local: "{zone}" is no time zone name of IANA 2026f'
    assert refused(f'local(i, "{zone}")') == [
        ("PIE-S2104", message if hint is None else f"{message}; {hint}", hint)
    ]


def test_a_long_text_that_is_no_zone_is_not_repeated() -> None:
    # Any number of calls may read the one `let`.
    lets = f'    let z = "{"x" * 65}"\n'
    message = (
        "Invalid arguments for function local: the Text literal is no time zone name of "
        "IANA 2026f"
    )
    found = refused("local(i, z) if n > 1 else local(j, z)", lets)
    assert found == [("PIE-S2104", message, None)] * 2


@pytest.mark.parametrize("zone", ("+05:30", "-3", "UTC+2", "GMT +1"))
def test_an_offset_is_no_zone_name(zone: str) -> None:
    ((code, message, suggestion),) = refused(f'instant(a, "{zone}")')
    assert (code, message.endswith(f"; {suggestion}")) == ("PIE-S2104", True)
    assert suggestion == (
        'write the name of a region, such as "Asia/Kolkata", or "Etc/GMT-5" for five '
        "hours ahead of UTC, whose sign is inverted"
    )


@pytest.mark.parametrize(
    ("item", "reason"),
    (
        ("local(i, zone)", f"Invalid arguments for function local: {STATIC_ZONE}"),
        (
            'local(i, lower("UTC"))',
            f"Invalid arguments for function local: {STATIC_ZONE}",
        ),
        (
            'instant(a, "UTC", "first")',
            f"Invalid arguments for function instant: {POLICY}",
        ),
        (
            'instant(a, "UTC", zone)',
            f"Invalid arguments for function instant: {POLICY}",
        ),
        (
            'instant("soon", "UTC")',
            "Invalid arguments for function instant: the Text literal at position 1 is "
            f"no Timestamp; {CIVIL_TEXT}",
        ),
        (
            'instant("9999-12-31 23:59:59.999999", "UTC")',
            "Invalid arguments for function instant: the Text literal at position 1 is "
            f"no Timestamp; {CIVIL_TEXT}",
        ),
        (
            'instant(d, "UTC")',
            "Invalid argument type for function instant at position 1: expected "
            "Timestamp, got Date",
        ),
        (
            "instant(a)",
            "Invalid arguments for function instant: expected 2 or 3, got 1",
        ),
        ("local(i)", "Invalid arguments for function local: expected 2, got 1"),
    ),
)
def test_a_refused_conversion_says_why(item: str, reason: str) -> None:
    way = CIVIL_TEXT if CIVIL_TEXT in reason else None
    assert refused(item) == [("PIE-S2104", reason, way)]


@pytest.mark.parametrize("function", ("sum", "avg"))
def test_an_instant_has_no_total(function: str) -> None:
    ((code, message, _),) = refused(f"{function}(i)")
    assert code == "PIE-S2314"
    assert message.endswith(
        "expects Int, Float, Decimal, or Duration field argument, got Instant"
    )


def test_a_def_takes_and_gives_the_time_types() -> None:
    source = (
        "def late(at: Instant, gap: Duration) -> Bool:\n"
        '    return at + gap < instant("2024-01-31 00:00:00", "UTC")\n'
        + program("late(i, f)")
    )
    assert check(source).diagnostics == ()
