"""The calls and operators of `Duration` in SQL emission: one table over the rows
of `tests/_pietto_sql_time.py`, and Python's own answer for every row."""

from __future__ import annotations

from collections.abc import Callable, Iterable
from datetime import date, datetime, timedelta
from decimal import Decimal
import re
from typing import Any

from _pietto_sql_time import FIELDS, FIRST, LAST, LAST_TIME

MICROSECOND = timedelta(microseconds=1)
LONGEST = 999_999_999_999_999_999
FIRST_TIME = datetime(1000, 1, 1)
ORIGIN = datetime(2000, 1, 3)


class Outside(Exception):
    """The result leaves its range; the detail word of the failure."""


def lasting(microseconds: int | None) -> int | None:
    if microseconds is not None and abs(microseconds) > LONGEST:
        raise Outside("duration_overflow")
    return microseconds


def between(first: Any, second: Any) -> int | None:
    """`second - first` in microseconds."""
    if first is None or second is None:
        return None
    return int((second - first) // MICROSECOND)


def times(count: int | None, unit: int) -> int | None:
    return None if count is None else lasting(count * unit)


def moved(value: Any, microseconds: int | None) -> Any:
    """A Timestamp, or by whole days a Date, moved by a Duration."""
    if value is None or microseconds is None:
        return None
    word = "timestamp" if isinstance(value, datetime) else "date"
    first, last = (FIRST_TIME, LAST_TIME) if word == "timestamp" else (FIRST, LAST)
    try:
        result = value + timedelta(microseconds=microseconds)
    except OverflowError:
        raise Outside(f"{word}_out_of_range") from None
    if not first <= result <= last:
        raise Outside(f"{word}_out_of_range")
    return result


def binned(width: int, value: datetime | None, origin: datetime = ORIGIN) -> Any:
    if value is None:
        return None
    count = (value - origin) // MICROSECOND
    try:
        return moved(origin, count // width * width)
    except Outside:
        raise Outside("timestamp_out_of_range") from None


def nearest(dividend: int | None, divisor: int | None) -> int | None:
    """`dividend / divisor` rounded once, a tie away from zero."""
    if dividend is None or divisor is None:
        return None
    if divisor == 0:
        raise Outside("duration_division_by_zero")
    count, rest = divmod(abs(dividend), abs(divisor))
    count += 2 * rest >= abs(divisor)
    return count if (dividend < 0) == (divisor < 0) else -count


def mean(values: Iterable[int | None]) -> int | None:
    """`avg` of Durations."""
    known = [value for value in values if value is not None]
    return nearest(sum(known), len(known)) if known else None


def seconds(microseconds: int | None) -> Decimal | None:
    return None if microseconds is None else Decimal(microseconds).scaleb(-6)


HOUR = 3_600_000_000
DAY = 24 * HOUR
Row = dict[str, Any]

# Each form's answer; a Duration is its microseconds, as the SQL gives it.
FORMS: dict[str, Callable[[Row], Any]] = {
    "tn - ts": lambda r: between(r["ts"], r["tn"]),
    "ts - tn": lambda r: between(r["tn"], r["ts"]),
    "dn - d": lambda r: between(r["d"], r["dn"]),
    "microseconds(n)": lambda r: times(r["n"], 1),
    "milliseconds(n)": lambda r: times(r["n"], 1_000),
    "seconds(n)": lambda r: times(r["n"], 1_000_000),
    "minutes(n)": lambda r: times(r["n"], 60_000_000),
    "hours(m)": lambda r: times(r["m"], HOUR),
    "days(m)": lambda r: times(r["m"], DAY),
    "weeks(m)": lambda r: times(r["m"], 7 * DAY),
    "days(-3)": lambda r: -3 * DAY,
    "ts + hours(-1)": lambda r: moved(r["ts"], -HOUR),
    "hours(-1) + tn": lambda r: moved(r["tn"], -HOUR),
    "tn - minutes(m)": lambda r: moved(r["tn"], _minus(times(r["m"], 60_000_000))),
    "ts + (tn - ts)": lambda r: r["tn"],
    "d + days(m)": lambda r: moved(r["d"], times(r["m"], DAY)),
    "days(-2) + d": lambda r: moved(r["d"], -2 * DAY),
    "dn - weeks(m)": lambda r: moved(r["dn"], _minus(times(r["m"], 7 * DAY))),
    "(tn - ts) + (tn - ts)": lambda r: times(between(r["ts"], r["tn"]), 2),
    "days(n) - minutes(m)": lambda r: _less(
        times(r["n"], DAY), times(r["m"], 60_000_000)
    ),
    "-(tn - ts)": lambda r: between(r["tn"], r["ts"]),
    "abs(tn - ts)": lambda r: _absolute(between(r["ts"], r["tn"])),
    "(tn - ts) * 3": lambda r: times(between(r["ts"], r["tn"]), 3),
    "m * (tn - ts)": lambda r: (
        None if r["m"] is None else times(between(r["ts"], r["tn"]), r["m"])
    ),
    "(tn - ts) / 3": lambda r: nearest(between(r["ts"], r["tn"]), 3),
    # An odd number of microseconds is a tie.
    "microseconds(n) / -2": lambda r: nearest(times(r["n"], 1), -2),
    "(tn - ts) / id": lambda r: nearest(between(r["ts"], r["tn"]), r["id"]),
    "total_seconds(tn - ts)": lambda r: seconds(between(r["ts"], r["tn"])),
    "date_bin(minutes(15), ts)": lambda r: binned(15 * 60_000_000, r["ts"]),
    "date_bin(days(7), tn)": lambda r: binned(7 * DAY, r["tn"]),
    'date_bin(hours(1) + minutes(30), ts, "2024-01-01 00:10:00")': lambda r: binned(
        90 * 60_000_000, r["ts"], datetime(2024, 1, 1, 0, 10)
    ),
    "tn - ts > minutes(30)": lambda r: _above(between(r["ts"], r["tn"]), HOUR // 2),
}


def _minus(value: int | None) -> int | None:
    return None if value is None else -value


def _less(left: int | None, right: int | None) -> int | None:
    return None if left is None or right is None else lasting(left - right)


def _absolute(value: int | None) -> int | None:
    return None if value is None else abs(value)


def _above(value: int | None, least: int) -> bool | None:
    return None if value is None else value > least


def expected(form: str, row: tuple[Any, ...]) -> Any:
    """Python's answer, or `Outside` with the detail word of the failure."""
    return FORMS_AND_FAILS[form](
        dict(zip((name for name, _, _ in FIELDS), row, strict=True))
    )


# A row for which every form has a value.
MIDDLE: tuple[Any, ...] = (1, ORIGIN, date(2000, 1, 3), -1, ORIGIN, date(2000, 1, 3), 1)

# One row each, and the forms of FORMS and FAILS that fail for it.
FAILING: dict[str, tuple[Any, ...]] = {
    "first": (1, FIRST_TIME, FIRST, -1, FIRST_TIME, FIRST, -1),
    "last": (1, LAST_TIME, LAST, 1, LAST_TIME, LAST, 1),
    # The last count of days that a Duration holds is 11574074.
    "wide": (1, ORIGIN, FIRST, 11_574_075, ORIGIN, FIRST, 2**62),
    "widest": (1, ORIGIN, FIRST, -(2**63), ORIGIN, FIRST, 2**63 - 1),
    "zero": (1, ORIGIN, FIRST, 0, ORIGIN, FIRST, 0),
    # No Duration is there to divide by 0.
    "none by zero": (1, ORIGIN, FIRST, 0, None, None, None),
}
FAILS: dict[str, Callable[[Row], Any]] = {
    "ts + microseconds(n)": lambda r: moved(r["ts"], times(r["n"], 1)),
    "ts - microseconds(-1)": lambda r: moved(r["ts"], 1),
    "d + days(n)": lambda r: moved(r["d"], times(r["n"], DAY)),
    "days(n)": lambda r: times(r["n"], DAY),
    "days(11574074) + days(n)": lambda r: _less(11574074 * DAY, times(r["n"], -DAY)),
    "(tn - ts) / n": lambda r: nearest(between(r["ts"], r["tn"]), r["n"]),
    "(tn - ts) / n / n": lambda r: nearest(
        nearest(between(r["ts"], r["tn"]), r["n"]), r["n"]
    ),
    "date_bin(days(7), ts)": lambda r: binned(7 * DAY, r["ts"]),
    "date_bin(days(11574074), ts)": lambda r: binned(11574074 * DAY, r["ts"]),
}
FORMS_AND_FAILS = {**FORMS, **FAILS}

# Averages over all rows of `rows`, read through a table that computes a form as `w`: `v`
# beside `k`.
SPANS = "table spans:\n    from rows\n    select id, m, w = {form}\n\nquery result:"
AVERAGES = {
    "group": "    from spans\n    group by m\n    select k = m, v = avg(w)\n",
    "window": "    from spans\n    select k = id, v = avg(w) window(order by id)\n",
}
AVERAGED = ("tn - ts", "microseconds(n)", "-microseconds(n)", "ts - tn")


def averages(query: str, form: str, rows: Iterable[tuple[Any, ...]]) -> dict[Any, Any]:
    """Python's answer to a query of AVERAGES: its `v` by its `k`."""
    named = [
        dict(zip((name for name, _, _ in FIELDS), row, strict=True)) for row in rows
    ]
    values = {
        "-microseconds(n)": lambda r: _minus(times(r["n"], 1)),
        **FORMS,
    }[form]
    if query == "group":
        return {
            row["m"]: mean(values(r) for r in named if r["m"] == row["m"])
            for row in named
        }
    return {
        row["id"]: mean(values(r) for r in named if r["id"] <= row["id"])
        for row in named
    }


# The columns that hold an infinite time beside the rest of MIDDLE, and the forms that read one.
INFINITE: dict[tuple[str, tuple[str, str]], list[str]] = {
    (word, fields): [
        form for form in FORMS_AND_FAILS if set(fields) & set(re.findall(r"\w+", form))
    ]
    for word in ("-infinity", "infinity")
    for fields in (("ts", "d"), ("tn", "dn"))
}


# What a project states for the values of each form that is no Date and no Timestamp.
DURATION = {"kind": "duration", "unit": "microsecond"}


def is_date(value: Any) -> bool:
    return isinstance(value, date) and not isinstance(value, datetime)
