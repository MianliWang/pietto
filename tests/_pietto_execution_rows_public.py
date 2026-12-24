"""Public-entry port of the Phase68 S05 row cells and the S06 source cases.

S05 (`_pietto_execution_rows_probe`) and S06 (`_pietto_execution_source_assurance_probe`)
read their cases through the private execution layer of a checkout. This port
reads the same cases, on the same S06 retained-source fixture, through the
public entries of an installed Pietto only: one owned container per target,
then one fresh `-I -B` worker per target in the given environment that
compiles each case with `pietto.execution.compile_query` and reads it on every
route of the target with `execute`. `judge` holds the facts to the independent
literal oracles of S05/S06; given two runs (two installs) it also compares
their facts. Facts only a private layer can see are not judged; `PYTHON_ONLY`
names each with its proposed public replacement. An explicit command, never
run by pytest:

    PY tests/_pietto_execution_rows_public.py run --directory NEW --python INSTALLED_PY
    PY tests/_pietto_execution_rows_public.py judge RUN [RUN]
"""

from __future__ import annotations

import argparse
import importlib
from collections import Counter
from datetime import date, datetime, time as clock
from decimal import Decimal
import json
import os
from pathlib import Path
import re
import sys
from typing import Any
from uuid import UUID

ROOT = Path(__file__).resolve().parents[1]
FORMAT = "pietto.execution-rows-public.v1"
ROUTES = {"postgres": ("postgres_rows", "postgres_adbc"), "mysql": ("mysql_rows",)}
POLICY = {"preserve_literals": "preserve", "bind_safe_literals": "bind-safe"}
WORKER_SECONDS = 3600
LIMIT_SECONDS = 120
# S06's literal R2 values (`_pietto_execution_source_assurance_check`).
BIG = 9007199254740993
DEFAULT = 9007199254740995
THIRD = float.fromhex("0x1.5555555555555p-2")
TWO_THIRDS = float.fromhex("0x1.5555555555555p-1")
SEVEN_TYPES = (
    "timestamp[us]",
    "timestamp[us]",
    "extension<arrow.uuid>",
    "extension<arrow.uuid>",
    "int32",
    "bool",
    "double",
    "string",
)
WIDTHS = {
    "pg_int2": "int16",
    "pg_int4": "int32",
    "pg_int8": "int64",
    "my_smallint": "int16",
    "my_int": "int32",
    "my_bigint": "int64",
    "my_signed_int": "int64",
}
TERMINAL = ("EOF", "COMMIT_ACK", "COMPLETE")
# Each route's own normal cleanup term (0.2.3 `project_job_publication.CLEAN`).
CLEAN = {
    "postgres_rows": "CLOSED",
    "postgres_adbc": "LOCAL_CLOSED_REMOTE_UNOBSERVED",
    "mysql_rows": "LOCAL_CLOSED_REMOTE_UNOBSERVED",
}
# Facts the original probes judged on private objects, not judged here, each
# with the public or wire fact proposed in its place (lead rules, R-W9-57).
PYTHON_ONLY = {
    "submissions": "the SQL and arguments handed to psycopg/ADBC/mysql-connector; "
    "proposed: the public emission's `sql` (judged for the seven cells) and the "
    "rows against the independent oracle",
    "context": "the session's user, isolation, read-only, encoding and search_path "
    "read through the route's own connection; proposed: l3probepg's and "
    "l3probemy's server-table witnesses of the same session",
    "metadata": "wire type OIDs (PostgreSQL) and column type codes/flags (MySQL) "
    "seen by the Python driver; proposed: the Arrow schema of every batch "
    "against the contract's storage kinds (judged)",
    "native_calls": "mysql-connector prepare/execute/fetch/close calls and the ADBC "
    "execute/_bind calls; proposed: the outcome terminals (judged) and "
    "l3probemy's COM_STMT_EXECUTE server witness",
    "raw": "the driver's raw values before the consumer; proposed: the delivered "
    "values against the oracle (judged)",
    "origins": "the `pietto._project` modules a worker loaded and their files; "
    "proposed: the installed distribution's RECORD",
    "bound": "S05 bound_cases (private `bind_values` of a template); proposed: the "
    "public `parameters=` cells of the joint acceptance and api_probe",
    "nested": "S05 nested_cases (S10 Collect on postgres_rows); covered by the "
    "engine cells `exec/postgres_*/collect-*`",
    "requirements": "S06 retained-source requirements, refinement and enumeration "
    "objects; proposed: the joint acceptance's public R2 save/recover steps",
}


# -- values ------------------------------------------------------------------


def encode(value: Any) -> Any:
    """One delivered or expected scalar as exact JSON."""
    if value is None:
        return None
    if type(value) is bool:
        return ["bool", value]
    if type(value) is int:
        return ["int", str(value)]
    if type(value) is float:
        return ["float", value.hex()]
    if type(value) is str:
        return ["text", value]
    if type(value) is bytes:
        return ["bytes", value.hex()]
    if isinstance(value, Decimal):
        # Exact value; the scale is the Arrow type's, judged with the schema.
        return ["decimal", *map(str, value.as_integer_ratio())]
    if isinstance(value, UUID):
        return ["uuid", value.hex]
    if isinstance(value, (datetime, date, clock)):
        return [type(value).__name__, value.isoformat()]
    return ["unregistered", type(value).__name__, repr(value)]


def oracle_python(rows: Any, columns: list[dict]) -> list[list[Any]]:
    """S05's `oracle_values`, to Python values (independent fixture notation)."""
    converted = []
    for row in rows:
        values: list[Any] = []
        for value, column in zip(row, columns, strict=True):
            kind = column["logical_type"]["name"]
            if value["kind"] == "null":
                decoded = None
            elif kind == "Bool":
                raw = value["value"]
                if raw not in (True, False, "0", "1"):
                    raise ValueError("oracle Bool")
                decoded = raw is True or raw == "1"
            elif value["kind"] == "int":
                decoded = int(value["value"])
            elif value["kind"] == "float":
                decoded = float.fromhex(value["value"])
            elif value["kind"] == "decimal":
                decoded = Decimal(value["value"])
            elif kind == "UUID":
                decoded = UUID(hex=value["value"])
            else:
                decoded = value["value"]
            values.append(decoded)
        converted.append(values)
    return converted


# -- cases -------------------------------------------------------------------


def seven(target: str, precision: int, state: str) -> tuple[dict, str, str]:
    """S05 `seven_artifact`'s source and contract."""
    import _pietto_results_product as product

    source = product.temporal_source(target, mixed=True, all_nullable=True)
    contract = json.loads(product.temporal_input(target, mixed=True, all_nullable=True))
    contract["sources"][0]["relation"]["name"] = f"p68seven{precision}_{state}"
    contract["environment"].append(
        dict(
            key="identifier_case",
            scope="statement",
            value="quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        )
    )
    if precision == 65:
        source = source.replace("Decimal(39, 4)", "Decimal(65, 30)")
        for part in ("storage", "domain"):
            contract["sources"][0]["fields"][8]["representation"][part].update(
                precision=65, scale=30
            )
    return {"main.pietto": source}, json.dumps(contract), "preserve_literals"


def _mysql_uuid_window(variant: str) -> tuple[dict, str, str]:
    """A direct UUID and its window values have different MySQL wire types."""
    import _pietto_results_product as product

    contract = json.loads(product.temporal_input("mysql"))
    contract["environment"].append(
        dict(key="identifier_case", scope="statement", value="lower_case_table_names=0")
    )
    source = contract["sources"][0]
    source["fields"] = source["fields"][2:]
    for index, field in enumerate(source["fields"]):
        field["ordinal"] = index
    header = """shape Row:
    identifier: UUID
    optional_identifier: UUID | None
source rows: Row = mysql.table("rows")
"""
    mixed = """query result:
    from rows
    select:
        identifier
        prev = lag(optional_identifier) window(order by identifier)
        following = lead(identifier) window(order by identifier)
        first_id = first_value(identifier) window(order by identifier)
        last_id = last_value(identifier) window(order by identifier)
        second = nth_value(identifier, 2) window(order by identifier)
"""
    forwarded = """table ranked:
    from rows
    select previous = lag(identifier) window(order by identifier)
query result:
    from ranked
    select previous
"""
    # A later join reads the window value through an index of its own.
    joined = """query result:
    let ranked:
        from rows
        select:
            identifier
            previous = lag(identifier) window(order by identifier)
    from ranked
    let other = rows
    inner join other on ranked.previous == other.identifier
    select:
        previous = ranked.previous
        matched = other.identifier
"""
    source["relation"]["name"] = "uuid_wrong" if variant == "varbinary" else "uuid_rows"
    body = {"forwarded": forwarded, "joined": joined}.get(variant, mixed)
    if variant == "parameter":
        contract["environment"].append(
            dict(key="parameter_protocol", scope="statement", value="mysql_prepared")
        )
        body = """query result(wanted: UUID, other: UUID, unset: UUID | None):
    from rows
    where identifier == wanted
    select:
        identifier
        echoed = wanted
        second = other
        empty_uuid = unset
"""
    return {"main.pietto": header + body}, json.dumps(contract), "preserve_literals"


def documents(target: str, variant: str) -> tuple[dict, str, str]:
    """Binary, JSON and UUID columns before and after outer joins."""
    import _pietto_sql_emission as emission

    full = variant.startswith("full_")
    variant = variant.removeprefix("full_")
    source = f"""shape Row:
    id: Int
    raw: Bytes | None
    other: Bytes | None
    doc: Json | None
    ident: UUID | None
source rows: Row = {target}.table("documents")
query result:
"""
    if full:
        column = "ident" if variant == "blob" else "raw"
        source += f"""    let a:
        from rows
        where id > 0 and id < 5
        select id, raw, doc, ident
    let b:
        from rows
        where id > 1 and id < 6
        select id, raw, doc, ident
    from a
    full join b on b.{column} == a.{column}
    select:
        aid = a.id
        araw = a.raw
        adoc = a.doc
        auuid = a.ident
        bid = b.id
        braw = b.raw
        bdoc = b.doc
        buuid = b.ident
"""
    else:
        source += """    from rows
    select:
        id
        raw
        doc
        ident
        absent = doc is None
        missing = raw is None
        same = raw == other
        different = raw != other
    order by id
"""
    pg = target == "postgres"
    contract = json.loads(emission.fixture(target)["contract"])
    contract["environment"].append(
        dict(
            key="identifier_case",
            scope="statement",
            value="quoted_exact" if pg else "lower_case_table_names=0",
        )
    )
    key = emission._int_field(
        target, "id", "id", nullable=False, low=-(1 << 31), high=(1 << 31) - 1, width=32
    )
    binary = dict(kind="pg_bytea" if pg else "my_blob")
    if variant == "varbinary":
        binary = dict(kind="my_varbinary", length=16)
    elif variant == "wide":
        # MySQL holds VARBINARY over 512 bytes as BLOB in a temporary table.
        binary = dict(kind="my_varbinary", length=600)
    json_kind = "pg_" + variant if pg else "my_json"
    fields = [key]
    for name, storage, domain in (
        ("raw", binary, dict(kind="bytes")),
        ("other", binary, dict(kind="bytes")),
        ("doc", dict(kind=json_kind), dict(kind="json")),
        (
            "ident",
            dict(kind="pg_uuid" if pg else "my_uuid_bytes"),
            dict(kind="uuid", encoding="standard_bytes"),
        ),
    ):
        fields.append(
            dict(
                name=name,
                column=name,
                representation=dict(storage=storage, domain=domain, nullable=True),
            )
        )
    contract["sources"] = [
        emission._declared_source(target, "rows", "docs_" + variant, fields)
    ]
    if full:
        contract["environment"].append(
            dict(key="parameter_protocol", scope="statement", value="mysql_prepared")
        )
        return {"main.pietto": source}, json.dumps(contract), "bind_safe_literals"
    return {"main.pietto": source}, json.dumps(contract), "preserve_literals"


# The text values keep their scale independently of Python's Decimal context.
_MAX_AMOUNT = "9" * 13 + "." + "9" * 30
_UNIT = "0." + "0" * 29 + "1"
MYSQL_SUMS = {
    "carry": (16, 0, ("9999999999999999", "1"), "10000000000000000"),
    "negative": (17, 2, ("-999999999999999.99", "-0.01"), "-1000000000000000.00"),
    "cancel": (43, 30, (_MAX_AMOUNT, _UNIT, "-" + _MAX_AMOUNT, None), _UNIT),
    "empty": (43, 30, (), None),
    "null": (16, 2, (None, None), None),
}


# Rows (id, money, whole) of a DECIMAL(12, 2) and a DECIMAL(12, 0). MySQL's hash join
# compares them in DECIMAL(12, 2) and clamps 25000000000 to its largest value, which
# the first table stores and the second does not.
MYSQL_EQUALITIES = {
    "stored": "(1,9999999999.99,25000000000),(2,7.00,7),(3,0.50,1),(4,NULL,NULL)",
    "absent": "(1,1.25,25000000000),(2,7.00,7),(3,0.50,1),(4,NULL,NULL)",
}


def numeric_windows(target: str, variant: str) -> tuple[str, dict]:
    import _pietto_sql_emission as emission

    fixture = emission.aggregate_fixture(target, "X_aggregate_grouped", "hidden")
    contract = json.loads(fixture["contract"])
    fields = contract["sources"][0]["fields"][-3:]
    for field in fields:
        del field["ordinal"]
        field["column"] = field["name"]
        field["representation"]["nullable"] = field["name"] != "rid"
    contract["sources"] = [
        emission._declared_source(target, "rows", "numeric_windows", fields)
    ]
    source = f"""shape Row:
    amount: Decimal(9, 2) | None
    ratio: Float | None
    rid: Int
source rows: Row = {target}.table("numeric_windows")
query result:
    from rows
"""
    if variant == "names":
        # Its text has no declared width.
        return (
            source.removesuffix("    from rows\n")
            + """    let named:
        from rows
        select rid, name = Text(rid)
    from named
    select names = string_agg(name, ",", order by rid desc)
""",
            contract,
        )
    if variant == "left":
        source += """    let peer = rows
    left join peer on rows.rid == peer.rid and rows.rid > 1
    let current = window(partition by rows.rid)
    select:
        rid = rows.rid
        n = count(peer.rid) window current
        low = min(peer.ratio) window current
        high = max(peer.amount) window current
"""
        if target == "postgres":
            source += """        total = sum(peer.amount) window current
        floating = sum(peer.ratio) window current
        mean = avg(peer.ratio) window current
"""
        return source + "    order by rows.rid\n", contract
    source += """    let prior = window(order by rid rows between 2 preceding and 1 preceding)
    select:
        rid
        n = count(amount) window prior
        low = min(ratio) window prior
        high = max(amount) window prior
"""
    if target == "postgres":
        source += """        total = sum(amount) window prior
        floating = sum(ratio) window prior
        mean = avg(ratio) window prior
"""
    return source + "    order by rid\n", contract


_LARGE = "1" + "0" * 308 + ".0"
# The fifth power of 9999999.99 has 45 digits.
_PAST = "amount * amount * amount * amount * amount"
# A Float failure, or a Decimal past its type, on each server: the clauses that
# fail, the SQLSTATE and the detail, None where another failure that the
# statement records has the same SQLSTATE. The rows hold the ratios -1.5, 2.5,
# None, None and 0.0.
FLOAT_FAILURES: dict[str, dict[str, tuple[str, str, str | None]]] = {
    "postgres": {
        "zero": ("select r = 1.0 / ratio", "22012", "float_division_by_zero"),
        "overflow": (
            f"select r = (ratio + {_LARGE}) + {_LARGE}",
            "22003",
            "float_overflow",
        ),
        # A `/` may overflow too.
        "underflow": (
            f"where rid == 1\n    select r = ratio / {_LARGE} / {_LARGE}",
            "22003",
            None,
        ),
        "beside_int": ("select r = 1.0 / ratio, q = rid / rid", "22012", None),
        # The guard of `add_months` names its own failure, whatever stands beside it.
        "beside_months": (
            "select r = ratio + 1.0, d = add_months(date_of(now()), rid * 3000000000)",
            "22007",
            "date_out_of_range",
        ),
        # The view computes `rid` by an Int division.
        "view": ("select r = 1.0 / ratio", "22012", None),
        "decimal": (f"select r = {_PAST}", "22003", "decimal_overflow"),
        "decimal_beside_int": (f"select r = {_PAST}, q = rid + 1", "22003", None),
    },
    "mysql": {
        "zero": ("select r = 1.0 / ratio", "22003", "float_division_by_zero"),
        "underflow": (
            f"where rid == 1\n    select r = ratio / {_LARGE} / {_LARGE}",
            "22003",
            "float_underflow",
        ),
        "beside_int": (
            f"where rid == 1\n    select r = ratio / {_LARGE} / {_LARGE}, q = rid + 1",
            "22003",
            "float_underflow",
        ),
        "decimal": (
            f"select r = {_PAST}, q = rid + 1",
            "22003",
            "decimal_overflow",
        ),
    },
}


def float_division(target: str, variant: str) -> tuple[str, dict]:
    """A quotient by a column with a zero, or by one tested first."""
    source, contract = numeric_windows(target, "ratios")
    body, _, _ = FLOAT_FAILURES[target].get(
        variant, ("select r = 1.0 / ratio if ratio != 0.0 else None", "", None)
    )
    if variant == "view":
        contract["sources"][0]["relation"]["name"] = "numeric_view"
    return source.partition("    let prior")[0] + f"    {body}\n", contract


# `lateral_rows` (kind, part) and the fewer `lateral_parts` (id, size), which MySQL reads first
# and which no small join buffer holds; one kind of three has `lateral_prices` (kind, price).
LATERAL_ROWS = [(i * i % 60, i * 7 % 4000) for i in range(4000)]
LATERAL_PARTS = [(i, i % 9) for i in range(3000)]
LATERAL_PRICES = [(kind, 10 * kind + n) for kind in range(0, 60, 3) for n in range(4)]


def _mysql_lateral_beside_join() -> tuple[str, dict]:
    """How many rows have each lowest price of their kind, which a LATERAL let reads beside
    a hash JOIN that goes to disk."""
    import _pietto_sql_emission as emission

    source = """shape Row:
    kind: Int
    part: Int
shape Part:
    id: Int
    size: Int
shape Price:
    kind: Int
    price: Int
source rows: Row = mysql.table("lateral_rows")
source parts: Part = mysql.table("lateral_parts")
source prices: Price = mysql.table("lateral_prices")
table priced:
    let lowest:
        capture rows
        from prices
        where prices.kind == rows.kind
        select price
        order by price
        limit 1
    from rows
    inner join parts on parts.id == rows.part
    let l = lowest
    left join l on True
    select price = l.price
query result:
    from priced
    group by price
    select price, n = count()
"""
    contract = json.loads(emission.fixture("mysql")["contract"])
    contract["environment"].append(
        dict(
            key="identifier_case",
            scope="statement",
            value="lower_case_table_names=0",
        )
    )
    contract["sources"] = [
        emission._declared_source(
            "mysql",
            name,
            "lateral_" + name,
            [
                emission._int_field("mysql", f, f, nullable=False, low=0, high=4000)
                for f in fields
            ],
        )
        for name, fields in (
            ("rows", ("kind", "part")),
            ("parts", ("id", "size")),
            ("prices", ("kind", "price")),
        )
    ]
    return source, contract


# Statements for which PostgreSQL 18.6 gives other rows and 18.7 these: it loses a test after
# three outer JOINs, or a condition of a table joined with itself on its key. Each table holds
# (id, b, c); PRODUCTS has an index on b.
_OWN_KEY = """    from r
    let other = products
    let kept = products
    inner join other on other.b == r.b
    inner join kept on kept.c == {} and kept.id == other.id
    select first = r.id, second = other.id, third = kept.id
"""
_KEPT = [(i, 499 * i, 499 * i) for i in range(2, 21, 2)]
_REQUESTS = "SELECT i, 499 * i, 0 FROM generate_series(1, 20) i"
_PRODUCTS = (
    "SELECT i, i, CASE WHEN i % 998 = 0 THEN i ELSE i + 1 END"
    " FROM generate_series(1, 10000) i"
)
LOST_TESTS: dict[str, tuple[str, dict[str, str], list[tuple]]] = {
    "first_join": (
        """    from r
    let y = p
    let x = q
    let z = s
    left join y on y.id == r.b and y.b == 5
    left join x on x.id == y.b
    left join z on z.b == x.id
    select first = r.id, second = x.id, third = z.id
""",
        {
            "r": "VALUES (1,1,0), (2,2,0)",
            "p": "VALUES (1,5,0), (2,3,0)",
            "q": "VALUES (3,0,0)",
            "s": "VALUES (50,5,0), (30,3,0)",
        },
        [(1, None, None), (2, None, None)],
    ),
    "second_join": (
        """    from r
    let y = p
    let x = q
    let z = q
    left join y on y.id == r.b
    left join x on x.b == y.b and x.b == 5
    left join z on z.id == x.b
    select first = r.id, second = x.b, third = z.id
""",
        {
            "r": "VALUES (1,3,0), (2,1,0), (3,3,0)",
            "p": "VALUES (1,1,0)",
            "q": "VALUES (1,1,0), (2,2,0), (3,5,0), (4,5,0), (5,3,0)",
        },
        [(1, None, None), (2, None, None), (3, None, None)],
    ),
    "other_read": (
        _OWN_KEY.format("other.b"),
        {"r": _REQUESTS, "products": _PRODUCTS},
        _KEPT,
    ),
    "third_table": (
        _OWN_KEY.format("r.b"),
        {"r": _REQUESTS, "products": _PRODUCTS},
        _KEPT,
    ),
}


def lost_tests(variant: str) -> tuple[str, dict]:
    import _pietto_sql_emission as emission

    body, tables, _ = LOST_TESTS[variant]
    wide = dict(low=-(1 << 63), high=(1 << 63) - 1)
    contract = json.loads(emission.fixture("postgres")["contract"])
    contract["environment"].append(
        dict(key="identifier_case", scope="statement", value="quoted_exact")
    )
    contract["sources"] = [
        emission._declared_source(
            "postgres",
            name,
            f"{variant}_{name}",
            [
                emission._int_field("postgres", field, field, nullable=False, **wide)
                for field in ("id", "b", "c")
            ],
        )
        for name in tables
    ]
    sources = "".join(
        f'source {name}: Row = postgres.table("{variant}_{name}")\n' for name in tables
    )
    return (
        f"shape Row:\n    id: Int\n    b: Int\n    c: Int\n{sources}query result:\n{body}",
        contract,
    )


def case_names(target: str) -> tuple[tuple[str, str], ...]:
    from _pietto_execution_source_assurance_cases import CASES

    divisions = tuple(
        ("float_division", variant) for variant in ("tested", *FLOAT_FAILURES[target])
    )
    if target == "mysql":
        return (
            CASES
            + divisions
            + (("numeric_windows", "prior"), ("numeric_windows", "left"))
            + tuple(
                ("uuid_window", variant)
                for variant in (
                    "mixed",
                    "forwarded",
                    "varbinary",
                    "parameter",
                    "joined",
                )
            )
            + tuple(("decimal_sum", variant) for variant in MYSQL_SUMS)
            + tuple(
                ("decimal_equality", f"{form}_{rows}")
                for form in ("join", "in")
                for rows in MYSQL_EQUALITIES
            )
            + tuple(
                ("analytics", variant)
                for variant in (
                    "mixed",
                    "empty",
                    "window",
                    "navigation",
                    "strings",
                    "strings_bound",
                    "full_bound",
                    "frame_bound",
                    "wide_limits",
                    "wide_high",
                    "wide_low",
                    "spread_grouped",
                    "spread_overflow",
                    "numeric_distinct",
                    "numeric_count",
                    "numeric_frame_bound",
                    "numeric_signed",
                    "numeric_signed_bound",
                    "numeric_sums_bound",
                    "numeric_abs_overflow",
                    "numeric_key_overflow",
                    "numeric_sum_overflow",
                    "numeric_negated_overflow",
                    "narrow_remainder",
                    "computed",
                    "computed_bound",
                )
            )
            + (
                ("calendar", "preserve_literals"),
                ("calendar", "bind_safe_literals"),
                ("limited_shift", "top"),
                ("lateral_beside_join", "top"),
            )
            + (
                ("arithmetic", "preserve_literals"),
                ("arithmetic", "bind_safe_literals"),
                ("rounding", "preserve_literals"),
                ("rounding", "bind_safe_literals"),
                ("documents", "blob"),
                ("documents", "varbinary"),
                ("documents", "full_blob"),
                ("documents", "full_varbinary"),
                ("documents", "full_wide"),
                ("values_only", "top"),
                ("values_only", "empty"),
                ("values_only", "nulls"),
                ("values_only", "derived"),
                ("values_only", "tied_twice"),
            )
        )
    return (
        CASES
        + divisions
        + (
            ("numeric_windows", "prior"),
            ("numeric_windows", "left"),
            ("numeric_windows", "names"),
            ("documents", "json"),
            ("documents", "jsonb"),
            ("fractions", "wide"),
            ("limited_shift", "top"),
        )
        + tuple(("lost_tests", variant) for variant in LOST_TESTS)
    )


def write_cases(
    work: Path, target: str, names: tuple[tuple[str, str], ...]
) -> list[dict[str, Any]]:
    import _pietto_execution_source_assurance_cases as sa
    import _pietto_sql_emission as emission

    cells = []
    for index, (case, variant) in enumerate(names):
        root = work / f"c{index:02d}"
        root.mkdir()
        if case in {"numeric_windows", "float_division"}:
            build = numeric_windows if case == "numeric_windows" else float_division
            source, declaration = build(target, variant)
            files = {"main.pietto": source}
            contract, policy = json.dumps(declaration), "preserve_literals"
        elif case == "lateral_beside_join":
            source, declaration = _mysql_lateral_beside_join()
            files = {"main.pietto": source}
            contract, policy = json.dumps(declaration), "preserve_literals"
        elif case == "fractions":
            source, declaration = emission.fractional_decimal(target, 65, 65)
            files = {"main.pietto": source}
            contract, policy = json.dumps(declaration), "preserve_literals"
        elif case == "lost_tests":
            source, declaration = lost_tests(variant)
            files = {"main.pietto": source}
            contract, policy = json.dumps(declaration), "preserve_literals"
        elif case == "documents":
            files, contract, policy = documents(target, variant)
        elif case == "values_only":
            source, declaration = emission.mysql_values_only(variant)
            files, contract = {"main.pietto": source}, json.dumps(declaration)
            policy = (
                "bind_safe_literals" if variant == "derived" else "preserve_literals"
            )
        elif case == "uuid_window":
            files, contract, policy = _mysql_uuid_window(variant)
        elif case == "calendar":
            policy = variant
            protocol = dict(
                key="parameter_protocol", scope="statement", value="mysql_prepared"
            )
            files, raw = emission.temporal_project(
                root,
                target,
                """    from rows
    where date_of(now()) == date_of(now())
    select:
        first_day = date_trunc("month", d)
        next_month = add_months(d, 1)
        previous = add_months(d, delta)
        minute_start = date_trunc("minute", ts)
        day_start = date_trunc("day", date_trunc("hour", ts))
""",
                fields=(
                    ("d", "Date", True),
                    ("ts", "Timestamp", True),
                    ("delta", "Int", True),
                ),
                entry="query result:",
                environment=(protocol,) if policy == "bind_safe_literals" else (),
            )
            declaration = json.loads(raw)
            declaration["sources"][0]["relation"]["name"] = "calendar_rows"
            contract = json.dumps(declaration)
        elif case == "limited_shift":
            # The next month of the row beyond the limit is no Pietto date.
            files, raw = emission.temporal_project(
                root,
                target,
                """    from rows
    select d, moved = add_months(d, 1)
    order by d
    limit 1
""",
                fields=(("d", "Date", False),),
                entry="query result:",
            )
            declaration = json.loads(raw)
            declaration["sources"][0]["relation"]["name"] = "limited_shifts"
            contract, policy = json.dumps(declaration), "preserve_literals"
        elif case in {"arithmetic", "rounding"}:
            build = (
                emission.mysql_arithmetic
                if case == "arithmetic"
                else emission.mysql_rounding
            )
            source, declaration = build(variant)
            if case == "arithmetic":
                source += """
query minimum:
    from rows
    select signed_minimum = -9223372036854775808, ordinary = -1, rebound = 7
"""
            files = {"main.pietto": source}
            contract, policy = json.dumps(declaration), variant
        elif case == "analytics":
            source, declaration = emission.mysql_analytics(variant)
            if variant == "narrow_remainder":  # a zero divisor fails: test it
                source = source.replace(
                    "% (qty - qty)\n", "% (qty - qty) if qty - qty != 0 else None\n"
                )
            files = {"main.pietto": source}
            contract = json.dumps(declaration)
            policy = (
                "bind_safe_literals"
                if variant.endswith("_bound")
                else "preserve_literals"
            )
        elif case == "decimal_sum":
            precision, scale, _, _ = MYSQL_SUMS[variant]
            source, declaration = emission.mysql_decimal_sum(
                precision,
                scale,
                nullable=variant != "carry",
                relation="amount_" + variant,
            )
            files = {"main.pietto": source}
            contract, policy = json.dumps(declaration), "preserve_literals"
        elif case == "decimal_equality":
            source, declaration = emission.mysql_equality(variant)
            files = {"main.pietto": source}
            contract, policy = json.dumps(declaration), "preserve_literals"
        elif case == "R2_seven":
            precision, state = variant.split("_")
            files, contract, policy = seven(target, int(precision), state)
        else:
            item = sa.fixture(target, case, variant)
            files = emission.source_files(item["source"])
            contract, policy = item["contract"], item.get("policy", "preserve_literals")
        (root / "pietto.toml").write_text(emission.CONFIG)
        for name, text in sorted(files.items()):
            if Path(name).name != name or not name.endswith(".pietto"):
                raise ValueError("closed fixture module path required")
            (root / name).write_text(text, encoding="utf-8", newline="\n")
        found = re.findall(r"^(table|query) result\b", files["main.pietto"], re.M)
        if len(found) != 1:
            raise ValueError("result declaration of " + case)
        (root / "contract.json").write_text(
            contract if isinstance(contract, str) else contract.decode()
        )
        cells.append(
            dict(
                key=case + "-" + variant,
                root=str(root),
                kind=found[0],
                policy=POLICY[policy],
            )
        )
    return cells


# -- worker (installed prefix, public entries only) ---------------------------


def _raised(error: BaseException) -> dict[str, Any]:
    fact: dict[str, Any] = {"class": type(error).__name__}
    for name in ("code", "detail"):
        if hasattr(error, name):
            fact[name] = getattr(error, name)
    failure = getattr(error, "failure", None)
    if failure is not None:
        fact.update(phase=failure.phase, sqlstate=failure.sqlstate, cause=failure.cause)
    return fact


def _failure(failure: Any) -> Any:
    if failure is None:
        return None
    return [
        failure.code,
        failure.detail,
        failure.phase,
        failure.sqlstate,
        failure.cause,
    ]


def _schema(schema: Any) -> list[list[Any]]:
    return [[field.name, str(field.type), field.nullable] for field in schema]


def _read(
    e: Any,
    pa: Any,
    query: Any,
    route: str,
    inputs: tuple,
    parameters=None,
    *,
    values=None,
) -> dict[str, Any]:
    access, premise, limits = inputs
    try:
        handle = e.execute(
            query,
            route=route,
            access=access,
            premise=premise,
            limits=limits,
            parameters=parameters,
            values=values,
        )
    except BaseException as error:
        return {"refused": _raised(error)}
    fact: dict[str, Any] = {"schema": _schema(pa.schema(handle))}
    rows: list[Any] = []
    sizes: list[int] = []
    schemas: list[Any] = []
    raised = None
    try:
        with handle as result:
            for batch in result:
                record = pa.record_batch(batch)
                sizes.append(record.num_rows)
                schemas.append(_schema(record.schema))
                rows += [
                    [encode(v) for v in row.values()] for row in record.to_pylist()
                ]
    except e.AttemptFailed as error:
        raised = _raised(error)
    o = handle.outcome
    fact.update(
        raised=raised,
        rows=rows,
        batch_sizes=sizes,
        batch_schemas=schemas,
        outcome=dict(
            end=o.end,
            source=o.source,
            transaction=o.transaction,
            delivery=o.delivery,
            cleanup=o.cleanup,
            remote=o.remote_source_use_end,
            rows=o.rows,
            batches=o.batches,
            bytes=o.bytes,
            deadline_expired=o.deadline_expired,
            cancel=[o.cancel_requested, o.cancel_sent, o.cancel_observed],
            primary=_failure(o.primary),
            cleanup_failures=[_failure(f) for f in o.cleanup_failures],
        ),
    )
    return fact


def worker() -> int:
    config = json.loads(sys.stdin.readline())
    pa: Any = importlib.import_module("pyarrow")
    import pietto.execution as e

    target = config["target"]
    if target == "postgres":
        access = e.PostgresAccess(**config["access"])
        premise = e.PostgresDeploymentPremise(tuple(config["schemas"]))
    else:
        access = e.MySQLAccess(**config["access"])
        premise = e.MySQLDeploymentPremise(tuple(config["schemas"]))
    inputs = (access, premise, e.ExecutionLimits(seconds=LIMIT_SECONDS))
    facts: dict[str, Any] = {}
    for cell in config["cells"]:
        try:
            query = e.compile_query(
                cell["root"],
                module="main.pietto",
                kind=cell["kind"],
                name="result",
                dialect=target,
                emission_contract="contract.json",
                literal_policy=cell["policy"],
            )
        except e.CompileRejected as error:
            document = json.loads(error.emission)
            facts[cell["key"]] = {
                "compile": {
                    "status": error.status,
                    "codes": [
                        item["code"]
                        for item in (
                            *document["diagnostics"],
                            *document.get("blockers", ()),
                        )
                    ],
                }
            }
            continue
        except e.ExecutionError as error:
            facts[cell["key"]] = {"compile": {"status": "refused", **_raised(error)}}
            continue
        document = json.loads(query.emission)  # pyright: ignore[reportArgumentType]
        parameters = None
        if cell["key"] == "fractions-wide":
            parameters = dict(x=Decimal("0." + "9" * 65), y=None)
        elif cell["key"] == "uuid_window-parameter":
            parameters = dict(
                wanted=UUID(int=1),
                other=UUID("fedcba98-7654-3210-ba98-76543210fedc"),
                unset=None,
            )
        facts[cell["key"]] = {
            "compile": {
                "status": "compiled",
                "sql": document["sql"],
                "columns": document["columns"],
                "parameters": [list(item) for item in query.parameters],
            },
            "routes": {
                route: _read(e, pa, query, route, inputs, parameters)
                for route in config["routes"]
            },
        }
        if cell["key"].startswith("arithmetic-"):
            # Reuse the three arithmetic rows without changing the recorded result.
            minimum = e.compile_query(
                cell["root"],
                module="main.pietto",
                kind="query",
                name="minimum",
                dialect=target,
                emission_contract="contract.json",
                literal_policy=cell["policy"],
            )
            values = (5, -(2**63)) if cell["policy"] == "bind-safe" else ()
            read = _read(e, pa, minimum, "mysql_rows", inputs, values=values)
            failures = judge_route(
                "mysql_rows",
                read,
                [(-(2**63), -5 if values else -1, -(2**63) if values else 7)] * 3,
                False,
                [
                    ["signed_minimum", "int64", False],
                    ["ordinary", "int64", False],
                    ["rebound", "int64", False],
                ],
            )
            assert not failures, failures
            extra = _read(e, pa, minimum, "mysql_rows", inputs, values=(*values, 5))
            refused = extra["refused"]
            assert (refused["code"], refused["detail"]) == (
                "PIE-R1006",
                "slot_count_mismatch",
            )
    descriptor = os.open(config["output"], os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(descriptor, "w", encoding="utf-8") as stream:
        json.dump(facts, stream, sort_keys=True, indent=1)
    return 0


# -- campaign (test tree; owns the containers) ---------------------------------


def run(directory: Path, *, python: Path, targets=("postgres", "mysql")) -> dict:
    import _pietto_execution_api_probe as api_probe
    import _pietto_target_conformance_resources as resources_module
    from _pietto_execution_recovery_cases import setup_target, target_inputs

    directory.mkdir(mode=0o700)
    pins = json.loads((ROOT / "tests/phase66_target_pins.json").read_text())
    report: dict[str, Any] = {"format": FORMAT, "python": str(python), "targets": {}}
    passwords: list[str] = []
    try:
        for target in targets:
            root = directory / ("resources-" + target)
            root.mkdir(mode=0o700)
            resource = resources_module.Resources(target, pins["targets"][target], root)
            passwords.extend(resource._passwords)
            state: dict[str, Any] = {}
            report["targets"][target] = state
            try:
                resource.acquire()
                if target == "mysql":
                    from _pietto_execution_api_mysql_native import _configure_tls

                    _configure_tls(resource)
                setup_target(resource)
                from _pietto_execution_source_assurance_probe import manager

                pg = target == "postgres"
                table = ("public." if pg else "phase66.") + "numeric_windows"
                manager(
                    resource,
                    f"CREATE TABLE {table} (amount DECIMAL(9,2), "
                    "ratio DOUBLE PRECISION, rid BIGINT PRIMARY KEY)",
                )
                manager(
                    resource,
                    f"INSERT INTO {table} VALUES "
                    "(9999999.99,-1.5,1),(0.01,2.5,2),(NULL,NULL,3),"
                    "(NULL,NULL,4),(-2.00,0,5)",
                )
                shifts = table.replace("numeric_windows", "limited_shifts")
                manager(resource, f"CREATE TABLE {shifts} (d DATE NOT NULL)")
                manager(
                    resource,
                    f"INSERT INTO {shifts} VALUES ('9999-12-31'), ('2024-01-31')",
                )
                if pg:
                    manager(
                        resource,
                        "CREATE VIEW public.numeric_view WITH (security_invoker=true) "
                        f"AS SELECT amount, ratio, rid / 1::bigint AS rid FROM {table}",
                    )
                    for name in (table, "public.numeric_view"):
                        manager(resource, f"GRANT SELECT ON {name} TO pietto_query")
                    manager(resource, f"GRANT SELECT ON {shifts} TO pietto_query")
                    manager(
                        resource,
                        "CREATE TABLE public.fractions (amount NUMERIC(65,65))",
                    )
                    manager(
                        resource, "GRANT SELECT ON public.fractions TO pietto_query"
                    )
                    manager(
                        resource, "INSERT INTO public.fractions VALUES (-1e-65), (NULL)"
                    )
                    for variant, (_, tables, _) in LOST_TESTS.items():
                        for name, rows in tables.items():
                            table = f"public.{variant}_{name}"
                            manager(
                                resource,
                                f"CREATE TABLE {table} (id BIGINT PRIMARY KEY,"
                                " b BIGINT NOT NULL, c BIGINT NOT NULL)",
                            )
                            manager(resource, f"INSERT INTO {table} {rows}")
                            if name == "products":
                                manager(resource, f"CREATE INDEX ON {table} (b)")
                            manager(resource, f"ANALYZE {table}")
                            manager(
                                resource, f"GRANT SELECT ON {table} TO pietto_query"
                            )
                for variant in (
                    ("json", "jsonb") if pg else ("blob", "varbinary", "wide")
                ):
                    table = ("public." if pg else "phase66.") + "docs_" + variant
                    binary = (
                        "BYTEA"
                        if pg
                        else "BLOB"
                        if variant == "blob"
                        else "VARBINARY(600)"
                        if variant == "wide"
                        else "VARBINARY(16)"
                    )
                    doc = variant if pg else "JSON"
                    ident = "UUID" if pg else "BINARY(16)"
                    manager(
                        resource,
                        f"CREATE TABLE {table} (id INT PRIMARY KEY, raw {binary}, "
                        f"other {binary}, doc {doc}, ident {ident})",
                    )
                    if pg:
                        manager(resource, f"GRANT SELECT ON {table} TO pietto_query")

                    def literal(data):
                        return f"decode('{data}', 'hex')" if pg else f"X'{data}'"

                    token = "fedcba98-7654-3210-ba98-76543210fedc"
                    uuid = f"'{token}'" if pg else f"UUID_TO_BIN('{token}', 0)"
                    manager(
                        resource,
                        f"INSERT INTO {table} VALUES "
                        f"(1,{literal('00ff61')},{literal('00ff61')},'null',{uuid}),"
                        f'(2,{literal("")},{literal("00")},\'{{"b":2,"a": 3}}\',NULL),'
                        "(3,NULL,NULL,NULL,NULL),"
                        f"(4,{literal('5c')},{literal('5c00')},'false',NULL)",
                    )
                    if not pg:
                        manager(
                            resource,
                            f"INSERT INTO {table} VALUES (5,X'00ff6100',X'00ff61',"
                            f"JSON_ARRAY(CONVERT(X'e99baa' USING utf8mb4)),{uuid})",
                        )

                if target == "mysql":
                    manager(
                        resource,
                        "CREATE TABLE phase66.rounding (id BIGINT PRIMARY KEY, "
                        "money DECIMAL(9,2), ratio DOUBLE)",
                    )
                    manager(
                        resource,
                        "INSERT INTO phase66.rounding VALUES "
                        "(1,15.25,2.5),(2,-15.25,-2.5),(3,9999999.99,0.49999999999999994e0),"
                        "(4,-9999999.99,-0.5),(5,NULL,NULL)",
                    )
                    manager(
                        resource,
                        "CREATE TABLE phase66.arithmetic (id BIGINT PRIMARY KEY, "
                        "money DECIMAL(9,2), rate DECIMAL(7,3))",
                    )
                    manager(
                        resource,
                        "INSERT INTO phase66.arithmetic VALUES "
                        "(-2,1.20,0.125),(3,-2.00,NULL),(4,NULL,-2.200)",
                    )
                    manager(
                        resource,
                        "CREATE TABLE phase66.calendar_rows (d DATE, ts DATETIME(6), delta INT)",
                    )
                    manager(
                        resource,
                        "INSERT INTO phase66.calendar_rows VALUES "
                        "('2024-01-31','2024-02-29 23:59:59.999999',-1),"
                        "('2000-02-29','1000-01-01 00:00:00.000001',NULL),(NULL,NULL,1)",
                    )
                    manager(
                        resource,
                        "CREATE TABLE phase66.analytics (id INT PRIMARY KEY, qty SMALLINT, "
                        "flag TINYINT, text VARCHAR(64) CHARACTER SET utf8mb4 "
                        "COLLATE utf8mb4_0900_bin NOT NULL)",
                    )
                    manager(
                        resource,
                        "INSERT INTO phase66.analytics VALUES (1,-32768,1,'a'),"
                        "(2,NULL,NULL,'a'),(3,32767,0,'a'),(4,4,1,'a '),(5,4,1,'a')",
                    )
                    manager(
                        resource,
                        "CREATE TABLE phase66.measures (id INT PRIMARY KEY, "
                        "g INT NOT NULL, amount BIGINT, ratio DOUBLE)",
                    )
                    manager(
                        resource,
                        "INSERT INTO phase66.measures VALUES "
                        "(1,0,-9223372036854775808,1),(2,0,9223372036854775807,3),"
                        "(3,1,4,2),(4,2,NULL,NULL),"
                        "(5,3,9223372036854775807,1e200),(6,3,1,-1e200),"
                        "(7,4,-9223372036854775808,1),(8,4,-1,1),"
                        "(9,5,NULL,-0e0),(10,5,NULL,0e0),(11,5,NULL,1e0),"
                        "(12,5,NULL,1.0000000000000002e0),(13,5,NULL,1e0),"
                        "(14,5,NULL,NULL),(15,5,NULL,NULL)",
                    )
                    for table, columns, rows in (
                        ("rows", "kind BIGINT, part BIGINT", LATERAL_ROWS),
                        ("parts", "id BIGINT, size BIGINT", LATERAL_PARTS),
                        ("prices", "kind BIGINT, price BIGINT", LATERAL_PRICES),
                    ):
                        table = "phase66.lateral_" + table
                        manager(resource, f"CREATE TABLE {table} ({columns})")
                        listed = ", ".join(map(str, rows))
                        manager(resource, f"INSERT INTO {table} VALUES {listed}")
                    manager(resource, "SET GLOBAL join_buffer_size = 128")
                    for variant, (precision, scale, values, _) in MYSQL_SUMS.items():
                        table = "phase66.amount_" + variant
                        required = " NOT NULL" if variant == "carry" else ""
                        manager(
                            resource,
                            f"CREATE TABLE {table} (id BIGINT PRIMARY KEY,"
                            f" money DECIMAL({precision},{scale}){required})",
                        )
                        if values:
                            rows = ", ".join(
                                f"({i}, {value or 'NULL'})"
                                for i, value in enumerate(values)
                            )
                            manager(resource, f"INSERT INTO {table} VALUES {rows}")
                    for variant, rows in MYSQL_EQUALITIES.items():
                        table = "phase66.equality_" + variant
                        manager(
                            resource,
                            f"CREATE TABLE {table} (id BIGINT PRIMARY KEY, "
                            "money DECIMAL(12,2), whole DECIMAL(12,0))",
                        )
                        manager(resource, f"INSERT INTO {table} VALUES {rows}")
                    for name, kind in (
                        ("uuid_rows", "BINARY"),
                        ("uuid_wrong", "VARBINARY"),
                    ):
                        manager(
                            resource,
                            f"CREATE TABLE phase66.{name} (identifier BINARY(16) NOT NULL, optional_identifier {kind}(16))",
                        )
                        manager(
                            resource,
                            f"INSERT INTO phase66.{name} VALUES (X'{1:032x}', X'{3:032x}'), (X'{2:032x}', NULL)",
                        )
                access, premise = target_inputs(resource)
                work = directory / ("work-" + target)
                work.mkdir(mode=0o700)
                cells = write_cases(work, target, case_names(target))
                config = {
                    "target": target,
                    "routes": list(ROUTES[target]),
                    "access": {
                        f: getattr(access, f) for f in access.__dataclass_fields__
                    },
                    "schemas": list(premise.schemas),
                    "cells": cells,
                    "output": str(directory / ("facts-" + target + ".json")),
                }
                record = api_probe.run(
                    python,
                    [str(Path(__file__)), "worker"],
                    cwd=work,
                    stdin=json.dumps(config) + "\n",
                    seconds=WORKER_SECONDS,
                )
                state.update(
                    cells=len(cells),
                    returncode=record["returncode"],
                    seconds=round(record["seconds"], 1),
                    stderr=record["stderr"][-4000:],
                )
            finally:
                state["cleanup"] = resource.cleanup()["status"]
    finally:
        encoded = json.dumps(report, indent=2, sort_keys=True) + "\n"
        if any(secret and secret in encoded for secret in passwords):
            raise ValueError("credential in report")
        (directory / "report.json").write_text(encoded)
    return report


# -- judge (test tree; independent oracles) ------------------------------------


def expected(target: str, case: str, variant: str, columns: list[dict]) -> tuple:
    """Expected Python rows and whether their order is declared."""
    from _pietto_execution_rows_cases import expected as rows_expected, seven_rows

    if case == "float_division":
        return [(1.0 / -1.5,), (0.4,), (None,), (None,), (None,)], False
    if case == "numeric_windows":
        if variant == "names":
            return [("5,4,3,2,1",)], False
        top = Decimal("9999999.99")
        penny = Decimal("0.01")
        rows = [
            (1, 0, None, None, None, None, None),
            (2, 1, -1.5, top, top, -1.5, -1.5),
            (3, 2, -1.5, top, Decimal("10000000.00"), 1.0, 0.5),
            (4, 1, 2.5, penny, penny, 2.5, 2.5),
            (5, 0, None, None, None, None, None),
        ]
        if variant == "left":
            # Only the first key has no right row. Keys 3 and 4 match a
            # real row whose two measures are both NULL.
            rows = [
                (1, 0, None, None, None, None, None),
                (2, 1, 2.5, penny, penny, 2.5, 2.5),
                (3, 1, None, None, None, None, None),
                (4, 1, None, None, None, None, None),
                (5, 1, 0.0, Decimal("-2.00"), Decimal("-2.00"), 0.0, 0.0),
            ]
        return (rows if target == "postgres" else [row[:4] for row in rows]), True
    if case == "fractions":
        maximum = Decimal("0." + "9" * 65)
        return [(Decimal("-1e-65"), maximum, None), (None, maximum, None)], False
    if case == "values_only":
        return {
            "top": ([(1, "a", 0.5, True)] * 2 + [(2, None, None, None)], False),
            "empty": ([], False),
            "nulls": ([(None, None, None, None)], False),
            "derived": ([(-(2**63), "左"), (2**63 - 1, "右")], True),
            "tied_twice": ([(n, True) for n in range(24) if n % 5 % 2], False),
        }[variant]

    if case == "documents":
        obj = '{"b":2,"a": 3}' if variant == "json" else '{"a": 3, "b": 2}'
        token = UUID("fedcba98-7654-3210-ba98-76543210fedc")
        data = [
            (1, b"\x00\xffa", "null", token, False, False, True, False),
            (2, b"", obj, None, False, False, False, True),
            (3, None, None, None, True, True, None, None),
            (4, b"\\", "false", None, False, False, False, True),
        ]
        if target == "mysql":
            data.append(
                (5, b"\x00\xffa\x00", '["雪"]', token, False, False, False, True)
            )
        if variant.startswith("full_"):
            pairs = (
                [(1, 5), (2, 0), (3, 0), (4, 0), (0, 2), (0, 3), (0, 4)]
                if variant == "full_blob"
                else [(1, 0), (2, 2), (3, 0), (4, 4), (0, 3), (0, 5)]
            )
            values = [(None,) * 4, *(row[:4] for row in data)]
            return [values[i] + values[j] for i, j in pairs], False
        return data, True
    if case == "rounding":
        return [
            (
                1,
                Decimal("15"),
                Decimal("15.3"),
                Decimal("20"),
                Decimal("15.25"),
                3.0,
                -3.0,
                4.0,
            ),
            (
                2,
                Decimal("-15"),
                Decimal("-15.3"),
                Decimal("-20"),
                Decimal("-15.25"),
                -3.0,
                -3.0,
                4.0,
            ),
            (
                3,
                Decimal("10000000"),
                Decimal("10000000.0"),
                Decimal("10000000"),
                Decimal("9999999.99"),
                0.0,
                -3.0,
                4.0,
            ),
            (
                4,
                Decimal("-10000000"),
                Decimal("-10000000.0"),
                Decimal("-10000000"),
                Decimal("-9999999.99"),
                -1.0,
                -3.0,
                4.0,
            ),
            (5,) + (None,) * 5 + (-3.0, 4.0),
        ], True
    if case == "arithmetic":
        return [
            (
                -2,
                Decimal("1.325"),
                Decimal("-1.075"),
                Decimal("-2.40"),
                Decimal("-0.80"),
                Decimal("-1.20"),
                Decimal("1.20"),
                Decimal("2.40"),
                Decimal("2.20"),
            ),
            (
                3,
                None,
                None,
                Decimal("-6.00"),
                Decimal("1.00"),
                Decimal("2.00"),
                Decimal("-2.00"),
                Decimal("-4.00"),
                Decimal("-1.00"),
            ),
            (4,) + (None,) * 8,
        ], True
    if case == "limited_shift":
        return [(date(2024, 1, 31), date(2024, 2, 29))], True
    if case == "lateral_beside_join":
        lowest = {kind: price for kind, price in reversed(LATERAL_PRICES)}
        found = Counter(lowest.get(kind) for kind, part in LATERAL_ROWS if part < 3000)
        return list(found.items()), False
    if case == "lost_tests":
        return LOST_TESTS[variant][2], False
    if case == "calendar":
        return [
            (
                date(2024, 1, 1),
                date(2024, 2, 29),
                date(2023, 12, 31),
                datetime(2024, 2, 29, 23, 59),
                datetime(2024, 2, 29),
            ),
            (
                date(2000, 2, 1),
                date(2000, 3, 29),
                None,
                datetime(1000, 1, 1),
                datetime(1000, 1, 1),
            ),
            (None,) * 5,
        ], False
    if case == "analytics":
        if variant == "full_bound":
            return [
                (1, None),
                (2, None),
                (None, 2),
                (3, 3),
                (4, 4),
                (4, 5),
                (5, 4),
                (5, 5),
            ], False
        if variant == "frame_bound":
            return [
                (1, None, None, 1),
                (2, -32768, -32768.0, 3),
                (3, None, None, 6),
                (4, 32767, 32767.0, 10),
                (5, 4, 4.0, 15),
            ], True
        if variant == "wide_limits":
            return [
                (1, -1, 0.0, -(1 << 63)),
                (2, -1, 0.0, (1 << 63) - 1),
                (3, 4, 4.0, 4),
                (4, None, None, None),
            ], True
        if variant == "spread_grouped":
            return [
                (0, 2.0, 1.0, 2.0**0.5, 1.0),
                (1, None, 0.0, None, 0.0),
                (2, None, None, None, None),
            ], True
        if variant == "numeric_distinct":
            return [(0.0,), (1.0,), (1.0000000000000002,), (None,)], False
        if variant == "numeric_count":
            return [(3,)], False
        if variant == "narrow_remainder":
            return [
                (0, -32768, None),
                (None, None, None),
                (0, 32767, None),
                (0, 4, None),
            ], False
        if variant == "computed":
            return [
                (1, -32768, True, None),
                (2, None, None, None),
                (3, 32767, False, False),
                (4, 4, True, True),
                (5, 4, True, True),
            ], True
        if variant == "computed_bound":
            return [
                ("雪", -32768, True),
                ("雪", None, None),
                ("a", 32767, None),
                ("a ", None, True),
                ("a", None, True),
            ], False
        if variant in {"numeric_signed", "numeric_signed_bound"}:
            return [
                (3, 5, 3, 8, 1, 4, -4, 1),
                (4, None, None, None, None, None, None, 1),
            ], True
        if variant == "numeric_sums_bound":
            return [(1, 3, 4), (2, None, 6)], True
        if variant == "numeric_frame_bound":
            return [
                (1, 2, 1.0, 3.0),
                (2, 2, 1.0, 3.0),
                (3, 1, 2.0, 2.0),
                (4, 0, None, None),
            ], True
        if variant in ("strings", "strings_bound"):
            return [
                (i, text + "雪é" + text, text.rjust(2, "雪"), None, ordered, True)
                for i, text, ordered in (
                    (1, "a", False),
                    (2, "a", None),
                    (3, "a", True),
                    (4, "a ", False),
                    (5, "a", False),
                )
            ], True
        if variant == "navigation":
            return [
                (1, "雪" * 22, "a"),
                (2, "a", "a"),
                (3, "a", "a "),
                (4, "a", "a"),
                (5, "a ", "a'b"),
            ], True
        if variant == "window":
            return [
                (1, 0, 0, None, None),
                (2, 1, 1, -32768, 1),
                (3, 1, 0, None, 2),
                (4, 1, 1, 32767, 3),
                (5, 1, 1, 4, 4),
            ], True
        if variant == "empty":
            return [(0, False, True, 0)], False
        return [(3, True, False, 3)], False
    if case == "decimal_sum":
        value = MYSQL_SUMS[variant][-1]
        return [(None if value is None else Decimal(value),)], False
    if case == "decimal_equality":
        return [(2, 2)], False
    if case == "uuid_window":
        a, b, c = (UUID(int=i) for i in (1, 2, 3))
        if variant == "parameter":
            return [(a, a, UUID("fedcba98-7654-3210-ba98-76543210fedc"), None)], False
        if variant == "forwarded":
            return [(None,), (a,)], False
        if variant == "mixed":
            return [(a, None, b, a, a, None), (b, c, None, a, b, b)], False
        if variant == "joined":
            return [(a, a)], False
        raise ValueError("a refused UUID source has no result rows")
    if case == "R2_mixed":
        rows = (
            [
                (0, 1, DEFAULT, 1, 0.0, 0.25, 1, 0, 0),
                (BIG, 2, 0, 2, THIRD, 0.75, 1, 0, BIG),
                (BIG, 3, BIG, 2, THIRD, 0.75, 2, BIG, BIG),
                (1, 4, BIG, 4, 1.0, 1.0, 3, BIG, 1),
            ]
            if target == "postgres"
            else [
                (1, 1, DEFAULT, 1, 0.0, 0.25, 1, 1, 1),
                (0, 2, 1, 2, THIRD, 0.5, 1, 1, 0),
                (BIG, 3, 0, 3, TWO_THIRDS, 1.0, 2, 0, BIG),
                (BIG, 4, BIG, 3, TWO_THIRDS, 1.0, 3, BIG, BIG),
            ]
        )
        return rows, True
    if case == "R2_repeated":
        rows = (
            [(0, 1, DEFAULT), (BIG, 2, 0)]
            if target == "postgres"
            else [(1, 1, DEFAULT), (0, 2, 1)]
        )
        return rows + rows, False
    if case == "R2_seven":
        precision, state = variant.split("_")
        if state == "empty":
            return [], False
        if state == "null":
            return [(None,) * 9], False
        return list(seven_rows("postgres", int(precision))), False
    rows, ordered = rows_expected(target, case, variant)
    return oracle_python(rows, columns), ordered


def expected_schema(case: str, variant: str, columns: list[dict]) -> list[list[Any]]:
    if case == "float_division":
        return [["r", "double", True]]
    if case == "numeric_windows":
        if variant == "names":
            return [["names", "string", True]]
        schema = [
            ["rid", "int64", False],
            ["n", "int64", False],
            ["low", "double", True],
            ["high", "decimal128(9, 2)", True],
        ]
        if len(columns) == 7:
            schema.extend(
                [
                    ["total", "decimal128(28, 2)", True],
                    ["floating", "double", True],
                    ["mean", "double", True],
                ]
            )
        return schema
    if case == "values_only":
        if variant == "derived":
            return [["id", "int64", False], ["label", "string", False]]
        if variant == "tied_twice":
            return [["id", "int64", False], ["same", "bool", True]]
        return [
            ["id", "int64", variant == "nulls"],
            ["label", "string", True],
            ["ratio", "double", True],
            ["flag", "bool", True],
        ]
    if case == "documents":
        if variant.startswith("full_"):
            return [
                [prefix + name, kind, True]
                for prefix in ("a", "b")
                for name, kind in (
                    ("id", "int32"),
                    ("raw", "binary"),
                    ("doc", "string"),
                    ("uuid", "extension<arrow.uuid>"),
                )
            ]
        return [
            ["id", "int32", False],
            ["raw", "binary", True],
            ["doc", "string", True],
            ["ident", "extension<arrow.uuid>", True],
            ["absent", "bool", False],
            ["missing", "bool", False],
            ["same", "bool", True],
            ["different", "bool", True],
        ]
    if case == "rounding":
        return [
            ["id", "int64", False],
            ["units", "decimal128(8, 0)", True],
            ["tenths", "decimal128(9, 1)", True],
            ["tens", "decimal128(8, 0)", True],
            ["cents", "decimal128(37, 30)", True],
            ["nearest", "double", True],
            ["lower_tie", "double", False],
            ["upper_tie", "double", False],
        ]
    if case == "arithmetic":
        return [
            ["id", "int64", False],
            ["plus", "decimal128(11, 3)", True],
            ["minus", "decimal128(11, 3)", True],
            ["extended", "decimal128(28, 2)", True],
            ["adjusted", "decimal128(22, 2)", True],
            ["credit", "decimal128(9, 2)", True],
            ["debit", "decimal128(9, 2)", True],
            ["twice", "decimal128(10, 2)", True],
            ["more", "decimal128(10, 2)", True],
        ]
    if case == "limited_shift":
        return [["d", "date32[day]", False], ["moved", "date32[day]", False]]
    if case == "lateral_beside_join":
        return [["price", "int64", True], ["n", "int64", False]]
    if case == "lost_tests":
        outer = variant.endswith("_join")
        return [["first", "int64", False]] + [
            [name, "int64", outer] for name in ("second", "third")
        ]
    if case == "calendar":
        return [
            ["first_day", "date32[day]", True],
            ["next_month", "date32[day]", True],
            ["previous", "date32[day]", True],
            ["minute_start", "timestamp[us]", True],
            ["day_start", "timestamp[us]", True],
        ]
    if case == "analytics":
        if variant == "full_bound":
            return [["a", "int32", True], ["b", "int32", True]]
        if variant == "frame_bound" or variant.startswith("wide_"):
            schema = [
                ["id", "int32", False],
                ["total", "int64", True],
                ["mean", "double", True],
            ]
            label = "running" if variant == "frame_bound" else "per_id"
            schema.append([label, "int64", True])
            return schema
        if variant.startswith("spread_"):
            return [["g", "int32", False]] + [
                [label, "double", True]
                for label in ("sample", "population", "deviation", "pop_deviation")
            ]
        if variant == "numeric_distinct":
            return [["ratio", "double", True]]
        if variant == "numeric_count":
            return [["n", "int64", False]]
        if variant == "narrow_remainder":
            return [[name, "int64", True] for name in ("direct", "nested", "missing")]
        if variant == "computed":
            return [
                ["id", "int32", False],
                ["number", "int64", True],
                ["truth", "bool", True],
                ["either", "bool", True],
            ]
        if variant == "computed_bound":
            return [
                ["label", "string", False],
                ["number", "int16", True],
                ["truth", "bool", True],
            ]
        if variant in {"numeric_signed", "numeric_signed_bound"}:
            return [
                ["id", "int32", False],
                ["plus", "int64", True],
                ["minus", "int64", True],
                ["product", "int64", True],
                ["residue", "int64", True],
                ["magnitude", "int64", True],
                ["negative", "int64", True],
                ["position", "int64", False],
            ]
        if variant == "numeric_sums_bound":
            return [
                ["g", "int32", False],
                ["shifted", "int64", True],
                ["combined", "int64", True],
            ]
        if variant.startswith("numeric_") and variant.endswith("_overflow"):
            return [["bad", "int64", variant != "numeric_key_overflow"]]
        if variant == "numeric_frame_bound":
            return [
                ["id", "int32", False],
                ["n", "int64", False],
                ["least", "double", True],
                ["greatest", "double", True],
            ]
        if variant in ("strings", "strings_bound"):
            return [
                ["id", "int32", False],
                ["joined", "string", False],
                ["padded", "string", False],
                ["missing", "string", True],
                ["ordered", "bool", True],
                ["same", "bool", False],
            ]
        if variant == "navigation":
            return [
                ["id", "int32", False],
                ["prev", "string", False],
                ["following", "string", False],
            ]
        if variant == "window":
            return [
                ["id", "int32", False],
                ["n", "int64", False],
                ["present", "int64", False],
                ["least_qty", "int64", True],
                ["last_id", "int64", True],
            ]
        return [
            ["n", "int64", False],
            ["passed", "bool", False],
            ["unanimous", "bool", False],
            ["pairs", "int64", False],
        ]
    if case == "decimal_sum":
        precision, scale, _, _ = MYSQL_SUMS[variant]
        width = 128 if precision <= 16 else 256
        return [["total", f"decimal{width}({precision + 22}, {scale})", True]]
    if case == "decimal_equality":
        return [["id", "int64", False], ["partner", "int64", False]]
    if case == "uuid_window":
        if variant == "parameter":
            return [
                [name, "extension<arrow.uuid>", name == "empty_uuid"]
                for name in ("identifier", "echoed", "second", "empty_uuid")
            ]
        if variant == "joined":
            return [
                [name, "extension<arrow.uuid>", False]
                for name in ("previous", "matched")
            ]
        labels = (
            ("previous",)
            if variant == "forwarded"
            else ("identifier", "prev", "following", "first_id", "last_id", "second")
        )
        return [
            [name, "extension<arrow.uuid>", name != "identifier"] for name in labels
        ]
    if case == "R2_seven":
        precision = int(variant.split("_")[0])
        scale = 4 if precision == 39 else 30
        types = (*SEVEN_TYPES, f"decimal256({precision}, {scale})")
        return [[c["label"], t, True] for c, t in zip(columns, types, strict=True)]
    schema = []
    for column in columns:
        kind, rep = column["logical_type"]["name"], column["representation"]
        if kind == "Int":
            typ = WIDTHS[rep["storage"]["kind"]]
        elif kind == "Decimal":
            domain = rep["domain"]
            width = 128 if domain["precision"] <= 38 else 256
            typ = f"decimal{width}({domain['precision']}, {domain['scale']})"
        else:
            typ = {"Float": "double", "Text": "string", "Bool": "bool"}[kind]
        schema.append([column["label"], typ, column["nullable"] is not False])
    return schema


def judge_route(
    route: str, fact: dict, rows: list, ordered: bool, schema: list
) -> list[str]:
    fails = []
    if "refused" in fact:
        return ["refused " + json.dumps(fact["refused"])]
    if fact["raised"] is not None:
        fails.append("raised " + json.dumps(fact["raised"]))
    o = fact["outcome"]
    terminal = (o["source"], o["transaction"], o["delivery"], o["cleanup"])
    if terminal != (*TERMINAL, CLEAN[route]):
        fails.append("terminals")
    if o["primary"] is not None or o["cleanup_failures"]:
        fails.append("failures")
    if o["rows"] != len(rows) or o["batches"] != len(fact["batch_schemas"]):
        fails.append("denominators")
    if fact["schema"] != schema:
        fails.append("schema")
    if any(s != fact["schema"] for s in fact["batch_schemas"]):
        fails.append("batch schema")
    want = [[encode(v) for v in row] for row in rows]
    if Counter(map(json.dumps, fact["rows"])) != Counter(map(json.dumps, want)):
        fails.append("values")
    elif ordered and fact["rows"] != want:
        fails.append("declared order")
    return fails


def judge_target(target: str, facts: dict) -> dict[str, Any]:
    import _pietto_sql_emission as emission
    from _pietto_execution_rows_probe import seven_sql

    verdicts: dict[str, Any] = {}
    for case, variant in case_names(target):
        key = case + "-" + variant
        fact = facts.get(key)
        if fact is None:
            verdicts[key] = ["missing"]
            continue
        compiled = fact["compile"]
        want = (
            "VERIFIED"
            if case.startswith("R2_")
            or case
            in {
                "uuid_window",
                "decimal_sum",
                "decimal_equality",
                "fractions",
                "numeric_windows",
                "float_division",
                "analytics",
                "calendar",
                "limited_shift",
                "lateral_beside_join",
                "lost_tests",
                "arithmetic",
                "rounding",
                "documents",
                "values_only",
            }
            else emission.expected_status(case, variant, target)
        )
        if want != "VERIFIED":
            verdicts[key] = (
                [] if compiled["status"] == want else ["compile " + compiled["status"]]
            )
            continue
        if compiled["status"] != "compiled":
            verdicts[key] = ["compile " + json.dumps(compiled)]
            continue
        if case == "float_division" and variant != "tested":
            _, sqlstate, word = FLOAT_FAILURES[target][variant]
            verdicts[key] = [
                f"{route}: Float failure"
                for route in ROUTES[target]
                if [
                    (fact["routes"][route].get("raised") or {}).get(name)
                    for name in ("code", "detail", "sqlstate")
                ]
                != ["PIE-R3003", word, sqlstate]
                or fact["routes"][route].get("outcome", {}).get("end") != "FAILED"
            ]
            continue
        if case == "analytics" and variant in (
            "wide_high",
            "wide_low",
            "spread_overflow",
            "numeric_abs_overflow",
            "numeric_key_overflow",
            "numeric_sum_overflow",
            "numeric_negated_overflow",
        ):
            read = fact["routes"]["mysql_rows"]
            outcome = read.get("outcome", {})
            primary = [
                "PIE-R3003",
                "float_overflow" if variant == "spread_overflow" else None,
                "query",
                "22003",
                "DataError",
            ]
            raised = read.get("raised") or {}
            refused = (
                outcome.get("primary") == primary
                and [
                    raised.get(k)
                    for k in ("code", "detail", "phase", "sqlstate", "cause")
                ]
                == primary
                and read.get("schema")
                == expected_schema(case, variant, compiled["columns"])
                and outcome.get("end") == outcome.get("delivery") == "FAILED"
                and outcome.get("transaction") == "ROLLBACK_ACK"
                and outcome.get("rows") == outcome.get("batches") == 0
                and read.get("rows") == []
                and outcome.get("cleanup_failures") == []
            )
            verdicts[key] = [] if refused else ["numeric overflow"]
            continue
        if case == "uuid_window" and variant == "varbinary":
            read = fact["routes"]["mysql_rows"]
            error = read.get("raised") or {}
            outcome = read.get("outcome", {})
            refusal = [
                "PIE-R2007",
                "source_temporal_storage_mismatch",
                "admission",
            ]
            refused = (
                [error.get(k) for k in ("code", "detail", "phase")] == refusal
                and outcome.get("primary") == [*refusal, None, "ExecutionError"]
                and outcome.get("end") == outcome.get("delivery") == "FAILED"
                and outcome.get("transaction") == "ROLLBACK_ACK"
                and outcome.get("rows") == outcome.get("batches") == 0
                and read.get("rows") == []
            )
            verdicts[key] = [] if refused else ["UUID source qualification"]
            continue
        columns = compiled["columns"]
        rows, ordered = expected(target, case, variant, columns)
        schema = expected_schema(case, variant, columns)
        fails = []
        if case == "R2_seven":
            precision, state = variant.split("_")
            if compiled["sql"] != seven_sql(int(precision), state, target):
                fails.append("seven SQL")
        if case == "analytics" and variant == "numeric_distinct":
            # Either signed zero can represent the one equality class. Keep
            # the exact bag check, including its multiplicity and nearby doubles.
            if [encode(-0.0)] in fact["routes"]["mysql_rows"]["rows"]:
                rows[0] = (-0.0,)
        for route in ROUTES[target]:
            fails += [
                route + ": " + f
                for f in judge_route(
                    route, fact["routes"][route], rows, ordered, schema
                )
            ]
        verdicts[key] = fails
    return verdicts


def judge(runs: list[Path]) -> dict[str, Any]:
    result: dict[str, Any] = {"runs": [], "python_only": sorted(PYTHON_ONLY)}
    loaded = []
    for run_dir in runs:
        report = json.loads((run_dir / "report.json").read_text())
        facts = {}
        summary: dict[str, Any] = {"run": str(run_dir), "targets": {}}
        for target, state in report["targets"].items():
            path = run_dir / ("facts-" + target + ".json")
            if state.get("returncode") != 0 or not path.exists():
                summary["targets"][target] = {"error": state}
                continue
            facts[target] = json.loads(path.read_text())
            verdicts = judge_target(target, facts[target])
            failed = {k: v for k, v in verdicts.items() if v}
            routes = len(ROUTES[target])
            summary["targets"][target] = {
                "cases": len(verdicts),
                "pass": len(verdicts) - len(failed),
                "cells": sum(
                    routes if "routes" in facts[target].get(k, {}) else 1
                    for k in verdicts
                ),
                "failed": failed,
            }
        result["runs"].append(summary)
        loaded.append(facts)
    if len(loaded) == 2:
        differences = []
        for target in sorted(set(loaded[0]) | set(loaded[1])):
            a, b = loaded[0].get(target, {}), loaded[1].get(target, {})
            for key in sorted(set(a) | set(b)):
                if a.get(key) != b.get(key):
                    differences.append(target + " " + key)
        result["differences"] = differences
    result["ok"] = all(
        not t.get("failed") and "error" not in t
        for r in result["runs"]
        for t in r["targets"].values()
    ) and not result.get("differences")
    return result


def main() -> int:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("worker")
    r = sub.add_parser("run")
    r.add_argument("--directory", type=Path, required=True)
    r.add_argument("--python", type=Path, required=True)
    r.add_argument("--target", action="append", choices=("postgres", "mysql"))
    j = sub.add_parser("judge")
    j.add_argument("runs", type=Path, nargs="+")
    args = parser.parse_args()
    if args.command == "worker":
        return worker()
    sys.path.insert(0, str(ROOT / "tests"))
    if args.command == "run":
        run(
            args.directory,
            python=args.python,
            targets=tuple(args.target or ("postgres", "mysql")),
        )
        print(json.dumps(judge([args.directory]), indent=1))
        return 0
    result = judge(args.runs[:2])
    print(json.dumps(result, indent=1))
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
