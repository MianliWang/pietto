"""Seeded queries over models that read measures of several relations, with an oracle in Python.

Each case holds rows of three relations (`shop`, its `sale`s, their `item`s) with keys that are
None, rows without a match, orphans and empty relations, and one query over a model: up to two
GROUP BY keys and one to four measures, each over a chain of at most two paths, below an optional
WHERE. `over_sets` adds a key and grouping sets. Some measures divide by a count, which is 0
in a group without a row. The oracle follows docs/language.md ("Measures of several relations
in one query"). Each row that passes WHERE reaches rows over the paths and belongs to one group
in each set. A measure reads each row of its own relation that the group reaches once. The oracle
never imports pietto.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass, replace
from itertools import combinations
import random
from typing import Any

SEEDS = range(80)
FIELDS: dict[str, tuple[tuple[str, str, bool], ...]] = {
    "shop": (("id", "Int", False), ("city", "Text", True), ("opened", "Date", False)),
    "sale": (
        ("id", "Int", False),
        ("shop_id", "Int", True),
        ("amount", "Int", True),
        ("rate", "Float", True),
        ("kind", "Text", False),
    ),
    "item": (
        ("sale_id", "Int", False),
        ("line", "Int", False),
        ("qty", "Int", True),
        ("gift", "Bool", False),
    ),
}
_UNIQUE = {"shop": "id", "sale": "id", "item": "sale_id, line"}
MODELS = """model shop:
    sales = sale on sales.shop_id == shop.id
    shops = count()
    last_shop = max(id)

model sale:
    at = shop on sale.shop_id == at.id
    items = item on items.sale_id == sale.id
    sold = count()
    total = sum(amount)
    best = max(amount)
    kinds = count_distinct(kind)
    has_a = any(s.kind == "A" for s in group)
    per_sale = total / sold
    left = total % sold

model item:
    of = sale on item.sale_id == of.id
    lines = count()
    quantity = sum(qty)
    gifts = sum(1 for i in group if i.gift)
    all_gifts = all(i.gift for i in group)
    per_gift = quantity / gifts
    share = Float(gifts) / lines

"""
# (relation, path): the relation it reaches, and the fields that its test compares.
PATHS = {
    ("shop", "sales"): ("sale", "id", "shop_id"),
    ("sale", "at"): ("shop", "shop_id", "id"),
    ("sale", "items"): ("item", "id", "sale_id"),
    ("item", "of"): ("sale", "sale_id", "id"),
}
Row = dict[str, Any]


def _known(rows: list[Row], field: str) -> list[Any]:
    return [row[field] for row in rows if row[field] is not None]


def _divided(whole: int, part: int) -> tuple[int, int] | tuple[None, None]:
    """The quotient toward zero and what is left, None where `part`, a count, is 0."""
    if part == 0:
        return None, None
    sign = 1 if whole >= 0 else -1
    quotient, left = divmod(abs(whole), part)
    return sign * quotient, sign * left


MEASURES: dict[str, dict[str, Callable[[list[Row]], Any]]] = {
    "shop": {
        "shops": len,
        "last_shop": lambda rows: max(_known(rows, "id"), default=None),
    },
    "sale": {
        "sold": len,
        "total": lambda rows: sum(_known(rows, "amount")),
        "best": lambda rows: max(_known(rows, "amount"), default=None),
        "kinds": lambda rows: len({row["kind"] for row in rows}),
        "has_a": lambda rows: any(row["kind"] == "A" for row in rows),
        "per_sale": lambda rows: _divided(sum(_known(rows, "amount")), len(rows))[0],
        "left": lambda rows: _divided(sum(_known(rows, "amount")), len(rows))[1],
    },
    "item": {
        "lines": len,
        "quantity": lambda rows: sum(_known(rows, "qty")),
        "gifts": lambda rows: sum(row["gift"] for row in rows),
        "all_gifts": lambda rows: all(row["gift"] for row in rows),
        "per_gift": lambda rows: _divided(
            sum(_known(rows, "qty")), sum(row["gift"] for row in rows)
        )[0],
        "share": lambda rows: (
            sum(row["gift"] for row in rows) / len(rows) if rows else None
        ),
    },
}
# What a case with an odd seed reads in place of the measures that the seed picks: quotients of the
# same relation, so its plan stays.
_QUOTIENTS = {
    "total": "per_sale",
    "sold": "left",
    "quantity": "per_gift",
    "lines": "share",
}
# The WHERE of a query from each relation: its text, and its test of a row of the case.
_WHERES: dict[str, list[tuple[str, Callable[[Case, Row], bool]]]] = {
    "shop": [
        ("shop.id > 1", lambda case, row: row["id"] > 1),
        (
            'any(s.kind == "A" for s in sales)',
            lambda case, row: any(
                s["shop_id"] == row["id"] and s["kind"] == "A"
                for s in case.rows["sale"]
            ),
        ),
    ],
    "sale": [
        ('sale.kind != "A"', lambda case, row: row["kind"] != "A"),
        (
            "not any(i.gift for i in items)",
            lambda case, row: (
                not any(
                    i["sale_id"] == row["id"] and i["gift"] for i in case.rows["item"]
                )
            ),
        ),
    ],
    "item": [
        ("item.qty > 1", lambda case, row: row["qty"] is not None and row["qty"] > 1)
    ],
}


@dataclass(frozen=True)
class Case:
    seed: int
    rows: dict[str, list[Row]]
    first: str
    where: int | None  # the place in _WHERES
    keys: tuple[tuple[tuple[str, ...], str], ...]  # (chain of paths, field)
    measures: tuple[tuple[tuple[str, ...], str], ...]  # (chain of paths, measure)
    form: str = ""  # the items of its GROUP BY, where they give several sets
    sets: tuple[tuple[int, ...], ...] = ()  # each as places in `keys`


def _relation(first: str, chain: tuple[str, ...]) -> str:
    for path in chain:
        first = PATHS[first, path][0]
    return first


def _rows(rng: random.Random) -> dict[str, list[Row]]:
    ids = range(1, 5)
    shops = [
        {
            "id": i,
            "city": rng.choice(["A", "B", "b", None]),
            "opened": rng.choice(["2024-01-31", "2024-02-01"]),
        }
        for i in range(1, rng.choice([1, 4, 5]))
    ]
    sales = [
        {
            "id": i,
            "shop_id": rng.choice([*ids, 9, None]),
            "amount": rng.choice([None, -5, 0, 7, 7, 2**59]),
            "rate": rng.choice([None, -0.0, 0.0, 1.5]),
            "kind": rng.choice("AAB"),
        }
        for i in range(1, rng.choice([1, 5, 8]))
    ]
    items = [
        {
            "sale_id": sale,
            "line": line,
            "qty": rng.choice([None, 1, 2, 2, 5]),
            "gift": rng.random() < 0.5,
        }
        for sale in (*range(1, 8), 99)
        for line in range(rng.choice([0, 0, 1, 2, 3]))
    ]
    return {"shop": shops, "sale": sales, "item": items}


def generate(seed: int) -> Case:
    """The case of ``seed``: deterministic and bounded."""
    rng = random.Random(seed)
    first = rng.choice(["shop", "sale", "sale", "item"])
    divided = set(_QUOTIENTS.values())

    def chain() -> tuple[str, ...]:
        steps: tuple[str, ...] = ()
        for _ in range(rng.choice([0, 1, 1, 2])):
            relation = _relation(first, steps)
            steps += (rng.choice([p for r, p in PATHS if r == relation]),)
        return steps

    keys: dict[tuple[tuple[str, ...], str], None] = {}
    for _ in range(rng.choice([0, 1, 1, 1, 2])):
        path = chain()
        fields = [name for name, _, _ in FIELDS[_relation(first, path)]]
        keys[path, rng.choice(fields)] = None
    measures: dict[tuple[tuple[str, ...], str], None] = {}
    for _ in range(rng.randint(1, 4)):
        path = chain()
        names = [n for n in MEASURES[_relation(first, path)] if n not in divided]
        name = rng.choice(names)
        measures[path, _QUOTIENTS.get(name, name) if seed % 2 else name] = None
    where = rng.randrange(len(_WHERES[first])) if rng.random() < 0.4 else None
    return Case(seed, _rows(rng), first, where, tuple(keys), tuple(measures))


def over_sets(case: Case) -> Case:
    """The case with one more GROUP BY key and several grouping sets."""
    rng = random.Random(-1 - case.seed)
    others = [
        (path, name)
        for path in {(), *(path for path, _ in case.measures)}
        for name, _, _ in FIELDS[_relation(case.first, path)]
        if (path, name) not in case.keys
    ]
    keys = (*case.keys, rng.choice(sorted(others)))
    names = [f"y{place}" for place in range(len(keys))]
    whole = tuple(range(len(keys)))
    parts = [part for n in whole for part in combinations(whole, n)] + [whole]
    kind = rng.choice(["rollup", "rollup", "cube", "sets", "sets", "beside"])
    form = f"rollup({', '.join(names)})"
    sets = tuple(whole[:n] for n in (*whole, len(whole)))
    if kind == "sets":
        drawn = tuple(rng.sample(parts, rng.randint(2, len(parts))))
        # The query reads each key: one that no set has would be no key of it.
        if all(any(key in part for part in drawn) for key in whole):
            listed = (", ".join(names[place] for place in part) for part in drawn)
            form = f"grouping sets({', '.join(f'({part})' for part in listed)})"
            sets = drawn
    elif kind == "cube":
        form, sets = f"cube({', '.join(names)})", tuple(parts)
    elif kind == "beside" and len(keys) > 1:
        form, sets = f"y0, rollup({', '.join(names[1:])})", sets[1:]
    return replace(case, keys=keys, form=form, sets=sets)


def module_text(case: Case, connector: str) -> str:
    """The module of the case over the bare tables of ``connector``."""
    lines = []
    for relation, fields in FIELDS.items():
        lines += [f"shape {relation.title()}:"]
        lines += [f"    {f}: {kind}{' | None' * empty}" for f, kind, empty in fields]
        lines += [f"    {relation}_key = unique({_UNIQUE[relation]})", ""]
        lines += [
            f'source {relation}: {relation.title()} = {connector}("{relation}")',
            "",
        ]
    query = ["query q:", f"    from {case.first}"]
    reads = [".".join([case.first, *chain, name]) for chain, name in case.keys]
    query += [f"    let y{i} = {read}" for i, read in enumerate(reads)]
    if case.where is not None:
        query.append(f"    where {_WHERES[case.first][case.where][0]}")
    names = [f"y{i}" for i in range(len(reads))]
    if names:
        query.append(f"    group by {case.form or ', '.join(names)}")
    query += ["    select:", *(f"        {name}" for name in names)]
    query += [
        f"        m{i} = {'.'.join([case.first, *chain, name])}"
        for i, (chain, name) in enumerate(case.measures)
    ]
    keys = [f"{name} nulls last" for name in names]
    if case.sets:
        query += [f"        level = grouping_id({', '.join(names)})"]
        query += [f"        t{i} = grouping({name})" for i, name in enumerate(names)]
        keys.insert(0, "level")
    if keys:
        query.append(f"    order by {', '.join(keys)}")
    return "\n".join([*lines, MODELS + query[0], *query[1:], ""])


def _reached(case: Case, chain: tuple[str, ...], row: Row | None) -> list[Row | None]:
    """The rows that the last path of `chain` reaches from `row`, [None] for no row."""
    relation, own, other = PATHS[_relation(case.first, chain[:-1]), chain[-1]]
    value = None if row is None else row[own]
    if value is None:
        return [None]
    return [r for r in case.rows[relation] if r[other] == value] or [None]


def answers(case: Case) -> list[tuple[Any, ...]]:
    """The rows of the query, in its order."""
    reads = (*case.keys, *case.measures)
    chains = {chain[:n] for chain, _ in reads for n in range(1, len(chain) + 1)}
    sets = case.sets or (tuple(range(len(case.keys))),)
    # The groups of each set; that of no key has its row also without input.
    groups: dict[
        tuple[tuple[int, ...], tuple[Any, ...]],
        list[dict[tuple[str, ...], Row | None]],
    ] = {(chosen, (None,) * len(case.keys)): [] for chosen in sets if not chosen}
    for row in case.rows[case.first]:
        if case.where is not None and not _WHERES[case.first][case.where][1](case, row):
            continue
        states: list[dict[tuple[str, ...], Row | None]] = [{(): row}]
        for chain in sorted(chains, key=lambda chain: (len(chain), chain)):
            states = [
                state | {chain: found}
                for state in states
                for found in _reached(case, chain, state[chain[:-1]])
            ]
        for state in states:
            rows = [(state[chain], field) for chain, field in case.keys]
            whole = [None if r is None else r[field] for r, field in rows]
            for chosen in sets:
                key = tuple(v if n in chosen else None for n, v in enumerate(whole))
                groups.setdefault((chosen, key), []).append(state)
    result = []
    width = len(case.keys)
    for (chosen, key), states in groups.items():
        values = []
        for chain, name in case.measures:
            own = {id(s[chain]): s[chain] for s in states}
            rows = [row for row in own.values() if row is not None]
            values.append(MEASURES[_relation(case.first, chain)][name](rows))
        totalled = [place not in chosen for place in range(width)]
        level = sum(flag << width - 1 - place for place, flag in enumerate(totalled))
        order = (level, *((v is None, 0 if v is None else v) for v in key))
        flags = (level, *totalled) if case.sets else ()
        result.append((order, (*key, *values, *flags)))
    return [row for _, row in sorted(result, key=lambda item: item[0])]
