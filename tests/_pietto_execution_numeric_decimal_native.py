"""Bounded native witnesses for exact Decimal quotients, averages and roundings.

The SQL is what `emit-sql` writes, and the cases are the quotients nearest to a tie: MySQL's
manual does not promise that it cuts a quotient instead of rounding it, and a server that
rounds its quotients fails here. Run explicitly; importing this module creates no database.
"""

from __future__ import annotations

import argparse
from decimal import Context, Decimal
from fractions import Fraction
import json
from pathlib import Path
import random
from typing import Any, NamedTuple

import _pietto_semantic_public as single_file
from _pietto_execution_numeric_avg_native import ROOT, _run, _write
from _pietto_target_conformance_resources import Resources, error_fact

TABLE = "pietto_decimal"
MODES = (
    "half_away_from_zero",
    "half_even",
    "toward_zero",
    "away_from_zero",
    "floor",
    "ceiling",
)
WIDE = Context(prec=200)


class Shape(NamedTuple):
    """The digits of a dividend and a divisor."""

    a: tuple[int, int]
    b: tuple[int, int]

    @property
    def places(self) -> int:
        return max(self.a[1], self.b[1], 12)


# The last two fill MySQL's nine words of nine digits, the last with its 30 decimal places.
SHAPES = (
    Shape((12, 2), (12, 2)),
    Shape((12, 2), (4, 2)),
    Shape((18, 4), (18, 4)),
    Shape((38, 10), (12, 2)),
    Shape((9, 9), (9, 9)),
    Shape((38, 0), (18, 0)),
    Shape((30, 14), (18, 5)),
    Shape((46, 2), (9, 0)),
    Shape((38, 10), (30, 26)),
    Shape((15, 0), (38, 30)),
)
AVERAGED = ((12, 2), (38, 10), (46, 3), (30, 24), (46, 29))
RATIO = Shape((12, 2), (12, 2))


def rounded(value: Fraction, places: int, mode: str = MODES[0]) -> Fraction:
    unit = Fraction(10) ** places
    whole, rest = divmod(abs(value) * unit, 1)
    negative = value < 0
    up = {
        "half_away_from_zero": rest >= Fraction(1, 2),
        "half_even": rest + whole % 2 > Fraction(1, 2) and rest >= Fraction(1, 2),
        "toward_zero": False,
        "away_from_zero": rest > 0,
        "floor": rest > 0 and negative,
        "ceiling": rest > 0 and not negative,
    }[mode]
    return (whole + up) * (-1 if negative else 1) / unit


def _decimal(unscaled: int, scale: int) -> Decimal:
    return Decimal(unscaled).scaleb(-scale, context=WIDE)


def _limit(whole: int, places: int, widest: int) -> int:
    """What a value of `whole` integer digits rounded at `places` stays below in its type,
    which holds 38 digits or those of its widest operand."""
    return 10 ** (min(whole + places, max(38, widest)) - places)


def _nearest(divisor: int, shift: int, above: bool) -> int:
    """The least dividend whose quotient, times 10 ** shift, is 1 / (2 * divisor) above or
    below a tie. No dividend is nearer; the divisor shares no factor with 10."""
    half = (divisor + (1 if above else -1)) // 2
    return half * pow(10**shift, -1, divisor) % divisor


def quotients(shape: Shape, places: int) -> list[tuple[Decimal, Decimal]]:
    """Dividends and divisors whose quotients are next to a tie at `places`, on a tie, whole
    or of the largest digits that their type holds."""
    rng = random.Random(f"{shape} {places}")
    (pa, sa), (pb, sb) = shape
    shift = sb + places - sa
    pairs = []
    for _ in range(60):
        divisor = rng.randrange(10 ** (pb - 1) + 1, 10**pb, 10) + 2 * rng.randrange(2)
        for above in (True, False):
            if shift < 0:
                continue
            least = _nearest(divisor, shift, above)
            most = (10**pa - 1 - least) // divisor
            if most >= 0:
                sign = rng.choice((1, -1))
                near = least + divisor * rng.randint(0, most)
                pairs.append((sign * near, rng.choice((1, -1)) * divisor))
        pairs.append((rng.randrange(-(10**pa) + 1, 10**pa), divisor))
    top, unit = 10**pa - 1, 10**pb - 1
    pairs += [
        (top, 1),
        (-top, unit),
        (top, unit),
        (1, unit),
        (0, unit),
        (5, 10),
        (5, 4),
    ]
    limit = _limit(pa - sa + sb, places, max(pa, pb))
    return [
        (_decimal(a, sa), _decimal(b, sb))
        for a, b in pairs
        if abs(b) < 10**pb
        and abs(rounded(Fraction(a * 10**sb, b * 10**sa), places)) < limit
    ]


def absent(shape: Shape) -> list[tuple[None, Decimal]]:
    """No dividend, over a divisor and over zero."""
    return [(None, _decimal(unit, shape.b[1])) for unit in (1, 0)]


def groups(digits: tuple[int, int], places: int) -> list[list[Decimal | None]]:
    """Values whose averages are next to a tie at `places`, None among them."""
    precision, scale = digits
    top = _limit(precision - scale, places, precision) * 10**scale - 1
    found: list[list[Decimal | None]] = [[None], [None, _decimal(1, scale)]]
    found += [[_decimal(top, scale)] * 41, [_decimal(-top, scale)] * 7 + [None]]
    for count in (3, 7, 9, 11, 13, 37, 99):
        for above in (True, False):
            total = _nearest(count, places - scale, above) + count * (top // 2 // count)
            values = [total // count] * (count - 1)
            values.append(total - sum(values))
            found.append([_decimal(value, scale) for value in values])
    return found


def statement(
    target: str,
    shape: Shape,
    expression: str,
    grouped: bool = False,
    keyed: bool = False,
) -> str:
    """The SQL of one expression over the fields `a` and `b`, as `emit-sql` writes it, over the
    rows of one `id` if it is `grouped`, or as the key of a group if it is `keyed`."""
    head = "".join(
        f"    {name}: Decimal({digits[0]}, {digits[1]}) | None\n"
        for name, digits in zip("ab", shape, strict=True)
    )
    clause = "    group by id\n" if grouped else ""
    items = f"id, r = {expression}"
    if keyed:
        clause = f"    let k = {expression}\n    group by k\n"
        items = "id = min(id), r = k"
    source = (
        f"shape Row:\n    id: Int\n{head}\n"
        f'source rows: Row = {target}.table("{TABLE}")\n\n'
        f"query q:\n    from rows\n{clause}    select {items}\n"
    )
    return single_file.sql(source, target)["q"]


def checks(shape: Shape) -> list[tuple[str, int, Any]]:
    """Expressions over one quotient, the places that they round it to, and their value."""
    places = shape.places

    def mode(name: str) -> Any:
        return lambda a, b: rounded(a / b, 1, name)

    return [
        ("a / b", places, lambda a, b: rounded(a / b, places)),
        ("round(a / b, 1)", 1, mode(MODES[0])),
        ("round(a / b * 100, 1)", 3, lambda a, b: rounded(100 * a / b, 1)),
        ("a % b", places, lambda a, b: a - b * rounded(a / b, 0, "toward_zero")),
        *((f'round(a / b, 1, "{name}")', 1, mode(name)) for name in MODES[1:]),
    ]


def averages(shape: Shape) -> list[tuple[str, int]]:
    """Averages of the dividend, and the places that they are rounded to."""
    finer = shape.a[1] + 1
    return [("avg(a)", shape.places), (f"round(avg(a), {finer})", finer)]


def ratios() -> list[tuple[str, Any]]:
    """Quotients with an average as an operand, whose own 12 decimal places count, and their
    values from the `a` and the `b` of a group of RATIO's digits."""

    def mean(values: list[Fraction]) -> Fraction:
        return rounded(sum(values, Fraction()) / len(values), 12)

    def ratio(a: list[Fraction], b: list[Fraction]) -> Fraction:
        return rounded(mean(a) / mean(b), 12)

    return [
        ("avg(a) / 7", lambda a, b: rounded(mean(a) / 7, 12)),
        ("avg(a) / avg(b)", ratio),
        ("sum(a) / avg(b)", lambda a, b: rounded(sum(a, Fraction()) / mean(b), 12)),
        ("round(avg(a) / avg(b), 8)", lambda a, b: rounded(ratio(a, b), 8)),
    ]


def ratio_groups() -> list[list[tuple[Decimal, Decimal]]]:
    rng = random.Random("ratios")
    top = 10 ** RATIO.a[0] - 1
    return [
        [
            (_decimal(rng.randint(1, top), 2), _decimal(rng.randint(1, top), 2))
            for _ in range(rng.choice((3, 7)))
        ]
        for _ in range(40)
    ]


def keys() -> list[tuple[Shape, str, list[tuple[Decimal, Decimal]], int]]:
    """Keys whose values MySQL would clamp to one, as wide as the digits that its own `/`
    declares, with their rows and the divisor's value where the key writes it."""
    one, cent = Decimal(1), Decimal("0.01")
    wide = [(Decimal(digit * 60), cent) for digit in "987"]
    whole = [(Decimal(digit * 37), one) for digit in "78"]
    return [
        (Shape((65, 2), (9, 2)), "round(a / b)", wide, 0),
        (Shape((38, 0), (1, 0)), "round(a / 3)", whole, 3),
    ]


def validate(name: str, expected: dict[int, Fraction | None], rows: Any) -> int:
    """The number of exact answers; the first wrong one is an error."""
    if len(rows) != len(expected):
        raise ValueError(f"{name}: {len(rows)} rows of {len(expected)}")
    for identity, value in rows:
        found = None if value is None else Fraction(value)
        if found != expected[identity]:
            raise ValueError(f"{name}: row {identity} is {value}, not exact")
    return len(rows)


def _table(connection: Any, target: str, shape: Shape, rows: list[tuple]) -> None:
    quote = '"' if target == "postgres" else "`"
    table = f"{quote}{TABLE}{quote}"
    (pa, sa), (pb, sb) = shape
    _run(connection, target, f"DROP TABLE IF EXISTS {table}")
    _run(
        connection,
        target,
        f"CREATE TABLE {table} (id BIGINT NOT NULL, "
        f"a DECIMAL({pa}, {sa}) NULL, b DECIMAL({pb}, {sb}) NULL)",
    )
    if target == "postgres":
        _run(connection, target, f"GRANT SELECT ON {table} TO pietto_query")
    for start in range(0, len(rows), 200):
        values = ", ".join(
            "(" + ", ".join("NULL" if v is None else f"{v:f}" for v in row) + ")"
            for row in rows[start : start + 200]
        )
        _run(connection, target, f"INSERT INTO {table} VALUES {values}")


def observe(resource: Any, target: str) -> list[dict[str, Any]]:
    cases = []
    # MySQL's own `/` and AVG take this many more places; the emitted SQL takes none of it.
    sessions = (
        [f"SET SESSION div_precision_increment = {n}" for n in (4, 0, 30)]
        if target == "mysql"
        else [""]
    )

    def answers(name: str, sql: str, expected: dict[int, Fraction | None]) -> None:
        for session in sessions:
            if session:
                _run(resource.query, target, session)
            rows, _ = _run(resource.query, target, sql, fetch=True)
            cases.append({"case": name, "rows": validate(name, expected, rows)})

    for shape in SHAPES:
        for expression, places, value in checks(shape):
            pairs = [*quotients(shape, places), *absent(shape)]
            rows = [(identity, *pair) for identity, pair in enumerate(pairs)]
            _table(resource.manager, target, shape, rows)
            expected = {
                identity: None if a is None else value(Fraction(a), Fraction(b))
                for identity, a, b in rows
            }
            answers(
                f"{shape} {expression}", statement(target, shape, expression), expected
            )
    for digits in AVERAGED:
        shape = Shape(digits, (1, 0))
        for expression, places in averages(shape):
            values = groups(digits, places)
            rows = [(k, v, None) for k, group in enumerate(values) for v in group]
            _table(resource.manager, target, shape, rows)
            present = [
                [Fraction(v) for v in group if v is not None] for group in values
            ]
            expected = {
                k: rounded(sum(group, Fraction()) / len(group), places)
                if group
                else None
                for k, group in enumerate(present)
            }
            answers(
                f"{digits} {expression}",
                statement(target, shape, expression, grouped=True),
                expected,
            )
    found = ratio_groups()
    rows = [(k, a, b) for k, group in enumerate(found) for a, b in group]
    _table(resource.manager, target, RATIO, rows)
    for expression, value in ratios():
        expected = {
            k: value(
                *([Fraction(v) for v in side] for side in zip(*group, strict=True))
            )
            for k, group in enumerate(found)
        }
        sql = statement(target, RATIO, expression, grouped=True)
        answers(f"{RATIO} {expression}", sql, expected)
    for shape, expression, pairs, divisor in keys():
        rows = [(identity, *pair) for identity, pair in enumerate(pairs)]
        _table(resource.manager, target, shape, rows)
        expected: dict[int, Fraction | None] = {
            identity: rounded(Fraction(a) / (divisor or Fraction(b)), 0)
            for identity, a, b in rows
        }
        sql = statement(target, shape, expression, keyed=True)
        answers(f"{shape} group by {expression}", sql, expected)
    return cases


def run(target: str, directory: Path) -> dict[str, Any]:
    """Acquire one owned fixture, observe every case, then clean it up."""
    if directory.exists():
        raise ValueError("witness directory already exists")
    pins = json.loads((ROOT / "tests/phase66_target_pins.json").read_text())
    directory.mkdir(mode=0o700, parents=True)
    resource = Resources(target, pins["targets"][target], directory)
    report: dict[str, Any] = {"target": target, "status": "STARTED", "cases": []}
    try:
        resource.acquire()
        for text, sensitive in resource.role_statements():
            _run(resource.manager, target, text)
            resource.event("role_statement", sensitive=sensitive)
        resource.query = resource.connect(query=True)
        report["cases"] = observe(resource, target)
        report["status"] = "PASS"
    except BaseException as error:
        report["status"] = "FAILED"
        report["failure"] = error_fact(error, "decimal_witness")
        raise
    finally:
        report["cleanup"] = resource.cleanup()
        if report["cleanup"]["status"] != "success":
            report["status"] = "FAILED"
        _write(directory / "report.json", report)
    if report["cleanup"]["status"] != "success":
        raise RuntimeError("Decimal witness resource cleanup failed")
    return report


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--target", choices=("postgres", "mysql"), required=True)
    parser.add_argument("--directory", type=Path, required=True)
    args = parser.parse_args()
    run(args.target, args.directory)
    return 0


if __name__ == "__main__":  # pragma: no cover - explicit native entry point
    raise SystemExit(main())
