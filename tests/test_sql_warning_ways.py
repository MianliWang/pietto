"""The ways that the texts of `check`'s warnings name: each checks without a warning and emits
where the text names it, in a single file and in a project of each target."""

from __future__ import annotations

import re
from pathlib import Path
from textwrap import indent

import pytest

import _pietto_sql_check_project as model
from _pietto_cli_public import run

_FIELDS = {
    "customers": {"id": "Int", "region": "Text?", "since": "Timestamp"},
    "orders": {
        "id": "Int",
        "customer_id": "Int",
        "n": "Int",
        "m": "Int?",
        "note": "Text?",
        "paid": "Bool",
        "at": "Timestamp",
    },
    "prices": {"id": "Int", "n": "Int", "price": "Decimal"},
}
_KEYS = {
    "customers": "unique(id)",
    "orders": "unique(customer_id, at)",
    "prices": "unique(id)",
}
_PLACES = [(target, "project") for target in model.TARGETS] + [
    (target, "file") for target in ("postgres", "mysql", "sqlite")
]
_EACH_PLACE = pytest.mark.parametrize(("target", "mode"), _PLACES)

_FLOAT_PARAMETERS = (
    "; take the values as Float parameters, such as `x: Float`, and pass an Int `n` as "
    "`Float(n)`"
)
_EXACT_BODY = ", or write `Decimal(x) / y` except on SQLite, for a fractional result"
_AS_A_COLUMN = (
    " for a fractional result; MySQL takes a header parameter there as a column, "
    "such as `d = p` in the query that this one reads"
)
_PROTOCOLS = {
    "postgres": "postgres_extended",
    "mysql": "mysql_prepared",
    "duckdb": "duckdb_prepared",
    "sqlite": "sqlite_prepared",
}

_JOINED = (
    "    from customers\n"
    "    let o = orders\n"
    "    {kind} join o on o.customer_id == customers.id{on}\n"
)
_AS_OF = (
    "    from customers\n"
    "    let o = orders\n"
    "    asof {kind} join o on o.customer_id == customers.id and o.at <= customers.since\n"
)


_EXACT = "or `Decimal(x) / y` except on SQLite"


def _exact(way: str) -> str:
    """``way`` with its Float quotient as a Decimal one."""
    call = r"[\w.]+(?:\(\w*\)(?: window\([\w ]*\))?)?"
    part = rf"(?:Float\()?({call})\)?"
    return re.sub(f"{part} / {part}", r"Decimal(\1) / \2", way).replace(
        "Float |", "Decimal |"
    )


def _int_divisions(target: str, mode: str) -> dict[str, tuple[str, str, dict]]:
    file = mode == "file"

    def divided(left: str, right: str) -> str:
        return f"Float({left}) / {right}"

    row = "query q:\n    from orders\n    select id, r = "
    joined = f"query q:\n{_JOINED.format(kind='inner', on='')}    select "
    grouped = "    from orders\n    group by customer_id\n    select customer_id, "
    # A number constant beside a Float is one: a project takes no `Float(...)` of it on DuckDB.
    below = "Float(x) / y"
    above = "Float(x) / y" if file else "x / Float(y)"
    both = "the number itself, such as `Float(3.5)`,"
    if file:
        both = f"`Float(x) / y`, {_EXACT},"
    here = f"; write `{divided('x', 'y')}`, {_EXACT}, for a fractional result"

    def over(left: str, right: str) -> str:
        return f"Float({left}) / {right}" if file else f"{left} / Float({right})"

    return {
        name: (
            "PIE-S2106",
            form,
            {phrase: way}
            | (
                {_EXACT: _exact(way)} if _EXACT in phrase and target != "sqlite" else {}
            ),
        )
        for name, form, phrase, way in (
            ("a row", f"{row}n / id\n", here, f"{row}{divided('n', 'id')}\n"),
            (
                "a constant below",
                f"{row}n / 2\n",
                f"; write `{below}`, {_EXACT}, for a fractional result",
                f"{row}Float(n) / 2\n",
            ),
            (
                "a constant above",
                f"{row}100 / n\n",
                f"; write `{above}`, {_EXACT}, for a fractional result",
                f"{row}{over('100', 'n')}\n",
            ),
            (
                "two constants",
                f"{row}7 / 2\n",
                f"; write {both} for a fractional result",
                f"{row}{'Float(7) / 2' if file else 'Float(3.5)'}\n",
            ),
            (
                "a test",
                "query q:\n    from orders\n    where n / id > 1\n    select id\n",
                here,
                f"query q:\n    from orders\n    where {divided('n', 'id')} > 1.0\n"
                "    select id\n",
            ),
            (
                "a joined row",
                f"{joined}r = o.n / customers.id\n",
                here,
                f"{joined}r = {divided('o.n', 'customers.id')}\n",
            ),
            (
                "the order of joined rows",
                f"{joined}a = o.id\n    order by o.n / customers.id, o.id\n",
                here,
                f"{joined}a = o.id\n"
                f"    order by {divided('o.n', 'customers.id')}, o.id\n",
            ),
            (
                "two totals",
                f"query q:\n{grouped}r = sum(n) / count()\n",
                here,
                f"query q:\n{grouped}r = {divided('sum(n)', 'count()')}\n",
            ),
            (
                "a total by a constant",
                f"query q:\n{grouped}r = sum(n) / 2\n",
                f"; write `{below}`, {_EXACT}, for a fractional result",
                f"query q:\n{grouped}r = Float(sum(n)) / 2\n",
            ),
            (
                "a constant by a total",
                f"query q:\n{grouped}r = 100 / count()\n",
                f"; write `{above}`, {_EXACT}, for a fractional result",
                f"query q:\n{grouped}r = {over('100', 'count()')}\n",
            ),
        )
    }


def _defs(target: str, mode: str) -> dict[str, tuple[str, str, dict]]:
    row = "query q:\n    from orders\n    select id, r = "

    def part(kind: str, result: str, value: str, *passed: str) -> str:
        return (
            f"def part(x: {kind}, y: {kind}) -> {result} | None:\n    return {value}\n\n"
            f"{row}part({', '.join(passed)})\n"
        )

    def ways(left: str, right: str) -> dict:
        exact = part("Int", "Decimal", "Decimal(x) / y", left, right)
        if mode == "file":
            found = {
                "write `Float(x) / y`": part(
                    "Int", "Float", "Float(x) / y", left, right
                )
            }
            return found if target == "sqlite" else found | {_EXACT: exact}
        passed = (
            value if value.isdigit() else f"Float({value})" for value in (left, right)
        )
        found = {_FLOAT_PARAMETERS: part("Float", "Float", "x / y", *passed)}
        return found if target == "sqlite" else found | {_EXACT_BODY: exact}

    # `%` and `sign` take no Float.
    whole = {
        value: (
            "PIE-S2106",
            part("Int", "Int", value, "n", "id"),
            {"; write `Float(x) / y`": part("Int", "Float", way, "n", "id")},
        )
        for value, way in (
            ("(x % 3) / y", "Float(x % 3) / y"),
            ("x / (y % 5)", "Float(x) / (y % 5)"),
            ("sign(x) / y", "Float(sign(x)) / y"),
        )
    }
    return whole | {
        f"{left} by {right}": (
            "PIE-S2106",
            part("Int", "Int", "x / y", left, right),
            ways(left, right),
        )
        for left, right in (("n", "id"), ("n", "2"), ("100", "n"))
    }


def _header_parameters(target: str, mode: str) -> dict[str, tuple[str, str, dict]]:
    if mode == "file":
        return {}

    def program(form: str, column: bool) -> str:
        """`form` over the parameter, or over the column that a query below makes of it."""
        below = (
            "    let w:\n        from orders\n"
            "        select id, customer_id, n, at, d = p\n"
        )
        return f"query q(p: Int):\n{below if column else ''}" + form.replace(
            "SOURCE", "w" if column else "orders"
        ).replace("BY", "customer_id, d" if column else "customer_id").replace(
            "COLUMN", "o.d" if column else "p"
        ).replace("VALUE", "d" if column else "p")

    joined = (
        "    from customers\n    let o = SOURCE\n"
        "    inner join o on o.customer_id == customers.id and {}\n"
        "    select id = customers.id\n"
    )
    both = "write `Float(x) / y`"
    return {
        name: (
            "PIE-S2106",
            program(form, False),
            {
                f"; {phrase}": program(way, target == "mysql"),
                _AS_A_COLUMN: program(way, True),
            }
            | ({} if target == "sqlite" else {_EXACT: _exact(program(way, True))}),
        )
        for name, form, phrase, way in (
            (
                "a row",
                "    from SOURCE\n    select id, r = n / VALUE\n",
                both,
                "    from SOURCE\n    select id, r = Float(n) / VALUE\n",
            ),
            (
                "a let",
                "    from SOURCE\n    let e = VALUE + 1\n    select id, r = n / e\n",
                both,
                "    from SOURCE\n    let e = VALUE + 1\n"
                "    select id, r = Float(n) / e\n",
            ),
            (
                "a constant below",
                "    from SOURCE\n    select id, r = VALUE / 2\n",
                "write `Float(x) / y`",
                "    from SOURCE\n    select id, r = Float(VALUE) / 2\n",
            ),
            (
                "a constant above",
                "    from SOURCE\n    select id, r = 100 / VALUE\n",
                "write `x / Float(y)`",
                "    from SOURCE\n    select id, r = 100 / Float(VALUE)\n",
            ),
            (
                "a test",
                "    from SOURCE\n    where n / VALUE > 1\n    select id\n",
                both,
                "    from SOURCE\n    where Float(n) / VALUE > 1.0\n    select id\n",
            ),
            (
                "a join",
                joined.format("o.n / COLUMN > 1"),
                both,
                joined.format("Float(o.n) / COLUMN > 1.0"),
            ),
            (
                "a total",
                "    from SOURCE\n    group by BY\n    select customer_id, r = sum(n) / VALUE\n",
                both,
                "    from SOURCE\n    group by BY\n"
                "    select customer_id, r = Float(sum(n)) / VALUE\n",
            ),
            (
                "a test of a group",
                "    from SOURCE\n    group by BY\n    select customer_id\n"
                "    having sum(n) / VALUE > 1\n",
                both,
                "    from SOURCE\n    group by BY\n    select customer_id\n"
                "    having Float(sum(n)) / VALUE > 1.0\n",
            ),
            (
                "a window",
                "    from SOURCE\n    select id\n"
                "    qualify rank() window(order by at) / VALUE > 1\n",
                both,
                "    from SOURCE\n    select id\n"
                "    qualify Float(rank() window(order by at)) / VALUE > 1.0\n",
            ),
        )
    }


def _parameter_of_a_def(target: str, mode: str) -> dict[str, tuple[str, str, dict]]:
    if mode == "file":
        return {}
    part = "def part(x: {0}, y: {0}) -> {0} | None:\n    return x / y\n\n"
    head = "query q(p: Int):\n"
    row = "    select id, r = part({}, {})\n"
    below = "    let w:\n        from orders\n        select id, n, d = p\n    from w\n"
    way = part.format("Float") + head
    column = way + below + row.format("Float(n)", "Float(d)")
    direct = way + "    from orders\n" + row.format("Float(n)", "Float(p)")
    exact = (
        "def part(x: Int, y: Int) -> Decimal | None:\n    return Decimal(x) / y\n\n"
        f"{head}{below}{row.format('n', 'd')}"
    )

    def whole(result: str, value: str, column: bool) -> str:
        """A body whose values take no Float, called with the parameter first."""
        return (
            f"def part(x: Int, y: Int) -> {result} | None:\n    return {value}\n\n{head}"
            + (below if column else "    from orders\n")
            + row.format("d" if column else "p", "n")
        )

    return {
        "a call": (
            "PIE-S2106",
            f"{part.format('Int')}{head}    from orders\n{row.format('n', 'p')}",
            {
                _FLOAT_PARAMETERS: column if target == "mysql" else direct,
                _AS_A_COLUMN: column,
            }
            | ({} if target == "sqlite" else {_EXACT_BODY: exact}),
        )
    } | {
        f"a call of {value}": (
            "PIE-S2106",
            whole("Int", value, False),
            {
                "; write `Float(x) / y`": whole("Float", way, target == "mysql"),
                _AS_A_COLUMN: whole("Float", way, True),
            },
        )
        for value, way in (
            ("(x % 3) / y", "Float(x % 3) / y"),
            ("x / (y % 5)", "Float(x) / (y % 5)"),
            ("sign(x) / y", "Float(sign(x)) / y"),
        )
    }


def _none_tests(target: str, mode: str) -> dict[str, tuple[str, str, dict]]:
    def where(test: str) -> str:
        return f"query q:\n    from orders\n    where {test}\n    select id\n"

    def captured(test: str) -> str:
        return (
            "query q:\n    let recent:\n        capture customers\n        from orders\n"
            f"        where orders.customer_id == customers.id and {test}\n"
            "        select id\n    from customers\n    where exists recent\n    select id\n"
        )

    field = "customers.region"
    # Only PostgreSQL and MySQL projects read a captured field.
    captures = mode == "project" and target in ("postgres", "mysql")
    return {
        **(
            {
                "not in over a captured None": (
                    "PIE-S2384",
                    captured(f'{field} not in ("a", "b")'),
                    {
                        f"write `... or {field} is None` to accept None": captured(
                            f'({field} not in ("a", "b") or {field} is None)'
                        ),
                        f"`{field} is not None and ...` to reject it": captured(
                            f'{field} is not None and {field} not in ("a", "b")'
                        ),
                    },
                )
            }
            if captures
            else {}
        ),
        "a None option": (
            "PIE-S2107",
            where('note in ("a", None)'),
            {
                'write `x == "a" or x is None`': where('note == "a" or note is None'),
            },
        ),
        "a None option of not in": (
            "PIE-S2107",
            where('note not in ("a", None)'),
            {
                'write `x != "a" and x is not None`': where(
                    'note != "a" and note is not None'
                ),
            },
        ),
        "not in over None": (
            "PIE-S2384",
            where('note not in ("a", "b")'),
            {
                "write `... or note is None` to accept None": where(
                    'note not in ("a", "b") or note is None'
                ),
                "`note is not None and ...` to reject it": where(
                    'note is not None and note not in ("a", "b")'
                ),
            },
        ),
    }


def _roundings(target: str, mode: str) -> dict[str, tuple[str, str, dict]]:
    if target == "sqlite":
        return {}  # Its SQL has no `/`, `round` or `avg` of a Decimal.
    grouped = "query means:\n    from prices\n    group by n\n    select n, mean = "
    read = "query q:\n    from means\n    select n, r = "
    return {
        "a let": (
            "PIE-S2115",
            "query q:\n    from prices\n    let t = price / 3\n    select id, r = round(t, 1)\n",
            {
                "round once where it is computed, such as `t = round(a / b, 1)`": "query q:\n"
                "    from prices\n    let t = round(price / 3, 1)\n    select id, r = t\n",
            },
        ),
        "an earlier query": (
            "PIE-S2115",
            f"{grouped}avg(price)\n{read}round(mean, 1)\n",
            {
                "round once where it is computed, such as `mean = round(a / b, 1)`": grouped
                + f"round(avg(price), 1)\n{read}mean\n",
            },
        ),
        "two quotients": (
            "PIE-S2115",
            "query q:\n    from prices\n    select id, r = round(price / 3 + price / n, 2)\n",
            {
                "round one quotient, such as `round(100 * part / whole, 2)`": "query q:\n"
                "    from prices\n    select id, r = round(100 * price / n, 2)\n",
            },
        ),
    }


def _left_joins(target: str, mode: str) -> dict[str, tuple[str, str, dict]]:
    selected = "    select k = customers.id, x = o.id\n"
    kept = {
        "to keep them, move the test into the JOIN's `on`": "query q:\n"
        + _JOINED.format(kind="left", on=" and o.n > 5")
        + selected
    }
    asof_kept = {
        "write `x = o.n if <test> else None` in select": "query q:\n"
        + _AS_OF.format(kind="left")
        + "    select k = customers.id, x = o.id if o.n > 5 else None\n"
    }
    where = "    where o.n > 5\n"
    return {
        "a left join": (
            "PIE-S2383",
            f"query q:\n{_JOINED.format(kind='left', on='')}{where}{selected}",
            kept
            | {
                "or write `inner join o` if only matched rows are wanted": "query q:\n"
                + _JOINED.format(kind="inner", on="")
                + where
                + selected
            },
        ),
        "an asof left join": (
            "PIE-S2383",
            f"query q:\n{_AS_OF.format(kind='left')}{where}{selected}",
            asof_kept
            | {
                "or write `asof inner join o` if only matched rows are wanted": "query q:\n"
                + _AS_OF.format(kind="inner")
                + where
                + selected
            },
        ),
    }


def _counts(target: str, mode: str) -> dict[str, tuple[str, str, dict]]:
    grouped = "    from orders\n    group by customer_id\n    select customer_id, "
    true = "sum(1 for o in group if o.paid)"
    totals = f"{grouped}c = {true}, most = max(n)\n"
    joined = _JOINED.format(kind="inner", on="")
    both = (
        f"query both:\n{joined}    select k = customers.id, paid = o.paid\n"
        f"query q:\n    from both\n    group by k\n    select k, c = {true}\n"
    )
    return {
        "an output": (
            "PIE-S2388",
            f"query q:\n{grouped}c = count(paid)\n",
            {f"write `{true}`": f"query q:\n{grouped}c = {true}\n"},
        ),
        "a let": (
            "PIE-S2388",
            "query q:\n    from orders\n    let first = paid\n    let seen = first\n"
            "    group by customer_id\n    select customer_id, c = count(seen)\n",
            {f"write `{true}`": f"query q:\n{grouped}c = {true}\n"},
        ),
        "beside another total": (
            "PIE-S2388",
            f"query q:\n{grouped}r = count(paid) + max(n)\n",
            {
                f"select `{true}` by itself and compute with it in a query that reads this "
                f"one": f"query totals:\n{totals}"
                "query q:\n    from totals\n    select customer_id, r = c + most\n",
            },
        ),
        "joined rows": (
            "PIE-S2388",
            f"query q:\n{joined}    group by customers.id\n"
            "    select k = customers.id, c = count(o.paid)\n",
            {
                f"select paid in a query that only joins, and `{true}` by itself in one that "
                f"reads it": both,
            },
        ),
        **(
            {}
            if mode == "file"
            else {
                "joined rows of a let": (
                    "PIE-S2388",
                    f"query q:\n    let w:\n{indent(joined, '    ')}"
                    "        group by customers.id\n"
                    "        select k = customers.id, c = count(o.paid)\n"
                    "    from w\n    select k, c\n",
                    {"select paid in a query that only joins": both},
                )
            }
        ),
    }


def _program(target: str, body: str) -> str:
    written = []
    for name, fields in _FIELDS.items():
        if target == "sqlite" and name == "prices":
            continue
        types = "".join(
            f"    {field}: {kind.rstrip('?').replace('Decimal', 'Decimal(6, 2)')}"
            f"{' | None' if kind.endswith('?') else ''}\n"
            for field, kind in fields.items()
        )
        written.append(
            f"shape {name}_row:\n{types}    {name}_key = {_KEYS[name]}\n\n"
            f"source {name}: {name}_row = {model.CONNECTORS[target].format(name)}\n"
        )
    return "\n".join([*written, body])


def _checked(
    root: Path, target: str, mode: str, body: str
) -> tuple[list[tuple[str, str]], list[str]]:
    """The code and text of each diagnostic of `body`, and the codes that keep SQL from `q`."""
    text = _program(target, body)
    if mode == "file":
        root.mkdir()
        (root / "main.pietto").write_text(text, encoding="utf-8")
        check = run("check", "main.pietto", "--format", "json", cwd=root)
        emit = run(
            *("emit-sql", "main.pietto", "--dialect", target, "--format", "json"),
            cwd=root,
        )
    else:
        sources = [
            model.source(target, "main.pietto", name, fields)
            for name, fields in _FIELDS.items()
            if not (target == "sqlite" and name == "prices")
        ]
        contract = model.contract(target, *sources)
        contract["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": _PROTOCOLS[target],
            }
        )
        model.write(root, {"main.pietto": text}, contract)
        check = run("check", "--project", root, "--format", "json")
        emit = run(
            *("emit-sql", "--project", root, "--module", "main.pietto"),
            *("--kind", "query", "--name", "q", "--dialect", target),
            *("--emission-contract", "contract.json", "--format", "json"),
        )
    found = [(item["code"], item["message"]) for item in check.json["diagnostics"]]
    if emit.code == 0:
        return found, []
    refused = emit.json.get("blockers") or emit.json["diagnostics"]
    return found, [item["code"] for item in refused]


@_EACH_PLACE
@pytest.mark.parametrize(
    "cases",
    [
        *(_int_divisions, _defs, _header_parameters, _parameter_of_a_def),
        *(_none_tests, _roundings, _left_joins, _counts),
    ],
)
def test_each_way_that_a_warning_names_checks_and_emits(
    tmp_path: Path, target: str, mode: str, cases
) -> None:
    for number, (name, (code, form, ways)) in enumerate(cases(target, mode).items()):
        found, _ = _checked(tmp_path / f"{number}", target, mode, form)
        assert [item for item, _ in found] == [code], (name, found)
        for at, (phrase, way) in enumerate(ways.items()):
            assert phrase in found[0][1], name
            result = _checked(tmp_path / f"{number}-{at}", target, mode, way)
            assert result == ([], []), (name, phrase)
