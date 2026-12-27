"""Generated programs whose totals can add a stored row more than once: the text of each, the
rows of its tables counted in Python, and the ways that the message of `check` names, written
into the program as a reader would write them."""

from __future__ import annotations

from collections.abc import Callable, Iterator
from dataclasses import dataclass, replace
import random
import re

import _pietto_sql_check_project as projects

FIELDS = {
    "orders": {"id": "Int", "region": "Int?", "amount": "Int?", "fee": "Int"},
    "lines": {"order_id": "Int", "line_no": "Int", "qty": "Int?"},
    "pays": {"order_id": "Int", "paid": "Int"},
}
_KEYS = {
    "orders": "    order_key = unique(id)\n",
    "lines": "    line_key = unique(order_id, line_no)\n",
}
type Values = dict[str, int | None]
type Stored = dict[str, list[Values]]
type Totals = dict[tuple[int | None, ...], float | None]


def declarations(target: str) -> str:
    text = ""
    for name, fields in FIELDS.items():
        columns = "".join(
            f"    {field}: {kind.replace('?', ' | None')}\n"
            for field, kind in fields.items()
        )
        text += (
            f"shape {name.title()}:\n{columns}{_KEYS.get(name, '')}\n"
            f"source {name}: {name.title()} = "
            f"{projects.CONNECTORS[target].format(name)}\n\n"
        )
    return text


def stored(seed: int) -> Stored:
    """Rows in which only the declared keys are unique."""
    draw = random.Random(f"rows {seed}")
    orders: list[dict[str, int | None]] = [
        {
            "id": at,
            "region": draw.choice([1, 1, 2, None]),
            "amount": draw.choice([5, 5, 7, None]),
            "fee": draw.randrange(4),
        }
        for at in range(1, 7)
    ]
    lines: list[dict[str, int | None]] = [
        {"order_id": at, "line_no": number, "qty": draw.choice([1, 2, 3, None])}
        for at in range(1, 7)
        for number in range(1, 1 + draw.randrange(4))
    ]
    pays: list[dict[str, int | None]] = [
        {"order_id": draw.randrange(1, 7), "paid": draw.randrange(3)} for _ in range(9)
    ]
    return {"orders": orders, "lines": lines, "pays": pays}


@dataclass(frozen=True)
class Value:
    """An aggregate's argument over the columns of the table: its text, the source whose row it
    is a value of, and that value, `None` where it adds none."""

    text: str
    source: str
    of: Callable[[Values], int | None]
    reads: tuple[str, ...]


def _product(row: Values) -> int | None:
    amount, fee = row["amount"], row["fee"]
    return None if amount is None or fee is None else amount * fee


VALUES = (
    Value("amount", "orders", lambda row: row["amount"], ("amount",)),
    Value("fee", "orders", lambda row: row["fee"], ("fee",)),
    Value("amount * fee", "orders", _product, ("amount", "fee")),
    Value(
        "amount if fee > 1 else 0",
        "orders",
        lambda row: row["amount"] if (row["fee"] or 0) > 1 else 0,
        ("amount", "fee"),
    ),
    Value(
        "amount if qty > 1 else None",
        "orders",
        lambda row: row["amount"] if (row["qty"] or 0) > 1 else None,
        ("amount", "qty"),
    ),
    Value(
        "fee if qty > 1 else 0",
        "orders",
        lambda row: row["fee"] if (row["qty"] or 0) > 1 else 0,
        ("fee", "qty"),
    ),
    Value(
        "fee if fee in (0, 2) else None",
        "orders",
        lambda row: row["fee"] if row["fee"] in (0, 2) else None,
        ("fee",),
    ),
    # A payment, or a constant where the order has none.
    Value("net", "pays", lambda row: row["paid"] or 0, ("net",)),
    Value("high", "orders", lambda row: row["high"], ("high",)),
    Value("qty", "lines", lambda row: row["qty"], ("qty",)),
    Value("paid", "pays", lambda row: row["paid"], ("paid",)),
)


def _shown(column: str) -> str:
    """The name of a selected column."""
    return column.split(" = ")[0].split(".")[-1]


@dataclass(frozen=True)
class Program:
    """`NAME_facts` joins orders to `others`, `NAME_kept` may read it, and `NAME` adds."""

    name: str
    others: tuple[str, ...]
    kind: str
    columns: tuple[str, ...]
    through: bool
    test: tuple[str, str, int] | None
    group: str | None
    window: bool
    call: str
    value: Value

    def table(self) -> str:
        return f"{self.name}_{'kept' if self.through else 'facts'}"

    def tables(self) -> str:
        joins = "".join(
            f"    {self.kind} join {other} on {other}.order_id == orders.id\n"
            for other in self.others
        )
        text = (
            f"table {self.name}_facts:\n    from orders\n{joins}"
            f"    select {', '.join(self.columns)}\n\n"
        )
        if self.through:
            names = ", ".join(map(_shown, self.columns))
            text += (
                f"table {self.name}_kept:\n    from {self.name}_facts\n"
                f"    where fee > 0\n    select {names}\n\n"
            )
        return text

    def head(self) -> str:
        where = f"    where {self.test[0]} > {self.test[2]}\n" if self.test else ""
        return f"    from {self.table()}\n{where}"

    def query(self, call: str | None = None) -> str:
        """The query that adds, or the one with `call` in the place of its aggregate."""
        over = f" window(partition by {self.group or ''})" if self.window else ""
        shown = call or f"{self.call}({self.value.text}){over}"
        group = f"    group by {self.group}\n" if self.group and not self.window else ""
        key = f"{self.group}, " if self.group else ""
        text = f"query {self.name}:\n{self.head()}{group}"
        return f"{text}    select {key}total = {shown}\n\n"

    def _rows(self, data: Stored) -> Iterator[tuple[Values, dict[str, int]]]:
        """The rows that the query adds, each with the place of its stored rows."""
        for at, order in enumerate(data["orders"]):
            rows: list[tuple[Values, dict[str, int]]] = [
                ({**order, "oid": order["id"]}, {"orders": at})
            ]
            for other in self.others:
                own = [
                    (place, row)
                    for place, row in enumerate(data[other])
                    if row["order_id"] == order["id"]
                ]
                rows = [
                    ({**row, **found}, {**places, other: place})
                    for row, places in rows
                    for place, found in own
                    or [(-1, dict.fromkeys(FIELDS[other]))] * (self.kind == "left")
                ]
            for row, places in rows:
                row["high"] = 1 if (row["fee"] or 0) > 1 else 0
                row["net"] = row.get("paid") or 0
                tests = [("fee", ">", 0)] * self.through
                tests += [self.test] if self.test else []
                values = [(row.get(name), least) for name, _, least in tests]
                if all(value is not None and value > least for value, least in values):
                    yield row, places

    def totals(self, data: Stored, *, once: bool) -> Totals:
        """The total of each group, with each stored row behind the value once, or with each row
        of the table."""
        groups: dict[tuple[int | None, ...], dict[object, int]] = {}
        for number, (row, places) in enumerate(self._rows(data)):
            key = (row[self.group],) if self.group else ()
            values = groups.setdefault(key, {})
            value = self.value.of(row)
            if value is not None:
                # A constant stands for no stored row: it is one of each row that has it.
                place: object = places[self.value.source]
                if not once or place == -1:
                    place = ("row", number)
                # A test of the line holds for an order once one of its lines passes it.
                values[place] = value or values.get(place, value)
        if not groups and not self.group and not self.window:
            groups[()] = {}
        return {
            key: _total(self.call, [*found.values()]) for key, found in groups.items()
        }


def _total(call: str, values: list[int]) -> float | None:
    if call == "count":
        return len(values)
    if call == "sum":
        return sum(values)
    return round(sum(values) / len(values), 9) if values else None


def programs(count: int, seed: int) -> list[Program]:
    draw = random.Random(seed)
    made = []
    for number in range(count):
        others = draw.choice([("lines",), ("lines",), ("pays",), ("lines", "pays")])
        keys = {
            "lines": ["line_no", "qty"],
            "pays": ["paid", "net = coalesce(paid, 0)"],
        }
        columns = ["region", "amount", "fee", "high = 1 if fee > 1 else 0"]
        columns += [name for other in others for name in keys[other]]
        if draw.random() < 0.3:
            columns = [name for name in columns if name != "line_no"]
        if draw.random() < 0.7:
            columns.insert(0, "oid = orders.id")
        names = {*map(_shown, columns)}
        value = draw.choice([item for item in VALUES if {*item.reads} <= names])
        tests = [("fee", ">", 1)] + [("qty", ">", 1)] * ("qty" in names)
        window = draw.random() < 0.2
        groups = ["region", "region", *({"oid"} & names), *([] if window else [None])]
        made.append(
            Program(
                name=f"q{number}",
                others=others,
                kind=draw.choice(["inner", "inner", "left"]),
                columns=tuple(columns),
                through=draw.random() < 0.3,
                test=draw.choice([None, None, *tests]),
                group=draw.choice(groups),
                window=window,
                call=draw.choice(["sum", "sum", "avg", "count"]),
                value=value,
            )
        )
    return made


_NAMES = r"`[^`]*`(?:(?:, | and )`[^`]*`)*"
_FIRST = re.compile(
    rf"(?:select (?P<columns>{_NAMES} in \w+ \w+(?:, {_NAMES} in \w+ \w+)*), )?"
    r"`group by (?P<keys>[^`]*)` in (?:a|the) first query(?: with this `where`)?"
    r", select them and `(?P<added>[^`]*)`, and take `(?P<call>[^`]*)` in "
    r"(?:a second query that reads `from` it|the second)"
)
_CALL = re.compile(r"take `(?P<call>[^`]*)`(?:, the one value of each group)?")
_THERE = re.compile(r"take `(?P<call>[^`]*)` there")


@dataclass(frozen=True)
class Way:
    """One reading that a message offers, and the program that its text makes."""

    program: Program
    once: bool
    text: str
    # Whether it counts rows, which gives 0 where there is none to add.
    counts: bool = False


def ways(program: Program, suggestion: str) -> list[Way]:
    """Each text of `suggestion` written into `program`; one that names no code is left out."""
    found = []
    first: re.Match[str] | None = None
    for text in suggestion.split("; "):
        start, _, rest = text.partition(", ")
        once = not start.startswith(("to read it once for each row", "to count"))
        if split := _FIRST.fullmatch(rest):
            first, call = split, split["call"]
        elif there := _THERE.fullmatch(rest):
            assert first is not None, suggestion
            split, call = first, there["call"]
        elif taken := _CALL.fullmatch(rest):
            written = program.tables() + program.query(taken["call"])
            counts = start.startswith("to count")
            found.append(Way(program, once, written, counts=counts))
            continue
        else:
            # A key that an author may declare, or none that the program can name.
            assert "`group by" not in text and "take `" not in text, text
            continue
        tables = _with_columns(program, split["columns"])
        keys = split["keys"]
        shown = f"{program.group}, " if program.group else ""
        group = (
            f"    group by {program.group}\n"
            if program.group and not program.window
            else ""
        )
        written = (
            f"{tables}table {program.name}_first:\n{program.head()}"
            f"    group by {keys}\n    select {keys}, {split['added']}\n\n"
            f"query {program.name}:\n    from {program.name}_first\n{group}"
            f"    select {shown}total = {call}\n\n"
        )
        found.append(Way(program, once, written))
    return found


def _with_columns(program: Program, columns: str | None) -> str:
    """The tables with the columns that a text asks them to select."""
    changed = program
    text = program.tables()
    for names, table in re.findall(rf"({_NAMES}) in table (\w+)", columns or ""):
        added = tuple(re.findall(r"`([^`]*)`", names))
        if table == f"{program.name}_facts":
            changed = replace(changed, columns=(*added, *changed.columns))
        else:
            assert table == f"{program.name}_kept", table
        text = changed.tables()
    return text
