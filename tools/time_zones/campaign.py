"""Convert in every listed time zone on one target, through ``execute()``, and compare with Python.

    engine-slot postgres -- uv run python tools/time_zones/campaign.py postgres [EVERY]
    engine-slot mysql -- uv run python tools/time_zones/campaign.py mysql [EVERY]
    uv run python tools/time_zones/campaign.py duckdb [EVERY]

It runs again with each move of the ``tzdata`` pin and of a server's or DuckDB's pin
(docs/development.md). Python reads the rules of the pinned ``tzdata`` package, never the
computer's. The times lie around each change of offset from 1800 to 2100 of each zone, or of each
EVERY-th one: ``local`` over UTC times, ``instant`` with each policy over local times. What a target
calls by its name stays out: a time outside the civil range, and on MySQL outside its window. A
rule that differs from 1970 on fails the run; the earlier ones, which a target may keep in another
form, are listed.
"""

from __future__ import annotations

from datetime import UTC, datetime, timedelta
import multiprocessing
from pathlib import Path
import sys
import tempfile
from typing import Any

import tzdata

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT), str(ROOT / "tests")]

import pyarrow as pa  # noqa: E402

import _pietto_sql_instants as instants  # noqa: E402
import _pietto_sql_zones as zones  # noqa: E402
from pietto import execution  # noqa: E402
from scripts.gen_time_zones import offset_changes  # noqa: E402

EPOCH = datetime(1970, 1, 1)
SPAN = (datetime(1800, 1, 1), datetime(2100, 1, 1))
TICK = timedelta(microseconds=1)
MINUTES = timedelta(minutes=17)
CALLS = ("local", "earlier", "later", "raise")
WORKERS = 16
Row = tuple[Any, ...]
# What the workers inherit: an access holds a password and is never pickled.
ACCESS: list[Any] = []


def names() -> list[str]:
    package = Path(tzdata.__file__).parent
    return [n for n in (package / "zones").read_text("ascii").split() if n != "UTC"]


def answer(target: str, call: str, zone: str, time: datetime) -> Any:
    """Python's answer, or the word of the failure."""
    try:
        if call == "local":
            return zones.local(target, time, zone)
        return zones.instant(target, time, zone, call)
    except instants.Outside as word:
        return str(word)


def times(zone: str) -> tuple[list[datetime], list[datetime]]:
    """The times in UTC and the local ones around each change of offset."""
    path = Path(tzdata.__file__).parent / "zoneinfo" / zone
    utc, civil = {datetime(2024, 1, 15), datetime(2024, 7, 15)}, set[datetime]()
    for second in offset_changes(path.read_bytes()):
        at = EPOCH + timedelta(seconds=second)
        if not SPAN[0] <= at < SPAN[1]:
            continue
        around = (at - TICK, at, at + TICK, at - MINUTES, at + MINUTES)
        utc.update(around)
        for time in around:
            shown = zones.local("postgres", time, zone)
            assert shown is not None
            civil.update((shown, shown + MINUTES, shown - MINUTES))
    return sorted(utc), sorted(civil or utc)


def rows(target: str, listed: list[str]) -> list[Row]:
    """The rows of `_pietto_sql_instants`, whose `n` is ten times the number of the zone and a
    group: 0 a time in UTC, 2 a local time with one instant, 4 another, and one more before 1970."""
    found: list[Row] = []
    for number, zone in enumerate(listed):
        utc, civil = times(zone)
        for time, group in [*((t, 0) for t in utc), *((t, 2) for t in civil)]:
            call = "raise" if group else "local"
            given = answer(target, call, zone, time)
            if given in ("local_time_missing", "local_time_duplicate"):
                group = 4
            elif isinstance(given, str):
                continue
            at, ts = (EPOCH, time) if group else (time, EPOCH)
            group += time < EPOCH
            found.append((len(found) + 1, at, None, ts, 10 * number + group, None))
    return found


def table(some: list[Row]) -> Any:
    zoned = pa.timestamp("us", tz="UTC")
    types = [pa.int64(), zoned, zoned, pa.timestamp("us"), pa.int64(), pa.int64()]
    columns = [
        [v.replace(tzinfo=UTC) if at in (1, 2) and v else v for v in column]
        for at, column in enumerate(zip(*some, strict=True))
    ]
    return pa.table(
        {
            name: pa.array(column, type=kind)
            for (name, *_), column, kind in zip(
                instants.FIELDS, columns, types, strict=True
            )
        }
    )


def converted(root: Path, target: str, call: str, zone: str, where: str) -> Any:
    """What `execute()` gives for some rows, by `id`, or the word of its failure."""
    form = "local(at" if call == "local" else "instant(ts"
    policy = "" if call == "local" else f', "{call}"'
    query = instants.compiled(
        root,
        target,
        body=f"    from rows\n    where {where}\n    select:\n        id\n"
        f'        v = {form}, "{zone}"{policy})\n',
    )
    route, premise = {
        "postgres": (
            "postgres_rows",
            execution.PostgresDeploymentPremise(
                schemas=("public", "pg_catalog"), verify="catalog"
            ),
        ),
        "mysql": (
            "mysql_rows",
            execution.MySQLDeploymentPremise(schemas=("phase66",), verify="catalog"),
        ),
        "duckdb": ("duckdb_arrow", None),
    }[target]
    try:
        with execution.execute(
            query, route=route, access=ACCESS[0], premise=premise, parameters=None
        ) as result:
            found = [r for batch in result for r in pa.record_batch(batch).to_pylist()]
    except execution.AttemptFailed as error:
        return error.failure.detail or error.failure.code
    return {
        row["id"]: row["v"].astimezone(UTC).replace(tzinfo=None)
        if row["v"].tzinfo
        else row["v"]
        for row in found
    }


def judge(work: tuple[str, int, str, list[Row]]) -> tuple[int, list[str], bool]:
    """Each call over the rows of one zone, and a `raise` over the first time of each failure."""
    target, number, zone, own = work
    judged, wrong, early = 0, list[str](), False
    with tempfile.TemporaryDirectory() as directory:

        def ask(call: str, some: list[Row], where: str) -> Any:
            nonlocal judged
            judged += len(some)
            root = Path(directory) / str(judged)
            return converted(root, target, call, zone, where)

        for old in (0, 1):
            for call in CALLS:
                groups = {"local": (0,), "raise": (2,)}.get(call, (2, 4))
                codes = [10 * number + group + old for group in groups]
                some = [r for r in own if r[4] in codes]
                want = {
                    r[0]: answer(target, call, zone, r[1 if call == "local" else 3])
                    for r in some
                }
                where = " or ".join(f"n == {code}" for code in codes)
                if some and (got := ask(call, some, where)) != want:
                    early = early or bool(old)
                    wrong += [] if old else [f"{zone} {call}: {got!s:.200}"]
        alone: dict[str, Row] = {}
        for row in own:
            if row[4] == 10 * number + 4:
                alone.setdefault(answer(target, "raise", zone, row[3]), row)
        for word, row in alone.items():
            if (got := ask("raise", [row], f"id == {row[0]}")) != word:
                wrong.append(f"{zone} {word}: {got!s:.200}")
    return judged, wrong, early


def serve(target: str, some: list[Row], directory: Path) -> Any:
    """A server of its own with the rows, and the access of the routes."""
    from _pietto_harness_generated_forms_differential import _prepare, _resource

    resource = _resource(target, directory / "server")
    try:
        ACCESS[:] = [_prepare(resource)[0]]
        cursor, pg = resource.manager.cursor(), target == "postgres"
        name = "phase66 safe int source"
        relation = f'public."{name}"' if pg else f"phase66.`{name}`"
        if not pg:
            password = resource._passwords[1]
            ACCESS[:] = [
                execution.MySQLAccess(
                    "localhost",
                    resource.port,
                    "phase66",
                    "pietto_query",
                    password,
                    str(resource.ca_path),
                    "pietto_query@%",
                )
            ]
            cursor.execute("SET SESSION sql_log_bin = 0")
            cursor.execute(
                "CREATE DATABASE IF NOT EXISTS phase66"
                " CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin"
            )
            cursor.execute("GRANT SELECT ON phase66.* TO 'pietto_query'@'%'")
        at, civil = ("timestamptz", "timestamp") if pg else ("datetime", "datetime")
        cursor.execute(
            f"CREATE TABLE {relation} (id bigint PRIMARY KEY,"
            f" {'at' if pg else '`at`'} {at}(6) NOT NULL, bt {at}(6), ts {civil}(6) NOT NULL,"
            " n bigint NOT NULL, m bigint)"
        )
        if pg:
            cursor.execute(f"GRANT SELECT ON {relation} TO pietto_query")
        values = ", ".join(f"${i}" if pg else "%s" for i in range(1, 7))
        stored = [
            (r[0], r[1].replace(tzinfo=UTC) if pg else r[1], *r[2:]) for r in some
        ]
        for start in range(0, len(stored), 5_000):
            cursor.executemany(
                f"INSERT INTO {relation} VALUES ({values})",
                stored[start : start + 5_000],
            )
        resource.manager.commit()
    except BaseException:
        resource.cleanup()
        raise
    return resource


def main(arguments: list[str]) -> int:
    if arguments[:1] not in (["postgres"], ["mysql"], ["duckdb"]):
        raise SystemExit("usage: campaign.py postgres|mysql|duckdb [EVERY]")
    target, every = arguments[0], int(arguments[1]) if arguments[1:] else 1
    listed = names()[::every]
    some = rows(target, listed)
    own: dict[int, list[Row]] = {}
    for row in some:
        own.setdefault(row[4] // 10, []).append(row)
    work = [(target, number, listed[number], own[number]) for number in own]
    with tempfile.TemporaryDirectory() as directory:
        resource = None
        if target == "duckdb":
            ACCESS[:] = [execution.DuckDBArrowInput("rows", table(some))]
        else:
            resource = serve(target, some, Path(directory))
        try:
            with multiprocessing.get_context("fork").Pool(WORKERS) as pool:
                results = pool.map(judge, work, chunksize=4)
        finally:
            if resource is not None:
                resource.cleanup()
    wrong = [text for _, texts, _ in results for text in texts]
    early = [zone for (_, _, zone, _), (*_, other) in zip(work, results) if other]
    judged = sum(count for count, *_ in results)
    print(
        f"{target}: {len(listed)} zones, {judged} values, {len(wrong)} wrong from 1970"
    )
    print(f"other rules before 1970 in {len(early)}: {', '.join(early)}")
    print("\n".join(wrong[:20]))
    return bool(wrong)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
