"""Named header parameters in project SQL: placeholders, numbering, obligations.

A header parameter is a native placeholder under every literal policy. One
occurrence stream in rendering order is shared with bind-safe literal slots:
PostgreSQL reuses one ``$n`` per owner, MySQL writes one ``?`` per occurrence.
The unbound template keeps declared carriers and lists the checks that wait
for a binding; nothing in the SQL text depends on a value.
"""

from __future__ import annotations

import contextlib
import errno
import io
import itertools
import json
import os
import re
import sys
from collections.abc import Callable
from dataclasses import dataclass
from importlib.resources import files
from pathlib import Path
from typing import Any, NamedTuple

import pytest

import _pietto_sql_duckdb as duckdb
import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
import _pietto_sql_sqlite as sqlite
from _pietto_sql_query_parameters import (
    COPIED_COPY,
    COPIED_VALUES,
    SCALAR_FIELDS,
    TYPED_FIELDS,
    typed_case,
)
from pietto import cli, execution
from pietto.compiler import compile_all_sql, compile_sql

# The command's exit code for each status (docs/spec/python-compile-api-v1.md).
EXITS = {"VERIFIED": 0, "BLOCKED": 1, "INPUT_REJECTED": 2}
# Where batch directory output is published: Linux by descriptor, Windows by
# path from CPython 3.12.4 (owner-only os.mkdir).
BATCH_PUBLICATION = sys.platform == "linux" or (
    sys.platform == "win32" and sys.version_info >= (3, 12, 4)
)


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("count", ["n", "5"])
@pytest.mark.parametrize("expression", ["g * 3", "g > 2"])
def test_limit_order_depends_on_the_slots_that_can_vary(
    tmp_path: Path, target: str, count: str, expression: str
) -> None:
    def emitted(order: str, policy: str) -> dict[str, Any]:
        header = "(n: Int)" if count == "n" else ""
        typed_case(
            tmp_path,
            target,
            f"query result{header}:\n    from rows\n"
            f"    select x = {expression}, y = {expression}\n"
            f"    order by {order}\n    limit {count}\n",
            fields=(("g", "Int", False),),
        )
        return json.loads(
            compile_sql(
                tmp_path / target,
                module="main.pietto",
                kind="query",
                name="result",
                dialect=target,
                emission_contract="contract.json",
                literal_policy=policy,
            ).document
        )

    assert emitted("x", "preserve")["status"] == "VERIFIED"
    assert emitted("x, y", "bind-safe")["status"] == "VERIFIED"
    blocked = emitted("x", "bind-safe")
    assert blocked["status"] == "BLOCKED"
    (error,) = blocked["diagnostics"]
    assert error["code"] == "PIE-S2389"
    assert error["location"]["line"] == 7
    assert error["location"]["column"] == 5
    assert f"`limit {count}`" in error["message"]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_limit_order_keys_follow_the_selected_statement(
    tmp_path: Path, target: str
) -> None:
    def emit(
        name: str, kind: str = "query", policy: str = "bind-safe"
    ) -> dict[str, Any]:
        return json.loads(
            compile_sql(
                tmp_path / target,
                module="main.pietto",
                kind=kind,
                name=name,
                dialect=target,
                emission_contract="contract.json",
                literal_policy=policy,
            ).document
        )

    typed_case(
        tmp_path,
        target,
        """table products:
    from rows
    select x = g * 3, y = g * 3

query partial(n: Int):
    from products
    select x, y
    order by x
    limit n

query whole(n: Int):
    from products
    select x, y
    order by x, y
    limit n

query keyed(n: Int):
    from rows
    select x = g * 3, y = g * 3
    order by x, id
    limit n

query shared(n: Int):
    from rows
    select x = g * n, y = g * n
    order by x
    limit n

query repeated(n: Int):
    from rows
    select x = g * 3
    order by g * 3
    limit n
""",
        fields=(("id", "Int", False), ("g", "Int", False)),
    )
    for name in ("whole", "shared", "repeated"):
        assert emit(name)["status"] == "VERIFIED"
    for policy, expected in (("preserve", []), ("bind-safe", [["total_order"]])):
        checks = emit("keyed", "check", policy)["checks"]
        assert [c["roles"] for c in checks if c["kind"] == "unique"] == expected
    (error,) = emit("partial")["diagnostics"]
    assert error["code"] == "PIE-S2389"


@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
def test_mysql_uuid_anchors_keep_parameter_order_and_byte_order(tmp_path, policy):
    typed_case(
        tmp_path,
        "mysql",
        """query result(wanted: UUID, other: UUID, unset: UUID | None):
    from rows
    where u == wanted
    select:
        u
        echoed = wanted
        second = other
        empty_uuid = unset
""",
    )
    data = compile_sql(
        tmp_path / "mysql",
        module="main.pietto",
        kind="query",
        name="result",
        dialect="mysql",
        emission_contract="contract.json",
        literal_policy=policy,
    ).document
    result = emission_public.decode_public(data)
    assert result["status"] == "VERIFIED"
    assert result["sql"].count("UUID_TO_BIN(?, 0)") == 4
    uses = result["parameter_uses"]
    assert [use["owner"]["parameter"] for use in uses] == [0, 0, 1, 2]
    assert all(use["physical_type"] == "my_uuid_bytes" for use in uses)
    assert [c["representation"]["nullable"] for c in result["columns"]] == [
        False,
        False,
        False,
        True,
    ]


TYPED_HEADER = "since: Timestamp, day: Date, floor: Decimal(9, 2), key: UUID"
# One program for each place of a typed header parameter, by its name.
TYPED_PLACES = {
    "on": """    from rows
    let o = rows
    left join o on o.id == rows.id and o.ts >= since and o.d == day
    let r = rows
    inner join r on r.money >= floor and r.u == key
    select:
        id = rows.id
""",
    "having": """    from rows
    group by:
        u
    select:
        u
        last = max(ts)
        first = min(d)
        top = max(money)
    having last >= since and first == day and top >= floor and u == key
""",
    "let": """    let p:
        from rows
        where ts >= since and d == day
        select distinct:
            u
            money
    from p
    where money >= floor and u == key
    select:
        u
""",
    "qualify": """    from rows
    select:
        id
        place = row_number() window(order by id)
    qualify place == 1 and ts >= since and (d == day or money >= floor or u == key)
""",
    "select": """    from rows
    select:
        late = ts >= since
        that = d == day
        high = money >= floor
        own = u == key
""",
}


@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
@pytest.mark.parametrize("place", TYPED_PLACES)
def test_a_typed_header_parameter_stands_at_every_place_on_mysql(
    tmp_path: Path, place: str, policy: str
) -> None:
    """Each typed declaration is one cast ``?`` at each place of a project's
    query, as PostgreSQL has it, and the bundle of the query loads."""
    uses = {}
    for target in ("postgres", "mysql"):
        typed_case(
            tmp_path, target, f"query result({TYPED_HEADER}):\n{TYPED_PLACES[place]}"
        )
        query = execution.compile_query(
            tmp_path / target,
            module="main.pietto",
            kind="query",
            name="result",
            dialect=target,
            emission_contract="contract.json",
            literal_policy=policy,
        )
        assert query.emission is not None
        document = emission_public.decode_public(query.emission)
        assert document["status"] == "VERIFIED"
        uses[target] = sorted(
            use["owner"]["parameter"]
            for use in document["parameter_uses"]
            if "parameter" in use["owner"]
        )
        if target == "mysql":
            assert [
                document["sql"].count(cast)
                for cast in (
                    "CAST(? AS DATETIME(6))",
                    "CAST(? AS DATE)",
                    "CAST(? AS DECIMAL(9,2))",
                    "UUID_TO_BIN(?, 0)",
                )
            ] == [1, 1, 1, 1]
        bundle = execution.export_bundle(query)
        loaded = execution.load_bundle(
            bundle.payload,
            expected_pin=bundle.pin,
            accepted_producer=bundle.producer,
            accepted_compatibility=bundle.compatibility,
        )
        assert execution.export_bundle(loaded).payload == bundle.payload
    assert uses["mysql"] == uses["postgres"] == [0, 1, 2, 3]


# Each place, its parameters and clauses, and its SQL on PostgreSQL and on MySQL.
_PLACES = {
    "limit": (
        "n: Int",
        "    select id\n    order by id\n    limit n\n",
        "LIMIT CAST($1 AS pg_catalog.int8)",
        "LIMIT ?",
    ),
    "frame": (
        "n: Int",
        "    select:\n        id\n"
        "        t = first_value(id) window(order by id rows between n preceding and n following)\n",
        "BETWEEN CAST($1 AS pg_catalog.int8) PRECEDING AND CAST($1 AS pg_catalog.int8) FOLLOWING)",
        "ROWS BETWEEN ? PRECEDING AND ? FOLLOWING)",
    ),
    "window_key": (
        "n: Int",
        "    select:\n        id\n"
        "        t = row_number() window(partition by id * n order by id)\n",
        '("s0"."id" * CAST($1 AS pg_catalog.int8)) AS "c6"',
        "(CAST(`s0`.`id` AS DECIMAL(65, 0)) * CAST(? AS SIGNED) DIV 1) AS `c6`",
    ),
    "same_value": (
        "day: Date | None",
        "    where same_value(d2, day)\n    select id\n",
        '"d2" IS NOT DISTINCT FROM CAST($1 AS pg_catalog.date)',
        "`d2` <=> CAST(? AS DATE)",
    ),
    "in_list": (
        "day: Date",
        "    where d2 in (day, d)\n    select id\n",
        '"d2" IN (CAST($1 AS pg_catalog.date), "s0"."d")',
        "`d2` IN (CAST(? AS DATE), `s0`.`d`)",
    ),
    "left_of_in": (
        "n: Int",
        "    where n in (id, 3)\n    select id\n",
        'CAST($1 AS pg_catalog.int8) IN ("s0"."id", ',
        "CAST(? AS SIGNED) IN (`s0`.`id`, ",
    ),
    "range_before_order": (
        "at: Timestamp",
        "    where ts > at\n    select id\n    order by id\n",
        '"ts" > CAST($1 AS pg_catalog.timestamp)',
        "`ts` > CAST(? AS DATETIME(6))",
    ),
    "function_argument": (
        "day: Date",
        "    select:\n        id\n        y = year(day)\n",
        "date_part('year', CAST($1 AS pg_catalog.date))",
        "YEAR(CAST(? AS DATE))",
    ),
    "let": (
        "top: Decimal(9, 2)",
        "    let k = coalesce(money, top)\n    select:\n        id\n        k\n",
        'COALESCE("s0"."money", CAST($1 AS pg_catalog.numeric(9,2)))',
        "COALESCE(`s0`.`money`, CAST(? AS DECIMAL(9,2)))",
    ),
    "join": (
        "key: UUID",
        "    let r = rows\n    left join r on r.id == rows.id and r.u == key\n"
        "    select:\n        id = rows.id\n        other = r.id\n",
        '"m1"."u" = CAST($1 AS pg_catalog.uuid)',
        "`m1`.`u` = UUID_TO_BIN(?, 0)",
    ),
    "grouped": (
        "day: Date",
        "    where d >= day\n    group by d2\n    select:\n        d2\n        n = count()\n",
        '"d" >= CAST($1 AS pg_catalog.date)',
        "`d` >= CAST(? AS DATE)",
    ),
}


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
@pytest.mark.parametrize("place", sorted(_PLACES))
def test_a_parameter_is_bound_where_a_literal_stands(tmp_path, place, policy, target):
    header, clauses, *texts = _PLACES[place]
    typed_case(tmp_path, target, f"query result({header}):\n    from rows\n{clauses}")
    result = emission_public.decode_public(
        compile_sql(
            tmp_path / target,
            module="main.pietto",
            kind="query",
            name="result",
            dialect=target,
            emission_contract="contract.json",
            literal_policy=policy,
        ).document
    )
    assert result["status"] == "VERIFIED"
    assert texts[target == "mysql"] in result["sql"]
    # A count is checked once for each place that reads it; no other place is.
    counts = {"limit": 1, "frame": 2}.get(place, 0)
    checks = [o["kind"] for o in result["binding_obligations"]]
    assert checks.count("structural_count_interval") == counts


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_mysql_refuses_a_parameter_as_the_offset_of_a_range_frame(tmp_path, target):
    """MySQL computes `key - ?` in the type of the bound value, which its driver sends as
    UNSIGNED: error 1690 where the bound is below 0. A literal has no such type."""
    names = {"parameter": ("(n: Int)", "n"), "literal": ("", "1")}
    results = {}
    for name, (header, offset) in names.items():
        clauses = (
            "    select:\n        id\n        t = count(id)"
            f" window(order by id range between {offset} preceding and current row)\n"
        )
        typed_case(
            tmp_path / name, target, f"query result{header}:\n    from rows\n{clauses}"
        )
        results[name] = emission_public.decode_public(
            compile_sql(
                tmp_path / name / target,
                module="main.pietto",
                kind="query",
                name="result",
                dialect=target,
                emission_contract="contract.json",
                literal_policy="preserve",
            ).document
        )
    assert results["literal"]["status"] == "VERIFIED"
    if target == "postgres":
        assert (
            "RANGE BETWEEN CAST($1 AS pg_catalog.int8) PRECEDING"
            in results["parameter"]["sql"]
        )
    else:
        assert [
            (b["code"], b["subject"]["detail"])
            for b in results["parameter"]["blockers"]
        ] == [("PIE-B1003", "window_frame_parameter_not_admitted")]


def _scalar_result(
    root: Path,
    target: str,
    header: str,
    clauses: str,
    *,
    origin: str = "    from rows\n",
    decode: Callable[[bytes], dict[str, Any]] = emission_public.decode_public,
    **options: Any,
):
    """The public result of a query over ``SCALAR_FIELDS``."""
    body = f"query result{header}:\n{origin}{clauses}"
    typed_case(root, target, body, fields=SCALAR_FIELDS)
    source = root / target / "main.pietto"
    keyed = source.read_text().replace(
        "source rows:", "    rows_key = unique(id)\nsource rows:"
    )
    source.write_text(keyed)
    request = {"literal_policy": "preserve", **options}
    return decode(
        compile_sql(
            root / target,
            module="main.pietto",
            kind="query",
            name="result",
            dialect=target,
            emission_contract="contract.json",
            **request,
        ).document
    )


def _blocked(result: dict[str, Any]) -> list[tuple[str, str]]:
    return [(b["code"], b["subject"]["detail"]) for b in result.get("blockers", ())]


@pytest.mark.parametrize(
    ("target", "argument", "refused"),
    [
        ("postgres", "a", []),
        ("postgres", "x", [("PIE-B1003", "aggregate_argument_not_admitted")]),
        ("mysql", "a", [("PIE-B1003", "aggregate_argument_not_admitted")]),
        ("mysql", "x", [("PIE-B1003", "aggregate_argument_not_admitted")]),
    ],
)
def test_a_parameter_gives_a_fraction_only_where_the_database_checks_its_range(
    tmp_path, target, argument, refused
):
    """PERCENTILE_CONT refuses a fraction outside 0 to 1, NaN included. A position that the SQL
    computes from it would read another row, or none."""
    clauses = f"    select x = quantile({argument}, q)\n"
    result = _scalar_result(
        tmp_path / "parameter", target, "(q: Float)", clauses, decode=json.loads
    )
    assert _blocked(result) == refused
    if not refused:
        assert "PERCENTILE_CONT(CAST($1 AS pg_catalog.float8))" in result["sql"]
    literal = clauses.replace("q)", "0.25)")
    written = _scalar_result(
        tmp_path / "literal", target, "", literal, decode=json.loads
    )
    assert written["status"] == "VERIFIED"


# Each parameter type: its field, and a test that a call or a comparison makes of it.
_TYPES = {
    "Bool": ("r", "same_value({0}r, k)"),
    "Date": ("d2", "{0}d2 >= k"),
    "Decimal(9, 2)": ("money", "same_value({0}money, k)"),
    "Float": ("x", "same_value({0}x, k)"),
    "Int": ("a", "{0}a + k > {0}b"),
    "Text": ("s", "starts_with({0}s, k)"),
    "Timestamp": ("ts", "{0}ts in (k, {0}ts)"),
    "UUID": ("u", "same_value({0}u, k)"),
}


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("declared", sorted(_TYPES))
def test_a_call_inside_an_aggregate_binds_each_parameter_that_it_reads(
    tmp_path, declared, target
):
    """A generator test and an aggregated value hold their calls as an aggregate argument,
    whose reads the native occurrences once left out (PIE-B1008)."""
    test = _TYPES[declared][1].format("o.")
    items = {
        "count": f"sum(1 for o in group if {test})",
        "any": f"any({test} for o in group)",
        "all": f"all({test} for o in group)",
    }
    if declared == "Text":
        items["length"] = "sum(1 for o in group if len(o.s) > len(k))"
    if declared == "Text" and target == "postgres":
        items["concat"] = 'string_agg(concat(k, s), ",", order by id)'
        items["coalesce"] = 'string_agg(coalesce(s, k), ",", order by id)'
        items["both"] = 'string_agg(replace(s, k, k), ",", order by id)'
    if target == "postgres":
        items["sum"] = f"sum(o.a for o in group if {test})"
    for name, item in items.items():
        result = _scalar_result(
            tmp_path / name,
            target,
            f"(k: {declared} | None)",
            f"    group by b\n    select:\n        b\n        n = {item}\n",
        )
        assert result["status"] == "VERIFIED", (name, _blocked(result))
        # A native use for each place that the SQL writes a placeholder in.
        written = result["sql"].count("?" if target == "mysql" else "$1")
        assert written >= 1
        assert len(result["parameter_uses"]) == written, name


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("declared", sorted(_TYPES))
def test_a_conditional_inside_an_aggregate_binds_each_parameter_that_it_reads(
    tmp_path, declared, target
):
    field, test = _TYPES[declared]
    distinct = "count" if declared == "UUID" else "count_distinct"
    for name, item in {
        "test": f"{distinct}({field} if {test.format('')} else None)",
        "value": f"{distinct}({field} if b > 1 else k)",
    }.items():
        result = _scalar_result(
            tmp_path / name,
            target,
            f"(k: {declared} | None)",
            f"    group by b\n    select:\n        b\n        n = {item}\n",
        )
        assert result["status"] == "VERIFIED", (name, _blocked(result))
        written = result["sql"].count("?" if target == "mysql" else "$1")
        assert len(result["parameter_uses"]) == written >= 1, name


@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
@pytest.mark.parametrize("declared", sorted(_TYPES))
def test_mysql_sums_beside_a_parameter_wherever_a_literal_stands(
    tmp_path, declared, policy
):
    """A sum(Int) needs the type and the range of its argument. No parameter changes
    either, so each stands where a literal does."""
    test = _TYPES[declared][1].format("")
    bodies = {
        "where": f"    where {test}\n    group by b\n    select:\n        b\n        n = sum(a)\n",
        "conditional": f"    where {test}\n    group by b\n    select:\n        b\n"
        "        n = sum(o.a for o in group if o.a > 1)\n",
        "join": "    let j = rows\n    inner join j on j.id == rows.id\n"
        f"    where rows.{_TYPES[declared][0]} == k\n"
        "    group by rows.b\n    select:\n        b = rows.b\n        n = sum(j.a)\n",
        # One Float operation is as closed as a sum.
        "float": f"    where {test}\n    select:\n        id\n        r = -x\n",
    }
    if declared == "Int":
        grouped = "    group by b\n    select:\n        b\n        n = sum(a)\n"
        bodies |= {
            "test": "    group by b\n    select:\n        b\n"
            "        n = sum(o.a for o in group if o.a > k and not (o.b > k))\n",
            "having": f"{grouped}    having n <= k\n",
            "having_key": f"{grouped}    having b != k\n",
            "limit": f"{grouped}    order by n desc, b\n    limit k\n",
            "on": "    let j = rows\n    inner join j on j.id == rows.id and j.id > k\n"
            "    group by rows.b\n    select:\n        b = rows.b\n        n = sum(j.a)\n",
        }
    # Three levels, two of them tables of the module.
    fields = "    select:\n        id\n        b\n        a\n" + "".join(
        f"        {field}\n" for field, _ in _TYPES.values() if field != "a"
    )
    bodies["levels"] = (
        bodies["where"]
        + f"\ntable upper:\n    from lower\n{fields}"
        + f"\ntable lower:\n    from rows\n{fields}"
    )
    for name, clauses in bodies.items():
        nullable = "" if name == "limit" else " | None"
        result = _scalar_result(
            tmp_path / name,
            "mysql",
            f"(k: {declared}{nullable})",
            clauses,
            origin=f"    from {'upper' if name == 'levels' else 'rows'}\n",
            literal_policy=policy,
        )
        assert result["status"] == "VERIFIED", (name, _blocked(result))


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize(
    "declared,fee",
    [
        ("Int", "a + k"),
        # These values keep the type of a field or of a length.
        ("Int", "nullif(a, k)"),
        ("Int", "len(substr(s, k, 2))"),
        ("Text", "len(coalesce(s, k))"),
        ("Text", "nullif(len(s), len(k))"),
    ],
)
def test_a_window_adds_up_a_column_that_a_parameter_computes(
    tmp_path, declared, fee, target
):
    origin = (
        "    let fees:\n        from rows\n        select:\n            id\n"
        f"            fee = {fee}\n    from fees\n"
    )
    clauses = (
        "    select:\n        id\n        total = sum(fee) window(order by id)\n"
        "        mean = avg(fee) window(order by id)\n"
    )
    result = _scalar_result(
        tmp_path, target, f"(k: {declared})", clauses, origin=origin
    )
    assert result["status"] == "VERIFIED", _blocked(result)
    assert result["sql"].count("?" if target == "mysql" else "$1") == 1


def test_a_mysql_set_column_names_the_parameter_that_gives_its_width(tmp_path):
    """Both sides of a set operation have one physical type, and a parameter's width is
    its value's."""

    def result(target: str, header: str, first: str):
        origin = (
            f"    let one:\n        from rows\n        select z = {first}\n"
            "    let two:\n        from rows\n        select z = s\n"
            "    let both:\n        union all one, two\n    from both\n"
        )
        root = tmp_path / f"{target}{len(header)}"
        return _scalar_result(root, target, header, "    select z\n", origin=origin)

    refused = result("mysql", "(k: Text)", "coalesce(s, k)")
    assert _blocked(refused) == [
        ("PIE-B1003", "set_column_parameter_width_not_admitted")
    ]
    assert "parameter" in refused["blockers"][0]["suggestion"]
    assert result("mysql", "", 'coalesce(s, "x")')["status"] == "VERIFIED"
    assert result("postgres", "(k: Text)", "coalesce(s, k)")["status"] == "VERIFIED"


@pytest.mark.parametrize(
    "item,reads",
    [
        ("sum(a + k)", 1),
        ("sum(a * k + k)", 2),
        ("sum(o.a for o in group if o.a > k)", 1),
        ("sum(o.a for o in group if o.a > k or not (o.b > k))", 2),
    ],
)
def test_a_mysql_sum_binds_the_parameter_once_for_each_read_of_its_operands(
    tmp_path, item, reads
):
    """The conversion of a MySQL sum(Int) reads the total once, and with it the operands."""
    clauses = f"    group by b\n    select:\n        b\n        n = {item}\n"
    mysql, postgres = (
        _scalar_result(tmp_path, target, "(k: Int)", clauses)
        for target in ("mysql", "postgres")
    )
    assert mysql["status"] == postgres["status"] == "VERIFIED", _blocked(mysql)
    assert mysql["sql"].count("?") == len(mysql["parameter_uses"]) == reads
    kinds = [
        [obligation["kind"] for obligation in result["binding_obligations"]]
        for result in (mysql, postgres)
    ]
    assert kinds[0] == kinds[1]


@pytest.mark.parametrize(
    "item,mysql,postgres", [("sum(x + k)", 3, 1), ("avg(x + k)", 4, 2)]
)
def test_a_float_total_binds_the_parameter_in_each_writing_of_its_argument(
    tmp_path, item, mysql, postgres
):
    clauses = f"    group by b\n    select:\n        b\n        n = {item}\n"
    for target, writings in (("mysql", mysql), ("postgres", postgres)):
        result = _scalar_result(tmp_path, target, "(k: Float)", clauses)
        assert result["status"] == "VERIFIED", _blocked(result)
        assert len(result["parameter_uses"]) == writings, target


@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
@pytest.mark.parametrize(
    "item", ["median(Float(a + k))", "quantile(Float(a * k), 0.9)"]
)
def test_a_quantile_of_a_float_binds_the_parameter_in_each_writing_of_its_value(
    tmp_path, item, policy
):
    """PostgreSQL SQL reads elements of the sorted values. MySQL ranks its rows by them and
    refuses a value that it may read once."""
    clauses = f"    group by b\n    select:\n        b\n        n = {item}\n"
    postgres, mysql = (
        _scalar_result(tmp_path, target, "(k: Int)", clauses, literal_policy=policy)
        for target in ("postgres", "mysql")
    )
    assert postgres["status"] == "VERIFIED", _blocked(postgres)
    assert len(postgres["parameter_uses"]) == postgres["sql"].count("$1") == 20
    assert _blocked(mysql) == [("PIE-B1003", "aggregate_argument_not_admitted")]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("function", ["sum", "avg"])
def test_a_float_total_over_a_frame_binds_its_offset_once_in_the_window_clause(
    tmp_path, function, target
):
    """The total has several calls, and its window stands after the other columns."""
    frame = "window(order by id rows between {} preceding and current row)"
    clauses = (
        f"    select:\n        id\n        n = {function}(x) {frame.format('k')}\n"
        f"        o = sum(a) {frame.format('m')}\n        p = lag(a, m) window(order by id)\n"
    )
    result = _scalar_result(tmp_path, target, "(k: Int, m: Int)", clauses)
    assert result["status"] == "VERIFIED", _blocked(result)
    owners = [use["owner"]["parameter"] for use in result["parameter_uses"]]
    assert owners == [1, 1, 0]


@pytest.mark.parametrize(
    "bounds, tested",
    [
        ("n preceding and 1 preceding", True),
        ("1 following and n following", True),
        ("n preceding and 0 preceding", False),
    ],
)
def test_a_frame_beside_the_current_row_binds_its_other_bound_once(
    tmp_path, bounds, tested
):
    """The test of the frame has a call of its own, so the frame stands after the other
    columns, in the WINDOW clause."""
    clauses = (
        f"    select:\n        id\n        top = max(a) window(order by id rows between {bounds})\n"
        "        o = lag(a, m) window(order by id)\n"
    )
    result = _scalar_result(tmp_path, "mysql", "(n: Int, m: Int)", clauses)
    assert result["status"] == "VERIFIED", result
    assert ("CASE WHEN" in result["sql"]) == tested, result["sql"]
    owners = [use["owner"]["parameter"] for use in result["parameter_uses"]]
    assert owners == ([1, 0] if tested else [0, 1])


@pytest.mark.parametrize(
    ("call", "bounds", "written"),
    [
        ("min(a)", "current row and n following", "MIN(COALESCE("),
        ("min(a)", "unbounded preceding and n following", "FIRST_VALUE("),
        ("max(a)", "current row and n following", "LAST_VALUE("),
    ],
)
def test_the_mysql_extreme_of_a_first_key_binds_the_end_of_its_frame(
    tmp_path, call, bounds, written
):
    """The least value stands at the start of the frame, which only the window ends."""
    clauses = (
        "    select:\n        id\n"
        f"        edge = {call} window(order by a, id rows between {bounds})\n"
    )
    result = _scalar_result(tmp_path, "mysql", "(n: Int)", clauses)
    assert result["status"] == "VERIFIED", result
    assert written in result["sql"] and "ROWS BETWEEN" in result["sql"], result["sql"]
    assert len(result["parameter_uses"]) == 1


@pytest.mark.parametrize("function", ["sum(a)", "avg(x)", "last_value(a)", "count(a)"])
@pytest.mark.parametrize(
    "bounds,test",
    [
        ("m preceding and k preceding", "ROW_NUMBER() OVER `w0` > 1"),
        ("k following and m following", "LEAD(1) OVER `w0` = 1"),
    ],
)
def test_the_mysql_test_of_a_frame_beside_this_row_reads_the_same_parameter(
    tmp_path, function, bounds, test
):
    """At 0 the frame holds the row. The test stands before the window's own clause."""
    clauses = (
        f"    select:\n        id\n        n = {function} window(order by id rows between {bounds})\n"
        "        p = lag(a, j) window(order by id)\n"
    )
    header = "(k: Int, m: Int, j: Int)"
    mysql, postgres = (
        _scalar_result(tmp_path, target, header, clauses)
        for target in ("mysql", "postgres")
    )
    assert mysql["status"] == postgres["status"] == "VERIFIED", _blocked(mysql)
    assert f"CASE WHEN ? = 0 OR {test} THEN " in mysql["sql"]
    owners = [use["owner"]["parameter"] for use in mysql["parameter_uses"]]
    assert owners == [0, 2, *((1, 0) if "preceding" in bounds else (0, 1))]
    assert "= 0 OR" not in postgres["sql"]


# A capturing let whose test reads the parameter, and the values that read it.
_CAPTURED = {
    "near": "        where others.id == rows.id and others.a + {k} > others.b\n"
    "        select:\n            s\n            x\n",
    "keys": "        where others.b == rows.b and others.a + {k} > 0\n"
    "        select id\n",
}
_READS = {
    "scalar": ("starts_with(s, scalar near.s)", 2, 2),
    "scalar last": ("ends_with(s, scalar near.s)", 2, 2),
    "in a call": ('starts_with(s, coalesce(scalar near.s, "x"))', 2, 2),
    "concat": ('starts_with(s, concat(scalar near.s, "q"))', 2, 2),
    "exists": ('starts_with(s, "a" if exists near else "b")', 2, 2),
    "in": ('starts_with(s, "a" if a in keys else "b")', 2, 2),
    "not in": ('ends_with("a" if a not in keys else "b", s)', 1, 1),
    "beside": ("starts_with(s, scalar near.s) or exists keys", 3, 3),
    "round": ("round(scalar near.x)", 5, None),
    "lpad": ('lpad(scalar near.s, 5, "0")', 3, None),
    "nested": ('starts_with(s, lpad(scalar near.s, 5, "0"))', 6, None),
}


@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
@pytest.mark.parametrize(
    "read,target",
    [
        (name, target)
        for name, (_, *counts) in _READS.items()
        for target, count in zip(("postgres", "mysql"), counts, strict=True)
        if count
    ],
)
def test_a_repeated_argument_binds_each_writing_of_the_let_that_it_reads(
    tmp_path, read, target, policy
):
    """A call that writes its argument again writes the let that the argument reads again,
    and each writing binds the placeholders inside (PIE-B1008 before)."""
    item, *counts = _READS[read]
    count = counts[target == "mysql"]
    others = "\ntable others:\n    from rows\n    select:\n        id\n        a\n        b\n        s\n        x\n"
    clauses = f"    select:\n        id\n        z = {item}\n{others}"
    lets = "".join(
        f"    let {name}:\n        capture rows\n        from others\n{body}"
        for name, body in _CAPTURED.items()
        if name in item
    )
    parameter, literal = (
        _scalar_result(
            tmp_path / name,
            target,
            header,
            clauses,
            origin=lets.replace("{k}", value) + "    from rows\n",
            # The tests' own decoder takes a column as an argument written again.
            decode=json.loads,
            literal_policy=policy,
        )
        for name, header, value in (("p", "(k: Int)", "k"), ("l", "", "3"))
    )
    assert literal["status"] == parameter["status"] == "VERIFIED", _blocked(parameter)
    uses = [use for use in parameter["parameter_uses"] if "parameter" in use["owner"]]
    if policy == "preserve":
        mark = (
            "CAST(? AS SIGNED)" if target == "mysql" else "CAST($1 AS pg_catalog.int8)"
        )
        assert parameter["sql"].count(mark) == len(uses) == count
        assert len(parameter["parameter_uses"]) == count
    # A check inside the let is one check, whatever the number of writings.
    assert len(parameter["binding_obligations"]) == lets.count("let ")
    assert "binding_obligations" not in literal


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_date_list_takes_a_parameter_beside_a_full_date_text(tmp_path, target):
    clauses = '    where d in (k, "2026-01-02")\n    select:\n        id\n'
    result = _scalar_result(tmp_path, target, "(k: Date)", clauses)
    assert result["status"] == "VERIFIED", _blocked(result)
    clauses = '    where d in (k, "2026-1-2")\n    select:\n        id\n'
    result = _scalar_result(tmp_path / "short", target, "(k: Date)", clauses)
    assert _blocked(result) == [("PIE-B1003", "membership_types_not_admitted")]
    [blocker] = result["blockers"]
    assert "a Text literal writes its value in full" in blocker["suggestion"]


@pytest.mark.parametrize(
    "width,admitted",
    [
        ("k", True),
        ("k + 1", True),
        ("k if a > 1 else 9", True),
        # The contract states a narrow range for `a`.
        ("a + k", True),
        # A binding of 0 gives a width of 0.
        ("len(s) * k", True),
        ("len(s) + k", False),
        ("-(k - len(s))", False),
        ("coalesce(k, len(s))", False),
        ("k if a > 1 else len(s)", False),
    ],
)
def test_an_lpad_width_that_no_binding_brings_into_range_is_refused(
    tmp_path, width, admitted
):
    """MySQL takes a width that is proven in 32 bits, and a `len` is a BIGINT: the binding
    refused every value of `k`."""
    clauses = f'    select:\n        id\n        z = lpad(s, {width}, "0")\n'
    result = _scalar_result(tmp_path / "pg", "postgres", "(k: Int)", clauses)
    assert result["status"] == "VERIFIED"
    result = _scalar_result(tmp_path / "my", "mysql", "(k: Int)", clauses)
    if admitted:
        assert result["status"] == "VERIFIED"
    else:
        assert _blocked(result) == [("PIE-B1002", "lpad_width_out_of_range")]


@pytest.mark.parametrize(
    "value,refusal",
    [
        ('lpad(k, len(s), "0")', ("PIE-B1002", "lpad_width_out_of_range")),
        ('lpad(k, a, "0")', None),
        (
            'concat(lpad(s, 16777217, "0"), k)',
            ("PIE-B1003", "call_signature_not_admitted"),
        ),
        ('concat(lpad(s, 16777216, "0"), k)', None),
        (
            'replace(lpad(s, 16777217, "0"), "a", k)',
            ("PIE-B1002", "text_replace_result_out_of_range"),
        ),
        ('replace(lpad(s, 16777216, "0"), "a", k)', None),
        # Without the text there is no replacement.
        ('replace(k, "a", lpad(s, 16777217, "0"))', None),
        (
            'lag(lpad(s, 20000, "0"), 1, k) window(order by id)',
            ("PIE-B1003", "window_default_not_admitted"),
        ),
        (
            'lead(coalesce(lpad(s, 20000, "0"), k), 1, k) window(order by id)',
            ("PIE-B1003", "window_default_not_admitted"),
        ),
        ('lag(lpad(s, 16383, "0"), 1, k) window(order by id)', None),
    ],
)
def test_mysql_refuses_a_text_that_no_binding_makes_fit(tmp_path, value, refusal):
    """The query with the text written in is refused too, or no value of `k` could bind."""
    clauses = f"    select:\n        id\n        z = {value}\n"
    result = _scalar_result(tmp_path / "pg", "postgres", "(k: Text)", clauses)
    assert result["status"] == "VERIFIED", _blocked(result)
    result = _scalar_result(tmp_path / "my", "mysql", "(k: Text)", clauses)
    assert _blocked(result) == ([] if refusal is None else [refusal])


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("operator", ["+", "-", "*"])
def test_an_order_name_reads_an_output_that_a_parameter_computes(
    tmp_path, operator, target
):
    clauses = (
        "    select:\n        id\n"
        f"        fee = a {operator} k\n    order by fee desc, id\n"
    )
    result = _scalar_result(tmp_path, target, "(k: Int)", clauses)
    assert result["status"] == "VERIFIED", _blocked(result)
    assert result["sql"].count("?" if target == "mysql" else "$1") == 1


_CHILD = """
import json, resource, sys
from pathlib import Path
resource.setrlimit(resource.RLIMIT_AS, (int(sys.argv[2]), int(sys.argv[2])))
from pietto.compiler import compile_sql
result = compile_sql(
    Path(sys.argv[1]), module="main.pietto", kind="query", name="result",
    dialect=sys.argv[3], emission_contract="contract.json", literal_policy="preserve",
)
document = json.loads(result.document)
print(json.dumps([document["status"], [b["subject"]["detail"] for b in document.get("blockers", [])]]))
"""


@pytest.mark.skipif(sys.platform != "linux", reason="RLIMIT_AS bounds a Linux process")
@pytest.mark.parametrize(
    "target,call,depth,refusal",
    [
        # Each PostgreSQL `round` of a Float writes its argument five times.
        ("postgres", "round({})", 4, None),
        ("postgres", "round({})", 7, "parameter_occurrence_limit_exceeded"),
        ("postgres", "round({})", 14, "parameter_occurrence_limit_exceeded"),
        ("postgres", "round({})", 40, "parameter_occurrence_limit_exceeded"),
        # `starts_with` writes its second argument twice.
        ("mysql", "(s if starts_with(s, {}) else s)", 6, None),
        (
            "mysql",
            "(s if starts_with(s, {}) else s)",
            24,
            "parameter_occurrence_limit_exceeded",
        ),
        (
            "mysql",
            "(s if starts_with(s, {}) else s)",
            40,
            "parameter_occurrence_limit_exceeded",
        ),
    ],
)
def test_nested_calls_reach_a_limit_before_they_are_written(
    tmp_path, target, call, depth, refusal
):
    """The compiler counts the placeholders of a tree before it writes the tree: the copies
    of a nested argument grow as a power of the depth."""
    import subprocess

    kind = "Float" if "round" in call else "Text"
    value = "k"
    for _ in range(depth):
        value = call.format(value)
    clauses = f"    select:\n        id\n        z = {value}\n"
    body = f"query result(k: {kind}):\n    from rows\n{clauses}"
    typed_case(tmp_path, target, body, fields=SCALAR_FIELDS)
    done = subprocess.run(
        [sys.executable, "-c", _CHILD, tmp_path / target, str(3 * 2**30), target],
        capture_output=True,
        text=True,
        timeout=120,
    )
    assert done.returncode == 0, done.stderr[-2000:]
    status, details = json.loads(done.stdout)
    if refusal is None:
        assert (status, details) == ("VERIFIED", [])
    else:
        assert (status, details) == ("BLOCKED", [refusal])


@pytest.mark.parametrize(
    ("header", "condition", "plain", "written"),
    [
        (
            "wanted: Float",
            "x == wanted",
            "`s0`.`x` = CAST(? AS DOUBLE)",
            "`s0`.`x` IN (CAST(? AS DOUBLE), NULL)",
        ),
        (
            "wanted: Float | None",
            "wanted is None or wanted == x",
            "CAST(? AS DOUBLE) = `s0`.`x`",
            "`s0`.`x` IN (CAST(? AS DOUBLE), NULL)",
        ),
        (
            "wanted: Float",
            "not (x not in (wanted,))",
            "`s0`.`x` NOT IN (CAST(? AS DOUBLE))",
            "`s0`.`x` NOT IN (CAST(? AS DOUBLE), NULL)",
        ),
        # The value can be zero for one run and not for another.
        (
            "zero: Bool",
            "x == (0.0 if zero else 5.0)",
            "`s0`.`x` = (CASE WHEN",
            "`s0`.`x` IN ((CASE WHEN",
        ),
        (
            "wanted: Float",
            "coalesce(x, 1.5) == wanted",
            "CAST(1.5e0 AS DOUBLE)) = CAST(? AS DOUBLE)",
            "CAST(1.5e0 AS DOUBLE)) + 0e0 = CAST(? AS DOUBLE) + 0e0",
        ),
        # The bounds of a range can be one zero to MySQL; its value stands once, too.
        (
            "wanted: Float",
            "coalesce(x, 0.0) <= wanted <= coalesce(x, 9.5)",
            "(CAST(? AS DOUBLE) BETWEEN COALESCE(",
            "`x`, CAST(9.5e0 AS DOUBLE)) + 0e0)",
        ),
        (
            "wanted: Float",
            "x <= wanted <= x",
            "(CAST(? AS DOUBLE) BETWEEN `s0`.`x` AND `s0`.`x`)",
            "(CAST(? AS DOUBLE) BETWEEN `s0`.`x` AND `s0`.`x` + 0e0)",
        ),
        (
            "wanted: Float | None",
            "0.0 <= coalesce(x, wanted) <= 0.0",
            " BETWEEN CAST(0.0e0 AS DOUBLE) AND CAST(0.0e0 AS DOUBLE))",
            " BETWEEN CAST(0.0e0 AS DOUBLE) AND CAST(0.0e0 AS DOUBLE) + 0e0)",
        ),
        # No row of a value alone is lost, and MySQL takes no two bound values for one.
        ("wanted: Float", "x != wanted", "`s0`.`x` <> CAST(? AS DOUBLE)", ""),
        ("wanted: Float", "not (x == wanted)", "`s0`.`x` = CAST(? AS DOUBLE)", ""),
        (
            "low: Float, top: Float",
            "low <= x <= top",
            "`s0`.`x` BETWEEN CAST(? AS DOUBLE) AND CAST(? AS DOUBLE)",
            "",
        ),
    ],
)
def test_mysql_tests_a_float_for_a_bound_value_by_a_range_where_an_index_is_read_in_order(
    tmp_path, header, condition, plain, written
):
    """A bound value can be zero, which MySQL then looks up by its bits. Its `?` still
    stands once."""
    found = []
    for tail in (
        "select id",
        "select id\n    order by id desc",
        "select high = max(id)",
    ):
        probe.temporal_project(
            tmp_path,
            "mysql",
            f"    from rows\n    where {condition}\n    {tail}\n",
            fields=(("id", "Int", False), ("x", "Float", True)),
            entry=f"query result({header}):",
            representations={
                "x": {
                    "storage": {"kind": "my_double"},
                    "nullable": True,
                    "domain": probe.FINITE_FLOAT,
                }
            },
            environment=(
                {
                    "key": "parameter_protocol",
                    "scope": "statement",
                    "value": "mysql_prepared",
                },
            ),
        )
        data = compile_sql(
            tmp_path,
            module="main.pietto",
            kind="query",
            name="result",
            dialect="mysql",
            emission_contract="contract.json",
        ).document
        result = emission_public.decode_public(data)
        assert result["status"] == "VERIFIED", result
        found.append(result["sql"])
    bare, *ordered = found
    assert plain in bare
    assert all((written or plain) in sql for sql in ordered)
    assert bare.count("?") == ordered[0].count("?") == ordered[1].count("?")


@pytest.mark.parametrize(
    ("clause", "written"),
    [
        ("where n == p", "(`s0`.`n` IN (CAST(? AS DECIMAL(9,4)), NULL))"),
        ("where p == n", "(`s0`.`n` IN (CAST(? AS DECIMAL(9,4)), NULL))"),
        ("where n in (p,)", "(`s0`.`n` IN (CAST(? AS DECIMAL(9,4)), NULL))"),
        (
            "where not (n != p)",
            "(NOT (`s0`.`n` NOT IN (CAST(? AS DECIMAL(9,4)), NULL)))",
        ),
        (
            "where not (n not in (p,))",
            "(NOT (`s0`.`n` NOT IN (CAST(? AS DECIMAL(9,4)), NULL)))",
        ),
        ("where money == p", "(`s0`.`money` IN (CAST(? AS DECIMAL(9,4)), NULL))"),
        (
            "where n > 0 and (n == p or id == 3)",
            "(`s0`.`n` IN (CAST(? AS DECIMAL(9,4)), NULL))",
        ),
        # An unequal row has no key to look up, and `IN (..., NULL)` finds no NULL.
        (
            "where n != p",
            "(CAST(`s0`.`n` AS DECIMAL(23,4)) <> CAST(? AS DECIMAL(9,4)))",
        ),
        (
            "where not (n == p)",
            "(NOT (CAST(`s0`.`n` AS DECIMAL(23,4)) = CAST(? AS DECIMAL(9,4))))",
        ),
        (
            "where same_value(n, p)",
            "(CAST(`s0`.`n` AS DECIMAL(23,4)) <=> CAST(? AS DECIMAL(9,4)))",
        ),
        (
            "where (n == p) is None",
            "(CAST(`s0`.`n` AS DECIMAL(23,4)) = CAST(? AS DECIMAL(9,4)))",
        ),
        # A computed value has no index.
        ("where n + 1 == p", " AS DECIMAL(23,4)) = CAST(? AS DECIMAL(9,4)))"),
    ],
)
def test_mysql_lists_a_parameter_of_another_exact_type_beside_null(
    tmp_path: Path, clause: str, written: str
) -> None:
    """MySQL rounds the bound value of `n = 1.50` to the type of an index of `n`, and
    finds the row 2. A list compares the values as they are and still reads the index,
    which a CAST of the column does not."""
    probe.temporal_project(
        tmp_path,
        "mysql",
        f"    from rows\n    {clause}\n    select id\n",
        fields=(
            ("id", "Int", False),
            ("n", "Int", True),
            ("money", "Decimal(9, 2)", True),
        ),
        entry="query result(p: Decimal(9, 4)):",
        environment=(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "mysql_prepared",
            },
        ),
    )
    data = compile_sql(
        tmp_path,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="mysql",
        emission_contract="contract.json",
    ).document
    result = emission_public.decode_public(data)
    assert result["status"] == "VERIFIED", result
    assert written in result["sql"]
    assert result["sql"].count("?") == 1


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize(
    ("condition", "writings"),
    [
        # The writings of the parameter `p` on PostgreSQL, and on MySQL.
        ("months_between(d, p) >= 0", (5, 3)),
        ("months_between(p, d) >= 0", (5, 3)),
        ("months_between(p, p) >= 0", (10, 6)),
        ('date_trunc("week", p) <= d', (3, 2)),
        ('date_trunc("month", p) <= d', (1, 1)),
        ('date_trunc("week", add_months(p, 1)) <= d', (3, 2)),
        ("months_between(d, add_months(p, 1)) >= 0", (5, 3)),
        ("add_months(q, 1) <= t", (3, 3)),
        ("add_months(t, n) <= t", (5, 2)),
        ('date_trunc("week", add_months(q, n)) <= t', (24, 10)),
        ("months_between(add_months(q, n), t) >= 0", (40, 15)),
    ],
)
def test_a_calendar_call_binds_each_writing_of_a_parameter(
    tmp_path: Path, target: str, condition: str, writings: tuple[int, int]
) -> None:
    types = {"p": "Date", "q": "Timestamp", "n": "Int"}
    header = ", ".join(
        f"{name}: {kind} | None"
        for name, kind in types.items()
        if re.search(rf"\b{name}\b", condition)
    )
    probe.temporal_project(
        tmp_path,
        target,
        f"    from rows\n    where {condition}\n    select d\n",
        fields=(("d", "Date", True), ("t", "Timestamp", True)),
        entry=f"query result({header}):",
        environment=(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "mysql_prepared" if target == "mysql" else "postgres_extended",
            },
        ),
    )
    query = execution.compile_query(
        tmp_path,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
    )
    assert query.emission is not None
    sql = json.loads(query.emission)["sql"]
    placeholder = "?" if target == "mysql" else "$"
    assert sql.count(placeholder) == writings[target == "mysql"], sql


# A field of `SCALAR_FIELDS` for each type of an argument. In a call below a type stands for an
# argument of it, after the literal that stands there where a call takes no field, and T for one
# of any type, N of a number, E of an exact one and D of a day.
_FIELDS = {
    "Int": "a",
    "Float": "x",
    "Decimal": "money",
    "Text": "s",
    "Bool": "r",
    "Date": "d2",
    "Timestamp": "ts",
    "UUID": "u",
}
_CLASSES = {
    "T": tuple(_FIELDS),
    "N": ("Int", "Float", "Decimal"),
    "E": ("Int", "Decimal"),
    "D": ("Date", "Timestamp"),
}
_CALLS = {
    "    select:\n        id\n        z = {}\n": """
        abs(N); sign(E); round(N); round(Decimal, 2:Int); Float(E); Text(Int); now()
        year(D); quarter(D); month(D); day(D); weekday(D); day_of_year(D); iso_year(D)
        iso_week(D); hour(Timestamp); minute(Timestamp); second(Timestamp)
        microsecond(Timestamp); date_of(Timestamp); date_trunc("month", D)
        date_trunc("week", D); date_trunc("hour", Timestamp); add_months(D, Int)
        months_between(D, D); len(Text); lower(Text); upper(Text); trim(Text)
        contains(Text, Text); starts_with(Text, Text); ends_with(Text, Text)
        matches(Text, Text); replace(Text, Text, Text); lpad(Text, Int, "0":Text)
        substr(Text, 2:Int, 3:Int); concat(Text, Text); coalesce(T, T, T)
        nullif(T, T); same_value(T, T); max(N, N); min(D, D)
        microseconds(Int); milliseconds(Int); seconds(Int); minutes(Int); hours(Int)
        days(Int); weeks(Int); total_seconds(Timestamp - Timestamp)
        date_bin(days(1), Timestamp); instant(Timestamp, "UTC")
        local(instant(Timestamp, "UTC"), "UTC")
    """,
    "    select z = {}\n": """
        count(T); count_distinct(T); sum(N); avg(N); max(N); min(D); median(N)
        quantile(N, 0.5:Float); stddev(Float); variance(Float); pstdev(Int)
        pvariance(Int); first(T, order by id); last(T, order by id)
        string_agg(Text, Text, order by T, id); any(o.a == 1:Int for o in group)
        all(o.a > 1:Int for o in group)
    """,
    "    select:\n        id\n        z = {} window(order by id)\n": """
        row_number(); rank(); dense_rank(); percent_rank(); cume_dist(); ntile(2:Int)
        lag(T, 1:Int, None:T); lead(T, 1:Int, None:T); nth_value(T, 2:Int); first_value(T)
        last_value(T); sum(N); count(T); max(D)
    """,
}


def _calls(text: str) -> list[str]:
    return [call.strip() for call in re.split(r"[;\n]", text) if call.strip()]


_ARGUMENT = re.compile(rf"(?:([^\s,(]+):)?\b({'|'.join(_FIELDS)})\b(?!\()")


def _forms(target: str) -> list[tuple[str, str]]:
    """Each call once for each type that its letter stands for, after the text that holds it."""
    forms = []
    for body, text in _CALLS.items():
        for call in _calls(text):
            letter = next((x for x in _CLASSES if re.search(rf"\b{x}\b", call)), "Int")
            for kind in _CLASSES.get(letter, ("Int",)):
                form = re.sub(rf"\b{letter}\b(?!\()", kind, call)
                # SQLite takes no Decimal parameter.
                if target != "sqlite" or not re.search(r"\bDecimal\b", form):
                    forms.append((body, form))
    return forms


def _with_fields(form: str) -> str:
    return _ARGUMENT.sub(lambda at: at[1] or _FIELDS[at[2]], form)


# A literal of each type.
_LITERALS = {
    "Int": "2",
    "Float": "2.0",
    "Decimal": "1.25",
    "Text": '"month"',
    "Bool": "True",
    "Date": '"2024-02-29"',
    "Timestamp": '"2024-02-29 01:02:03"',
    "UUID": '"12345678-1234-1234-1234-123456789abc"',
}


def _calls_with(given: str, target: str) -> list[tuple[str, str]]:
    """Each call by its function, as a query for each of its arguments, which `p`, a literal or a
    top-level constant gives."""
    queries = []
    for body, form in _forms(target):
        for at in _ARGUMENT.finditer(form):
            declared = at[2].replace("Decimal", "Decimal(9, 2)")
            literal = _LITERALS[at[2]]
            head, value = {
                "a parameter": (f"query result(p: {declared}):", "p"),
                "a literal": ("query result:", literal),
                "a constant": (f"top: {declared} = {literal}\n\nquery result:", "top"),
            }[given]
            parts = (form[: at.start()], form[at.end() :])
            call = value.join(map(_with_fields, parts))
            query = f"{head}\n    from rows\n{body.format(call)}"
            queries.append((re.split(r"\W", form)[0], query))
    return queries


def _rows_project(tmp_path: Path, target: str) -> tuple[Path, str]:
    """A project of the one source `rows` of `SCALAR_FIELDS`, and the text that declares it."""
    fields = tuple(f for f in SCALAR_FIELDS if target != "sqlite" or f[0] != "money")
    root = tmp_path / target
    if target in ("postgres", "mysql"):
        typed_case(tmp_path, target, "query result:\n    from rows\n", fields)
        head = (root / "main.pietto").read_text().partition("query result")[0]
    else:
        helper = duckdb if target == "duckdb" else sqlite
        connector = "duckdb.arrow" if target == "duckdb" else "sqlite.table"
        columns = "".join(
            f"    {name}: {kind}{' | None' if nullable else ''}\n"
            for name, kind, nullable in fields
        )
        head = f"shape Row:\n{columns}    row_key = unique(id)\n"
        head += f'source rows: Row = {connector}("rows")\n'
        probe.write_case(root, {"main.pietto": head})
        contract = helper.contract(helper.source_entry("rows", fields))
        (root / "contract.json").write_text(json.dumps(contract))
    return root, head


# The functions of which a target refuses a call with a parameter as an argument.
_PICKED = {"first_value", "lag", "last_value", "lead", "nth_value"}
_DURATIONS = {"microseconds", "milliseconds", "seconds", "minutes", "hours", "days"}
_DURATIONS |= {"weeks", "total_seconds", "date_bin"}
_REFUSED = {
    "postgres": _PICKED | {"quantile"},
    "mysql": _PICKED | {"quantile", "string_agg"},
    "duckdb": _PICKED | {"lpad", "quantile", "string_agg"},
    "sqlite": _PICKED | {"lpad", "matches", "round", "string_agg"},
}


@pytest.mark.parametrize("target", list(_REFUSED))
@pytest.mark.parametrize("given", ("a parameter", "a literal", "a constant"))
def test_a_call_with_a_value_of_no_row_is_compiled_or_refused_by_name(
    tmp_path, target, given
):
    """A call whose SQL writes an argument more often than the compiler counts ends in the
    internal PIE-B1008, so each function of the vocabulary has its calls here. compile_query
    takes each that emission verifies: it follows a parameter to its readers once more."""
    vocabulary = json.loads((files("pietto") / "vocabulary.json").read_text())
    known = {
        name
        for group, names in vocabulary["builtins"].items()
        # A model's `total` stands in no query yet.
        if group not in ("types", "measureFunctions")
        for name in names
    }
    # The argument of a subtotal's flag is a key of the GROUP BY, never a parameter.
    known -= {"grouping", "grouping_id"}
    calls = _calls("\n".join(_CALLS.values()))
    assert known <= {re.split(r"\W", call)[0] for call in calls}
    root, head = _rows_project(tmp_path, target)
    refused = set()
    for name, query in _calls_with(given, target):
        (root / "main.pietto").write_text(head + query)
        try:
            compiled = execution.compile_query(
                root,
                module="main.pietto",
                kind="query",
                name="result",
                dialect=target,
                emission_contract="contract.json",
            )
        except execution.CompileRejected as error:
            document = json.loads(error.emission or b"")
        else:
            document = json.loads(compiled.emission or b"")
        refusals = document.get("blockers", []) + document.get("diagnostics", [])
        assert document["status"] == "VERIFIED" or refusals, query
        for blocker in document.get("blockers", []):
            detail = blocker["subject"]["detail"]
            assert not detail.startswith("internal_"), (query, blocker)
            refused.add(name)
    if given == "a parameter":
        assert refused == _REFUSED[target]


# A query that reads the values v0, v1, ... of the relation `g`; it repeats what stands in braces
# for each of them.
_COLLECTED = """query held:
    let children:
        capture rows
        from g
        where g.k == rows.id
        select:
            g.k
{            g.v
}        order by g.k
    from rows
    select:
        id
        money
        list = collect children

query result:
    from held
"""
_READERS = {
    "itself": "query result:\n    from g\n    select:\n        k\n{        v = g.v\n}",
    "a collected list": _COLLECTED
    + """    let o = unnest(held.list)
    cross join o
    select:
        held.id
{        v = o.v
}""",
    # Beside a product that no column shows.
    "a test of a list": _COLLECTED
    + """    select:
        id
        far = money * 2 > 9
{        v = any(o.v is not None for o in held.list)
}""",
    "a window over a JOIN": """query result:
    from rows
    left join g on g.k == rows.id
    select:
        rows.id
{        v = lag(g.v) window(order by rows.id)
}""",
    "a set": "query result:\n    union all g, g\n",
    # The window's own query holds the filter as a JOIN.
    "a filter and a computed window": """query result:
    from g
    where any(r.id == g.k for r in rows)
    select:
        k
        most = max(k) window() + 1
{        v
}""",
}


# The functions whose values a target refuses to write, and those that one reader more refuses;
# None for a reader that the target has no SQL for.
# No list holds a Duration or an Instant.
_UNLISTED = _DURATIONS - {"date_bin", "total_seconds"} | {"instant"}
_UNWRITTEN: dict[str, set[str]] = {
    "postgres": set(),
    "mysql": {"first", "last", "pstdev", "pvariance", "string_agg"},
    "duckdb": {"lpad", "pstdev", "pvariance", "string_agg"},
    "sqlite": {"lpad", "matches", "now", "pstdev", "pvariance", "round", "stddev"}
    | {"string_agg", "variance"},
}
_UNREAD: dict[tuple[str, str], set[str] | None] = {
    ("postgres", "a collected list"): {"matches", "string_agg"} | _UNLISTED,
    ("postgres", "a test of a list"): {"matches"} | _UNLISTED,
    ("mysql", "a collected list"): None,
    ("mysql", "a test of a list"): None,
    ("duckdb", "a collected list"): {"matches"} | _UNLISTED,
    ("duckdb", "a test of a list"): {"matches"} | _UNLISTED,
    ("sqlite", "a set"): None,
    ("sqlite", "a collected list"): None,
    ("sqlite", "a test of a list"): None,
}


@pytest.mark.parametrize("target", list(_REFUSED))
def test_compile_query_takes_each_computed_value_that_emission_verifies(
    tmp_path, target
):
    """compile_query types a verified statement again from its own records, so a value that
    emission alone knows ends there in an internal word, whatever reads it."""
    root, head = _rows_project(tmp_path, target)

    def refused(body: str, reader: str, forms: list[str]) -> list[str]:
        """The forms that a query of all of them is refused for, each found alone."""
        group = "" if "        id\n" in body else "    group by id\n"
        window = " window(order by id)" if "window" in body else ""
        values = "".join(
            f"        v{at} = {_with_fields(form)}{window}\n"
            for at, form in enumerate(forms)
        )
        each = re.compile(r"\{(.*?)\}", re.DOTALL)
        query = each.sub(
            lambda line: "".join(
                re.sub(r"\bv\b", f"v{at}", line[1]) for at in range(len(forms))
            ),
            _READERS[reader],
        )
        (root / "main.pietto").write_text(
            f"{head}query g:\n    from rows\n{group}    select:\n        k = id\n"
            f"{values}\n{query}"
        )
        try:
            execution.compile_query(
                root,
                module="main.pietto",
                kind="query",
                name="result",
                dialect=target,
                emission_contract="contract.json",
            )
        except execution.CompileRejected:
            half = len(forms) // 2
            if half == 0:
                return forms
            # Many forms at once can also pass a limit of the statement's size.
            first = refused(body, reader, forms[:half])
            return first + refused(body, reader, forms[half:])
        return []

    forms = _forms(target)
    for reader in _READERS:
        unread = _UNREAD.get((target, reader), set())
        if unread is None:
            continue
        found = {
            (body, form)
            for body in _CALLS
            for form in refused(body, reader, [f for text, f in forms if text == body])
        }
        taken = [item for item in forms if item not in found]
        names = [{re.split(r"\W", f)[0] for _, f in items} for items in (forms, taken)]
        assert names[0] - names[1] == (
            unread if reader != "itself" else _UNWRITTEN[target]
        )
        if reader == "itself":
            forms = taken


_ROWS = "query result:\n    from rows\n"


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    ("width", "body"),
    [
        (
            300,
            "    where:\n"
            + "".join(f"        f{at} != 1\n" for at in range(300))
            + "    select id\n",
        ),
        (300, f"    select z = {' + '.join(f'f{at}' for at in range(300))}\n"),
        (800, "    select id, f1\n"),
        (
            800,
            "    select:\n" + "".join(f"        v{at} = f{at}\n" for at in range(800)),
        ),
        (
            520,
            "    group by id\n    select:\n"
            + "".join(f"        v{at} = max(f{at})\n" for at in range(520)),
        ),
    ],
    ids=["conditions", "terms", "source", "result", "aggregates"],
)
def test_compile_query_takes_each_size_that_emission_verifies(
    tmp_path, target, width, body
):
    """A statement's limits are those that emission names: its levels, columns, nodes and bytes.
    compile_query has none of its own that a verified statement can pass."""
    fields = (
        ("id", "Int", False),
        *((f"f{at}", "Float", True) for at in range(width)),
    )
    typed_case(tmp_path, target, _ROWS + body, fields)
    query = execution.compile_query(
        tmp_path / target,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
    )
    assert json.loads(query.emission or b"")["status"] == "VERIFIED"


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_compile_query_takes_a_table_of_many_keys(tmp_path, target):
    """No limit counts what the keys of a set's operands say of their columns."""
    fields = (("id", "Int", False), *((f"f{at}", "Int", False) for at in range(60)))
    columns = "".join(f"        {name}\n" for name, _, _ in fields)
    body = (
        "query result:\n    from every\n    select id, f1\n"
        f"table every:\n    union all {', '.join(['wide'] * 43)}\n"
        f"table wide:\n    from rows\n    select:\n{columns}"
    )
    typed_case(tmp_path, target, body, fields)
    pairs = itertools.islice(itertools.combinations(range(60), 2), 1700)
    source = tmp_path / target / "main.pietto"
    source.write_text(
        source.read_text().replace(
            "    row_key = unique(id)\n",
            "".join(f"    k{a}_{b} = unique(f{a}, f{b})\n" for a, b in pairs),
        )
    )
    query = execution.compile_query(
        tmp_path / target,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
    )
    assert json.loads(query.emission or b"")["status"] == "VERIFIED"


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_compile_query_counts_the_places_of_a_windows_average_in_a_set(
    tmp_path, target
):
    """An average has places of its own: beside a field with the places of what it averages,
    the set converts that field."""
    fields = (*TYPED_FIELDS, ("rate", "Decimal(9, 2)", False))
    body = """query result:
    union all averages, rates

query averages:
    from rows
    select v = avg(money) window()

query rates:
    from rows
    select v = rate
"""
    where = {
        "module": "main.pietto",
        "kind": "query",
        "name": "result",
        "dialect": target,
        "emission_contract": "contract.json",
    }
    typed_case(tmp_path, target, body, fields)
    path = tmp_path / target / "main.pietto"
    text = path.read_text().replace("rate: Decimal(9, 2)", "rate: Decimal(20, 12)")
    path.write_text(text)
    contract = json.loads((tmp_path / target / "contract.json").read_text())
    rate = contract["sources"][0]["fields"][-1]["representation"]
    for part in ("storage", "domain"):
        rate[part] |= {"precision": 20, "scale": 12}
    (tmp_path / target / "contract.json").write_text(json.dumps(contract))
    query = execution.compile_query(tmp_path / target, **where)
    assert json.loads(query.emission or b"")["status"] == "VERIFIED"
    sql = json.loads(query.emission or b"")["sql"]
    assert "CAST(`o1`" not in sql and 'CAST("o1"' not in sql
    path.write_text(text.replace("v = rate", "v = money"))
    query = execution.compile_query(tmp_path / target, **where)
    sql = json.loads(query.emission or b"")["sql"]
    assert re.search(r"CAST\([`\"]o1[`\"]\.[^ ]+ AS [\w.]+\(\d+, ?12\)\)", sql)


@pytest.mark.parametrize(
    ("condition", "written"),
    [
        ("x == {}", "(`s0`.`x` IN (CAST(? AS DOUBLE), NULL))"),
        ("x in ({},)", "(`s0`.`x` IN (CAST(? AS DOUBLE), NULL))"),
        ("x <= {} <= x", "(CAST(? AS DOUBLE) BETWEEN `s0`.`x` AND `s0`.`x` + 0e0)"),
    ],
)
def test_mysql_writes_one_text_for_each_value_of_a_bound_float_literal(
    tmp_path, condition, written
):
    """A run may bind another value than the literal, zero as well."""
    texts = set()
    for index, literal in enumerate(("0.0", "5.0")):
        _, data = probe.temporal_case(
            tmp_path / str(index),
            "mysql",
            f"    from rows\n    where {condition.format(literal)}\n"
            "    select id\n    order by id desc\n",
            "bind_safe_literals",
            fields=(("id", "Int", False), ("x", "Float", True)),
            representations={
                "x": {
                    "storage": {"kind": "my_double"},
                    "nullable": True,
                    "domain": probe.FINITE_FLOAT,
                }
            },
            environment=(
                {
                    "key": "parameter_protocol",
                    "scope": "statement",
                    "value": "mysql_prepared",
                },
            ),
        )
        document = emission_public.decode_public(data)
        assert document["status"] == "VERIFIED", document
        texts.add(document["sql"])
    (sql,) = texts
    assert written in sql


def _respaced(document: dict[str, Any], at: int, more: int) -> dict[str, Any]:
    """``document`` with ``more`` spaces before the ``?`` at byte ``at``, in its
    ``value_space`` range or a new one, the range gone at none, every later
    range moved by them."""
    ranges = document["ranges"]
    (mark,) = [r for r in ranges if r["kind"] == "parameter" and r["start"] == at]
    spaces = [r for r in ranges if r["role"] == "value_space" and r["end"] == at]
    start = spaces[0]["start"] if spaces else at
    width = at - start + more

    def moved(item: dict[str, Any]) -> dict[str, Any]:
        # The `?` moves past new spaces, and so does its use's range (no kind).
        parameter = item.get("kind", "parameter") == "parameter"
        return item | {
            k: item[k] + more
            for k in ("start", "end")
            if item[k] > start or item[k] == at and parameter
        }

    respaced = []
    for item in ranges:
        if item["role"] == "value_space" and item["end"] == at:
            continue
        if item is mark and width:
            space = {"kind": "syntax", "role": "value_space", "start": start}
            respaced.append(mark | space | {"end": start + width})
        respaced.append(moved(item))
    sql = document["sql"].encode()
    return document | {
        "sql": (sql[:start] + b" " * width + sql[at:]).decode(),
        "ranges": respaced,
        "parameter_uses": [
            use | {"range": moved(use["range"])} for use in document["parameter_uses"]
        ],
    }


@pytest.mark.parametrize("program", [COPIED_VALUES, COPIED_COPY], ids=["read", "copy"])
@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
def test_mysql_moves_a_copied_value_off_the_place_of_an_earlier_one(
    tmp_path, policy, program
):
    """MySQL parses the second read of ``p`` again (in ``copy`` that of ``m``,
    and ``p`` with it, as ``m`` reads it) and binds a ``?`` of that copy by its
    byte offset from the body's ``(``: the offset of ``a`` there is the offset
    of ``e`` in the statement. One space before the ``?`` of ``a`` keeps them
    apart, and one before a value of no copy is needless;
    PostgreSQL numbers its values and has none."""
    documents = {}
    for target in ("mysql", "postgres"):
        typed_case(tmp_path, target, program)
        documents[target] = emission_public.decode_public(
            compile_sql(
                tmp_path / target,
                module="main.pietto",
                kind="query",
                name="result",
                dialect=target,
                emission_contract="contract.json",
                literal_policy=policy,
            ).document
        )
    mysql, postgres = documents["mysql"], documents["postgres"]
    assert mysql["status"] == postgres["status"] == "VERIFIED"
    assert [r for r in postgres["ranges"] if r["role"] == "value_space"] == []
    (space,) = [r for r in mysql["ranges"] if r["role"] == "value_space"]
    values = [use["range"]["start"] for use in mysql["parameter_uses"]]
    body = mysql["sql"].index("`p1` AS (") + len("`p1` AS ")
    assert (space["kind"], space["start"], space["end"]) == (
        "syntax",
        values[1] - 1,
        values[1],
    )
    assert values[1] - 1 - body == values[0]
    for at, more, refusal in (
        (values[1], -1, "one bound value read for another"),
        (values[1], 1, "a needless space"),
        *((value, 1, "a needless space") for value in values[2:]),
    ):
        with pytest.raises(ValueError, match=refusal):
            emission_public.decode_public(
                json.dumps(_respaced(mysql, at, more)).encode()
            )


class _Run(NamedTuple):
    """An entry's outcome: its exit code, standard output and standard error,
    and whether it wrote its --output (the test reads the output's directory
    before and after the run)."""

    code: int
    stdout: bytes
    stderr: str
    written: bool


def _arguments(root: Path, *options: str) -> list[str]:
    """``emit-sql --project`` of the MySQL query ``result`` at ``root``, in
    ``main.pietto`` unless the options give a module, or with ``--all`` its
    batch, in JSON unless the options give a format."""
    module = any(option.startswith("--module=") for option in options)
    selected = (
        ("--all",)
        if "--all" in options
        else (
            *(() if module else ("--module=main.pietto",)),
            "--kind=query",
            "--name=result",
        )
    )
    shown = any(option.startswith("--format=") for option in options)
    return [
        f"--project={root}",
        *selected,
        "--dialect=mysql",
        "--emission-contract=contract.json",
        *(() if shown else ("--format=json",)),
        *(option for option in options if option != "--all"),
    ]


def _emitted_by(root: Path, *options: str) -> _Run:
    """The run of these arguments through ``pietto emit-sql``."""
    return _Run(*_shown(_arguments(root, *options)), False)


def _to_file(root: Path, output: Path) -> _Run:
    return _emitted_by(root, f"--output={output}")


def _to_directory(root: Path, output: Path) -> _Run:
    return _emitted_by(root, "--all", f"--output={output}")


class _FullStdout:
    """A standard output on a full device: each write fails, on its binary
    buffer too."""

    @property
    def buffer(self) -> _FullStdout:
        return self

    def write(self, data: object) -> int:
        raise OSError(errno.ENOSPC, "No space left on device")

    def flush(self) -> None:
        return None


class _UnencodableStdout:
    """A standard output installed without a binary buffer, whose encoding
    cannot hold the text."""

    def write(self, text: str) -> int:
        raise UnicodeEncodeError("ascii", text, 0, 1, "ordinal not in range(128)")

    def flush(self) -> None:
        return None


def _printed_by(stdout: Any, root: Path, output: Path, *options: str) -> _Run:
    """The run of these arguments through ``pietto.cli.main`` with ``stdout``
    as its standard output, which keeps nothing."""
    error = io.StringIO()
    with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(error):
        code = cli.main(["emit-sql", *_arguments(root, *options)])
    return _Run(code, b"", error.getvalue(), False)


def _refusal(run: _Run) -> tuple[int, str | None]:
    """The exit code and the last refusal of a run: the kind and message of
    its last CLI error, the error pietto.cli writes for its standard output
    (after a refused rendering, if any), or None."""
    note = re.search(r"(?:\A|\n)pietto(?: emit-sql)?: error: (.*)\n\Z", run.stderr)
    if note is not None:
        return run.code, note[1]
    if not run.stdout.startswith(b"{"):
        return run.code, None
    document = json.loads(run.stdout)
    errors = (document.get("failure", document) or {}).get("cli_errors", [])
    if not errors:
        return run.code, None
    return run.code, f"{errors[-1]['kind']}: {errors[-1]['message']}"


def _renderings(stdout: bytes) -> list[bytes]:
    """The first line of each text rendering on a standard output: its
    format and status."""
    return [
        line for line in stdout.splitlines() if line.startswith(b"pietto.sql-emission.")
    ]


def _unnamed(root: Path, output: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    try:
        Path(os.fsdecode(os.fsencode(root) + b"/\xff.pietto")).write_bytes(b"")
    except (OSError, UnicodeError):
        pytest.skip("this file system refuses a file name that is not UTF-8")


def _unnamed_module(root: Path, output: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    # The queries move to a module whose name is not UTF-8, beside an empty
    # file whose name, also not UTF-8, comes first.
    main = root / "main.pietto"
    shapes, query, queries = main.read_text().partition("query result")
    try:
        Path(os.fsdecode(os.fsencode(root) + b"/\xff.pietto")).write_text(
            f'from "main.pietto" import source rows\n{query}{queries}'
        )
        Path(os.fsdecode(os.fsencode(root) + b"/\x80.pietto")).write_bytes(b"")
    except (OSError, UnicodeError):
        pytest.skip("this file system refuses a file name that is not UTF-8")
    main.write_text(f"{shapes}export source rows\n")


def _read_only(root: Path, output: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output.write_text("kept")
    output.chmod(0o444)
    if os.access(output, os.W_OK):
        pytest.skip("this user may write a read-only file")


def _locked(root: Path, output: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output.parent.chmod(0o555)
    if os.access(output.parent, os.W_OK):
        pytest.skip("this user may write a read-only directory")


def _directory(root: Path, output: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    if not BATCH_PUBLICATION:
        pytest.skip("Linux or Windows publication required")


def _locked_directory(
    root: Path, output: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    _directory(root, output, monkeypatch)
    _locked(root, output, monkeypatch)


# MySQL holds no Decimal scale above 30, so it refuses a parameter declared so.
_REFUSED_TYPE = "Decimal(40, 31)"


@dataclass(frozen=True)
class _Emits:
    """A stage after emission that only a VERIFIED document reaches: the run
    of an entry for a project root and a fresh
    output path; what the chain gets there as 0.2.1 emitted it, and what it
    gets (``_refusal``); how many ``_REFUSED_TYPE`` declarations it has and
    whether it reads an upstream query; a step on each project before the runs (its
    root, its output path and the test's monkeypatch); and the head of each
    other item's text
    rendering that 0.2.1 wrote on standard output after the chain's.

    What 0.2.1 emitted is recorded: the chain with a Date declaration, run on the
    pure 0.2.3 release under CPython 3.13 with that declaration admitted."""

    run: Callable[[Path, Path], _Run]
    control: tuple[int, str | None]
    typed: tuple[int, str | None] = (1, None)
    declarations: int = 1
    upstream: bool = True
    prepare: Callable[[Path, Path, pytest.MonkeyPatch], object] | None = None
    others: tuple[bytes, ...] = ()


_STDOUT = "standard output could not be written"


# Each stage after emission that only a VERIFIED document reaches, which a
# chain's typed declarations now keep it from, in the order the entries run
# them. First, the encoding of the document, which names every project
# file: another project file whose name is not UTF-8 is refused as
# project_path. A refused document is checked instead for its own locations:
# a blocker or diagnostic located in such a file refuses it as project_path,
# naming that file, so a chain in such a module names its own module where
# 0.2.1 named the first such file, as the body with a WHERE does.
# Then the write of emit-sql's --output file, a row for each of its
# refusals that the file system gives (the contract as the file, a read-only
# file and a failed write) and one for the file written; and the write of
# the batch's --output directory, for a VERIFIED batch, a row for a failed
# write and one for the directory written. The batch's 64 MiB limit and the
# refusals whose fault only a patched private name injects (a destination
# that has become a symbolic link since the check before emission, a file
# of another user, a temporary file that is not removed, project inputs that
# change, a file system without safe directory output) are the rows of the
# Rust test of this name in pietto-emit (forge_l5orphans_cli.rs).
# Last, the streams: in --format text, the rendering of a VERIFIED document,
# alone or in a batch, with an --output file or directory or without, on
# standard output, which pietto.cli writes only when it is not empty, so
# that a full standard output, or one that cannot encode the text, is an
# error (a closed pipe or descriptor gives the full one's), and which still
# gets the rendering of another VERIFIED item of the batch; and the ending
# of that error, which says, in either format, that the --output file or
# directory written is kept. Realization's SQL and artifact byte limits are
# rows of _BESIDE_A_CHAIN. compile_query's template stage, whose refusal the
# compiled-bundle test pins, gives way as a whole, and main's re-derivation
# of a VERIFIED MySQL statement for compile_query refuses nothing of its
# own. The handler of a RecursionError, at any stage, needs a sign chain
# deeper than the parser admits.
_ONCE_A_QUERY_EMITS: dict[str, _Emits] = {
    "project_path": _Emits(
        lambda root, _: _emitted_by(root),
        (
            2,
            "project_path: Project source path must be valid UTF-8 to emit SQL:"
            ' "\\udcff.pietto"; rename it.',
        ),
        prepare=_unnamed,
    ),
    "project_path_own_module": _Emits(
        lambda root, _: _emitted_by(root, "--module=\udcff.pietto"),
        (
            2,
            "project_path: Project source path must be valid UTF-8 to emit SQL:"
            ' "\\udc80.pietto"; rename it.',
        ),
        typed=(
            2,
            "project_path: Project source path must be valid UTF-8 to emit SQL:"
            ' "\\udcff.pietto"; rename it.',
        ),
        prepare=_unnamed_module,
    ),
    "output_path": _Emits(
        lambda root, _: _emitted_by(root, f"--output={root / 'contract.json'}"),
        (
            2,
            "output_path: Output path must differ from the project configuration,"
            " sources and emission contract.",
        ),
    ),
    "output_read_only": _Emits(
        _to_file, (2, "output_write: Output file is read-only."), prepare=_read_only
    ),
    "output_failed": _Emits(
        _to_file,
        (2, "output_write: Output file could not be written."),
        prepare=_locked,
    ),
    "output_file": _Emits(_to_file, (0, None)),
    "batch_failed": _Emits(
        _to_directory,
        (2, "output_write: Output directory could not be written."),
        prepare=_locked_directory,
    ),
    "batch_directory": _Emits(_to_directory, (0, None), prepare=_directory),
    "text": _Emits(lambda root, _: _emitted_by(root, "--format=text"), (0, None)),
    "batch_text": _Emits(
        lambda root, _: _emitted_by(root, "--all", "--format=text"),
        (0, None),
        upstream=False,
    ),
    "text_stdout_full": _Emits(
        lambda root, output: _printed_by(_FullStdout(), root, output, "--format=text"),
        (2, _STDOUT),
    ),
    "text_stdout_unencodable": _Emits(
        lambda root, output: _printed_by(
            _UnencodableStdout(), root, output, "--format=text"
        ),
        (2, "terminal output could not be encoded"),
    ),
    "batch_text_stdout_full": _Emits(
        lambda root, output: _printed_by(
            _FullStdout(), root, output, "--all", "--format=text"
        ),
        (2, _STDOUT),
        upstream=False,
    ),
    "text_output_file": _Emits(
        lambda root, output: _emitted_by(root, "--format=text", f"--output={output}"),
        (0, None),
    ),
    "text_stdout_full_output_file": _Emits(
        lambda root, output: _printed_by(
            _FullStdout(), root, output, "--format=text", f"--output={output}"
        ),
        (2, f"{_STDOUT}; the replaced artifact file is kept"),
    ),
    "batch_text_output_directory": _Emits(
        lambda root, output: _emitted_by(
            root, "--all", "--format=text", f"--output={output}"
        ),
        (0, None),
        upstream=False,
        prepare=_directory,
    ),
    "batch_text_beside": _Emits(
        lambda root, _: _emitted_by(root, "--all", "--format=text"),
        (0, None),
        others=(b"pietto.sql-emission.v1 VERIFIED",),
    ),
    "batch_text_beside_stdout_full": _Emits(
        lambda root, output: _printed_by(
            _FullStdout(), root, output, "--all", "--format=text"
        ),
        (2, _STDOUT),
        typed=(2, _STDOUT),
    ),
    "stdout_full_output_file": _Emits(
        lambda root, output: _printed_by(
            _FullStdout(), root, output, f"--output={output}"
        ),
        (2, f"{_STDOUT}; the replaced artifact file is kept"),
        typed=(2, _STDOUT),
    ),
    "stdout_full_output_directory": _Emits(
        lambda root, output: _printed_by(
            _FullStdout(), root, output, "--all", f"--output={output}"
        ),
        (2, f"{_STDOUT}; the replaced artifact file is kept"),
        typed=(2, _STDOUT),
        prepare=_directory,
    ),
}


@pytest.mark.parametrize("entry", tuple(_ONCE_A_QUERY_EMITS))
def test_a_typed_mysql_projection_chain_reaches_no_stage_of_an_emitted_query(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, entry: str
) -> None:
    """A MySQL projection chain that declares a refused type reaches no stage after
    emission that only a VERIFIED document reaches, where the chain as 0.2.1
    emitted it reaches that stage: emit-sql writes no --output file or
    directory and reports none of their refusals, nor project_path for
    another project file whose name is not UTF-8 (in a module whose name is
    not UTF-8, it names that module); in --format text it writes nothing of
    its own to standard output, so a standard output that fails is no error
    unless another VERIFIED item's rendering goes there, and in JSON the
    error of one says no --output is kept; and it lists PIE-B1003 alone, as
    the body with a WHERE does."""
    row = _ONCE_A_QUERY_EMITS[entry]
    read = "    from up\n" if row.upstream else "    from rows\n"
    upstream = (
        "query up:\n    from rows\n    select:\n        id\n        d\n"
        if row.upstream
        else ""
    )
    roots, outputs = {}, {}
    header = ", ".join(
        f"p{index}: {_REFUSED_TYPE}" for index in range(row.declarations)
    )
    for name, where in (
        ("typed", ""),
        ("where", "    where id > 1\n"),
    ):
        body = f"query result({header}):\n{read}{where}    select:\n        id\n"
        typed_case(tmp_path / name, "mysql", body + upstream)
        roots[name] = tmp_path / name / "mysql"
        outputs[name] = tmp_path / f"{name}-output" / "artifact"
        outputs[name].parent.mkdir()

    try:
        for name in roots:
            if row.prepare is not None:
                row.prepare(roots[name], outputs[name], monkeypatch)
        before = {name: _tree(outputs[name].parent) for name in roots}
        runs = {
            name: row.run(roots[name], outputs[name])._replace(
                written=_tree(outputs[name].parent) != before[name]
            )
            for name in roots
        }
    finally:
        for output in outputs.values():
            output.parent.chmod(0o700)

    def selected(result: _Run) -> tuple[Any, ...]:
        # The query's own document, where the run printed one, and in text
        # the head of each rendering: an upstream query's names its
        # project's files, which differ.
        if not result.stdout.startswith(b"{"):
            return (result.code, _renderings(result.stdout), *result[2:])
        document = json.loads(result.stdout)
        items = document.get("items", [{"document": document}])
        return (
            _refusal(result),
            document["status"],
            items[:1],
            result.stderr,
            result.written,
        )

    chain = runs["typed"]
    assert selected(chain) == selected(runs["where"])
    assert _refusal(chain) == row.typed
    assert not chain.written
    if row.typed == (1, None) and chain.stdout.startswith(b"{"):
        document = json.loads(chain.stdout)
        items = document.get("items", [{"document": document}])
        assert [
            (
                b["code"],
                b["subject"]["detail"],
                b["location"]["line"],
                b["location"]["column"],
            )
            for b in items[0]["document"]["blockers"]
        ] == [("PIE-B1003", "parameter_type_not_admitted", 10, 14)]
        assert [item["document"]["status"] for item in items[1:]] == (
            ["VERIFIED"] * (len(items) - 1)
        )
    elif row.typed == (1, None):
        # In --format text, the BLOCKED document is rendered on standard
        # error alone; standard output gets every other item's rendering, as
        # 0.2.1 wrote it after the chain's.
        assert _renderings(chain.stdout) == list(row.others)
        assert [
            line for line in chain.stderr.splitlines() if line.startswith("blocker ")
        ] == [
            "blocker PIE-B1003 UNSUPPORTED_RULE:"
            " parameter_type_not_admitted (main.pietto:10:14)"
        ]


class _Cell(NamedTuple):
    """A cell of the cross product: the route, the format, the output, the
    neighbour, and whether the names of the chain's module and of the
    neighbour's file are UTF-8."""

    route: str
    format: str
    output: str
    neighbour: str
    module: str
    beside: str


class _Report(NamedTuple):
    """How a run reports the chain: its exit code; the status, CLI errors,
    blockers and diagnostics of the chain's own document, or of the document
    that refuses the run before the chain's body, or the error pietto.cli
    writes in place of a document (status None); the status of each other
    item of its batch; and whether emission comes to the chain's body, which
    a batch refused before it lists as no item at all."""

    code: int
    status: str | None
    errors: tuple[str, ...] = ()
    blockers: tuple[str, ...] = ()
    diagnostics: tuple[str, ...] = ()
    others: tuple[str, ...] = ()
    body: bool = True


_IMPORTED = 'from "main.pietto" import source rows\n'
# The neighbour, the block of a query `beside` in a file of its own.
_NEIGHBOURS: dict[str, str | None] = {
    # An empty file.
    "none": None,
    # A query that emits.
    "verified": "    from rows\n    select:\n        id\n",
    # A query refused at its body, by a label MySQL cannot spell.
    "blocked": f"    from rows\n    select:\n        id\n        {'l' * 300} = 1\n",
    # A query refused before its body, at the plan stage.
    "before": "    from rows\n    select:\n        id\n    order by None is None\n",
    # A warning (PIE-S2385) at z, in a query refused before its body too.
    "warning": "    from rows\n    select:\n        id\n        z = None\n",
    # An error, which refuses the project before any query's body.
    "error": "    from rows\n    select:\n        nope\n",
}
# The names of the chain's module and of the neighbour's file.
_NAMED = {
    "module": {"utf8": "ä.pietto".encode(), "unnamed": b"\xff.pietto"},
    "beside": {"utf8": "é.pietto".encode(), "unnamed": b"\x80.pietto"},
}
_TYPED = "PIE-B1003 parameter_type_not_admitted ä.pietto:2:14"
_OWN_FILE = (
    "project_path: Project source path must be valid UTF-8 to emit SQL:"
    ' "\\udcff.pietto"; rename it.'
)
_BESIDE_FILE = (
    "project_path: Project source path must be valid UTF-8 to emit SQL:"
    ' "\\udc80.pietto"; rename it.'
)
_LISTED = _Report(1, "BLOCKED", blockers=(_TYPED,))
_OWN = _Report(2, "INPUT_REJECTED", (_OWN_FILE,))
_BESIDE_LISTED = _Report(2, "INPUT_REJECTED", (_BESIDE_FILE,), (_TYPED,))
_BESIDE = _Report(2, "INPUT_REJECTED", (_BESIDE_FILE,))
_ERRED = _Report(1, "BLOCKED", diagnostics=("PIE-S2102 é.pietto:5:9",), body=False)
_BESIDE_ERRED = _BESIDE._replace(body=False)
_CRASH = _Report(2, None, ("terminal output could not be encoded",), body=False)
_U, _X = "utf8", "unnamed"


# Every cell of the cross product of the axes that decide how a run reports a
# MySQL projection chain that its parameter's type refuses, read from
# run_project_emit_sql, _emit_owner, _normalized_failure, the batch and the
# writes of its output, and pietto.cli: the route (one query, selected by
# --module, --kind and --name; the batch of the chain's module, selected by
# --all and --module; and --all); the format; the output (standard output,
# --output naming an existing file, which one query replaces, and --output
# naming a directory: an existing one for one query, a new one, which the
# batch creates, for a batch); the neighbour (above); and the names of the
# chain's module and of the neighbour's file, in UTF-8 or not. Each cell
# reports what the same header over a WHERE reports and writes nothing. The
# table gives each report on standard output, by route; an --output a route
# refuses before emission (a directory for one query, an existing file for a
# batch) replaces it, and any other --output changes nothing. In JSON the
# report is the document; in text, the chain's rendering is the first on
# standard error, another item's goes to standard error, or to standard
# output when it is VERIFIED. The Python entries (compile_sql and
# compile_query for one query, compile_all_sql for a batch) report what JSON
# on standard output does. Where a selected owner's module name is not UTF-8,
# a batch fails to encode its owner, as 0.2.1 did: pietto.cli reports that
# the terminal output could not be encoded, and compile_all_sql raises. No
# cell is out of reach. A fault of a standard stream acts on these reports
# afterwards, in pietto.cli, as rows of _ONCE_A_QUERY_EMITS pin it.
_CROSSED: dict[tuple[str, str, str], tuple[_Report, _Report, _Report]] = {
    ("none", _U, _U): (_LISTED, _LISTED, _LISTED),
    ("none", _U, _X): (_LISTED, _LISTED, _LISTED),
    ("none", _X, _U): (_OWN, _CRASH, _CRASH),
    ("none", _X, _X): (_OWN, _CRASH, _CRASH),
    ("verified", _U, _U): (
        _LISTED,
        _LISTED,
        _LISTED._replace(others=("VERIFIED",)),
    ),
    ("verified", _U, _X): (_LISTED, _LISTED, _CRASH),
    ("verified", _X, _U): (_OWN, _CRASH, _CRASH),
    ("verified", _X, _X): (_OWN, _CRASH, _CRASH),
    ("blocked", _U, _U): (_LISTED, _LISTED, _LISTED._replace(others=("BLOCKED",))),
    ("blocked", _U, _X): (_LISTED, _LISTED, _CRASH),
    ("blocked", _X, _U): (_OWN, _CRASH, _CRASH),
    ("blocked", _X, _X): (_OWN, _CRASH, _CRASH),
    ("before", _U, _U): (_LISTED, _LISTED, _LISTED._replace(others=("BLOCKED",))),
    ("before", _U, _X): (_LISTED, _LISTED, _CRASH),
    ("before", _X, _U): (_OWN, _CRASH, _CRASH),
    ("before", _X, _X): (_OWN, _CRASH, _CRASH),
    # The neighbour's warning stands in the document of its own query alone, but its file's
    # name decides as any other.
    ("warning", _U, _U): (_LISTED, _LISTED, _LISTED._replace(others=("BLOCKED",))),
    ("warning", _U, _X): (_BESIDE_LISTED, _BESIDE_LISTED, _CRASH),
    ("warning", _X, _U): (_OWN, _CRASH, _CRASH),
    ("warning", _X, _X): (_BESIDE, _CRASH, _CRASH),
    ("error", _U, _U): (_ERRED, _ERRED, _ERRED),
    ("error", _U, _X): (_BESIDE_ERRED, _BESIDE_ERRED, _BESIDE_ERRED),
    ("error", _X, _U): (_ERRED, _ERRED, _ERRED),
    ("error", _X, _X): (_BESIDE_ERRED, _BESIDE_ERRED, _BESIDE_ERRED),
}
_ROUTES = ("single", "batch", "all")
_REFUSED_OUTPUT = {
    ("single", "dir"): _Report(
        2,
        "INPUT_REJECTED",
        ("output_path: Output path must be a regular file.",),
        body=False,
    ),
    **{
        (route, "file"): _Report(
            2,
            "INPUT_REJECTED",
            ("output_path: Output directory must not already exist.",),
            body=False,
        )
        for route in ("batch", "all")
    },
}


@pytest.fixture(scope="module")
def crossed_base(tmp_path_factory: pytest.TempPathFactory) -> Path:
    """The configuration, contract and shape of a MySQL typed case."""
    root = tmp_path_factory.mktemp("crossed")
    typed_case(
        root,
        "mysql",
        "query result:\n    from rows\n    select:\n        id\n",
    )
    return root / "mysql"


def _crossed_project(base: Path, root: Path, cell: _Cell, where: str) -> str:
    """Build the cell's project at ``root``: main.pietto declares the source,
    the chain (over ``where``) has the module the cell names and the
    neighbour a file of its own. Return the chain's module path."""
    root.mkdir(parents=True)
    for name in ("pietto.toml", "contract.json"):
        (root / name).write_bytes((base / name).read_bytes())
    shapes = (base / "main.pietto").read_text().partition("query result")[0]
    (root / "main.pietto").write_text(f"{shapes}export source rows\n")
    block = _NEIGHBOURS[cell.neighbour]
    files = {
        _NAMED["module"][
            cell.module
        ]: f"{_IMPORTED}query result(p0: {_REFUSED_TYPE}):\n"
        f"    from rows\n{where}    select:\n        id\n",
        _NAMED["beside"][cell.beside]: ""
        if block is None
        else f"{_IMPORTED}query beside:\n{block}",
    }
    for name, text in files.items():
        try:
            path = Path(os.fsdecode(os.fsencode(root) + b"/" + name))
            path.write_text(text, encoding="utf-8")
        except (OSError, UnicodeError):
            pytest.skip("this file system refuses a file name that is not UTF-8")
    return os.fsdecode(_NAMED["module"][cell.module])


def _shown(arguments: list[str]) -> tuple[int, bytes, str]:
    """The exit code, standard output and standard error of ``pietto
    emit-sql`` with these arguments."""
    raw, error = io.BytesIO(), io.StringIO()
    stdout = io.TextIOWrapper(raw, encoding="utf-8", newline="")
    with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(error):
        code = cli.main(["emit-sql", *arguments])
    stdout.flush()
    return code, raw.getvalue(), error.getvalue()


def _tree(directory: Path) -> list[tuple[str, bytes | None]]:
    """Each path under ``directory``, with a file's bytes."""
    return sorted(
        (
            str(path.relative_to(directory)),
            path.read_bytes() if path.is_file() else None,
        )
        for path in directory.rglob("*")
    )


def _seen(run: _Run, form: str) -> tuple[Any, ...]:
    """A run as its WHERE twin's must match it: the document or rendering of
    a VERIFIED item names its project's sources, which differ, so only its
    status counts."""
    if form == "text":
        return (run.code, _renderings(run.stdout), run.stderr, run.written)
    if not run.stdout.startswith(b"{"):
        return tuple(run)
    document = json.loads(run.stdout)
    for item in document.get("items", ()):
        if item["document"]["status"] == "VERIFIED":
            item["document"] = "VERIFIED"
    return (run.code, document, run.stderr, run.written)


def _located(subject: str, location: dict[str, Any] | None) -> str:
    if location is None or location["path"] is None:
        return subject
    return f"{subject} {location['path']}:{location['line']}:{location['column']}"


def _rendered(stderr: str, stdout: bytes) -> tuple[Any, ...]:
    """The first rendering on standard error, the chain's, as its status,
    CLI errors, blockers and diagnostics, and the status of each other
    rendering, on either stream."""
    renderings: list[list[str]] = []
    for line in stderr.splitlines():
        if line.startswith("pietto.sql-emission."):
            renderings.append([])
        renderings[-1].append(line)
    errors, blockers, diagnostics = [], [], []
    own, *rest = renderings or [[]]
    for line in own[1:]:
        if line.startswith("error "):
            errors.append(line.removeprefix("error "))
        elif blocker := re.fullmatch(r"blocker (\S+) \S+: (\S+)(?: \((.+)\))?", line):
            blockers.append(" ".join(part for part in blocker.groups() if part))
        elif diagnostic := re.match(r"(\S+) (PIE-\w+) \w+: ", line):
            diagnostics.append(f"{diagnostic[2]} {diagnostic[1]}")
    others = [lines[0].split()[1] for lines in rest]
    others += [line.split()[1].decode() for line in _renderings(stdout)]
    return (
        own[0].split()[1] if own else None,
        tuple(errors),
        tuple(blockers),
        tuple(diagnostics),
        tuple(others),
    )


def _reported(run: _Run, form: str) -> tuple[Any, ...]:
    """A run's report of the chain: the fields of a _Report but ``body``."""
    note = re.fullmatch(r"pietto: error: (.*)\n", run.stderr)
    if not run.stdout and note is not None:
        return (run.code, None, (note[1],), (), (), ())
    if form == "text":
        return (run.code, *_rendered(run.stderr, run.stdout))
    assert run.stderr == ""
    document = json.loads(run.stdout)
    items = document.get("items")
    own = document if items is None else document["failure"]
    for item in items or ():
        if item["owner"]["name"] == "result":
            own = item["document"]
    return (
        run.code,
        own["status"],
        tuple(f"{error['kind']}: {error['message']}" for error in own["cli_errors"]),
        tuple(
            _located(
                f"{blocker['code']} {blocker['subject']['detail']}", blocker["location"]
            )
            for blocker in own["blockers"]
        ),
        tuple(
            _located(diagnostic["code"], diagnostic["location"])
            for diagnostic in own["diagnostics"]
        ),
        tuple(
            item["document"]["status"]
            for item in items or ()
            if item["owner"]["name"] != "result"
        ),
    )


@pytest.mark.parametrize(
    "cell",
    [
        _Cell(*axes)
        for axes in itertools.product(
            _ROUTES,
            ("json", "text"),
            ("stdout", "file", "dir"),
            tuple(_NEIGHBOURS),
            (_U, _X),
            (_U, _X),
        )
    ],
    ids="-".join,
)
def test_a_typed_mysql_projection_chain_reports_as_its_where_twin_in_every_cell(
    tmp_path: Path, crossed_base: Path, cell: _Cell
) -> None:
    """In every cell of route, format, output, neighbour and the names of
    the chain's module and of the neighbour's file, a MySQL projection chain
    that declares a refused type reports what the same header over a WHERE reports,
    as the table gives it, and writes nothing; the Python entries report it
    as JSON on standard output does."""
    if cell.route != "single" and cell.output != "stdout":
        if not BATCH_PUBLICATION:
            pytest.skip("Linux or Windows publication required")
    runs, modules = {}, {}
    for name, where in (("chain", ""), ("where", "    where id > 1\n")):
        root = tmp_path / name / "mysql"
        modules[name] = _crossed_project(crossed_base, root, cell, where)
        output = tmp_path / name / "output" / "artifact"
        output.parent.mkdir()
        if cell.output == "file":
            output.write_text("kept")
        elif cell.output == "dir" and cell.route == "single":
            output.mkdir()
        selected = {
            "single": (f"--module={modules[name]}", "--kind=query", "--name=result"),
            "batch": ("--all", f"--module={modules[name]}"),
            "all": ("--all",),
        }[cell.route]
        before = _tree(output.parent)
        code, stdout, stderr = _shown(
            [
                f"--project={root}",
                *selected,
                "--dialect=mysql",
                "--emission-contract=contract.json",
                f"--format={cell.format}",
                *(() if cell.output == "stdout" else (f"--output={output}",)),
            ]
        )
        runs[name] = _Run(code, stdout, stderr, _tree(output.parent) != before)
    chain = runs["chain"]
    report = (
        _REFUSED_OUTPUT.get((cell.route, cell.output))
        or _CROSSED[cell.neighbour, cell.module, cell.beside][_ROUTES.index(cell.route)]
    )
    assert _seen(chain, cell.format) == _seen(runs["where"], cell.format)
    assert _reported(chain, cell.format) == report[:-1]
    assert not chain.written
    if cell.format == "json" and cell.route != "single" and report.status:
        assert bool(json.loads(chain.stdout)["items"]) == report.body
    if cell.format != "json" or cell.output != "stdout":
        return
    root, module = tmp_path / "chain" / "mysql", modules["chain"]
    if cell.route == "single":
        import pietto.execution as execution

        emission = compile_sql(
            root,
            module=module,
            kind="query",
            name="result",
            dialect="mysql",
            emission_contract="contract.json",
        )
        assert (EXITS[emission.status], emission.document) == chain[:2]
        with pytest.raises(execution.CompileRejected) as rejected:
            execution.compile_query(
                root,
                module=module,
                kind="query",
                name="result",
                dialect="mysql",
                emission_contract="contract.json",
            )
        assert (rejected.value.status, rejected.value.emission) == (
            report.status,
            chain.stdout,
        )
        text = _Run(chain.code, b"", f"{rejected.value}\n", False)
        assert _reported(text, "text") == report[:-1]
        return
    selectors = {"module": module} if cell.route == "batch" else {}
    if report is _CRASH:
        with pytest.raises(UnicodeEncodeError):
            compile_all_sql(
                root, dialect="mysql", emission_contract="contract.json", **selectors
            )
        return
    emission = compile_all_sql(
        root, dialect="mysql", emission_contract="contract.json", **selectors
    )
    assert (EXITS[emission.status], emission.document) == chain[:2]
