"""`local` and `instant` in named zones: one table of forms, its rows and Python's own answer for
each, by the rules of the pinned `tzdata` package and never by the computer's.

The fields, their storages and the projects are those of `_pietto_sql_instants`."""

from __future__ import annotations

from collections.abc import Callable
from datetime import UTC, date, datetime, timedelta
from functools import cache
from pathlib import Path
from typing import Any
from zoneinfo import ZoneInfo

import tzdata

from _pietto_cli_public import emit_sql
from _pietto_sql_instants import FIELDS, FIRST, LAST, SHAPE, Outside

TARGETS = ("postgres", "mysql", "duckdb")
NEW_YORK, PARIS, TOKYO = "America/New_York", "Europe/Paris", "Asia/Tokyo"
Row = dict[str, Any]


@cache
def _zone(name: str) -> ZoneInfo:
    path = Path(tzdata.__file__).parent / "zoneinfo" / name
    with path.open("rb") as file:
        return ZoneInfo.from_file(file, key=name)


def _within(target: str, value: datetime, first: datetime, last: datetime) -> None:
    if target == "mysql" and not first <= value < last:
        raise Outside("time_zone_out_of_range")


def _kept(value: datetime, word: str) -> datetime:
    if not FIRST <= value <= LAST:
        raise Outside(word)
    return value


def local(target: str, at: datetime | None, zone: str) -> datetime | None:
    """The civil time of `at`, a naive datetime in UTC."""
    if at is None:
        return None
    _within(target, at, datetime(1970, 1, 1, 0, 0, 1), datetime(2038, 1, 1))
    try:
        civil = at.replace(tzinfo=UTC).astimezone(_zone(zone)).replace(tzinfo=None)
    except OverflowError:
        raise Outside("timestamp_out_of_range") from None
    return _kept(civil.replace(fold=0), "timestamp_out_of_range")


def instant(
    target: str, ts: datetime | None, zone: str, policy: str = "earlier"
) -> datetime | None:
    """The time in UTC, a naive datetime, that `ts` means in `zone`."""
    if ts is None:
        return None
    _within(target, ts, datetime(1970, 1, 2, 0, 0, 1), datetime(2037, 12, 31))

    def at(fold: int) -> datetime:
        offset = ts.replace(tzinfo=_zone(zone), fold=fold).utcoffset()
        assert offset is not None
        try:
            return ts - offset
        except OverflowError:
            raise Outside("instant_out_of_range") from None

    earlier, later = at(0), at(1)
    skipped = earlier > later
    if policy == "raise" and earlier != later:
        raise Outside("local_time_missing" if skipped else "local_time_duplicate")
    picked = earlier if policy != "later" or skipped else later
    return _kept(picked, "instant_out_of_range")


def _day(target: str, row: Row) -> datetime | None:
    civil = local(target, row["at"], NEW_YORK)
    assert civil is not None
    midnight = datetime(civil.year, civil.month, civil.day)
    return instant(target, midnight, NEW_YORK)


def _date(value: datetime | None) -> date | None:
    return None if value is None else value.date()


# Each form's answer, for a target and a row.
FORMS: dict[str, Callable[[str, Row], Any]] = {
    f'local(at, "{NEW_YORK}")': lambda t, r: local(t, r["at"], NEW_YORK),
    f'local(bt, "{TOKYO}")': lambda t, r: local(t, r["bt"], TOKYO),
    'local(at, "Australia/Lord_Howe")': lambda t, r: local(
        t, r["at"], "Australia/Lord_Howe"
    ),
    # PostgreSQL would read this name as one hour for all times.
    'local(at, "CET")': lambda t, r: local(t, r["at"], "CET"),
    f'local(at + hours(n), "{PARIS}")': lambda t, r: local(
        t, r["at"] + timedelta(hours=r["n"]), PARIS
    ),
    f'instant(ts, "{NEW_YORK}")': lambda t, r: instant(t, r["ts"], NEW_YORK),
    f'instant(ts, "{NEW_YORK}", "earlier")': lambda t, r: instant(t, r["ts"], NEW_YORK),
    f'instant(ts, "{NEW_YORK}", "later")': lambda t, r: instant(
        t, r["ts"], NEW_YORK, "later"
    ),
    f'instant(ts, "{NEW_YORK}", "raise")': lambda t, r: instant(
        t, r["ts"], NEW_YORK, "raise"
    ),
    f'instant(ts, "{PARIS}", "later")': lambda t, r: instant(
        t, r["ts"], PARIS, "later"
    ),
    'instant(ts, "CET")': lambda t, r: instant(t, r["ts"], "CET"),
    f'instant("2024-03-10 02:30:00", "{NEW_YORK}")': lambda t, r: datetime(
        2024, 3, 10, 7, 30
    ),
    # The start of the day in the zone, a day of 23 or 25 hours among them.
    f'instant(date_trunc("day", local(at, "{NEW_YORK}")), "{NEW_YORK}")': _day,
    f'local(instant(ts, "{PARIS}"), "{TOKYO}")': lambda t, r: local(
        t, instant(t, r["ts"], PARIS), TOKYO
    ),
    f'date_of(local(bt, "{TOKYO}"))': lambda t, r: _date(local(t, r["bt"], TOKYO)),
    f'at < instant(ts, "{PARIS}")': lambda t, r: r["at"] < _some(t, r),
}


def _some(target: str, row: Row) -> datetime:
    value = instant(target, row["ts"], PARIS)
    assert value is not None
    return value


def expected(target: str, form: str, row: tuple[Any, ...]) -> Any:
    """Python's answer for a row, or the `Outside` that names its failure."""
    values = dict(zip((name for name, *_ in FIELDS), row, strict=True))
    try:
        return FORMS[form](target, values)
    except Outside as failure:
        return failure


TICK = timedelta(microseconds=1)
# The hours that New York (07:00 and 06:00 UTC) and Paris (01:00 UTC) skip and show twice, one
# microsecond on either side of each, an ordinary day and None. Every target converts them.
ROWS: tuple[tuple[Any, ...], ...] = tuple(
    (number, at, bt, ts, n, None)
    for number, (at, bt, ts, n) in enumerate(
        (
            (
                datetime(2024, 7, 1, 12),
                datetime(2024, 7, 1, 15),
                datetime(2024, 7, 1),
                0,
            ),
            (datetime(2024, 3, 10, 7), None, datetime(2024, 3, 10, 2), 1),
            (
                datetime(2024, 3, 10, 7) - TICK,
                datetime(2024, 3, 10, 7),
                datetime(2024, 3, 10, 2) - TICK,
                -1,
            ),
            (datetime(2024, 3, 10, 7) + TICK, None, datetime(2024, 3, 10, 3) - TICK, 2),
            (datetime(2024, 11, 3, 5), None, datetime(2024, 3, 10, 3), 24),
            (datetime(2024, 11, 3, 6), None, datetime(2024, 11, 3, 1), 0),
            (datetime(2024, 11, 3, 6) - TICK, None, datetime(2024, 11, 3, 1) - TICK, 0),
            (datetime(2024, 11, 3, 6) + TICK, None, datetime(2024, 11, 3, 2) - TICK, 0),
            (datetime(2024, 11, 3, 7), None, datetime(2024, 11, 3, 2), 0),
            (datetime(2024, 3, 31, 1), None, datetime(2024, 3, 31, 2, 30), -1),
            (datetime(2024, 10, 27, 1), None, datetime(2024, 10, 27, 2, 30), 1),
            (datetime(1970, 1, 2, 0, 0, 1), None, datetime(1970, 1, 2, 0, 0, 1), 0),
            (datetime(2037, 12, 30), None, datetime(2037, 12, 31) - TICK, 0),
        )
    )
)
# Times that MySQL does not convert, and those whose zone takes them out of the range.
OUTSIDE: tuple[tuple[Any, ...], ...] = (
    (1, FIRST, None, FIRST, 0, None),
    (2, LAST, None, LAST, 0, None),
    (3, datetime(1969, 7, 1), None, datetime(1969, 7, 1), 0, None),
    (4, datetime(2050, 7, 1), None, datetime(2050, 7, 1), 0, None),
)


# What a PostgreSQL column of a time can hold beside a time.
INFINITE = ("-infinity", "infinity")
# The second row fails by itself in each query of LIMITS, which leaves it out: by a LIMIT, or by a
# test in the relation of two conversions, of which each server stores the first for its size.
LIMITED: tuple[tuple[Any, ...], ...] = (
    (1, datetime(2024, 7, 1), None, datetime(2024, 7, 1), 1, None),
    (2, LAST, None, datetime(2024, 3, 10, 2, 30), 2, None),
)
LIMITS = {
    name: f"    from rows\n    select id, v = {form}\n    order by n, id\n    limit 1\n"
    for name, form in {
        "local": f'local(at, "{TOKYO}")',
        "instant": f'instant(ts, "{NEW_YORK}", "raise")',
    }.items()
} | {
    "filtered": f"""    from rows
    let day = instant(date_trunc("day", local(at, "{PARIS}")), "{PARIS}")
    let next = instant(date_trunc("day", local(day + hours(36), "{PARIS}")), "{PARIS}")
    where n != 2 and next > day
    select id, v = next - day
"""
}


def body(form: str) -> str:
    return f"    from rows\n    select:\n        id\n        v = {form}\n"


def file_text(target: str, query: str, before: str = "") -> str:
    """A single file of one query over the rows, and of the tables `before` it."""
    return (
        f"{SHAPE}    row_key = unique(id)\n"
        f'source rows: Row = {target}.table("rows")\n{before}query result:\n{query}'
    )


def file_sql(directory: Path, target: str, query: str, before: str = "") -> str:
    """The SQL of the query of `file_text`."""
    text = file_text(target, query, before)
    emitted = emit_sql(directory, text, target, "--format", "json")
    assert emitted.code == 0, emitted.json["diagnostics"]
    return str(emitted.json["artifacts"][-1]["sql"])
