"""Preregistered two-database plans of one form, for opening it on MySQL.

A form opens in MySQL SQL after a differential against PostgreSQL that was
fixed before it ran. A plan file is Python that binds ``PLAN`` to a ``Plan``:
the form as an expression over the fields of the tables ``t`` and ``u``, and
where the plan needs them its own programs, data, field values and settings.
``programs`` writes the form at every clause of ``_scalar``, ``_aggregate`` or
``_window``, alone and beside each admitted form of ``BESIDE`` that can stand
there; ``data`` draws the tables, with one-row tables for the products of the
values in ``EDGE`` and many-row tables for the plans; ``SETTINGS`` holds the
MySQL sessions. ``digest`` covers all of them and ``RULE``, the functions that
decide a cell.

    python tests/_pietto_harness_generated_forms_plan.py prepare PLAN.py... --directory NEW
    engine-slot postgres -- engine-slot mysql -- \\
        python tests/_pietto_harness_generated_forms_plan.py run --directory NEW
    python tests/_pietto_harness_generated_forms_plan.py report --directory NEW

``prepare`` compiles every program in both modes for both targets, without a
database, and counts what each refuses. ``run`` holds the engines (``hold`` in
tests/_pietto_harness_generated_forms_differential.py) for as many plans as the
directory has, and continues a run that its time cut. ``report`` prints the
counts, each difference with a small program and few rows, and what the plan
did not cover, and refuses a plan that changed since.

Two results count as the same by ``difference``: the rows in the order that
the program promises and otherwise as a multiset; a Float by its bits, where a
zero in a merged column is 0.0 (docs/language.md, Float values), but for a sum
or an average of a class that another order of adding its members rounds
otherwise, by as much as that can; a failure by its kind. PostgreSQL gives the
members of each such class by a query of their own.
"""

from __future__ import annotations

import argparse
from collections import Counter
from collections.abc import Callable, Sequence
from contextlib import redirect_stdout
from dataclasses import dataclass, field, replace
from datetime import date, datetime, timedelta, timezone
from decimal import Decimal
from fractions import Fraction
from functools import lru_cache
import hashlib
import inspect
import io
import itertools
import json
import math
import multiprocessing
from pathlib import Path
import random
import re
import runpy
import sys
import tempfile
from types import SimpleNamespace
from typing import Any

import _pietto_harness_generated_forms as forms

TARGETS = ("postgres", "mysql")
MODES = ("project", "single file")
# The columns of ``t`` and ``u``: (name, kind of the forms module, nullable).
FIELDS = (
    ("id", "Int64", False),
    ("a", "Int64", True),
    ("b", "Int64", True),
    ("n", "Int32", True),
    ("x", "Float", True),
    ("y", "Float", True),
    ("k", "Text(64)", True),
    ("w", "Text(1000)", True),
    ("p", "Bool", True),
    ("d", "Date", True),
    ("e", "Date", True),
    ("s", "Timestamp", True),
    ("m", "Decimal(12, 2)", True),
)
# Values that can show a difference, for the one-row tables and "extremes".
EDGE: dict[str, tuple] = {
    "Int64": (0, 1, -1, 2, 7, -7, 2**53 + 1, 2**63 - 1, -(2**63)),
    "Int32": (0, 1, -1, 5, 64, 1001, 70000, 2**31 - 1, -(2**31)),
    "Float": (-0.0, 0.0, 1.5, -2.5, 0.1, 1e-200, 1e200, 1e308, -1e308, 5e-324),
    "Text": ("", "a", "a ", "A", "é", "ab\\'%_", "0"),
    "Bool": (True, False),
    "Date": (
        date(1000, 1, 1),
        date(2024, 2, 29),
        date(2024, 3, 31),
        date(9999, 12, 31),
    ),
    "Timestamp": (
        datetime(1000, 1, 1),
        datetime(2024, 2, 29, 23, 59, 59, 999999),
        datetime(9999, 12, 31, 23, 59, 59),
    ),
    "Decimal": (Decimal("0.00"), Decimal("0.01"), Decimal("-9999999999.99")),
}
# Values of the many-row tables: few, so that they repeat, and with exact sums
# of the Floats, so that no order of the rows changes a result.
POOL: dict[str, tuple] = {
    "Int64": (-7, -1, 0, 1, 2, 7),
    "Int32": (-1, 0, 1, 3, 5, 40),
    "Float": (-2.5, -0.0, 0.0, 0.5, 1.5, 2.0),
    "Text": ("", "a", "a ", "A", "é", "zz"),
    "Bool": (False, True),  # True in a one-row table, or no condition would hold
    "Date": (date(2023, 12, 31), date(2024, 1, 31), date(2024, 2, 29)),
    "Timestamp": (datetime(2024, 1, 31, 8, 30), datetime(2024, 2, 29, 0, 0, 0, 5)),
    "Decimal": (Decimal("-1.50"), Decimal("0.00"), Decimal("12.34")),
}
for _kind in forms.NARROW_INTS:
    _least, _most = forms.int_range(_kind)
    EDGE[_kind] = tuple({_least: 0, _least + 1: 0, 0: 0, 1: 0, 7: 0, _most: 0})
    POOL[_kind] = (0, 1, 2, 3, 5, 7)
EDGE["IntYear"] = (0, 1901, 1970, 2000, 2024, 2155)
POOL["IntYear"] = (0, 1999, 2000, 2023, 2024, 2025)
ONE_ROW_TABLES = 200  # at most; the report counts the products left out


@dataclass(frozen=True, slots=True)
class Program:
    clause: str
    text: str = ""  # from the first declaration on; sources `t` and `u` exist
    beside: str = ""  # the admitted form that it stands beside
    ordered: bool = False  # the program promises its row order
    null_key: int | None = None  # the leading order key's column, if it holds NULL
    merged: tuple[int, ...] = ()  # columns that stand for equal values
    lazy: bool = False  # a value may stay uncomputed, so may its failure
    sql: tuple[tuple[str, str], ...] = ()  # (target, statement), instead of `text`
    sums: tuple[int, ...] = ()  # columns that show a sum or average of Floats
    # The query of the values behind `sums`, for PostgreSQL, SQL where `sql` is
    # given: one row for each value `member`, beside it columns of
    # the program that tell the classes. Without it all the values of the fields
    # that the program names are one class.
    members: str = ""


@dataclass(frozen=True, slots=True)
class Data:
    name: str
    t: tuple[tuple, ...]
    u: tuple[tuple, ...]
    keyed: bool = False  # a primary key and indexes
    values: bool = False  # for values, not for plans: only VALUE_SETTINGS
    explained: bool = False  # the report counts the steps of the plans over it


@dataclass(frozen=True, slots=True)
class Plan:
    form: str  # what opens, in words
    expression: str = ""  # with fields in braces: "{x} * {y}", "sum({x})"
    kind: str = "scalar"  # scalar, aggregate or window
    type: str = "Float"  # the Pietto type of the expression
    clauses: tuple[str, ...] = ()  # of the template; all when empty
    fields: tuple[tuple[str, str, bool], ...] = FIELDS
    edge: dict[str, tuple] = field(default_factory=dict)  # by field name
    pool: dict[str, tuple] = field(default_factory=dict)  # by field name
    programs: tuple[Program, ...] = ()  # besides the template's
    data: tuple[Data, ...] = ()  # besides the drawn
    settings: dict[str, dict[str, Any]] = field(
        default_factory=dict
    )  # besides SETTINGS


# ---- the MySQL sessions ----

# The switches of MySQL 8.4.13, at their defaults.
SWITCHES = {
    item.partition("=")[0]: item.partition("=")[2]
    for item in (
        "index_merge=on,index_merge_union=on,index_merge_sort_union=on,"
        "index_merge_intersection=on,engine_condition_pushdown=on,"
        "index_condition_pushdown=on,mrr=on,mrr_cost_based=on,block_nested_loop=on,"
        "batched_key_access=off,materialization=on,semijoin=on,loosescan=on,"
        "firstmatch=on,duplicateweedout=on,subquery_materialization_cost_based=on,"
        "use_index_extensions=on,condition_fanout_filter=on,derived_merge=on,"
        "use_invisible_indexes=off,skip_scan=on,hash_join=on,subquery_to_derived=off,"
        "prefer_ordering_index=on,hypergraph_optimizer=off,"
        "derived_condition_pushdown=on,hash_set_operations=on"
    ).split(",")
}
# Not turned: a release server refuses the first; no table here has an
# invisible index; the last is for INTERSECT and EXCEPT alone, and each
# statement of Pietto with one turns it off for itself.
UNTURNED = ("hypergraph_optimizer", "use_invisible_indexes", "hash_set_operations")
# The switches that every MySQL statement of Pietto fixes for itself with SET_VAR.
# Both are on by default, so a session holds them for a statement without the
# hint; only a statement with it runs in the sessions that turn them off.
PINS = "derived_merge=on,firstmatch=on"
_SWITCH = "optimizer_switch"
_STRATEGIES = ("materialization", "loosescan", "duplicateweedout")
SETTINGS: dict[str, dict[str, Any]] = {
    "default": {},
    "MEMORY": {"internal_tmp_mem_storage_engine": "MEMORY"},
    "big_tables": {"big_tables": "ON"},
    "1 KiB tables": {"tmp_table_size": 1024},
    "64 KiB tables": {"tmp_table_size": 65536},
    "2 MiB TempTable": {"temptable_max_ram": 2097152, "temptable_max_mmap": 0},
    "MEMORY, 16 KiB tables": {
        "internal_tmp_mem_storage_engine": "MEMORY",
        "tmp_table_size": 16384,
        "max_heap_table_size": 16384,
    },
    **{
        f"{engine}semijoin by {strategy}": {
            _SWITCH: ",".join(f"{s}=off" for s in _STRATEGIES if s != strategy)
        }
        | ({"internal_tmp_mem_storage_engine": "MEMORY"} if engine else {})
        for engine in ("", "MEMORY, ")
        for strategy in ("firstmatch", *_STRATEGIES)
    },
    "no semijoin": {_SWITCH: "semijoin=off"},
    "MEMORY, no semijoin": {
        "internal_tmp_mem_storage_engine": "MEMORY",
        _SWITCH: "semijoin=off",
    },
    "no materialization": {_SWITCH: "materialization=off"},
    "no semijoin, no materialization": {_SWITCH: "semijoin=off,materialization=off"},
    "subqueries as derived tables": {_SWITCH: "subquery_to_derived=on"},
    "batched key access": {_SWITCH: "mrr=on,mrr_cost_based=off,batched_key_access=on"},
    "no block nested loop": {_SWITCH: "block_nested_loop=off"},
    # Switches of different steps, turned together: a difference shows as well.
    "no index tricks": {
        _SWITCH: "index_merge=off,index_merge_union=off,index_merge_sort_union=off,"
        "index_merge_intersection=off,mrr=off,index_condition_pushdown=off,"
        "engine_condition_pushdown=off,use_index_extensions=off,skip_scan=off,"
        "prefer_ordering_index=off"
    },
    "no estimates, no pushdown": {
        _SWITCH: "condition_fanout_filter=off,derived_condition_pushdown=off,"
        "subquery_materialization_cost_based=off,hash_join=off"
    },
    "small buffers": {"sort_buffer_size": 32768, "join_buffer_size": 128},
    "no pruning": {"optimizer_prune_level": 0},
    "search depth 1": {"optimizer_search_depth": 1},
    "fast window sums": {"windowing_use_high_precision": "OFF"},
    # Only for a statement that fixes the switch itself (``applies``).
    "derived_merge=off": {_SWITCH: "derived_merge=off"},
    "firstmatch=off": {_SWITCH: "firstmatch=off"},
}
# The sessions that force temporary tables to disk or sorts into merges; the
# session's status variable says for each statement whether it did.
MEASURED = dict.fromkeys(
    (
        "big_tables",
        "1 KiB tables",
        "64 KiB tables",
        "2 MiB TempTable",
        "MEMORY, 16 KiB tables",
    ),
    "Created_tmp_disk_tables",
) | {"small buffers": "Sort_merge_passes"}
VALUE_SETTINGS = ("default", "MEMORY")
# The step of a MySQL plan that a setting is there for, in the words of its
# EXPLAIN: a setting under which no statement took it covers nothing by it.
STEPS = {
    "semijoin by firstmatch": "semijoin",
    "semijoin by materialization": "lookup on <subquery>",
    "semijoin by loosescan": "duplicates from input sorted",
    "semijoin by duplicateweedout": "weedout",
    "batched key access": "Batched key access",
}


def settings(plan: Plan) -> dict[str, dict[str, Any]]:
    return SETTINGS | plan.settings


def merged_settings(plans: Sequence[Plan]) -> dict[str, dict[str, Any]]:
    """The settings of all the plans of one hold."""
    merged: dict[str, dict[str, Any]] = {}
    for plan in plans:
        for name, values in settings(plan).items():
            if merged.setdefault(name, values) != values:
                raise ValueError(f"two plans give the setting {name} other values")
    return merged


def judges(program: Program, data: Data, setting: str = VALUE_SETTINGS[0]) -> bool:
    """Whether the setting runs the program over the data: over one row it could
    change a value, and no plan, and a neighbour changes neither."""
    return not data.values or (setting in VALUE_SETTINGS and not program.beside)


def fixed(sql: str) -> str:
    """The optimizer switches that a statement of Pietto fixes for itself."""
    return ",".join(re.findall(r"SET_VAR\(optimizer_switch='([^']*)'\)", sql))


def applies(sql: str, values: dict[str, Any]) -> bool:
    """Whether a session with ``values`` says anything about the statement: one
    that turns a switch of ``PINS`` does so only where the statement fixes it."""
    turned = {
        item.replace("=off", "=on") for item in str(values.get(_SWITCH)).split(",")
    }
    turned -= set(str(values.get(_SWITCH)).split(","))
    return turned & set(PINS.split(",")) <= set(fixed(sql).split(","))


# ---- the template: the form at every clause ----

TYPES = ("Int", "Float", "Text", "Bool", "Date", "Timestamp", "Decimal")
_TESTS = {
    "Int": "{} > 0",
    "Float": "{} > 0.437",  # no sum of drawn values is so near that rounding decides
    "Text": '{} != "a"',
    "Bool": "{}",
    "Date": "{} is not None",
    "Timestamp": "{} is not None",
    "Decimal": "{} > 0",
}
_LISTS = {"Int": "(0, 2)", "Float": "(0.0, 1.5)", "Text": '("a", "zz")'}
_AGGREGATES = {
    **dict.fromkeys(("Int", "Float", "Decimal"), ("min", "max", "sum", "avg")),
    **dict.fromkeys(("Date", "Timestamp"), ("min", "max")),
}
# What the template writes nowhere, so a plan covers it only by its own programs.
UNWRITTEN = (
    "recursive relations",
    "asof JOIN",
    "collect and unnest",
    "VALUES rows",
    "string_agg, first and last",
    "header parameters",
    "bind-safe literals",
    "conditional aggregates over a JOIN",
)


def type_of(kind: str) -> str:
    """The logical type of a field kind: ``Int`` of ``Int64``."""
    kind = kind.replace("Folded", "Text")
    return next(name for name in TYPES if kind.startswith(name))


def _block(name: str, parts: dict[str, Any], keyword: str = "query") -> str:
    """One declaration from its clauses, in the language's order."""
    lines = [*parts.get("lets", ()), f"from {parts.get('source', 't')}"]
    lines += parts.get("join", ())
    lines += [f"let {name} = {value}" for name, value in parts.get("values", ())]
    if parts.get("where"):
        lines.append("where " + " and ".join(f"({p})" for p in parts["where"]))
    if parts.get("keys"):
        lines += ["group by:"] + [f"    {key}" for key in parts["keys"]]
    lines.append("select distinct:" if parts.get("distinct") else "select:")
    lines += [f"    {item}" for item in parts["items"]]
    lines += [f"{c} {parts[c]}" for c in ("having", "qualify") if parts.get(c)]
    if parts.get("order"):
        lines += ["order by:"] + [f"    {key}" for key in parts["order"]]
    if parts.get("limit"):
        lines.append(f"limit {parts['limit']}")
    return "\n".join([f"{keyword} {name}:"] + [f"    {line}" for line in lines]) + "\n"


def _capture(name: str, *lines: str) -> list[str]:
    return [f"let {name}:"] + [f"    {line}" for line in ("capture t", *lines)]


def _relation(name: str, **parts: Any) -> str:
    return _block(name, parts, "table")


def _reads(plan: Plan) -> list[str]:
    """The fields that the expression names, once each, in reading order."""
    return list(dict.fromkeys(re.findall(r"\{(\w+)\}", plan.expression)))


def _writer(plan: Plan) -> Callable[..., str]:
    """``write(b)`` reads every field of the form from binding ``b``;
    ``write(b, c)`` reads the first from ``b`` and the others from ``c``."""
    names = _reads(plan)

    def write(first: str = "", rest: str | None = None) -> str:
        rest = first if rest is None else rest
        bound = {n: (rest if i else first) + n for i, n in enumerate(names)}
        text = plan.expression.format(**bound)
        plain = plan.kind == "window" or re.fullmatch(r"[\w.]+", text)
        return text if plain else f"({text})"

    return write


def _peers(plan: Plan) -> tuple[str, str]:
    """Two fields of the form's type, or the one twice: first those that the
    form does not read, and of them those that can be NULL."""
    names = [
        (name in _reads(plan), not null, i, name)
        for i, (name, kind, null) in enumerate(plan.fields)
        if type_of(kind) == plan.type
    ]
    one, two = (sorted(names) * 2)[:2]
    return one[-1], two[-1]


def _pair(plan: Plan) -> tuple[tuple[str, str], ...]:
    """The two fields, each with its kind, of a test between fields of two kinds;
    nothing of another form."""
    kinds = {name: kind for name, kind, _ in plan.fields}
    names = [name for name in _reads(plan) if name in kinds]
    if (plan.kind, plan.type, len(names)) != ("scalar", "Bool", 2):
        return ()
    one, two = ((name, kinds[name]) for name in names)
    return (one, two) if one[1] != two[1] else ()


def _pins(plan: Plan) -> list[str]:
    """Either side of a test between two kinds beside each value that its field has
    in the many-row tables, ``m == 1.5``. MySQL hands such a constant on to the other
    side, whose key rounds, cuts or clamps what its type does not hold."""
    return [
        f"{name} == {_constant(value)}"
        for name, kind in _pair(plan)
        for value in _values(plan, "pool", name, kind)
        if value is not None
    ]


def _constant(value: Any) -> str:
    """The value as a literal of the language."""
    if isinstance(value, float):
        text = format(Decimal(repr(value)), "f")
        return text if "." in text else f"{text}.0"
    if isinstance(value, (int, Decimal)):
        return format(Decimal(value), "f")
    return json.dumps(str(value), ensure_ascii=False)


def _reduced(plan: Plan) -> tuple[str, Callable[..., str]] | None:
    """The name and the argument of a form that is one min, max, sum or avg of
    Floats, in a group or a window; its result reads a class of rows. A form that
    computes with one has no class, and ``_uncovered`` says so."""
    found = re.fullmatch(
        r"(min|max|sum|avg)\((.+?)\)(?: window\(.*\))?", plan.expression
    )
    if plan.type != "Float" or not found:
        return None
    depth = itertools.accumulate((c == "(") - (c == ")") for c in found[2])
    if min(depth) < 0:  # max(x) - min(x)
        return None
    return found[1], _writer(replace(plan, expression=found[2], kind="scalar"))


def _partition(plan: Plan) -> list[str]:
    """The fields that tell the classes of a window of ``_reduced``; none where a
    key is computed or no partition is written, and all rows are one class."""
    fields = r"(\{\w+\}(?:, \{\w+\})*)(?: (?:order by|rows|range) .*)?"
    found = re.search(rf" window\(partition by {fields}\)$", plan.expression)
    return re.findall(r"\w+", found[1]) if found and _reduced(plan) else []


Parts = dict[str, Any]
# All of `t`, without what a clause or its neighbour adds.
_WHOLE: Parts = {"before": "", "source": "t", "join": (), "where": ()}


def _scalar(
    plan: Plan, b: str, wide: Sequence[str], kept: Sequence[str] = ()
) -> dict[str, Parts]:
    """The clauses of a row expression. ``b`` is the binding prefix of ``t``;
    ``wide`` is a wide Text key beside the form, or nothing; ``kept`` are the
    fields that a neighbour reads, so the relations before the query keep them."""
    write, (one, two) = _writer(plan), _peers(plan)
    v, test = write(b), _TESTS[plan.type]
    across = write("t.", "r.")  # over two rows, if it reads two fields
    ident, by_id = f"id = {b}id", [f"{b}id"]
    also = [f"{name} = {b}{name}" for name in wide]
    bound = {"values": [("v", v)], "items": [ident, "v"]}
    inner = _relation("r1", source="u", items=[f"v = {write()}"])
    peers = _relation("r1", source="u", items=[f"v = {one}"])
    held = [f"v = {write()}", *wide, *kept]
    sides = _relation("l1", items=held) + _relation("l2", source="u", items=held)
    held = list(dict.fromkeys(["id", held[0], "a", *held[1:]]))
    base = {"before": _relation("base", items=held), "source": "base"}
    c = "base." if b else ""  # the prefix of the columns of `base`
    # An aggregate and lag() read a direct field only.
    staged = {} if re.fullmatch(r"[\w.]+", v) else base
    s, value = (c, f"{c}v") if staged else (b, v)
    match, left = "r.a == t.a", "left join r on t.a == r.a"
    where_in = {"items": [ident], "order": by_id}
    joined = {"items": ["l = t.id", "r = r.id"]}
    clauses: dict[str, Parts] = {
        "select": {"items": [ident, f"v = {v}"], "order": by_id},
        "let": bound | {"order": by_id},
        "where": where_in | {"where": [test.format(v)]},
        "order by": bound | {"order": ["v", f"{b}id"], "null_key": 1},
        "order by, descending": bound | {"order": ["v desc", f"{b}id"], "null_key": 1},
        "limit": bound
        | {
            "where": ["v is not None"],
            "order": ["v", f"{b}id"],
            "limit": 5,
        },
        "group by": {
            "values": [("v", v)],
            "keys": ["v", *wide],
            "items": ["v", *wide, "c = count()"],
            "merged": (0,),
        },
        "having": staged
        | {
            "keys": [f"{s}a"],
            "items": [f"a = {s}a", f"c = count({value})"],
            "having": "c > 1",
        },
        "distinct": {
            "distinct": True,
            "items": [f"v = {v}", *also],
            "merged": (0,),
        },
        "window partition by": bound
        | {
            "items": [
                ident,
                f"c = row_number() window(partition by {', '.join(['v', *wide])}"
                f" order by {b}id)",
            ],
            "order": by_id,
        },
        "window order by": bound
        | {
            "where": ["v is not None"],
            "items": [ident, "c = rank() window(order by v)"],
            "order": by_id,
        },
        "window lag": staged
        | {
            "items": [f"id = {s}id", f"c = lag({value}) window(order by {s}id)"],
            "order": [f"{s}id"],
        },
        "qualify": bound
        | {
            "qualify": f"row_number() window(partition by v order by {b}id) == 1",
            "order": by_id,
        },
        "in list, an option": where_in | {"where": [f"{b}{one} in ({v}, {b}{two})"]},
        "in, outer side": where_in | {"before": peers, "where": [f"{v} in r1"]},
        "in, inner side": where_in
        | {"before": inner, "where": [f"{b}{one} in r1"], "lazy": True},
        "in, both sides": where_in
        | {"before": inner, "where": [f"{v} in r1"], "lazy": True},
        "not in": where_in
        | {"before": inner, "where": [f"{v} not in r1"], "lazy": True},
        "in, as a value": {
            "before": inner,
            "items": [ident, f"v = {v} in r1"],
            "order": by_id,
            "lazy": True,
        },
        "any": where_in
        | {
            "where": [f"any(r.a == t.a and {write('r.')} == {write('t.')} for r in u)"],
            "lazy": True,
        },
        "not any": where_in
        | {
            "where": [f"not any({write('r.')} == {write('t.')} for r in u)"],
            "lazy": True,
        },
        "capture, in": where_in
        | {
            "lets": _capture(
                "c1", "from u", "where u.a == t.a", "select:", f"    v = {write('u.')}"
            ),
            "where": [f"t.{one} in c1"],
            "lazy": True,
        },
        "capture, exists": where_in
        | {
            "lets": _capture(
                "c1",
                "from u",
                f"where u.a == t.a and {write('u.')} == {write('t.')}",
                "select:",
                "    id",
            ),
            "where": ["exists c1"],
            "lazy": True,
        },
        "capture, scalar": {
            "lets": _capture(
                "c1",
                "from u",
                "where u.id == t.id",
                "select:",
                f"    v = {write('u.')}",
            ),
            "items": [ident, "v = scalar c1.v"],
            "order": by_id,
        },
        "relation": base
        | {
            "where": [test.format(f"{c}v")],
            "items": [f"id = {c}id", f"v = {c}v"],
            "order": [f"{c}id"],
        },
        "relation, read twice": base
        | {
            "join": ["let r = base", "inner join r on base.v == r.v"],
            "items": ["l = base.id", "r = r.id"],
        },
        "relation, grouped": base
        | {
            "keys": [f"{c}v"],
            "items": [f"v = {c}v", "c = count()", f"h = max({c}a)"],
            "merged": (0,),
        },
        "comparison": {
            "items": [ident, f"v = {v} == {b}{two}", f"o = {v} != {b}{one}"],
            "order": by_id,
        },
        "same_value": {
            "items": [ident, f"v = same_value({v}, {b}{one})"],
            "order": by_id,
        },
        "conditional": {
            "items": [ident, f"v = {v} if {b}p else {b}{one}"],
            "order": by_id,
        },
        "coalesce": {
            "items": [
                ident,
                f"v = coalesce({v}, {b}{one})",
                f"o = coalesce({b}{one}, {v})",
            ],
            "order": by_id,
        },
        "nullif": {
            "items": [ident, f"v = nullif({v}, {b}{one})"],
            "order": by_id,
        },
        "is None": where_in | {"where": [f"{v} is None"]},
        "JOIN on": joined
        | {
            "join": ["let r = u", f"inner join r on {match} and {test.format(across)}"],
            "lazy": True,
        },
        "JOIN on, equality": joined
        | {"join": ["let r = u", f"inner join r on {write('t.')} == {write('r.')}"]},
        "LEFT JOIN on": joined
        | {
            "join": ["let r = u", f"left join r on {match} and {test.format(across)}"],
            "lazy": True,
        },
        "FULL JOIN on": joined
        | {"join": ["let r = u", f"full join r on {write('t.')} == {write('r.')}"]},
        "select after a LEFT JOIN": {
            "join": ["let r = u", left],
            "items": ["l = t.id", "r = r.id", f"v = {write('r.')}"],
        },
        "where after a LEFT JOIN": joined
        | {"join": ["let r = u", left], "where": [test.format(write("r."))]},
        "group by after a LEFT JOIN": {
            "join": ["let r = u", left],
            "values": [("v", write("r."))],
            "keys": ["v"],
            "items": ["v", "c = count()"],
            "merged": (0,),
        },
        "LATERAL": {
            "lets": _capture(
                "c1",
                "from u",
                "where u.a == t.a",
                "select:",
                "    id",
                f"    v = {write('u.')}",
                "order by:",
                "    id",
                "limit 2",
            ),
            "join": ["let r = c1", "left join r on True"],
            "items": ["l = t.id", "r = r.id", "v = r.v"],
            "lazy": True,
        },
    }
    for name in ("count", "count_distinct", *_AGGREGATES.get(plan.type, ())):
        for keys in ([], [f"{s}a", *(s + name for name in wide)]):
            told = [f"{column} = {s}{column}" for column in ("a", *wide)[: len(keys)]]
            clauses[f"{name}, {'grouped' if keys else 'one group'}"] = staged | {
                "keys": keys,
                "items": [*told, f"v = {name}({value})"],
                "merged": (len(told),) if name in ("min", "max") else (),
                "members": {"items": [*told, f"member = {value}"]},
                # A target may add an Int as a Float for its average.
                "sums": (len(told),)
                if (name, plan.type)
                in (("sum", "Float"), ("avg", "Float"), ("avg", "Int"))
                else (),
            }
    for name in ("union", "intersect", "except"):
        for repeated in ("distinct", "all"):
            clauses[f"{name} {repeated}"] = {
                "before": f"{sides}table l3:\n    {name} {repeated} l1, l2\n",
                "source": "l3",
                "items": [f"{n} = {'l3.' if b else ''}{n}" for n in ("v", *wide)],
                "merged": () if name + repeated == "unionall" else (0,),
            }
    if plan.type in _LISTS:
        clauses["in list"] = where_in | {"where": [f"{v} in {_LISTS[plan.type]}"]}
    if plan.type == "Bool" and len(_reads(plan)) > 1:
        clauses |= {
            "JOIN on, alone": joined
            | {"join": ["let r = u", f"inner join r on {across}"]},
            "LEFT JOIN on, alone": joined
            | {"join": ["let r = u", f"left join r on {across}"]},
            "any, across rows": where_in
            | {"where": [f"any({across} for r in u)"], "lazy": True},
            "not any, across rows": where_in
            | {"where": [f"not any({across} for r in u)"], "lazy": True},
        }
    return clauses


def _paired(plan: Plan, pin: str = "") -> dict[str, Parts]:
    """The clauses of a test between fields of two kinds, where MySQL may look the
    one side up in a key of the other: in one row, and across two rows with either
    field from either. The second row is one of a source, or of a relation that MySQL
    stores and gives a key of its own. ``pin`` stands in the test, or in WHERE after
    the JOIN."""
    if not _pair(plan):
        return {}
    write, (one, two) = _writer(plan), _reads(plan)
    stored = {"items": ["id", one, two], "order": ["id"], "limit": 10**6}
    base = {"before": _relation("base", **stored), "source": "base"}
    held = _relation("held", source="u", **stored)
    rows = {"items": ["id = id"], "order": ["id"], "lazy": True}
    pins = [pin] if pin else []
    clauses: dict[str, Parts] = {
        "where": rows | {"where": [write(), *pins]},
        "where, stored": rows | base | {"where": [write(), *pins]},
        "select": rows | {"where": pins, "items": ["id = id", f"v = {write()}"]},
    }
    for turned, sides in {"": ("t.", "r."), ", turned": ("r.", "t.")}.items():
        test = write(*sides)
        after = [sides[not pin.startswith(f"{one} ")] + pin] if pin else []
        inside = " and ".join([test, *after])
        joins = {
            "JOIN on, alone": (f"inner join r on {inside}", ()),
            "LEFT JOIN on, alone": (f"left join r on {inside}", ()),
            "FULL JOIN on, alone": (f"full join r on {test}", after),
        }
        if pin:
            joins["LEFT JOIN on, then where"] = f"left join r on {test}", after
        for source, before in {"u": "", "held": held}.items():
            place = ", stored" * bool(before) + turned
            for name, (join, where) in joins.items():
                clauses[name + place] = {
                    "before": before,
                    "join": [f"let r = {source}", join],
                    "where": where,
                    "items": ["l = t.id", "r = r.id"],
                    "lazy": True,
                }
            for name in ("any", "not any"):
                where = [f"{name}({inside} for r in {source})"]
                clauses[f"{name}, across rows{place}"] = rows | {
                    "before": before,
                    "where": where,
                }
    return clauses


def _classed(
    plan: Plan, clauses: dict[str, Parts], members: Callable[..., Parts]
) -> dict[str, Parts]:
    """The clauses with what a min, max, sum or avg of Floats needs: the column
    that stands for a class, or that sums it, and the query of a summed class."""
    name, write = _reduced(plan) or ("", str)
    marked = {}
    for clause, parts in clauses.items():
        shown = parts.get("merged", (1,))
        if name in ("min", "max"):
            parts = parts | {"merged": shown}
        elif plan.kind == "aggregate":
            parts = parts | {"merged": ()}
        if name in ("sum", "avg"):
            parts = parts | {"sums": shown, "members": members(clause, write)}
        marked[clause] = parts
    return marked


def _aggregate(
    plan: Plan, b: str, wide: Sequence[str], kept: Sequence[str] = ()
) -> dict[str, Parts]:
    """The clauses of an aggregate over rows of ``t``."""
    write, test = _writer(plan), _TESTS[plan.type]
    v = write(b)
    # max() reads no Text, so a kept one is a key.
    kinds = {name: type_of(kind) for name, kind, _ in plan.fields}
    texts = [*wide, *(name for name in kept if kinds.get(name) == "Text")]
    held = [f"{n} = max({n})" for n in kept if n != "a" and n not in texts]

    def groups(name: str, source: str = "t") -> str:
        items = ["a", f"v = {write()}", *texts, *held]
        return _relation(name, source=source, keys=["a", *texts], items=items)

    base = {"before": groups("base"), "source": "base"}
    c = "base." if b else ""  # the prefix of the columns of `base`
    keys = [f"{b}a", *(b + name for name in wide)]
    # Not `a`, which a query after a JOIN could not read as an output.
    items = [f"g = {b}a", f"v = {v}", *(f"{name} = {b}{name}" for name in wide)]
    beside = [f"{name} = t.{name}" for name in wide]  # after a LEFT JOIN
    shown = [f"{name} = base.{name}" for name in wide]
    same = " and ".join(f"base.{name} == r.{name}" for name in ("a", *wide))
    whole = _relation("base", items=[f"v = {write()}"])

    def members(clause: str, value: Callable[..., str]) -> Parts:
        """The query of the rows by the group whose value a row shows: those that
        the clause and its neighbour leave, and all where it reads a relation of
        the groups, since they then test the groups."""
        if clause == "over a LEFT JOIN":
            return {"items": ["g = t.a", *beside, f"member = {value('r.')}"]}
        if "before" not in clauses[clause]:
            told = [] if clause == "one group" else [items[0], *items[2:]]
            return {"items": [*told, f"member = {value(b)}"]}
        told = [] if clause == "scalar" else ["g = a", *wide]
        rows = _WHOLE | {"items": [*told, f"member = {value()}"]}
        if clause != "union distinct":
            return rows
        sides = _relation("m1", **rows) + _relation("m2", **rows | {"source": "u"})
        both = {"before": sides + "table m3:\n    union all m1, m2\n", "source": "m3"}
        return rows | both | {"items": ["g", *wide, "member"]}

    clauses: dict[str, Parts] = {
        "one group": {"keys": [], "items": [f"v = {v}"], "merged": (0,)},
        "grouped": {"keys": keys, "items": items},
        "having": {"keys": keys, "items": items, "having": test.format("v")},
        "order by": {
            "where": [f"{b}a is not None"],
            "keys": [f"{b}a"],
            "items": items[:2],
            "order": ["v", "g"],
            "null_key": 1,
        },
        "composition": {
            "keys": keys,
            "items": [items[0], f"v = coalesce({v}, {v})", *items[2:]],
        },
        "over a LEFT JOIN": {
            "join": ["let r = u", "left join r on t.id == r.id"],
            "keys": ["t.a", *(f"t.{name}" for name in wide)],
            "items": ["g = t.a", f"v = {write('r.')}", *beside],
        },
        "relation": base
        | {
            "where": [test.format(f"{c}v")],
            "items": [f"g = {c}a", f"v = {c}v", *wide],
        },
        "relation, read twice": base
        | {
            "join": ["let r = base", f"inner join r on {same}"],
            "items": ["g = base.a", "v = base.v", "r = r.v", *shown],
            "merged": (1, 2),
        },
        "scalar": {
            "before": whole,
            "items": [f"id = {b}id", "v = scalar base.v"],
            "order": [f"{b}id"],
        },
        "union distinct": {
            "before": groups("l1")
            + groups("l2", "u")
            + "table l3:\n    union distinct l1, l2\n",
            "source": "l3",
            "items": [
                f"{name} = {'l3.' if b else ''}{column}"
                for name, column in (("g", "a"), *zip(("v", *wide), ("v", *wide)))
            ],
        },
        "window over groups": {
            "where": [f"{b}a is not None"],
            "keys": [f"{b}a"],
            "items": [*items[:2], "c = row_number() window(order by g)"],
        },
    }
    return _classed(plan, clauses, members)


def _window(
    plan: Plan, b: str, wide: Sequence[str], kept: Sequence[str] = ()
) -> dict[str, Parts]:
    """The clauses of a window over rows of ``t``. Its value must not depend
    on the order of tied rows."""
    del wide
    write, test = _writer(plan), _TESTS[plan.type]
    ident, by_id = f"id = {b}id", [f"{b}id"]
    keys = _partition(plan)

    def told(prefix: str) -> list[str]:
        """The partition of a row, which tells its class."""
        return [f"{key} = {prefix}{key}" for key in keys if key != "id"]

    selected = {"items": [ident, f"v = {write(b)}", *told(b)]}
    held = list(dict.fromkeys(["id", "a", f"v = {write()}", *keys, *kept]))
    base = {"before": _relation("base", items=held), "source": "base"}
    c = "base." if b else ""  # the prefix of the columns of `base`
    # A server that knows the one row may compute the window without its frame.
    row = list(dict.fromkeys(["id", "a", *_reads(plan), *keys, *kept]))
    first = {"before": _relation("base", items=row, order=["id"], limit=1)}

    def members(clause: str, value: Callable[..., str]) -> Parts:
        """The query of the rows by their partition, as that of ``_aggregate``. A
        group over the window reads several partitions: all rows are one class."""
        if clause == "relation, grouped":
            return _WHOLE | {"items": [f"member = {value()}"]}
        whole = _WHOLE if clause == "relation" else {}
        left = clause == "after a LEFT JOIN"
        own = "" if whole else "t." if left else c if clause == "first row" else b
        ident = [f"{'l' if left else 'id'} = {own}id"] * ("id" in keys)
        return whole | {"items": [*ident, *told(own), f"member = {value(own)}"]}

    return _classed(
        plan,
        {
            "select": selected | {"order": by_id},
            "order by": selected | {"order": ["v", f"{b}id"], "null_key": 1},
            "limit": selected | {"order": by_id, "limit": 5},
            "qualify": selected | {"order": by_id, "qualify": test.format("v")},
            "row of a key": selected | {"where": [f"{b}id == 1"], "order": by_id},
            "first row": first
            | {
                "source": "base",
                "items": [f"id = {c}id", f"v = {write(c)}", *told(c)],
                "order": [f"{c}id"],
            },
            "after a LEFT JOIN": {
                "join": ["let r = u", "left join r on t.id == r.id"],
                "items": ["l = t.id", f"v = {write('t.')}", "r = r.id", *told("t.")],
            },
            "relation": base
            | {
                "where": [test.format(f"{c}v")],
                "items": [f"id = {c}id", f"v = {c}v", *told(c)],
                "order": [f"{c}id"],
            },
            "relation, grouped": base
            | {
                "keys": [f"{c}a"],
                # Each row of a partition shows its value, so `count(v)` counts it more than once.
                "items": [
                    f"a = {c}a",
                    f"h = max({c}v)",
                    f"c = count(1 if {c}v is not None else None)",
                ],
                "merged": (1,),
            },
        },
        members,
    )


CLAUSES = {"scalar": _scalar, "aggregate": _aggregate, "window": _window}

Change = Callable[[Parts, str], Parts]


def _unchanged(parts: Parts, b: str) -> Parts:
    del b
    return parts


def _beside_test(test: str, before: str = "") -> tuple[Change, Change]:
    """A second test in WHERE, over rows and over groups: a plan may make it
    first, and leave a value of the form uncomputed."""

    def add(parts: Parts, b: str) -> Parts:
        where = parts.get("where", ())
        return parts | {
            "before": parts.get("before", "") + before,
            "where": [*where, test.format(b=b, row=f"{parts.get('source', 't')}.")],
            "lazy": parts.get("lazy") or bool(where),
        }

    return add, add


def _beside_scalar_read(parts: Parts, b: str) -> Parts:
    top = _relation("top", source="u", items=["h = max(id)"])
    return parts | {
        "before": parts.get("before", "") + top,
        "items": [*parts["items"], "z1 = scalar top.h"],
    }


def _beside_items(*items: str) -> Change:
    def add(parts: Parts, b: str) -> Parts:
        added = [item.format(b=b) for item in items]
        return parts | {"items": [*parts["items"], *added]}

    return add


def _beside_windows(parts: Parts, b: str) -> Parts:
    """Over rows that repeat ``t.id``, those of a JOIN or a set operation, no
    row number: tied rows have no promised order."""
    if parts.get("join") or parts.get("source") == "l3":
        first = "z1 = count({b}id) window(partition by {b}k)"
    else:
        first = "z1 = row_number() window(partition by {b}k order by {b}id, {b}a)"
    return _beside_items(first, "z2 = max({b}b) window(partition by {b}a)")(parts, b)


def _beside_join(parts: Parts, b: str) -> Parts:
    """A LEFT JOIN that keeps one row for each row before it."""
    join = ["let j = u", *parts.get("join", ()), f"left join j on {b}id == j.id"]
    return parts | {"join": join}


# The admitted forms that a clause of the template is written beside: the fields
# that it reads, and the change over ungrouped rows and over groups, or None
# where it cannot stand.
BESIDE: dict[str, tuple[tuple[str, ...], Change | None, Change | None]] = {
    "WHERE": (("a", "b"), *_beside_test("{b}b is not None or {b}a > 0")),
    "any": (
        ("a",),
        *_beside_test("any(z.a == {row}a and z.b is not None for z in u)"),
    ),
    "not in": (
        ("id",),
        *_beside_test(
            "{b}id not in ids",
            _relation("ids", source="u", where=["p"], items=["id"]),
        ),
    ),
    "LEFT JOIN": (("id",), _beside_join, _beside_join),
    "scalar read": ((), _beside_scalar_read, None),
    "Int, Text and Bool expressions": (
        ("b", "k", "w"),
        _beside_items(
            "z1 = coalesce({b}b, 0)",
            "z2 = lower({b}k)",
            "z3 = {b}b in (1, 2)",
            "z4 = {b}k == {b}w",
        ),
        _beside_items("z1 = coalesce(max({b}b), 0)", "z2 = count({b}b) * 2"),
    ),
    "windows": (
        ("id", "a", "b", "k"),
        _beside_windows,
        # Not over the key: the target places its NULL.
        _beside_items("z1 = count()", "z2 = rank() window(order by z1)"),
    ),
    "aggregates": (
        ("b", "d", "s"),
        None,
        _beside_items(
            "z1 = count()",
            "z2 = count_distinct({b}b)",
            "z3 = max({b}d)",
            "z4 = min({b}s)",
        ),
    ),
}
WIDE = "wide Text key"
_BESIDE_WIDE = _beside_items("zw = count({b}id) window(partition by {b}w)")
# The rows before they merge, for the query of the members.
_UNMERGED: Parts = {
    "keys": (),
    "having": "",
    "qualify": "",
    "order": (),
    "limit": 0,
    "distinct": False,
}


def _program(plan: Plan, clause: str, beside: str, parts: Parts) -> Program:
    # Another type than Float has one value in a class, and exact sums.
    merged = parts.get("merged", ()) if plan.type == "Float" else ()
    members = ""
    if parts.get("sums"):
        plain = parts | _UNMERGED | parts["members"]
        members = plain.get("before", "") + _block("q", plain)
    return Program(
        clause,
        parts.get("before", "") + _block("q", parts),
        beside,
        # It ends on the id or on every key. A clause whose own JOIN repeats
        # them has no order.
        ordered=bool(parts.get("order")),
        null_key=parts.get("null_key"),
        merged=merged,
        lazy=bool(parts.get("lazy")),
        sums=parts.get("sums", ()),
        members=members,
    )


def written(plan: Plan) -> tuple[tuple[Program, ...], dict[str, list[str]]]:
    """The plan's programs, the form at each clause, alone and beside each
    admitted form, then the plan's own; and by neighbour the clauses that it
    cannot stand beside."""
    if not plan.expression:
        return plan.programs, {}
    clauses = CLAUSES[plan.kind]
    known = {*clauses(plan, "", ()), *_paired(plan, "a pin")}
    unknown = set(plan.clauses) - known
    if unknown:
        raise ValueError(f"no such clause: {sorted(unknown)}")
    held: dict[str, Program] = {}
    left: dict[str, list[str]] = {}

    def add(clause: str, beside: str, parts: Parts, change: Change | None) -> None:
        if plan.clauses and clause not in plan.clauses:
            return
        if change is None:
            left.setdefault(beside, []).append(clause)
            return
        joined = beside == "LEFT JOIN" or parts.get("join")
        b = f"{parts.get('source', 't')}." if joined else ""
        program = _program(plan, clause, beside, change(parts, b))
        held.setdefault(program.text, program)

    alone, wide = clauses(plan, "", ()), clauses(plan, "", ("w",))
    for clause, parts in alone.items():
        add(clause, "", parts, _unchanged)
    for clause, parts in clauses(plan, "", (), ("id", "w")).items():
        texts = {_program(plan, clause, "", one[clause]).text for one in (alone, wide)}
        if len(texts) == 2:
            add(clause, WIDE, wide[clause], _unchanged)
        else:  # it has no place for a second key
            add(clause, WIDE, parts, None if "keys" in parts else _BESIDE_WIDE)
    for beside, (kept, rows, groups) in BESIDE.items():
        b = "t." if beside == "LEFT JOIN" else ""
        for clause, parts in clauses(plan, b, (), kept).items():
            add(clause, beside, parts, groups if "keys" in parts else rows)
    for pin in ("", *_pins(plan)):
        for clause, parts in _paired(plan, pin).items():
            add(clause, pin, parts, _unchanged)
    return (*held.values(), *plan.programs), left


def programs(plan: Plan) -> tuple[Program, ...]:
    return written(plan)[0]


# ---- the tables ----


def _length(kind: str) -> int:
    """The characters that a Text field holds, and 0 of another kind."""
    texts = ("Text(", "Folded(")
    return int(kind.partition("(")[2][:-1]) if kind.startswith(texts) else 0


def _cast(kind: str, value: Any) -> Any:
    """The value as one of the kind, a Float as the nearest one, or None where the
    kind does not hold it."""
    base = type_of(kind)
    if base == "Float":
        return float(value)
    if base == "Int" and value == int(value):
        value = int(value)
    if base == "Date" and value == datetime(value.year, value.month, value.day):
        value = value.date()
    return value if _holds(kind, value) else None


@lru_cache
def _near(kind: str, other: str) -> tuple:
    """The values of ``kind`` in a test beside ``other``. A key of either, or the one
    type that MySQL compares both in, rounds, cuts or clamps some values of the one
    onto values of the other. Nothing for types that have no such values here."""
    kinds = kind, other
    types = {type_of(one) for one in kinds}
    values: list[Any] = []
    if types <= {"Int", "Decimal", "Float"}:
        values = [Decimal(text) for text in ("2", "1.5", "1", "0", "-0.5")]
        if "Float" in types:
            values += [Decimal("0.1"), Decimal(2**53), Decimal(2**53 + 1)]
        for one in kinds:  # the largest value, and one above all of them
            sizes = [int(size) for size in re.findall(r"\d+", one)]
            if type_of(one) == "Int":
                least, most = forms.int_range(one)
                values += [Decimal(n) for n in (most, most + 1)]
                if one in forms.NARROW_INTS:  # and those that a YEAR reads otherwise
                    values += [Decimal(n) for n in (least - 1, 24, 1900, 2024)]
            if type_of(one) == "Decimal":  # and the one next to zero, below it
                values.append(Decimal((1, (1,), -sizes[1])))
                values.append(Decimal((0, (9,) * sizes[0], -sizes[1])))
                values.append(Decimal((0, (2, 5), sizes[0] - sizes[1] - 1)))
    elif types <= {"Date", "Timestamp"}:
        before = (0, 500_000, 999_000, 999_500, 10**6, 86_400 * 10**6)
        values = [datetime(2024, 2, 1) - timedelta(microseconds=n) for n in before]
    elif types == {"Text"}:
        short = "é" * min(map(_length, kinds))
        values = ["a", short, short + "a"]
    held = [_cast(kind, value) for value in values]
    return tuple(dict.fromkeys(value for value in held if value is not None))


def _values(plan: Plan, which: str, name: str, kind: str) -> tuple:
    given, usual = {"edge": (plan.edge, EDGE), "pool": (plan.pool, POOL)}[which]
    if name in given:
        return given[name]
    for (one, own), (_, other) in itertools.permutations(_pair(plan), 2):
        if one == name and _near(own, other):
            return _near(own, other)
    values = usual.get(kind) or usual[type_of(kind)]
    length = _length(kind)
    if length >= 100 and which == "pool":  # the last two differ at their ends
        return (*values[:3], "é" * (length - 1) + "a", "é" * (length - 1) + "b")
    if length:
        return tuple(dict.fromkeys(value[:length] for value in values))
    return tuple(value for value in values if _holds(kind, value))


def _many(kind: str, rng: random.Random) -> Any:
    """One of about 3,000 values, or one of the two zeros now and then. Wide
    texts take more than 2 MiB together."""
    number, base = rng.randrange(-1500, 1500), type_of(kind)
    if base == "Float":
        return rng.choice((-0.0, 0.0)) if number < -1450 else number / 2
    if base == "Text":
        length = _length(kind)
        wide = "é" * min(length - 5, 600) if length >= 100 else ""
        return (wide + str(number))[-length:]
    if base in ("Date", "Timestamp"):
        moment = datetime(2024, 2, 29, 12) + number * timedelta(hours=25)
        return moment.date() if base == "Date" else moment
    if base == "Decimal":
        places = int(re.findall(r"\d+", kind)[1])
        return round(Decimal(number) / 4, min(places, 2))
    if kind in forms.NARROW_INTS:
        least, most = forms.int_range(kind)
        return max(least, 1901 if kind == "IntYear" else -1500) + (number + 1500) % min(
            most - least + 1, 255 if kind == "IntYear" else 3000
        )
    return number if base == "Int" else number > 0


def data(plan: Plan) -> tuple[Data, ...]:
    """The tables of the plan. Equal fields and values give equal tables, so
    that the plans of one hold share them."""

    def table(name: str, sizes: tuple[int, int], pick: Any, **flags: Any) -> Data:
        sources = []
        for source, size in zip("tu", sizes):
            rng = random.Random(f"{name}:{source}")
            sources.append(
                tuple(
                    (key,)
                    + tuple(
                        None
                        if null and rng.random() < 1 / 8
                        else pick(rng, field, kind)
                        for field, kind, null in plan.fields[1:]
                    )
                    for key in range(size)
                )
            )
        return Data(name, sources[0], sources[1], **flags)

    def pooled(rng: random.Random, field: str, kind: str) -> Any:
        return rng.choice(_values(plan, "pool", field, kind))

    def zeros(*signs: float) -> Callable[..., Any]:
        def pick(rng: random.Random, field: str, kind: str) -> Any:
            two = _values(plan, "pool", field, kind)[-2:]
            return rng.choice(signs if kind == "Float" else two)

        return pick

    def extreme(rng: random.Random, field: str, kind: str) -> Any:
        return rng.choice(_values(plan, "edge", field, kind))

    def largest(rng: random.Random, field: str, kind: str) -> Any:
        """Floats whose sums leave the range in every order of the rows."""
        return (
            pooled(rng, field, kind) if kind != "Float" else rng.choice((1e200, 1e308))
        )

    def many(rng: random.Random, field: str, kind: str) -> Any:
        return _many(kind, rng)

    full = table("mixed", (40, 25), pooled)
    tables = [
        table("empty", (0, 0), pooled),
        table("empty u", (12, 0), pooled),
        table("zeros", (14, 10), zeros(-0.0, 0.0)),
        table("zeros, few t", (6, 60), zeros(-0.0, 0.0), explained=True),
        table("negative zeros", (14, 10), zeros(-0.0)),
        full,
        replace(full, name="mixed, keyed", keyed=True, explained=True),
        table("extremes", (24, 16), extreme),
        table("large Floats", (24, 16), largest),
        table("spill", (3000, 600), many, explained=True),
        *(Data(f"row {i}", (r,), (r,), values=True) for i, r in enumerate(_rows(plan))),
    ]
    if _pair(plan):  # each value of the one field beside each of the other
        rows = [(i, *row[1:]) for i, row in enumerate(_rows(plan))]
        few = random.Random("pairs").sample(range(len(rows)), min(len(rows), 40))
        pairs = Data("pairs", tuple(rows), tuple(rows[i] for i in sorted(few)))
        keyed = replace(pairs, name="pairs, keyed", keyed=True, explained=True)
        tables += [pairs, keyed]
    return (*tables, *plan.data)


def _products(plan: Plan) -> tuple[list[str], list[tuple]]:
    """The fields of the form and every combination of their edge values."""
    names = _reads(plan)
    kinds = {name: (kind, null) for name, kind, null in plan.fields}
    choices = [
        _values(plan, "edge", name, kinds[name][0]) + (None,) * kinds[name][1]
        for name in names
    ]
    return names, list(itertools.product(*choices)) if names else []


def _rows(plan: Plan) -> list[tuple]:
    names, products = _products(plan)
    if len(products) > ONE_ROW_TABLES:
        products = random.Random("products").sample(products, ONE_ROW_TABLES)
    rows = []
    for product in products:
        row = {name: _values(plan, "pool", name, k)[-1] for name, k, _ in plan.fields}
        row |= {"id": 1} | dict(zip(names, product))
        rows.append(tuple(row[name] for name, _, _ in plan.fields))
    return rows


def digest(plan: Plan) -> str:
    """Of the programs, the tables, the settings and the rule of sameness."""
    rule = [inspect.getsource(each) for each in RULE]
    failures = _FAILURES, _GUARD, _GUARDS, _RAISED
    values = ALIKE, VALUE_FAILURES, *failures, MAX_ROWS
    fixed = (plan, programs(plan), data(plan), settings(plan), PINS, VALUE_SETTINGS)
    return hashlib.sha256(repr((fixed, rule, values)).encode()).hexdigest()


# ---- compiling, before any database ----


def module_text(plan: Plan, program: Program, target: str) -> str:
    """The program with the shape and the sources that it reads."""
    lines = ["shape Row:", "    row_key = unique(id)"]
    lines += [
        f"    {name}: {re.sub(r'(?<=^Int)\w+|\(\d+\)', '', kind)}{' | None' if null else ''}"
        for name, kind, null in (
            (name, kind.replace("Folded", "Text"), null)
            for name, kind, null in plan.fields
        )
    ]
    lines += [f'source {s}: Row = {target}.table("app.{s}")' for s in ("t", "u")]
    return "\n".join(lines) + "\n" + program.text


def compiled(plan: Plan, program: Program, mode: str, target: str) -> dict[str, Any]:
    """``{"sql": ...}``, or ``{"refused": ...}`` with the codes and reasons. The
    target ``members`` is PostgreSQL's query of them, in the mode that has one,
    or nothing."""
    from pietto import cli
    from pietto.execution import CompileRejected, RequestRejected, compile_query

    if target == "members":
        if program.sql or not program.members:
            return {"sql": program.members} if program.members else {}
        query = replace(program, text=program.members)
        one = compiled(plan, query, mode, "postgres")
        other = next(m for m in MODES if m != mode)
        return one if "sql" in one else compiled(plan, query, other, "postgres")
    if program.sql:
        return {"sql": dict(program.sql)[target]}
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        (root / "main.pietto").write_text(
            module_text(plan, program, target), encoding="utf-8"
        )
        if mode == "single file":
            output = io.StringIO()
            with redirect_stdout(output):
                arguments = ["--dialect", target, "--format", "json"]
                cli.main(["emit-sql", str(root / "main.pietto"), *arguments])
            document = json.loads(output.getvalue())
            sql = [a["sql"] for a in document["artifacts"] if a["name"] == "q"]
        else:
            (root / "pietto.toml").write_text(forms.CONFIGURATION, encoding="utf-8")
            row: Any = SimpleNamespace(fields=plan.fields)
            contract = forms.contract(row, target)
            (root / "contract.json").write_text(contract, encoding="utf-8")
            emission: Any
            try:
                emission = compile_query(
                    root,
                    module="main.pietto",
                    kind="query",
                    name="q",
                    dialect=target,
                    emission_contract="contract.json",
                ).emission
            except CompileRejected as error:
                emission = error.emission
            except RequestRejected as error:  # `emit-sql` may still give the SQL
                return {"refused": [f"compile_query: {error}"]}
            document = json.loads(emission)
            sql = [document["sql"]] if "sql" in document else []
    if sql:
        return {"sql": sql[0]}
    reasons = [f"{d['code']} {d['message']}" for d in document["diagnostics"]]
    for blocker in document.get("blockers", ()):
        detail = (blocker.get("subject") or {}).get("detail")
        reasons.append(f"{blocker['code']} {blocker['reason']}: {detail}")
    for error in document.get("cli_errors", ()):  # of the contract, before any rule
        reasons.append(f"{error['kind']} {error.get('path')}: {error['message']}")
    return {"refused": reasons}


# ---- the rule: which results are the same ----


def normal(value: Any) -> str | None:
    """A value as text, equal where the values are the same: a Float by its
    bits, an exact number, a Bool too, by its amount."""
    if value is None:
        return None
    if isinstance(value, float):
        return "float " + value.hex()
    if isinstance(value, (int, Decimal)):
        text = format(Decimal(value), "f")
        text = text.rstrip("0").rstrip(".") if "." in text else text
        return "0" if text == "-0" else text
    if isinstance(value, datetime):
        return value.isoformat(timespec="microseconds")
    return value.isoformat() if isinstance(value, date) else "'" + str(value)


def _unsigned(value: str | None) -> str | None:
    return "float 0x0.0p+0" if value == "float -0x0.0p+0" else value


def values_named(program: Program, fields: tuple, data: Data) -> dict[str, Any]:
    """The members of a program that has no query of them: every value of the
    fields that it names, as one class."""
    text = program.text + "".join(sql for _, sql in program.sql)
    named = [i for i, (name, _, _) in enumerate(fields) if _names(text, name)]
    rows = [(row[i],) for row in (*data.t, *data.u) for i in named]
    return {"names": ["member"], "rows": rows}


def _names(text: str, name: str) -> bool:
    return bool(re.search(rf"\b{re.escape(name)}\b", text))


def classes(names: Sequence[str], members: dict) -> tuple[list[int], dict]:
    """The columns of a result with ``names`` that tell its classes, and the
    values of each class by those columns, the sign of a zero left out."""
    own = members["names"]
    told = [name for name in own if name != "member" and name in names]
    held: dict[tuple, list] = {}
    for row in members["rows"]:
        key = tuple(_unsigned(normal(row[own.index(name)])) for name in told)
        value = row[own.index("member")]
        held.setdefault(key, []).extend([value] * (value is not None))
    return [names.index(name) for name in told], held


def _exact(values: Sequence[Any]) -> list[Fraction]:
    return [Fraction(v) for v in values if isinstance(v, (int, float, Decimal)) if v]


def order_fails(values: Sequence[Any]) -> bool:
    """Whether it is the order of adding the values that makes a sum too large."""
    exact = _exact(values)
    signs = {value > 0 for value in exact}
    return len(signs) == 2 and sum(map(abs, exact)) > Fraction(sys.float_info.max)


def rounding(values: Sequence[Any]) -> Fraction:
    """How far two sums of the values as Floats, added in different orders, may be
    apart, and two averages with them; 0 where every order gives the same."""
    exact = _exact(values)
    size = sum(map(abs, exact), Fraction())
    # Each partial sum is a multiple of the last bit that any value has.
    last = [Fraction(v.numerator & -v.numerator, v.denominator) for v in exact]
    if size <= 2**53 * min(last, default=0):
        return Fraction()
    return len(exact) * size / 2**52  # each of both adds rounds by 2**-53 of `size`


def near(one: str | None, other: str | None, most: Fraction) -> bool:
    """Whether two values as ``normal`` writes them are the same, or Floats that
    differ by at most ``most``. The two zeros differ, and not by rounding."""
    if one == other:
        return True
    if not all(value and value.startswith("float ") for value in (one, other)):
        return False
    first, second = (float.fromhex(str(value)[6:]) for value in (one, other))
    return 0 < abs(first - second) <= most


def rounded(program: Program, one: list, other: list, told: list, held: dict) -> bool:
    """Whether two results, each as ``canonical`` gives it, are the same but for
    the ``sums`` of classes whose members another order rounds otherwise. Where a
    sum leads the order, sums so near may change places."""
    classes = held.items() if program.sums else ()
    spread = {key: rounding(values) for key, values in classes}

    def bound(row: tuple) -> Fraction:
        return spread.get(tuple(_unsigned(row[i]) for i in told), Fraction())

    def matched(row: tuple, peer: tuple) -> bool:
        most = bound(row)
        return all(
            near(value, shown, most) if i in program.sums else value == shown
            for i, (value, shown) in enumerate(zip(row, peer))
        )

    def place(row: tuple) -> tuple:
        """By the other columns, then by the sums as numbers."""
        rest = [value for i, value in enumerate(row) if i not in program.sums]
        sums = [str(row[i]) for i in program.sums]
        floats = [float.fromhex(v[6:]) if v[:6] == "float " else 0.0 for v in sums]
        return repr(rest), floats, sums

    pairs = zip(sorted(one, key=place), sorted(other, key=place))
    if len(one) != len(other) or not all(matched(*pair) for pair in pairs):
        return False
    key = program.null_key

    def tied(row: tuple, peer: tuple) -> bool:
        """Whether the rows may stand in each other's place."""
        if key is None or key not in program.sums:
            return False
        most = max(bound(row), bound(peer))
        return bool(most) and row[key] is not None and near(row[key], peer[key], most)

    return not program.ordered or all(
        matched(row, peer) or tied(row, peer) for row, peer in zip(one, other)
    )


def canonical(
    program: Program, rows: Sequence[Sequence[Any]], signed: bool = True
) -> list:
    """The rows as far as the program promises them. NULL has the target's
    place in an order, so the rows whose leading key is NULL go last. Without
    ``signed`` a zero has no sign."""
    written = normal if signed else lambda value: _unsigned(normal(value))
    result = [tuple(map(written, row)) for row in rows]
    if not program.ordered:
        return sorted(result, key=repr)
    key = program.null_key
    if key is not None:
        result.sort(key=lambda row: row[key] is None)
    return result


def wrong_zero(program: Program, rows: Sequence[Sequence[Any]]) -> bool:
    """Whether a merged column shows -0.0, where it shows 0.0 for either zero.
    ``merged`` may name more columns than the rows have."""
    merged = (normal(row[i]) for row in rows for i in program.merged if i < len(row))
    return "float -0x0.0p+0" in merged


def difference(program: Program, one: dict, other: dict) -> str:
    """How two observations, ``{"rows": ...}`` or ``{"fails": kind}``, differ,
    or nothing: the first is PostgreSQL's, with its ``names`` and ``members``."""
    failures = one.get("fails"), other.get("fails")
    for own in _SERVERS_OWN:
        if own in failures:
            return f"not judged: {own}"
    members = one.get("members") or {"names": ["member"], "rows": ()}
    told, held = classes(one.get("names", members["names"]), members)
    if any(failures):
        if all(failures):
            return "" if failures[0] == failures[1] else "fails in another way"
        if set(failures) & set(VALUE_FAILURES):
            if program.lazy:
                return "left to the plan"
            if program.sums and any(map(order_fails, held.values())):
                return "left to the row order"
        return f"MySQL alone {'fails' if failures[1] else 'returns'}"
    loose = replace(program, ordered=False)
    if not any(wrong_zero(program, side["rows"]) for side in (one, other)):
        rows = [canonical(program, side["rows"]) for side in (one, other)]
        if rows[0] == rows[1]:
            return ""
        if rounded(program, rows[0], rows[1], told, held):
            return "same within rounding"
        if rounded(loose, rows[0], rows[1], told, held):
            return "order"
    bare = [canonical(loose, side["rows"], signed=False) for side in (one, other)]
    return "zero sign" if rounded(loose, bare[0], bare[1], told, held) else "rows"


# PostgreSQL's SQLSTATE and MySQL's error number of each kind of failure.
_FAILURES = {
    "22003": "out of range",
    "22012": "division by zero",
    "21000": "more than one row",
    "22008": "datetime out of range",
    "54000": "too long",
    "57014": "timeout",
    "53100": "no room",
    "53200": "no room",
    "1690": "out of range",
    "1242": "more than one row",
    "1441": "datetime out of range",
    "3024": "timeout",
    "1021": "no room",
    "1030": "no room",
    "1114": "no room",
}
# The failures of a server that has too little time, disk or memory for the
# statement: they say nothing about it.
_SERVERS_OWN = ("timeout", "no room")
# The failures of computing a value, which a plan that leaves the value
# uncomputed does not have. Any other is the statement's own.
VALUE_FAILURES = tuple(sorted({*_FAILURES.values()} - {*_SERVERS_OWN} | {"too long"}))
# What Pietto's own SQL fails with (rust/crates/pietto-sql/src/sql/failures.rs).
# A guard on MySQL is ``9223372036854775807 + k``, and ``k`` tells why; 1 and 3
# stand for a value out of range. The error then quotes the guard alone: one that
# quotes more is of a result round the guard, which did not fail. The others
# have a text of their own.
_GUARD = (
    r"'\((?:cast\(9223372036854775807 as signed\)|9223372036854775807)"
    r" \+ (?:cast\((\d) as signed\)|(\d))\)'"
)
_GUARDS = (
    dict.fromkeys("245", "division by zero")
    | dict.fromkeys("67", "datetime out of range")
    | {"8": "too long"}
)
_RAISED = {
    "Pietto Date out of range": "datetime out of range",
    "Pietto Timestamp out of range": "datetime out of range",
    "'(9223372036854775801 + ((": "datetime out of range",
    "Pietto Duration overflow": "out of range",
    "Pietto Duration division by zero": "division by zero",
    "'(1 + ~(": "division by zero",
    "'(1 + <cache>(~(": "division by zero",
    "'(8939359512055275808 ": "datetime out of range",
    "'(9223372036851488626 ": "datetime out of range",
    "Pietto Instant out of range": "datetime out of range",
    "'(8939359512055275807 ": "datetime out of range",
    "Pietto local time missing": "local time missing",
    "+ cast(10 as signed))'": "local time missing",
    "Pietto local time duplicate": "local time duplicate",
    "+ cast(11 as signed))'": "local time duplicate",
    "Pietto lpad result limit": "too long",
}
MAX_ROWS = 5_000  # of one result of PostgreSQL; a larger one is not judged


# The outcomes of a cell that are no difference between the engines, and those
# of them that judged nothing.
UNJUDGED = (
    "left to the plan",
    "left to the row order",
    *(f"not judged: {own}" for own in _SERVERS_OWN),
)
ALIKE = ("same", "same within rounding", "both fail", *UNJUDGED)


def failure(code: Any, message: str) -> str:
    """The kind of a failure, which both targets must share."""
    for text, kind in _RAISED.items():
        if text in message:
            return kind
    kind = _FAILURES.get(str(code), f"error {code}")
    guard = re.search(_GUARD, message) if code == 1690 else None
    return _GUARDS.get(guard[1] or guard[2], kind) if guard else kind


# What decides a cell: the digest covers the text of each.
RULE = (
    judges,
    fixed,
    applies,
    normal,
    _unsigned,
    values_named,
    _names,
    classes,
    _exact,
    order_fails,
    rounding,
    near,
    rounded,
    canonical,
    wrong_zero,
    difference,
    failure,
)


def steps(tree: str) -> set[str]:
    """The kinds of the steps of a plan that MySQL's EXPLAIN shows as a tree,
    without the names, the conditions and the costs."""
    found = set()
    for line in tree.splitlines():
        text = re.split(r"  \(|: ", line.strip().removeprefix("-> "))[0]
        text = re.sub(r"<subquery\d+>", "<subquery>", text)
        text = re.sub(r" on (?!<subquery>).*| using (?!temporary).*", "", text)
        text = re.sub(r"join \(.*", "join", text)
        text = re.sub(r"^Remove duplicate .* rows", "Remove duplicate rows", text)
        found.add(re.sub(r"#\d+ ", "", text))
    return found


# ---- prepare, and the report ----


def load(path: Path) -> Plan:
    return runpy.run_path(str(path))["PLAN"]


def stamp() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def _holds(kind: str, value: Any) -> bool:
    """Whether a column of the kind gives the value back as it is."""
    if type(value) is not type((EDGE.get(kind) or EDGE[type_of(kind)])[0]):
        return False  # an Int among Floats, a Bool among Ints
    if isinstance(value, str):
        return "\0" not in value and len(value) <= (_length(kind) or len(value))
    if isinstance(value, float):
        return math.isfinite(value)
    sizes = [int(size) for size in re.findall(r"\d+", kind)]
    if isinstance(value, Decimal):
        if not value.is_finite():
            return False
        # A Fraction, since a Decimal computes with 28 digits.
        units = abs(Fraction(value)) * 10 ** sizes[1]
        return units.denominator == 1 and units < 10 ** sizes[0]
    if kind.startswith("Int"):
        least, most = forms.int_range(kind)
        return least <= value <= most and (kind != "IntYear" or not 0 < value < 1901)
    if isinstance(value, datetime) and sizes:  # the digits of its seconds
        return value.tzinfo is None and value.microsecond % 10 ** (6 - sizes[0]) == 0
    return getattr(value, "tzinfo", None) is None


def checked(plan: Plan) -> tuple[Program, ...]:
    """The programs of a plan without a mistake that would show in the hold
    alone, or nowhere."""
    fields = {name for name, _, _ in plan.fields}
    unknown = ({*plan.edge, *plan.pool} | {*_reads(plan)}) - fields
    if unknown:
        raise ValueError(f"{plan.form}: no such field: {sorted(unknown)}")
    held = programs(plan)
    if not held:
        raise ValueError(f"{plan.form}: neither an expression nor programs")
    for program in held:
        columns = program.merged, program.sums
        if not all(
            isinstance(one, tuple) and min(one, default=0) >= 0 for one in columns
        ):
            raise ValueError(
                f"{plan.form}: `merged` and `sums` are tuples of columns, from 0"
            )
    given = [
        (field, value)
        for field in plan.fields
        for own in (plan.edge, plan.pool)
        for value in own.get(field[0], ())  # not every table draws each of them
    ]
    for each in data(plan):
        for row in (*each.t, *each.u):
            given += zip(plan.fields, row, strict=True)
    for (name, kind, null), value in given:
        if not (null if value is None else _holds(kind, value)):
            shown = f"{value!r:.60}"
            raise ValueError(f"{plan.form}: {name}, {kind}, cannot hold {shown}")
    return held


def prepare(files: Sequence[Path], directory: Path) -> dict[str, Any]:
    """Fix the plans' digests and compile their programs into ``directory``."""
    from pietto import _native

    plans = [load(path) for path in files]
    merged_settings(plans)
    keys, jobs = [], []
    for index, plan in enumerate(plans):
        for number, program in enumerate(checked(plan)):
            for mode in ("SQL",) if program.sql else MODES:
                keys.append((index, number, mode))
                jobs += [(plan, program, mode, target) for target in TARGETS]
                jobs.append((plan, program, mode, "members"))
    directory.mkdir(mode=0o700)
    report = {
        "status": "PREPARED",
        "compiler": _native.code_identity(),
        "holds": [],
        "plans": [
            {
                "file": str(path.resolve()),
                "form": plan.form,
                "digest": digest(plan),
                "fixed": stamp(),
                "done": [],
                "cells": [],
                "steps": {},
                "written": {},
                "judged": [],
                "differences": [],
                "examples": [],
                "not judged": [],
            }
            for path, plan in zip(files, plans)
        ],
    }
    spawn = multiprocessing.get_context("spawn")
    with spawn.Pool(min(8, multiprocessing.cpu_count())) as pool:
        results = pool.starmap(compiled, jobs, chunksize=6)
    statements = []
    for i, key in enumerate(keys):
        *both, members = results[3 * i : 3 * i + 3]
        sql: dict[str, dict] = dict(zip(TARGETS, both))
        if "sql" in members:
            sql["members"] = members
        elif members and all("sql" in one for one in both):
            clause = jobs[3 * i][1].clause
            raise ValueError(f"no query of the members at {clause!r}: {members}")
        statements.append([*key, sql])
    text = json.dumps(statements, indent=1)
    (directory / "statements.json").write_text(text, encoding="utf-8")
    report["statements"] = hashlib.sha256(text.encode()).hexdigest()
    (directory / "report.json").write_text(json.dumps(report), encoding="utf-8")
    return report


def refusals(directory: Path) -> list[tuple[str, int]]:
    """For each plan a line with its digest, its form and how many statements
    each target refuses; and the number of statements that both have."""
    report = json.loads((directory / "report.json").read_text(encoding="utf-8"))
    sent = json.loads((directory / "statements.json").read_text(encoding="utf-8"))
    lines = []
    for index, record in enumerate(report["plans"]):
        mine = [sql for i, _, _, sql in sent if i == index]
        refused = {t: sum("sql" not in sql[t] for sql in mine) for t in TARGETS}
        both = sum(all("sql" in sql[t] for t in TARGETS) for sql in mine)
        counts = ", ".join(f"{t} refuses {n}" for t, n in refused.items())
        line = f"{record['digest']} {record['form']}: {len(mine)} statements, {counts}"
        lines.append((line, both))
    return lines


def opened(directory: Path) -> tuple[dict, list[Plan], list[tuple]]:
    """The report, the plans and the statements both targets have, each as
    (index of the plan, program, mode, SQL by target and of the members)."""
    report = json.loads((directory / "report.json").read_text(encoding="utf-8"))
    text = (directory / "statements.json").read_text(encoding="utf-8")
    if hashlib.sha256(text.encode()).hexdigest() != report["statements"]:
        raise ValueError("the statements changed after `prepare`")
    plans, held = [], []
    for record in report["plans"]:
        plans.append(load(Path(record["file"])))
        held.append(programs(plans[-1]))
        if digest(plans[-1]) != record["digest"]:
            raise ValueError(f"{record['file']} changed after its digest was fixed")
    statements = [
        (plan, held[plan][number], mode, {t: one["sql"] for t, one in sql.items()})
        for plan, number, mode, sql in json.loads(text)
        if all("sql" in one for one in sql.values())
    ]
    return report, plans, statements


def shrunk(
    rows: tuple[tuple, tuple],
    optional: Sequence[int],
    shows: Callable[[tuple, tuple], bool],
    over: Callable[[], bool],
) -> tuple[tuple, tuple]:
    """The rows of ``t`` and ``u`` without those, and without the values of the
    ``optional`` columns, that the difference does not need, until ``over``."""
    size = max(map(len, rows))
    while size and not over():
        for side in (0, 1):
            first = 0
            while first < len(rows[side]) and not over():
                fewer = list(rows)
                fewer[side] = rows[side][:first] + rows[side][first + size :]
                if shows(*fewer):
                    rows = fewer[0], fewer[1]
                else:
                    first += size
        size //= 2
    for column in optional:
        bare = tuple(
            tuple((*row[:column], None, *row[column + 1 :]) for row in side)
            for side in rows
        )
        if not over() and shows(*bare):
            rows = bare[0], bare[1]
    return rows


def _shown(value: str | None) -> str:
    """A value of an example, its long runs of one character counted."""
    text = "NULL" if value is None else value
    text += "'" * text.startswith("'")
    if text.startswith("float "):
        return repr(float.fromhex(text[6:]))
    return re.sub(r"(.)\1{20,}", lambda run: f"<{len(run[0])} x {run[1]}>", text)


def _rows_text(rows: Sequence[Sequence[str | None]]) -> str:
    shown = ["(" + ", ".join(map(_shown, row)) + ")" for row in rows[:12]]
    return ", ".join(shown) + (f", ... {len(rows)} rows" if len(rows) > 12 else "")


def _place(clause: str, beside: str, mode: str = "") -> str:
    where = clause + f" beside {beside}" * bool(beside)
    return where + f", {mode}" * bool(mode)


def _uncovered(plan: Plan, record: dict, sent: list) -> list[str]:
    """What the counts of a plan say nothing about. ``sent`` has the number of
    the program, the mode and the SQL of each statement."""
    lines = []
    refused: dict[tuple, list[str]] = {}
    held, left = written(plan)
    for number, mode, sql in sent:
        for target in TARGETS:
            if "refused" in sql[target]:
                reason = "; ".join(sql[target]["refused"])[:200]
                place = _place(held[number].clause, held[number].beside)
                refused.setdefault((mode, target, reason), []).append(place)
                break
    for (mode, target, reason), where in sorted(refused.items()):
        lines.append(f"{mode}, {target} refuses ({reason}): {', '.join(where)}")
    for beside, where in left.items():
        lines.append(f"never written beside {beside}: {', '.join(where)}")
    outcomes: dict[tuple, set] = {}
    unjudged: dict[tuple[str, str], list[str]] = {}
    for *where, setting, outcome, count in record["cells"]:
        if outcome in UNJUDGED:
            places = unjudged.setdefault((outcome, setting), [])
            places.append(f"{_place(*where)} {count}")
        elif not outcome.startswith("warning "):
            outcomes.setdefault(tuple(where), set()).add(outcome)
    lines += [
        f"both engines always fail: {_place(*where)}"
        for where, seen in sorted(outcomes.items())
        if seen == {"both fail"}
    ]
    for (outcome, setting), places in unjudged.items():
        lines.append(f"{outcome}, setting {setting}: {'; '.join(places)}")
    for *where, name, why in record["not judged"]:
        lines.append(f"PostgreSQL, {why}: {_place(*where)}, {name}")
    fields, products = _products(plan)
    if len(products) > ONE_ROW_TABLES:
        some = len(products) - ONE_ROW_TABLES
        lines.append(f"{some} of {len(products)} products of the values of {fields}")
    if products:
        lines.append(
            f"the one-row tables beside a neighbour, or under another setting than"
            f" {' and '.join(VALUE_SETTINGS)}"
        )
    missing = [name for name in settings(plan) if name not in record["done"]]
    if missing:
        lines.append(f"settings not run: {'; '.join(missing)}")
    runs = [one for one in sent if all("sql" in one[2][t] for t in TARGETS)]
    for name in record["done"]:
        values = settings(plan)[name]
        out = [
            _place(held[number].clause, held[number].beside, mode)
            for number, mode, sql in runs
            if not applies(sql["mysql"]["sql"], values)
        ]
        if out:
            which = "every statement" if len(out) == len(runs) else "; ".join(out)
            lines.append(f"{name}, a switch that the statement does not fix: {which}")
        step = STEPS.get(name.removeprefix("MEMORY, "))
        if step and not any(step in taken for taken in record["steps"].get(name, ())):
            lines.append(f"{name}: no plan had the step '{step}'")
        wrote, asked = record["written"].get(name, (0, 0))
        if name in MEASURED and not wrote:
            lines.append(f"{name}: {MEASURED[name]} is 0 in all of {asked} runs")
    if plan.expression:
        lines.append(f"never written by the template: {', '.join(UNWRITTEN)}")
    kinds = {name: type_of(kind) for name, kind, _ in plan.fields}
    if (
        plan.kind != "scalar"
        and not _reduced(plan)
        and re.search(r"\b(min|max|sum|avg)\(", plan.expression)
        and "Float" in (plan.type, *map(kinds.get, _reads(plan)))
    ):
        lines.append(
            "no class for a form that computes with a min, max, sum or avg of"
            " Floats: each sign of a zero and each rounding counts as a difference;"
            " programs of the plan's own can name `merged`, `sums` and `members`"
        )
    return lines


def _silent(plan: Plan, record: dict, sent: list) -> list[str]:
    """The statements of both targets that no table with rows judged."""
    held = programs(plan)
    return [
        _place(held[number].clause, held[number].beside, mode)
        for at, number, mode, sql in sent
        if at is not None and at not in record["judged"]
    ]


def summary(directory: Path) -> tuple[str, bool]:
    """The report as text, and whether every plan is complete, unchanged and
    without a difference, a crash and a statement that no cell judged."""
    report = json.loads((directory / "report.json").read_text(encoding="utf-8"))
    sent = json.loads((directory / "statements.json").read_text(encoding="utf-8"))
    good = report["status"] == "COMPLETE"
    lines = [f"status {report['status']}, compiler {report['compiler']}"]
    for hold in report["holds"]:
        spent = ", ".join(f"{k} {v}" for k, v in hold["seconds"].items())
        lines.append(f"hold of {hold['started']}, seconds: {spent}")
        lines += [f"  {problem}" for problem in hold["problems"]]
        if "crash" in hold:
            lines.append(f"  A SERVER CRASHED: {hold['crash']}")
            good = False
    for target, ended in report.get("cleanup", {}).items():  # of the last hold
        if ended != "success":
            lines.append(f"  the cleanup of {target}: {ended}")
    at = itertools.count()  # a statement's number in the hold
    numbered = [
        (next(at) if all("sql" in sql[t] for t in TARGETS) else None, *one, sql)
        for *one, sql in sent
    ]
    for index, record in enumerate(report["plans"]):
        plan = load(Path(record["file"]))
        same = digest(plan) == record["digest"]
        lines += [
            "",
            f"== {record['form']}",
            f"plan {record['digest']}, {record['fixed']}",
        ]
        if not same:
            lines.append("THE PLAN CHANGED AFTER ITS DIGEST WAS FIXED")
        outcomes: Counter = Counter()
        counts: dict[str, Counter] = {}
        shapes: Counter = Counter()
        for *where, outcome, count in record["cells"]:
            if outcome.startswith("warning "):
                counts.setdefault("warnings", Counter())[outcome] += count
                continue
            outcomes[outcome] += count
            if outcome not in ALIKE:
                shapes[*where[:3], outcome] += count
            for kind, name in zip(("clause", "beside", "mode", "setting"), where):
                counter = counts.setdefault(kind, Counter())
                counter[name or "alone"] += count
                if outcome not in ALIKE:
                    counter[name or "alone", "differ"] += count
        lines.append(f"cells {outcomes.total()}: " + json.dumps(outcomes))
        for kind, counter in counts.items():
            names = [name for name in counter if isinstance(name, str)]
            shown = [
                f"{name} {counter[name]}"
                + (
                    f" ({counter[name, 'differ']} differ)"
                    * bool(counter[name, "differ"])
                )
                for name in names
            ]
            lines.append(f"by {kind}: " + "; ".join(shown))
        shown = [
            f"{name} {wrote} of {asked}"
            for name, (wrote, asked) in record["written"].items()
        ]
        lines.append(
            "runs over many rows that wrote a temporary table to disk, or for"
            f" small buffers merged a sort: {'; '.join(shown)}"
        )
        taken: Counter = Counter()
        for counted in record["steps"].values():
            taken.update(counted)
        shown = [f"{step} {count}" for step, count in taken.most_common()]
        lines.append("steps of MySQL's plans: " + "; ".join(shown))
        lines.append(f"differences: {len(record['differences'])}")
        for one in record["examples"]:
            where = _place(one["clause"], one["beside"], one["mode"])
            lines += [
                f"-- {one['words']}: {where}, setting {one['setting']},"
                f" from the data {one['data']}"
            ]
            if not one["again"]:
                lines.append("   IT DID NOT SHOW AGAIN ON THESE ROWS ALONE")
            lines += [f"   {line}" for line in one["program"].splitlines()]
            lines += [f"   {t}: {' '.join(one['sql'][t].split())}" for t in TARGETS]
            lines.append(f"   columns ({', '.join(one['fields'])})")
            lines += [f"   {name}: {_rows_text(one[name])}" for name in "tu"]
            for target, result in one["results"].items():
                text = result if isinstance(result, str) else _rows_text(result)
                lines.append(f"   {target} gives {text or 'no rows'}")
            shapes.pop((one["clause"], one["beside"], one["mode"], one["words"]), None)
        for (*where, outcome), count in shapes.items():
            lines.append(f"-- no example: {outcome}: {_place(*where)}, {count} cells")
        if same:  # the numbers of the statements are those of its programs
            mine = [(n, *one) for n, i, *one in numbered if i == index]
            silent = _silent(plan, record, mine)
            if silent and record["done"]:
                lines.append(f"NOTHING WAS JUDGED: {'; '.join(silent)}")
            if record["done"] and not record["judged"]:
                lines.append("NO CELL OF THE PLAN WAS JUDGED")
            good = good and not silent and bool(record["judged"])
            lines.append("not covered:")
            rest = _uncovered(plan, record, [one for _, *one in mine])
            lines += [f"  {line}" for line in rest]
        good = good and same and not record["differences"]
    return "\n".join(lines) + "\n", good


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("step", choices=("prepare", "run", "report"))
    parser.add_argument("plans", nargs="*", type=Path)
    parser.add_argument("--directory", type=Path, required=True)
    args = parser.parse_args(argv)
    if (args.step == "prepare") != bool(args.plans):
        parser.error("`prepare` alone takes plan files, at least one")
    if args.step == "prepare":
        prepare(args.plans, args.directory)
        counted = refusals(args.directory)
        for line, both in counted:
            print(line + "; NOTHING IS LEFT TO COMPARE" * (not both))
        return 0 if all(both for _, both in counted) else 1
    if args.step == "run":
        from _pietto_harness_generated_forms_differential import hold

        hold(args.directory)
    text, good = summary(args.directory)
    print(text, end="")
    return 0 if good else 1


if __name__ == "__main__":  # the plan files import this module by its name
    from _pietto_harness_generated_forms_plan import main as imported

    raise SystemExit(imported())
