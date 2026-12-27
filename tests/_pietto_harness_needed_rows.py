"""Random programs for rules K, C and W of rewrite rule set v2, compiled with and without them.

``program`` writes, for a seed, a relation ``x`` over the source ``f`` that
groups, parts its rows by windows or is DISTINCT, and a query ``main`` that
reads it: with inputs, JOIN kinds, conditions, their places, the keys of each
barrier and the names of outputs and ``let``s at random. Every fourth seed gives
``joined``, whose aggregates over a LEFT JOIN share some of their tests. So the
premises of the laws (docs/language.md, Rewrite rules) hold in some programs and
fail in others. The compiler alone decides which statement it changes. ``rereads``
writes one that joins ``x`` with totals of it and with its row one key before
(rule W), or with something close to them. ``rows`` draws small tables with NULL in
every column that admits it, repeated keys, and in half of the databases rows
that break the declared key of ``p``: no row may rest on it.

``campaign`` runs both texts of each changed statement on one owned PostgreSQL
and one owned MySQL container, on many databases and under one planner setting
after another. The metamorphic relation is that they give the same rows. A
statement that fails as authored may answer, since a group that nobody needs is
not computed; the reverse is an error. Importing this module opens nothing, and
pytest checks the programs and their compilations
(tests/test_harness_needed_rows.py).
"""

from __future__ import annotations

import argparse
from collections import Counter
import json
from pathlib import Path
import random
import time
from typing import Any

SHAPES = """shape F:
    id: Int
    k: Int | None
    j: Int | None
    t: Text | None
    v: Int | None
    d: Decimal(12, 2) | None
    w: Decimal(38, 0) | None
    f_key = unique(id)
    f_by_k = index(k, id)

shape P:
    pid: Int | None
    pj: Int | None
    tag: Text | None
    x: Int | None
    p_key = unique(pid)

"""
FIELDS = {
    "f": {
        "id": "Int",
        "k": "Int",
        "j": "Int",
        "t": "Text",
        "v": "Int",
        "d": "Decimal",
        "w": "Wide",
    },
    "p": {"pid": "Int", "pj": "Int", "tag": "Text", "x": "Int"},
}
# Columns that a program compares, so that JOINs find rows.
NEAR = ({"k", "pid"}, {"j", "pj"}, {"t", "tag"}, {"id", "pid"}, {"v", "pid"})
VALUES = {
    "Int": ("0", "1", "1", "2", "3"),
    "Text": ("'a'", "'a'", "'b'", "'ab'", "''"),
    "Decimal": ("0.50", "1.00", "1.50", "7.25"),
    "Wide": ("1", "2", "7"),
}
ENDS = {
    "Int": ("9223372036854775807", "-9223372036854775808"),
    # The average of some passes the digits of its type, and the sum of others.
    "Wide": ("5" + "0" * 30, "6" + "0" * 37),
}
# Sums of these as Floats have other last digits in another order.
WIDE = ("9007199254740993", "9007199254740995", "36028797018963971")
SETTINGS = {
    "postgres": (
        "enable_hashjoin=off",
        "enable_mergejoin=off",
        "enable_nestloop=off",
        "enable_hashagg=off",
        "enable_sort=off",
        "enable_material=off",
        "enable_seqscan=off",
        "from_collapse_limit=1",
        "jit_above_cost=0",
        "work_mem='64kB'",
    ),
    "mysql": (
        *(
            f"optimizer_switch='{switch}'"
            for switch in (
                "materialization=off",
                "semijoin=off",
                "block_nested_loop=off",
                "duplicateweedout=off",
                "loosescan=off",
                "derived_condition_pushdown=off",
                "subquery_to_derived=on",
                "subquery_materialization_cost_based=off",
            )
        ),
        "internal_tmp_mem_storage_engine=MEMORY",
        "big_tables=ON",
    ),
}


def _test(rng: random.Random, row: str, fields: dict[str, str]) -> str:
    """One condition over the row ``row``."""
    name = rng.choice(list(fields))
    read, number = f"{row}.{name}", rng.choice((0, 1, 1, 2, 3))
    choices = {
        "Int": (
            f"{read} == {number}",
            f"{read} >= {number}",
            f"{read} != {number}",
            f"{read} in ({number}, 2)",
            f"{number} <= {read} < 3",
            f"coalesce({read}, {number}) == {number}",
            f"{read} * 2 > {number}",
        ),
        "Text": (
            f'{read} == "a"',
            f'{read} in ("a", "b")',
            f'{read} like "a%"',
            f'{read} != "a"',
            f'coalesce({read}, "a") == "a"',
        ),
        "Decimal": (f"{read} > 1", f"{read} <= 1.5"),
        "Wide": (f"{read} > 1", f"{read} <= 7"),
    }[fields[name]]
    always = f"{read} not in ()"
    test = rng.choice((*choices, f"{read} is None", f"{read} is not None", always))
    chance = rng.random()
    if chance < 0.12:
        return f"({test} or {_test(rng, row, fields)})"
    return f"not ({test})" if chance < 0.18 else test


def _equal(rng: random.Random, one: str, other: str, fields: dict) -> list[str]:
    """One or two equalities between fields of one type."""
    left, right = fields[one.split("~")[0]], fields[other.split("~")[0]]
    pairs = [
        (a, b)
        for a, kind in left.items()
        for b, same in right.items()
        if kind == same and kind not in ("Decimal", "Wide")
    ]
    near = [(a, b) for a, b in pairs if a == b or {a, b} in NEAR] or pairs
    names = [row.split("~")[-1] for row in (one, other)]
    chosen = rng.sample(near, min(len(near), rng.choice((1, 1, 2))))
    return [f"{names[0]}.{a} == {names[1]}.{b}" for a, b in chosen]


def _narrow(rng: random.Random) -> tuple[str, dict[str, str]]:
    """The relation ``x`` and the types of its outputs."""
    fields, source, text = FIELDS["f"], "f", ""
    if rng.random() < 0.25:
        source = "s"
        text = f"query s:\n    from f\n    where {_test(rng, 'f', fields)}\n"
        text += f"    select {', '.join(fields)}\n\n"
    keys = rng.choice((["k"], ["k"], ["k"], ["t"], ["k", "j"], ["j", "t"], ["id"]))
    kind = rng.choice(("group", "group", "window", "window", "both", "distinct"))
    outputs = {key: (key, fields[key]) for key in keys}
    clauses = [f"from {source}"]
    if rng.random() < 0.4:
        clauses.append(f"where {_test(rng, source, fields)}")

    def part(names: list[str]) -> str:
        return "partition by " + ", ".join(rng.sample(names, len(names)))

    after: list[str] = []
    if kind in ("group", "both"):
        clauses.append(f"group by {', '.join(keys)}")
        if rng.random() < 0.25:
            clauses.append(rng.choice(("having count() >= 2", "having sum(v) > 1")))
        outputs["n"] = ("count()", "Int")
        # A sum of Ints can pass its type.
        outputs["total"] = (rng.choice(("sum(v)", "count(v)", "count(v)")), "Int")
        # An output may have the name of a field that it does not show.
        outputs["v"] = ("max(v)", "Int")
        if rng.random() < 0.15:  # too large for some groups
            outputs["large"] = ("sum(id * 900000000000000000)", "Int")
        if rng.random() < 0.3:
            outputs["wide"] = (rng.choice(("avg(w)", "sum(w)")), "Wide")
        if kind == "both":
            over = part(rng.sample(keys, rng.randint(1, len(keys))))
            if rng.random() < 0.4:
                over = part(rng.sample([*keys, "max(v)"], rng.randint(1, len(keys))))
            outputs["place"] = (f"rank() window({over} order by sum(v))", "Int")
    elif kind == "window":
        rest = [name for name in fields if name not in keys]
        for name in rng.sample(rest, 3):
            outputs[name] = (name, fields[name])
        outputs.setdefault("id", ("id", "Int"))
        over = [keys, keys, keys, keys[:1], [*keys, "j"] if "j" not in keys else keys]
        windows = (
            f"row_number() window({part(rng.choice(over))} order by id)",
            f"sum(v) window({part(rng.choice(over))})",
            f"lag(v) window({part(rng.choice(over))} order by id desc)",
        )
        outputs["seen"] = (rng.choice(windows), "Int")
        if rng.random() < 0.6:
            window = f"row_number() window({part(rng.choice(over))} order by id desc)"
            after.append(f"qualify {window} <= {rng.choice((1, 2))}")
    else:
        outputs["v"] = ("v", "Int")
    items = ", ".join(
        name if name == value else f"{name} = {value}"
        for name, (value, _) in outputs.items()
    )
    clauses.append(f"select {'distinct ' if kind == 'distinct' else ''}{items}")
    if kind == "group" and rng.random() < 0.08:
        after += [f"order by {', '.join(keys)}", "limit 2"]
    text += "query x:\n" + "".join(f"    {line}\n" for line in (*clauses, *after))
    types = {name: kind for name, (_, kind) in outputs.items()}
    if rng.random() < 0.15:  # a plain filter between the two
        shown = ", ".join(types)
        text += f"\nquery y:\n    from x\n    where {_test(rng, 'x', types)}\n"
        text += f"    select {shown}\n"
    return text, types


def joined(rng: random.Random) -> str:
    """The queries of a ``main`` that groups the rows of a JOIN of ``p`` with ``f``."""
    fields, text, right = FIELDS["f"], "", "f"
    chance = rng.random()
    if chance < 0.2:
        right = "s"
        text = f"query s:\n    from f\n    where {_test(rng, 'f', fields)}\n"
        text += f"    select {', '.join(fields)}\n\n"
    elif chance < 0.35:  # rule K can take its groups
        right = "s"
        text = "query s:\n    from f\n    group by k, t\n    select id = min(id), k, "
        text += "j = max(j), t, v = sum(v), d = sum(d)\n\n"
    elif chance < 0.55:  # what it computes can fail, also for a row that no ``p`` joins
        right = "s"
        divided = ("10 / v", "10 / coalesce(v, 0)", "v * 2", "coalesce(v, 1)")
        text = "query s:\n    from f\n"
        if rng.random() < 0.3:
            text += f"    where {rng.choice(divided)} > 1\n"
        text += f"    select id, k, j, t, v = {rng.choice(divided)}, d\n\n"
    second = rng.random() < 0.25
    both = [
        f"{right}.v > p.x",
        f"{right}.t == p.tag",
        f"p.x <= {right}.id",
        f"{right}.v == 1.5",
        f"{right}.d == p.x",
        f"{right}.v in (1, p.x)",
        f'coalesce({right}.t, p.tag) == "a"',
        f"{right}.v * p.x > 2",
        f"10 / p.x > {right}.v",
        f"10 / {right}.v >= p.x",
        f"10 / coalesce({right}.v, 0) > 1",
        "10 / p.x > 3",
        _test(rng, "p", FIELDS["p"]),
        f"{right}.d <= bound",
    ]
    if second:
        near = rng.choice(("x", "x", "10 / x"))
        text += f"query o:\n    from p\n    select pid, near = {near}\n\n"
        both += [f"o.near == {right}.v", "o.near > 3"]

    def some(most: int) -> list[str]:
        return [
            rng.choice(both) if rng.random() < 0.3 else _test(rng, right, fields)
            for _ in range(rng.randint(0, most))
        ]

    shared = some(2) + [_test(rng, right, fields)]
    values = [f"{right}.v", f"{right}.d", f"{right}.id", f"{right}.v + p.x", "p.x"]
    lets, items = [], []
    for place in range(rng.choice((1, 2, 2, 3))):
        tests = shared + (some(1) if rng.random() < 0.3 else [])
        if rng.random() < 0.1:
            tests = tests[1:] or tests
        rng.shuffle(tests)
        other = "0" if rng.random() < 0.05 else "None"
        value = f"{rng.choice(values)} if {' and '.join(tests)} else {other}"
        name = rng.choice(("sum", "min", "max", "avg", "count", "count_distinct"))
        lets.append(f"a{place} = {value}")
        items.append((f"n{place}", name, f"a{place}", value))
    keys = rng.choice((["pid"], ["pid", "tag"], ["tag"], ["x"]))
    above = rng.choice(("having", "where", "join")) if rng.random() < 0.15 else ""
    if above:  # a server takes a test of these keys below the groups
        keys = ["pid", "tag", "x"]
    lines = ["from p"]
    if second:
        lines.append(f"{rng.choice(('inner', 'left'))} join o on o.pid == p.x")
    kind = "inner" if rng.random() < 0.08 else "left"
    on = [f"{right}.k == p.pid"] + (some(1) if rng.random() < 0.3 else [])
    if rng.random() < 0.15:  # a second key, or one alone
        on = [*on[rng.choice((0, 0, 1)) :], f"{right}.v == p.x"]
        rng.shuffle(on)
    lines.append(f"{kind} join {right} on {' and '.join(on)}")
    where = [f"where {_test(rng, 'p', FIELDS['p'])}"] if rng.random() < 0.25 else []
    if rng.random() < 0.06:
        where = [f"where {_test(rng, right, fields)}"]
    # A test of the left side that can fail, and mostly one beside it that hides that.
    picks = [f"10 / {{}}x {rng.choice(('> 1', '>= 0'))}"]
    if rng.random() < 0.8:
        picks.append(rng.choice(("{}pid <= 2", "{}pid in (1, 2)", '{}tag == "a"')))
    rng.shuffle(picks)
    picked = " and ".join(picks)
    if rng.random() < 0.1:
        where = [f"where {picked.replace('{}', 'p.')}"]
    row = "p."
    if rng.random() < 0.4:  # the relation with the JOIN hands its rows on
        shown = [f"p.{name}" for name in FIELDS["p"]]
        shown += lets
        text += "query steps:\n" + "".join(
            f"    {line}\n" for line in (*lines, *where, f"select {', '.join(shown)}")
        )
        text += "\n"
        lines, where, row = ["from steps"], [], ""
        written = [f"{out} = {name}({let})" for out, name, let, _ in items]
        if rng.random() < 0.2:
            where = [f"where {_test(rng, 'steps', FIELDS['p'])}"]
        if rng.random() < 0.1:
            where = [f"where {picked.replace('{}', '')}"]
    elif rng.random() < 0.5:
        lines += [f"let {item}" for item in lets]
        written = [f"{out} = {name}({let})" for out, name, let, _ in items]
    else:
        written = [f"{out} = {name}({value})" for out, name, _, value in items]
    if rng.random() < 0.4:
        left = rng.choice(("min", "max", "count_distinct", "count_distinct", "sum"))
        written.append(f"left_side = {left}({row}x)")
    if rng.random() < 0.05:
        written.append("lines = count()")
    lines += [*where, f"group by {', '.join(row + key for key in keys)}"]
    if rng.random() < 0.08:
        written.append(f"place = rank() window(order by {items[0][1]}({row}x))")
    lines.append(f"select {', '.join([row + key for key in keys] + written)}")
    if rng.random() < 0.15:
        lines.append(f"having {items[0][1]}({row}x) >= 1" if row else "having n0 > 1")
    elif above == "having":
        lines.append(f"having {picked.replace('{}', row)}")
    body = "".join(f"    {line}\n" for line in lines)
    if above not in ("where", "join"):
        return text + "query main:\n" + body
    text += f"query g:\n{body}\nquery main:\n"
    if above == "join":  # a server may leave out groups that this one does not need
        text += "    from p\n    inner join g on g.pid == p.pid\n"
        return text + '    where p.tag == "a"\n    select p.pid, g.n0\n'
    text += "    from g\n"
    return text + f"    where {picked.replace('{}', '')}\n    select pid, n0\n"


def program(seed: int) -> str:
    """The queries of ``seed``; the statement is ``main``."""
    rng = random.Random(f"needed rows {seed}")
    if seed % 4 == 3:
        return joined(rng)
    text, types = _narrow(rng)
    top = "y" if "\nquery y:" in text else "x"
    fields = {**FIELDS, top: types}
    inputs = [top, *rng.sample(("p", "f"), rng.choice((0, 1, 1, 1, 2)))]
    asked = len(inputs) > 1 and rng.random() < 0.2
    if asked:
        inputs.remove(top)
    rng.shuffle(inputs)
    lines, tests = [f"from {inputs[0]}"], []
    for place, name in enumerate(inputs[1:], 1):
        kind = rng.choice(("inner", "inner", "inner", "left", "left", "left", "right"))
        earlier = rng.choice(inputs[:place])
        on = _equal(rng, name, earlier, fields)
        if rng.random() < 0.3:
            row = rng.choice((name, earlier))
            on.append(_test(rng, row, fields[row]))
        lines.append(f"{kind} join {name} on {' and '.join(on)}")
    for _ in range(rng.choice((0, 1, 1, 1, 2))):
        row = rng.choice(inputs)
        tests.append(_test(rng, row, fields[row]))
    key = next(iter(types))
    if top in inputs and rng.random() < 0.25:  # what a server takes below the groups
        tests.append(_test(rng, top, {key: types[key]}))
    # Named like a field of ``p``: an ``any(...)`` over ``p`` reads the ``let``.
    having = [name for name in inputs if "v" in fields[name]]
    if "p" not in inputs and having and rng.random() < 0.5:
        lines.append(f"let pj = {rng.choice(having)}.v")
    outputs = [
        f"c{place} = {row}.{field}"
        for place, (row, field) in enumerate(
            (row, field) for row in inputs for field in fields[row]
        )
    ]

    def some(name: str, row: str) -> str:
        on = _equal(rng, f"{name}~z", row, fields)
        on += [_test(rng, "z", fields[name]) for _ in range(rng.choice((0, 1, 1)))]
        if name == "p" and rng.random() < 0.4:
            on.append(f"pj == {rng.choice((1, 2))}")
        return f"any({' and '.join(on)} for z in {name})"

    if asked:
        test, chance = some(top, rng.choice(inputs)), rng.random()
        if chance < 0.7:
            tests.append(test)
        elif chance < 0.8:
            tests.append(f"not {test}")
        else:
            outputs.append(f"found = {test}")
    elif rng.random() < 0.3:
        tests.append(some(rng.choice(("p", "f")), rng.choice(inputs)))
    if tests:
        rng.shuffle(tests)
        lines.append(f"where {' and '.join(tests)}")
    lines.append(f"select {', '.join(outputs)}")
    return text + "\nquery main:\n" + "".join(f"    {line}\n" for line in lines)


def _again(rng: random.Random, x: str, keys: list[str], types: dict[str, str]) -> tuple:
    """A second read of ``x`` for the program ``rereads``: its declarations, its kind of JOIN, its
    ``on``, and what it shows."""
    number = [name for name, kind in types.items() if kind != "Text"]
    if rng.random() < 0.5:
        calls = [f"{call}({{0}})" for call in ("sum", "max", "min", "avg", "count")]
        shown = {}
        for place in range(rng.choice((1, 2, 2))):
            call = rng.choice(calls).format(rng.choice(number))
            if rng.random() < 0.2:
                call = rng.choice(("coalesce({}, 0)", "{} * 2", "count()")).format(call)
            shown[f"m{place}"] = call
        test = f"    where {_test(rng, x, types)}\n" if rng.random() < 0.1 else ""
        items = ", ".join(f"{name} = {value}" for name, value in shown.items())
        text = f"query NAME:\n    from {x}\n{test}    select {items}\n\n"
        near = [f"{x}.{rng.choice(number)} {op} NAME.m0" for op in ("==", ">=", "<")]
        kind, on = rng.choice(
            (("cross", []), ("cross", []), ("inner", [rng.choice(near)]))
        )
        if rng.random() < 0.06:
            kind, on = "left", [rng.choice(near)]
        elif rng.random() < 0.15:  # a project's read of one value
            kind, on = "scalar", []
        return text, kind, on, dict.fromkeys(shown, "Int")
    step = rng.choice([key for key in keys if FIELDS["f"][key] == "Int"] or keys)
    whole = FIELDS["f"][step] == "Int"
    apart = rng.choice((1, 1, 1, 1, 1, 1, 1, 2, 0, -1)) if whole else 0
    on = [f"NAME.{key} == {x}.{key}" for key in keys if key != step]
    if len(on) > 0 and rng.random() < 0.06:
        on.pop()
    # The number stands in the relation between the two, on one side of the test, or on both.
    if whole and rng.random() < 0.6:
        within = rng.choice((apart, apart, 0, 3))
        rest = [name for name in types if name != step]
        items = ", ".join([*rest, f"{step} = {step} + {within}"])
        text = f"query NAME:\n    from {x}\n    select {items}\n\n"
        name = "NAME"
    else:
        within, text, name = 0, "", x
    left = f"NAME.{step}" + (f" + {apart - within}" if apart != within else "")
    if whole and apart > within and rng.random() < 0.5:
        left, right = f"NAME.{step}", f"{x}.{step} - {apart - within}"
    else:
        right = f"{x}.{step}"
    on.append(rng.choice((f"{left} == {right}", f"{right} == {left}")))
    if rng.random() < 0.06:
        on.append(_test(rng, "NAME", {"n": "Int"}))
    rng.shuffle(on)
    kind = rng.choice(("left", "left", "inner", "inner", "right"))
    text, on = text.replace("+ -", "- "), [test.replace("+ -", "- ") for test in on]
    return text, kind, on, dict(types), name


def rereads(seed: int) -> str:
    """As ``program``, for rule W."""
    rng = random.Random(f"read once {seed}")
    fields, names = FIELDS["f"], ["k", "j", "t", "id"]
    keys = rng.sample(names, rng.choice((1, 2, 2, 2, 3)))
    types = {key: fields[key] for key in keys}
    outputs = [*keys, "n = count()"]
    types["n"] = "Int"
    for name, value, kind, chance in (
        ("total", "sum(v)", "Int", 0.6),
        ("most", "max(d)", "Decimal", 0.6),
        ("paid", "sum(d)", "Decimal", 0.6),
        ("middle", "avg(d)", "Decimal", 0.4),
        ("mean", "avg(v)", "Float", 0.05),
    ):
        if rng.random() < chance:
            outputs.append(f"{name} = {value}")
            types[name] = kind
    risky = []  # tests of the reader that drop a row for which an output fails
    if rng.random() < 0.15:
        outputs += ["low = max(j)", "part = sum(v) / max(j)"]
        types |= {"low": "Int", "part": "Int"}
        risky.append("low != 0")
    lines = ["from f"]
    joined = rng.random() < 0.3
    if joined:  # a relation over a JOIN, whose rows keep their number
        lines = ["from g"]
    if rng.random() < 0.3:
        lines.append(f"where {_test(rng, 'g' if joined else 'f', fields)}")
    lines.append(f"group by {', '.join(keys)}")
    lines.append(f"select {', '.join(outputs)}")
    if rng.random() < 0.15:
        lines.append("having count() >= 2")
    if rng.random() < 0.15:
        lines += [f"order by {', '.join(rng.sample(keys, len(keys)))}", "limit 4"]
    text, x = "query x:\n" + "".join(f"    {line}\n" for line in lines) + "\n", "x"
    if joined:
        shown = ", ".join(f"f.{name}" for name in fields)
        text = (
            "query g:\n    from f\n    left join p on p.pid == f.k\n"
            f"    select {shown}, other = p.x\n\n{text}"
        )
    exact = {name: kind for name, kind in types.items() if kind != "Float"}
    if rng.random() < 0.3:
        x, shown = "y", list(types)
        test = f"    where {_test(rng, 'x', exact)}\n" if rng.random() < 0.6 else ""
        if rng.random() < 0.5:
            whole = [name for name, kind in types.items() if kind == "Int"]
            one, other = rng.choice(whole), rng.choice(whole)
            value = rng.choice((f"{one} / {other}", f"{one} % {other}"))
            shown.append(f"risk = {value}")
            types["risk"] = exact["risk"] = "Int"
            risky.append(f"{other} != 0")
        text += f"query y:\n    from x\n{test}    select {', '.join(shown)}\n\n"
    joins, tests, rows, values = [], [], {x: types}, []
    for place in range(rng.choice((1, 1, 1, 2))):
        name = f"r{place}"
        body, kind, on, shown, *read = _again(rng, x, keys, exact)
        text += body.replace("NAME", name)
        if kind == "scalar":
            values += [f"scalar {name}.{field}" for field in shown]
            continue
        if read and read[0] == x:
            joins.append(f"let {name} = {x}")
        test = f" on {' and '.join(on)}" if on else ""
        joins.append(f"{kind} join {name}{test}".replace("NAME", name))
        rows[name] = shown
    lines = [f"from {x}", *joins]
    if rng.random() < 0.3:
        other = _equal(rng, "p", x, {**FIELDS, x: exact})
        join = f"{rng.choice(('inner', 'left'))} join p on {' and '.join(other)}"
        if rng.random() < 0.3:  # the relation is a JOIN itself
            lines[:1] = ["from p", join.replace("join p", f"join {x}")]
        else:
            lines.insert(rng.choice((1, len(lines))), join)
        rows["p"] = FIELDS["p"]
    for _ in range(rng.choice((0, 0, 1, 2))):
        row = rng.choice(list(rows))
        named = {name: kind for name, kind in rows[row].items() if kind != "Float"}
        tests.append(_test(rng, row, named))
    tests += [f"{x}.{test}" for test in risky if rng.random() < 0.7]
    if tests:
        lines.append(f"where {' and '.join(tests)}")
    items = [
        f"c{place} = {value}"
        for place, value in enumerate(
            [f"{row}.{field}" for row, shown in rows.items() for field in shown]
            + values
        )
    ]
    name = "main"
    if rng.random() < 0.1:  # a sum of Floats: its last digits tell the rows' order
        name = "each"
        items.append(f"third = Float({x}.n) / 3")
    lines.append(f"select {', '.join(items)}")
    text += f"query {name}:\n" + "".join(f"    {line}\n" for line in lines)
    if name == "each":
        text += "\nquery main:\n    from each\n    select s = sum(third), n = count()\n"
    return text


PROGRAMS = {"k": program, "w": rereads}


def rows(rng: random.Random, unique: bool) -> dict[str, list[tuple[str, ...]]]:
    """The rows of ``f`` and ``p``; ``unique`` keeps the declared key of ``p``."""
    found = {}
    # In some databases a number is one at the end of its type, in some a large one.
    chance = rng.random()
    more = ENDS if chance < 0.1 else {"Int": WIDE} if chance < 0.2 else {}
    for name, most in (("f", 14), ("p", 6)):
        found[name] = [
            tuple(
                str(place)
                if field == "id"
                else rng.choice(
                    (*VALUES[kind], *VALUES[kind], *more.get(kind, ()), "NULL")
                )
                for field, kind in FIELDS[name].items()
            )
            for place in range(rng.randrange(most + 1))
        ]
    if unique:
        found["p"] = list({row[0]: row for row in found["p"]}.values())
    return found


# ---- the texts ----


def contract(dialect: str) -> str:
    """The emission contract of ``f`` and ``p``."""
    postgres = dialect == "postgres"
    text = {
        "kind": "text",
        "max_characters": 20,
        "encoding": "UTF8" if postgres else "utf8mb4",
        "collation": "C" if postgres else "utf8mb4_0900_bin",
        "padding": "NO PAD",
    }
    most = 9223372036854775807
    domains = {
        "Int": {"kind": "int_range", "min": str(-most - 1), "max": str(most)},
        "Text": text,
        "Decimal": {"kind": "decimal", "precision": 12, "scale": 2},
        "Wide": {"kind": "decimal", "precision": 38, "scale": 0},
    }
    storages = {
        "Int": {"kind": "pg_int8" if postgres else "my_bigint"},
        "Text": {"kind": "pg_text"}
        if postgres
        else {"kind": "my_varchar", "length": 20},
        "Decimal": {
            "kind": "pg_numeric" if postgres else "my_decimal",
            "precision": 12,
            "scale": 2,
        },
        "Wide": {
            "kind": "pg_numeric" if postgres else "my_decimal",
            "precision": 38,
            "scale": 0,
        },
    }
    sources = [
        {
            "selector": {"module": "binding.pietto", "kind": "source", "name": name},
            "relation": {
                "namespace": "public" if postgres else "needed",
                "name": name,
            },
            "scan": "relation_rows",
            "fields": [
                {
                    "ordinal": place,
                    "name": field,
                    "column": field,
                    "representation": {
                        "storage": storages[kind],
                        "nullable": field != "id",
                        "domain": domains[kind],
                    },
                }
                for place, (field, kind) in enumerate(fields.items())
            ],
            "premises": [
                {"key": key, "scope": "source", "value": True}
                for key in ("row_domain_matches", "read_only_object")
            ],
        }
        for name, fields in FIELDS.items()
    ]
    environment = {
        "client_encoding": "UTF8" if postgres else "utf8mb4",
        "operator_environment": "builtin_only",
        "parameter_protocol": "postgres_extended" if postgres else "mysql_prepared",
        "identifier_case": "quoted_exact" if postgres else "lower_case_table_names=0",
    }
    return json.dumps(
        {
            "format": "pietto.emission-contract.v1",
            "target": {"family": dialect, "release": "18.7" if postgres else "8.4.13"},
            "sources": sources,
            "environment": [
                {"key": key, "scope": "statement", "value": value}
                for key, value in environment.items()
            ],
        }
    )


def _sources(dialect: str) -> str:
    prefix = "needed." if dialect == "mysql" else ""
    return "".join(
        f'source {name}: {name.upper()} = {dialect}.table("{prefix}{name}")\n'
        for name in FIELDS
    )


def _constant(body: str) -> str:
    # Its reads are nodes of their own.
    return ("bound: Decimal(12, 2) = 1.5\n\n" if "bound" in body else "") + body


def project(root: Path, body: str, dialect: str) -> Path:
    """The project of ``body``, whose sources stand in a module of their own."""
    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    exported = "export source f, source p\n\n"
    (root / "binding.pietto").write_text(
        exported + SHAPES + _sources(dialect), encoding="utf-8"
    )
    (root / "main.pietto").write_text(
        'from "binding.pietto" import source f, source p\n\n' + _constant(body),
        encoding="utf-8",
    )
    (root / "contract.json").write_text(contract(dialect), encoding="utf-8")
    return root


def single(root: Path, body: str, dialect: str) -> Path:
    """The file of ``body``."""
    root.mkdir(parents=True)
    path = root / "main.pietto"
    path.write_text(
        SHAPES + _sources(dialect) + "\n" + _constant(body), encoding="utf-8"
    )
    return path


def texts(
    root: Path, seed: int, dialect: str, mode: str, rule: str = "k"
) -> dict[str, str] | None:
    """The authored statement of ``seed`` and the default one; None where the authored one
    is refused, as a file refuses DISTINCT."""
    from contextlib import redirect_stderr, redirect_stdout
    import io

    from pietto.cli import main

    where, body = root / f"{seed}-{dialect}-{mode}-{rule}", PROGRAMS[rule](seed)
    if mode == "file":
        place = [str(single(where, body, dialect)), "--dialect", dialect]
    else:
        project(where, body, dialect)
        place = ["--project", str(where), "--module", "main.pietto", "--kind", "query"]
        place += ["--name", "main", "--dialect", dialect]
        place += ["--emission-contract", "contract.json"]
    found = {}
    for rules in ("off", "v2"):
        out = io.StringIO()
        command = ["emit-sql", *place, "--format", "json", "--rewrite-rules", rules]
        with redirect_stdout(out), redirect_stderr(io.StringIO()):
            status = main(command)
        if status:
            if rules == "v2":
                raise AssertionError(f"seed {seed}: only the default is refused")
            return None
        document = json.loads(out.getvalue())
        found[rules] = document.get("sql") or next(
            item["sql"] for item in document["artifacts"] if item["name"] == "main"
        )
    return found


# ---- the campaign: one container of an engine ----


def tables(dialect: str) -> list[str]:
    names = {
        "postgres": {
            "Int": "int8",
            "Text": "text",
            "Decimal": "numeric(12, 2)",
            "Wide": "numeric(38, 0)",
        },
        "mysql": {
            "Int": "BIGINT",
            "Text": "VARCHAR(20)",
            "Decimal": "DECIMAL(12, 2)",
            "Wide": "DECIMAL(38, 0)",
        },
    }[dialect]
    found = []
    if dialect == "mysql":
        found = [
            "CREATE DATABASE needed CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin",
            "USE needed",
        ]
    for name, fields in FIELDS.items():
        columns = ", ".join(f"{field} {names[kind]}" for field, kind in fields.items())
        found.append(f"CREATE TABLE {name} ({columns})")
    return [*found, "CREATE INDEX f_k ON f (k, id)", "CREATE INDEX p_pid ON p (pid)"]


def answer(resource: Any, sql: str) -> list[str]:
    """The rows as a multiset, or the failure."""
    from _pietto_execution_source_assurance_probe import manager

    try:
        return sorted(
            repr([str(value) for value in row]) for row in manager(resource, sql)
        )
    except Exception as error:
        return [f"failed: {type(error).__name__}"]


def verdict(authored: list[str], changed: list[str]) -> str:
    failed = [
        bool(rows) and rows[0].startswith("failed: ") for rows in (authored, changed)
    ]
    if authored == changed or all(failed):
        return "same"
    if failed == [True, False]:
        return "answers now"
    return "FAILS NOW" if failed[1] else "OTHER ROWS"


def campaign(
    directory: Path, dialect: str, seeds: range, seconds: float, rule: str = "k"
) -> dict:
    """Run the changed statements of ``seeds`` on ``dialect`` for ``seconds``, and write
    ``report.json`` in ``directory``."""
    from _pietto_execution_source_assurance_probe import manager
    from _pietto_harness_generated_forms_differential import _resource

    directory.mkdir(mode=0o700)
    changed = []
    for seed in seeds:
        for mode in ("file", "project"):
            found = texts(directory / "work", seed, dialect, mode, rule)
            if found and found["off"] != found["v2"]:
                changed.append((seed, mode, found))
    report: dict[str, Any] = {
        "dialect": dialect,
        "rule": rule,
        "seeds": [seeds.start, seeds.stop],
        "changed": len(changed),
        "status": "FAILED",
    }
    counts: Counter[str] = Counter()
    different: list[Any] = []
    resource = _resource(dialect, directory / dialect)
    try:
        resource.acquire()
        for sql in tables(dialect):
            manager(resource, sql)
        until, database = time.monotonic() + seconds, 0
        while changed and time.monotonic() < until:
            rng = random.Random(f"{seeds.start} {dialect} {database}")
            for name, values in rows(rng, database % 2 == 0).items():
                manager(resource, f"DELETE FROM {name}")
                if values:
                    listed = ", ".join(f"({', '.join(row)})" for row in values)
                    manager(resource, f"INSERT INTO {name} VALUES {listed}")
            setting = rng.choice((None, *SETTINGS[dialect]))
            for seed, mode, found in rng.sample(changed, min(60, len(changed))):
                authored = answer(resource, found["off"])
                if setting:
                    manager(resource, f"SET SESSION {setting}")
                outcome = verdict(authored, answer(resource, found["v2"]))
                if setting:
                    manager(resource, f"SET SESSION {setting.split('=')[0]} = DEFAULT")
                counts[outcome] += 1
                counts["with rows"] += bool(authored)
                if outcome.isupper():
                    different.append([seed, mode, database, setting, outcome])
            database += 1
        report["status"] = "COMPLETE"
    finally:
        report["cleanup"] = resource.cleanup()["status"]
        report |= {"counts": counts, "different": different[:100]}
        (directory / "report.json").write_text(json.dumps(report, indent=1) + "\n")
    return report


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--dialect", choices=("postgres", "mysql"), required=True)
    parser.add_argument("--rule", choices=tuple(PROGRAMS), default="k")
    parser.add_argument("--first", type=int, default=0)
    parser.add_argument("--stop", type=int, default=400)
    parser.add_argument("--seconds", type=float, default=300)
    args = parser.parse_args(argv)
    seeds = range(args.first, args.stop)
    report = campaign(args.directory, args.dialect, seeds, args.seconds, args.rule)
    print(json.dumps(report))
    done = report["status"] == "COMPLETE" and report["cleanup"] == "success"
    return 0 if done and not report["different"] else 1


if __name__ == "__main__":  # explicit native entry point
    raise SystemExit(main())
