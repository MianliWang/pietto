"""A bag and None oracle of the data rules of one file: the rows, computed in Python with its
exact `==` and the language's three-valued logic, that violate each rule on planted tables."""

from __future__ import annotations

from collections import Counter
from collections.abc import Callable
import random
import sqlite3

Row = dict[str, object]
Tables = dict[str, list[Row]]

MODEL = """enum Status: active, closed

type Age = Int:
    ensure self >= 0
    ensure self < 200

shape Parent:
    id: Int
    code: Text
    region: Text | None
    weight: Float | None
    parent_code = unique(code, region)
    parent_weight = unique(weight)

shape Child:
    id: Int
    parent_code: Text | None
    region: Text | None
    parent_weight: Float | None
    amount: Int | None
    age: Age | None
    status: Status
    kind: Text | None
    born: Date | None
    child_id = unique(id)
    small = check(amount < 10)
    grown = check(amount is None or amount > 1)

source parents: Parent = {table}("parents")

source children: Child = {table}("children")

relationship OfParent(c: Child, p: Parent):
    c.parent_code == p.code and p.region == c.region

relationship OfWeight(c: Child, p: Parent):
    c.parent_weight == p.weight

check covered:
    from children
    ensure any(OfParent(children, p) for p in parents)

check covered_or_none:
    from children
    ensure children.parent_code is None or region is None or any(OfParent(children, p) for p in parents)

check covered_weight:
    from children
    ensure parent_weight is None or any(OfWeight(children, p) for p in parents)

check positive:
    from children
    where kind != "z"
    select id, value = amount
    ensure value > 0

check one_per_kind:
    from children
    group by kind
    ensure count() == 1

check totals:
    from children
    group by kind
    select kind, n = count(), top = max(amount)
    having n > 1
    ensure top > 3 and count(amount) < 4 and kind != "z"

check enough:
    from children
    ensure count() > 4

check group_test:
    from children
    group by kind
    ensure any(c.amount > 3 for c in group)
"""

# The rules that SQLite single-file SQL refuses, whose bodies it cannot write yet.
WIDER = """
check doubled:
    from children
    let double = amount * 2
    ensure double > 6 or double is None

check first_of_kind:
    from children
    where amount is not None
    select:
        kind
        amount
        place = rank() window(partition by kind order by amount)
    ensure place == 1

check beside_a_window:
    from children
    where amount is not None
    select:
        id
        amount
        running = sum(amount) window(partition by kind order by amount)
        place = rank() window(order by amount desc)
    ensure amount > 0

check share_of_kind:
    from children
    where amount is not None
    select:
        id
        share = 2 * amount - sum(amount) window(partition by kind)
    ensure share > 0

check known_beside_a_window:
    from children
    select:
        id
        peers = count() window(partition by kind)
    ensure id > 5 or any(h.id == children.id for h in heavy)

check per_double:
    from children
    let double = amount * 2
    group by double
    ensure count() == 1

check joined:
    from children
    let mother = parents
    left join mother on children.id == mother.id
    where children.amount > 0
    ensure mother.weight > 1.0

check heavy_parent:
    from children
    ensure any(h.id == children.id for h in heavy)

check matched_or_no_kind:
    from children
    ensure kind is None or any(p.id == children.id for p in parents)

check raised:
    from children
    where any(p.id == children.id for p in parents)
    select id, net = amount + 1, unit = 1
    ensure net > 2

check heavy_where:
    from children
    where any(p.id == children.id for p in parents)
    ensure any(h.id == children.id for h in heavy)

check found_heavy:
    from children
    select id, found = any(h.id == children.id for h in heavy)
    ensure found or id > 3

query heavy:
    from parents
    where weight > 1.0
    select id, weight
"""

PARENT = ("id", "code", "region", "weight")
CHILD = (
    "id",
    "parent_code",
    "region",
    "parent_weight",
    "amount",
    "age",
    "status",
    "kind",
    "born",
)

SQLITE_DDL = """
CREATE TABLE parents (id INTEGER, code TEXT COLLATE NOCASE, region TEXT COLLATE NOCASE, weight REAL);
CREATE TABLE children (id INTEGER, parent_code TEXT COLLATE NOCASE, region TEXT,
    parent_weight REAL, amount INTEGER, age INTEGER, status TEXT COLLATE NOCASE, kind TEXT, born TEXT);
"""


def tables(seed: int) -> Tables:
    """Tables with NULLs, duplicates, values that differ in case, accent, a trailing space or the
    sign of zero, orphans, and conditions that are false or None."""
    pick = random.Random(seed)
    texts = [None, "a", "A", "b", "a ", "\u00e9", "e"]
    regions = [None, "x", "X"]
    weights = [None, 0.0, -0.0, 1.5, 2.5]
    parents = [
        {
            "id": pick.choice([None, 1, 2, 3, 4]),
            "code": pick.choice(texts),
            "region": pick.choice(regions),
            "weight": pick.choice(weights),
        }
        for _ in range(pick.randrange(7))
    ]
    children = [
        {
            "id": pick.choice([None, 1, 2, 3, 4, 5, 6]),
            "parent_code": pick.choice(texts),
            "region": pick.choice(regions),
            "parent_weight": pick.choice([*weights, 7.0]),
            "amount": pick.choice([None, -1, 0, 1, 2, 3, 4, 10, 11]),
            "age": pick.choice([None, -1, 0, 30, 199, 200]),
            "status": pick.choice([None, "active", "closed", "Active", "other"]),
            "kind": pick.choice([None, "k", "l", "z"]),
            "born": pick.choice([None, "2026-01-02"]),
        }
        for _ in range(pick.randrange(9))
    ]
    return {"parents": parents, "children": children}


def plant(database: sqlite3.Connection, seed: int) -> Tables:
    """`tables(seed)`, which the tables of `SQLITE_DDL` in `database` then hold alone."""
    data = tables(seed)
    for table, fields in (("parents", PARENT), ("children", CHILD)):
        database.execute(f"DELETE FROM {table}")
        database.executemany(
            f"INSERT INTO {table} VALUES ({', '.join('?' * len(fields))})",
            [[row[field] for field in fields] for row in data[table]],
        )
    return data


def _equal(left: object, right: object) -> bool:
    """Whether `left == right` is True; None equals nothing."""
    return left is not None and right is not None and left == right


def _over(value: object, limit: float) -> bool | None:
    return None if value is None else value > limit  # type: ignore[operator]


def violations(data: Tables, wider: bool) -> dict[str, Counter[tuple[object, ...]]]:
    """For each rule of the file, in catalog order, the bag of its violating rows."""
    parents, children = data["parents"], data["children"]

    def rows(
        table: list[Row], fields: tuple[str, ...], holds: Callable[[Row], bool | None]
    ) -> Counter[tuple[object, ...]]:
        return Counter(
            tuple(row[field] for field in fields)
            for row in table
            if holds(row) is not True
        )

    def repeated(table: list[Row], *fields: str) -> Counter[tuple[object, ...]]:
        keys = Counter(tuple(row[field] for field in fields) for row in table)
        return Counter(
            (*key, count)
            for key, count in keys.items()
            if count > 1 and None not in key
        )

    def groups(table: list[Row], field: str) -> dict[object, list[Row]]:
        found: dict[object, list[Row]] = {}
        for row in table:
            found.setdefault(row[field], []).append(row)
        return found

    def match(child: Row) -> bool:
        return any(
            _equal(child["parent_code"], parent["code"])
            and _equal(child["region"], parent["region"])
            for parent in parents
        )

    def small(row: Row) -> bool | None:
        over = _over(row["amount"], 9)
        return None if over is None else not over

    def total(kind: object, group: list[Row]) -> tuple[tuple[object, ...], bool | None]:
        amounts = [row["amount"] for row in group if row["amount"] is not None]
        top = max(amounts, default=None)  # type: ignore[type-var]
        parts = [_over(top, 3), len(amounts) < 4, None if kind is None else kind != "z"]
        holds = False if False in parts else None if None in parts else True
        return (kind, len(group), top), holds

    kinds = groups(children, "kind")
    found = {
        "parents.id.not_null": rows(parents, PARENT, lambda r: r["id"] is not None),
        "parents.code.not_null": rows(parents, PARENT, lambda r: r["code"] is not None),
        "parents.parent_code": repeated(parents, "code", "region"),
        "parents.parent_weight": repeated(parents, "weight"),
        "children.id.not_null": rows(children, CHILD, lambda r: r["id"] is not None),
        "children.age.type.Age": rows(
            children,
            CHILD,
            lambda r: r["age"] is None or 0 <= r["age"] < 200,  # type: ignore[operator]
        ),
        "children.status.not_null": rows(
            children, CHILD, lambda r: r["status"] is not None
        ),
        "children.status.enum.Status": rows(
            children, CHILD, lambda r: r["status"] in (None, "active", "closed")
        ),
        "children.child_id": repeated(children, "id"),
        "children.small": rows(children, CHILD, small),
        "children.grown": rows(
            children, CHILD, lambda r: r["amount"] is None or _over(r["amount"], 1)
        ),
        "covered": rows(children, CHILD, match),
        "covered_or_none": rows(
            children,
            CHILD,
            lambda r: r["parent_code"] is None or r["region"] is None or match(r),
        ),
        "covered_weight": rows(
            children,
            CHILD,
            lambda r: (
                r["parent_weight"] is None
                or any(
                    _equal(r["parent_weight"], parent["weight"]) for parent in parents
                )
            ),
        ),
        "positive": rows(
            [row for row in children if row["kind"] not in (None, "z")],
            ("id", "amount"),
            lambda r: _over(r["amount"], 0),
        ),
        "one_per_kind": Counter(
            (kind, len(group)) for kind, group in kinds.items() if len(group) != 1
        ),
        "totals": Counter(
            row
            for row, holds in (
                total(*item) for item in kinds.items() if len(item[1]) > 1
            )
            if holds is not True
        ),
        "enough": Counter([(len(children),)] if len(children) <= 4 else []),
        "group_test": Counter(
            (kind, any(_over(row["amount"], 3) is True for row in group))
            for kind, group in kinds.items()
            if not any(_over(row["amount"], 3) is True for row in group)
        ),
    }
    if not wider:
        return found

    counted = [row for row in children if row["amount"] is not None]

    def place(row: Row) -> int:
        """The rank by amount in the row's kind."""
        return 1 + sum(
            other["kind"] == row["kind"] and other["amount"] < row["amount"]  # type: ignore[operator]
            for other in counted
        )

    def running(row: Row) -> tuple[object, ...]:
        """The sum up to the amount in the row's kind, and the rank from the highest amount."""
        low, high = [], []
        for other in counted:
            over = _over(other["amount"], row["amount"])  # type: ignore[arg-type]
            if over:
                high.append(other)
            elif other["kind"] == row["kind"]:
                low.append(other["amount"])
        return (row["id"], row["amount"], sum(low), 1 + len(high))  # type: ignore[arg-type]

    def share(row: Row) -> int:
        """Twice the amount less the sum of the row's kind."""
        return 2 * row["amount"] - sum(  # type: ignore[operator]
            other["amount"]  # type: ignore[misc]
            for other in counted
            if other["kind"] == row["kind"]
        )

    kin = Counter(row["kind"] for row in children)
    doubles = Counter(
        None if row["amount"] is None else 2 * row["amount"]  # type: ignore[operator]
        for row in children
    )
    absent: Row = {name: None for name in PARENT}
    pairs = [
        (child, mother)
        for child in children
        if _over(child["amount"], 0)
        for mother in [
            parent for parent in parents if _equal(child["id"], parent["id"])
        ]
        or [absent]
    ]
    heavy = [parent["id"] for parent in parents if _over(parent["weight"], 1.0)]

    def matched(row: Row) -> bool:
        return any(_equal(row["id"], parent["id"]) for parent in parents)

    return found | {
        "doubled": rows(
            children, CHILD, lambda r: r["amount"] is None or _over(r["amount"], 3)
        ),
        "first_of_kind": Counter(
            (row["kind"], row["amount"], place(row))
            for row in counted
            if place(row) != 1
        ),
        "beside_a_window": Counter(
            running(row) for row in counted if not _over(row["amount"], 0)
        ),
        "share_of_kind": Counter(
            (row["id"], share(row)) for row in counted if share(row) <= 0
        ),
        "known_beside_a_window": Counter(
            (row["id"], kin[row["kind"]])
            for row in children
            if not _over(row["id"], 5)
            and not any(_equal(row["id"], parent) for parent in heavy)
        ),
        "per_double": Counter(
            (double, count) for double, count in doubles.items() if count != 1
        ),
        "joined": Counter(
            (*(child[field] for field in CHILD), *(mother[field] for field in PARENT))
            for child, mother in pairs
            if _over(mother["weight"], 1.0) is not True
        ),
        "heavy_parent": rows(
            children, CHILD, lambda r: any(_equal(r["id"], parent) for parent in heavy)
        ),
        "matched_or_no_kind": rows(
            children, CHILD, lambda r: r["kind"] is None or matched(r)
        ),
        "raised": Counter(
            (row["id"], None if row["amount"] is None else row["amount"] + 1, 1)  # type: ignore[operator]
            for row in children
            if matched(row) and not _over(row["amount"], 1)
        ),
        "heavy_where": rows(
            [row for row in children if matched(row)],
            CHILD,
            lambda r: any(_equal(r["id"], parent) for parent in heavy),
        ),
        "found_heavy": Counter(
            (row["id"], False)
            for row in children
            if not _over(row["id"], 3)
            and not any(_equal(row["id"], parent) for parent in heavy)
        ),
    }


def differences(
    checks: list[dict[str, object]],
    expected: dict[str, Counter[tuple[object, ...]]],
    query: Callable[[dict[str, object], str], list[tuple[object, ...]]],
) -> list[str]:
    """What the statements of `checks`, a document's rules, give but `expected` does not: the
    rules in order, each count and each bag of rows. `query` runs a check's member `sql` or
    `rows_sql`."""
    found = [str(check["name"]) for check in checks]
    if found != list(expected):
        return [f"rules {found}"]
    wrong = []
    for check, (name, rows) in zip(checks, expected.items(), strict=True):
        count = query(check, "sql")
        if count != [(rows.total(),)]:
            wrong.append(f"{name}: count {count}, not {rows.total()}")
        selected = Counter(query(check, "rows_sql"))
        if selected != rows:
            wrong.append(f"{name}: rows {selected}, not {rows}")
    return wrong
