"""The data rules of `_pietto_sql_check_oracle` as a project of two modules for each target, with
its emission contract; the enum field, which no project contract describes, is a plain Text. And a
project of one source for each type, whose tables hold values in and outside its domain."""

from __future__ import annotations

from collections import Counter
import json
from pathlib import Path
from typing import Any

import _pietto_sql_check_oracle as oracle

TARGETS = ("postgres", "mysql", "duckdb", "sqlite")
RELEASES = {
    "postgres": "18.7",
    "mysql": "8.4.13",
    "duckdb": "2.0.1",
    "sqlite": "3.53.2",
}
CONNECTORS = {
    "postgres": 'postgres.table("app.{}")',
    "mysql": 'mysql.table("app.{}")',
    "duckdb": 'duckdb.arrow("{}")',
    "sqlite": 'sqlite.table("{}")',
}
NAMESPACES = {"postgres": "app", "mysql": "app", "duckdb": "arrow", "sqlite": "main"}
ENVIRONMENTS = {
    "postgres": {
        "client_encoding": "UTF8",
        "operator_environment": "builtin_only",
        "identifier_case": "quoted_exact",
    },
    "mysql": {
        "client_encoding": "utf8mb4",
        "operator_environment": "builtin_only",
        "identifier_case": "lower_case_table_names=0",
    },
    "duckdb": {"client_encoding": "UTF8", "operator_environment": "builtin_only"},
    "sqlite": {"client_encoding": "UTF-8", "operator_environment": "builtin_only"},
}
_MICROSECONDS = {"fractional_seconds": 6}
STORAGES: dict[str, tuple[dict[str, Any], ...]] = {
    "Int": (
        {"kind": "pg_int8"},
        {"kind": "my_bigint"},
        {"kind": "arrow_int64"},
        {"kind": "sqlite_integer"},
    ),
    "Bool": (
        {"kind": "pg_bool"},
        {"kind": "my_bool01"},
        {"kind": "arrow_bool"},
        {"kind": "sqlite_bool01"},
    ),
    "Text": (
        {"kind": "pg_text"},
        {"kind": "my_varchar", "length": 40},
        {"kind": "arrow_string"},
        {"kind": "sqlite_text"},
    ),
    "Float": (
        {"kind": "pg_float8"},
        {"kind": "my_double"},
        {"kind": "arrow_float64"},
        {"kind": "sqlite_real"},
    ),
    "Date": (
        {"kind": "pg_date"},
        {"kind": "my_date"},
        {"kind": "arrow_date32"},
        {"kind": "sqlite_date_text"},
    ),
    "Timestamp": (
        {"kind": "pg_timestamp"} | _MICROSECONDS,
        {"kind": "my_datetime"} | _MICROSECONDS,
        {"kind": "arrow_timestamp_us"},
        {"kind": "sqlite_timestamp_text_us"},
    ),
    "UUID": (
        {"kind": "pg_uuid"},
        {"kind": "my_uuid_bytes"},
        {"kind": "arrow_uuid_fixed_size_binary_16"},
        {"kind": "sqlite_uuid_blob"},
    ),
    "Bytes": (
        {"kind": "pg_bytea"},
        {"kind": "my_blob"},
        {"kind": "arrow_binary"},
        {"kind": "sqlite_blob"},
    ),
    "Json": (
        {"kind": "pg_jsonb"},
        {"kind": "my_json"},
        {"kind": "arrow_json_utf8"},
    ),
    "Decimal": (
        {"kind": "pg_numeric", "precision": 6, "scale": 2},
        {"kind": "my_decimal", "precision": 6, "scale": 2},
        {"kind": "arrow_decimal128", "precision": 6, "scale": 2},
        {"kind": "sqlite_decimal_text"},
    ),
}
TEXTS = {
    "postgres": ("UTF8", "C"),
    "mysql": ("utf8mb4", "utf8mb4_0900_bin"),
    "duckdb": ("UTF8", "C"),
    "sqlite": ("UTF-8", "BINARY"),
}


def domain(target: str, kind: str) -> dict[str, Any]:
    """The widest domain of each type, but for a Text of 20 characters and a Decimal(6, 2)."""
    encoding, collation = TEXTS[target]
    return {
        "Int": {"kind": "int_range", "min": str(-(2**63)), "max": str(2**63 - 1)},
        "Bool": {"kind": "bool01"},
        "Text": {
            "kind": "text",
            "max_characters": 20,
            "encoding": encoding,
            "collation": collation,
            "padding": "NO PAD",
        },
        "Float": {"kind": "finite_float", "format": "binary64"},
        "Date": {"kind": "date"},
        "Timestamp": {"kind": "timestamp"},
        "UUID": {"kind": "uuid", "encoding": "standard_bytes"},
        "Bytes": {"kind": "bytes"},
        "Json": {"kind": "json"},
        "Decimal": {"kind": "decimal", "precision": 6, "scale": 2},
    }[kind]


def source(
    target: str,
    module: str,
    name: str,
    fields: dict[str, str],
    narrowed: dict[str, dict[str, Any]] | None = None,
) -> dict[str, Any]:
    """The contract entry of the source `name` over `app.NAME`, each field `TYPE` or `TYPE?`; a
    column is named as its field, but `c_kind` holds `kind`."""
    narrowed = narrowed or {}
    storage = TARGETS.index(target)
    return {
        "selector": {"module": module, "kind": "source", "name": name},
        "relation": {"namespace": NAMESPACES[target], "name": name},
        "scan": "arrow_registration" if target == "duckdb" else "relation_rows",
        "fields": [
            {
                "ordinal": ordinal,
                "name": field,
                "column": f"c_{field}" if field == "kind" else field,
                "representation": {
                    "storage": STORAGES[kind.rstrip("?")][storage],
                    "nullable": kind.endswith("?"),
                    "domain": domain(target, kind.rstrip("?"))
                    | narrowed.get(field, {}),
                },
            }
            for ordinal, (field, kind) in enumerate(fields.items())
        ],
        "premises": [
            {"key": key, "scope": "source", "value": True}
            for key in ("row_domain_matches", "read_only_object")
        ],
    }


def contract(target: str, *sources: dict[str, Any]) -> dict[str, Any]:
    return {
        "format": "pietto.emission-contract.v1",
        "target": {"family": target, "release": RELEASES[target]},
        "sources": list(sources),
        "environment": [
            {"key": key, "scope": "statement", "value": value}
            for key, value in ENVIRONMENTS[target].items()
        ],
    }


def write(root: Path, modules: dict[str, str], document: dict[str, Any]) -> Path:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    for name, text in modules.items():
        (root / name).write_text(text, encoding="utf-8")
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    return root


PARENT = {"id": "Int", "code": "Text", "region": "Text?", "weight": "Float?"}
CHILD = {
    "id": "Int",
    "parent_code": "Text?",
    "region": "Text?",
    "parent_weight": "Float?",
    "amount": "Int?",
    "age": "Int?",
    "status": "Text",
    "kind": "Text?",
    "born": "Date?",
}


# Checks that read a set operation or `values`, over which the analysis refuses an aggregate.
SETS = """
query mothers:
    from parents
    select id

query offspring:
    from children
    select id

query everyone:
    union all mothers, offspring

query few:
    values(id: Int):
        1
        2
        9

check known:
    from everyone
    ensure any(p.id == everyone.id for p in parents)

check known_few:
    from few
    ensure any(p.id == few.id for p in parents)

check small_few:
    from few
    ensure id < 9

check among_few:
    from children
    let some = few
    left join some on children.id == some.id
    select id = children.id
    ensure some.id is not None
"""


def model(target: str) -> dict[str, str]:
    """The oracle's file and `SETS` as two modules: `parents.pietto` holds the parents, the alias
    `Age` and the relationships, under other names than `main.pietto` gives the imports."""
    text = oracle.MODEL + oracle.WIDER + SETS
    text = text.replace("enum Status: active, closed\n\n", "")
    text = text.replace("status: Status", "status: Text")
    parts = text.split("\n\n")

    def part(start: str) -> str:
        (found,) = [part for part in parts if part.lstrip("\n").startswith(start)]
        return found.strip("\n")

    moved = [
        part(start)
        for start in ("type Age", "shape Parent", "shape Child", "source parents")
    ]
    relations = [part(f"relationship {name}") for name in ("OfParent", "OfWeight")]
    kept = [
        text.strip("\n")
        for text in parts
        if text.strip("\n") and text.strip("\n") not in moved + relations
    ]
    first = "\n\n".join([*moved, *relations]).replace("Parent", "Mother")
    first = first.replace("OfWeight", "SameWeight").replace("parents:", "people:")
    main = "\n\n".join(kept)
    for old, table in (("parents", "parents"), ("children", "children")):
        connector = CONNECTORS[target].format(table)
        first = first.replace(f'{{table}}("{old}")', connector)
        main = main.replace(f'{{table}}("{old}")', connector)
    return {
        "a_parents.pietto": "export type Age, shape Child, source people, relationship OfMother, "
        "relationship SameWeight\n\n" + first + "\n",
        "main.pietto": 'from "a_parents.pietto" import shape Child, source people as parents, '
        "relationship OfMother as OfParent, relationship SameWeight as OfWeight\n\n"
        + main
        + "\n",
    }


def project(root: Path, target: str) -> Path:
    """The oracle's project; its `age` and `amount` have narrowed domains."""
    ages = {"kind": "int_range", "min": "-1", "max": "199"}
    amounts = {"kind": "int_range", "min": str(-(2**63)), "max": "10"}
    return write(
        root,
        model(target),
        contract(
            target,
            source(target, "a_parents.pietto", "people", PARENT)
            | {"relation": {"namespace": NAMESPACES[target], "name": "parents"}},
            source(
                target,
                "main.pietto",
                "children",
                CHILD,
                {"age": ages, "amount": amounts},
            ),
        ),
    )


def violations(
    target: str, data: oracle.Tables
) -> dict[str, Counter[tuple[object, ...]]]:
    """For each rule of `project`, in catalog order, the bag of its violating rows."""
    found = oracle.violations(data, True)
    del found["children.status.enum.Status"]
    # The tables hold no other value outside a domain.
    outside = {"age": lambda age: age > 199, "amount": lambda amount: amount > 10}
    tested = {"Text", "Date"} | ({"Float"} if target != "mysql" else set())
    if target == "sqlite":
        tested |= {"Int"}
    rules: dict[str, Counter[tuple[object, ...]]] = {}
    for table, name, fields in (
        ("parents", "people", PARENT),
        ("children", "children", CHILD),
    ):
        for field, kind in fields.items():
            for rule in ("not_null", "type.Age"):
                if (rows := found.pop(f"{table}.{field}.{rule}", None)) is not None:
                    rules[f"{name}.{field}.{rule}"] = rows
            if field in outside or kind.rstrip("?") in tested:
                test = outside.get(field, lambda _: False)
                rules[f"{name}.{field}.domain"] = Counter(
                    tuple(row.values())
                    for row in data[table]
                    if row[field] is not None and test(row[field])
                )
        for rule in [rule for rule in found if rule.startswith(f"{table}.")]:
            rules[rule.replace(table, name, 1)] = found.pop(rule)
    mothers, offspring = ([row["id"] for row in data[table]] for table in data)
    known = {found for found in mothers if found is not None}
    sets = {
        "known": [one for one in mothers + offspring if one not in known],
        "known_few": [one for one in (1, 2, 9) if one not in known],
        "small_few": [9],
        "among_few": [one for one in offspring if one not in (1, 2, 9)],
    }
    return (
        rules | found | {name: Counter((v,) for v in ids) for name, ids in sets.items()}
    )


_DAYS = (
    ("1000-01-01", True),
    ("9999-12-31", True),
    ("2024-02-29", True),
)
_TIMES = (
    ("1000-01-01 00:00:00.000000", True),
    ("9999-12-31 23:59:59.499999", True),
    ("9999-12-31 23:59:59.500000", False),
    ("0999-12-31 23:59:59.999999", False),
)
_CHARACTERS = (
    ("''", True),
    ("'abc'", True),
    ("'abcd'", False),
    ("'\u00e9\u00e9\u00e9'", True),
    ("'\U0001f600\U0001f600\U0001f600'", True),
    ("'\U0001f600\U0001f600\U0001f600\U0001f600'", False),
    ("'abc '", False),
)
_WHOLE = (
    ("0", False),
    ("1", True),
    ("5", True),
    ("6", False),
    ("-9223372036854775808", False),
)
_FLAGS = (("0", True), ("1", True), ("2", False), ("-1", False))


def _quoted(
    *groups: tuple[tuple[str, bool], ...], prefix: str = ""
) -> tuple[tuple[str, bool], ...]:
    return tuple(
        (f"{prefix}'{value}'", inside) for group in groups for value, inside in group
    )


# For each target and each type whose column holds more than its contract domain: the column's
# declaration, and SQL literals with whether the domain holds them. An Int is 1 to 5, a Text at
# most three characters, a Decimal(6, 2), and on DuckDB one from 0 to 100.5.
VALUES: dict[str, dict[str, tuple[str, tuple[tuple[str, bool], ...]]]] = {
    "postgres": {
        "Int": ("bigint", _WHOLE),
        "Text": ("text", _CHARACTERS),
        "Float": (
            "double precision",
            (
                ("'-0'", True),
                ("'1.7976931348623157e308'", True),
                ("'NaN'", False),
                ("'Infinity'", False),
                ("'-Infinity'", False),
            ),
        ),
        "Decimal": (
            "numeric",
            (
                ("9999.99", True),
                ("-9999.99", True),
                ("1.500", True),
                ("10000", False),
                ("-10000", False),
                ("1.005", False),
                ("9999.991", False),
                ("'NaN'", False),
                ("'Infinity'", False),
                ("'-Infinity'", False),
            ),
        ),
        "Date": (
            "date",
            _quoted(
                _DAYS,
                (
                    ("0999-12-31", False),
                    ("10000-01-01", False),
                    ("0044-03-15 BC", False),
                    ("infinity", False),
                    ("-infinity", False),
                ),
            ),
        ),
        "Timestamp": (
            "timestamp",
            _quoted(_TIMES, (("infinity", False), ("-infinity", False))),
        ),
    },
    "mysql": {
        "Int": ("BIGINT", _WHOLE),
        "Bool": ("TINYINT", _FLAGS),
        "Text": ("VARCHAR(40) COLLATE utf8mb4_0900_ai_ci", _CHARACTERS),
        "Date": (
            "DATE",
            _quoted(
                _DAYS,
                (
                    ("0999-12-31", False),
                    ("0000-00-00", False),
                    ("2024-00-01", False),
                    ("2024-01-00", False),
                    ("2024-00-00", False),
                    ("2023-02-29", False),
                    ("2024-04-31", False),
                ),
            ),
        ),
        "Timestamp": (
            "DATETIME(6)",
            _quoted(
                _TIMES,
                (
                    ("0000-00-00 00:00:00", False),
                    ("2024-00-01 01:00:00", False),
                    ("2024-01-00 01:00:00", False),
                    ("2023-02-29 23:59:59.999999", False),
                ),
            ),
        ),
    },
    "duckdb": {
        "Int": ("BIGINT", _WHOLE),
        "Text": ("VARCHAR", _CHARACTERS),
        "Float": (
            "DOUBLE",
            (
                ("'-0'", True),
                ("1.7976931348623157e308", True),
                ("'nan'", False),
                ("'inf'", False),
                ("'-inf'", False),
            ),
        ),
        "Decimal": (
            "DECIMAL(6, 2)",
            (
                ("0", True),
                ("100.5", True),
                ("-0.01", False),
                ("100.51", False),
                ("-9999.99", False),
            ),
        ),
        "Date": (
            "DATE",
            _quoted(
                _DAYS,
                (
                    ("0999-12-31", False),
                    ("10000-01-01", False),
                    ("0044-03-15 (BC)", False),
                    ("infinity", False),
                    ("-infinity", False),
                ),
            ),
        ),
        "Timestamp": (
            "TIMESTAMP",
            _quoted(_TIMES, (("infinity", False), ("-infinity", False))),
        ),
    },
    "sqlite": {
        # No table of these is STRICT: a blob stands in any column, a text or a REAL in others.
        "Int": (
            "BIGINT",
            (*_WHOLE, ("'abc'", False), ("2.5", False), ("X'02'", False)),
        ),
        "Bool": ("BOOLEAN", (*_FLAGS, ("'true'", False), ("0.5", False))),
        "Text": (
            "TEXT COLLATE NOCASE",
            (
                *_CHARACTERS,
                ("CHAR(97, 0)", False),
                ("CHAR(97, 0, 98, 99)", False),
                ("X'61'", False),
            ),
        ),
        "Float": (
            "DOUBLE",
            (
                ("7", True),
                ("'7 '", True),
                ("'seven'", False),
                ("X'37'", False),
                ("-0.0", True),
                ("1.7976931348623157e308", True),
                ("9e999", False),
                ("-9e999", False),
            ),
        ),
        "Date": (
            "DATE COLLATE NOCASE",
            _quoted(
                _DAYS,
                (
                    ("0999-12-31", False),
                    ("2023-02-29", False),
                    ("2024-2-01", False),
                    ("2024-01-01 ", False),
                    ("2024-01-01 00:00", False),
                    ("2460000", False),
                    ("20240101", False),
                    ("now", False),
                    ("", False),
                ),
            ),
        ),
        "Timestamp": (
            "DATETIME COLLATE NOCASE",
            (
                *_quoted(
                    _TIMES,
                    (
                        ("2024-02-29T00:00:00.000000", False),
                        ("2024-02-29 00:00:00", False),
                        ("2024-02-29 00:00:00.0000000", False),
                        ("2024-02-29 24:00:00.000000", False),
                        ("2024-01-01 24:00:00.000000", False),
                        ("2023-02-29 00:00:00.000000", False),
                        ("now", False),
                    ),
                ),
                ("'2024-02-29 00:00:00.000000' || CHAR(0)", False),
            ),
        ),
        "Decimal": (
            "VARCHAR(20) COLLATE NOCASE",
            _quoted(
                (("9999.99", True), ("-9999.99", True), ("0.00", True)),
                (
                    ("-0.01", True),
                    ("10000.00", False),
                    ("-10000.00", False),
                    ("-0.00", False),
                    ("1.5", False),
                    ("1.500", False),
                    ("01.50", False),
                    (".50", False),
                    ("+1.50", False),
                    ("1.50 ", False),
                    ("1e2", False),
                    ("1,50", False),
                    ("15", False),
                    ("99999999999999999999999.99", False),
                    ("", False),
                ),
            ),
        ),
        "UUID": (
            "BLOB",
            (
                ("ZEROBLOB(16)", True),
                ("ZEROBLOB(15)", False),
                ("ZEROBLOB(17)", False),
                ("X''", False),
                ("'0123456789abcdef'", False),
            ),
        ),
        "Bytes": ("", (("X''", True), ("X'FF00'", True), ("'a'", False), ("1", False))),
    },
}
_NARROW: dict[str, dict[str, Any]] = {
    "Int": {"min": "1", "max": "5"},
    "Text": {"max_characters": 3},
}
_BOUNDED = {"min": "0", "max": "100.5"}


def domains(root: Path, target: str) -> Path:
    """A project of a source `boxed_KIND` for each type that the target has a storage of, whose
    field `value` has the type: `VALUES` names those with a rule of their domain."""
    kinds = [
        kind
        for kind, storages in STORAGES.items()
        if TARGETS.index(target) < len(storages)
    ]
    written = {"Decimal": "Decimal(6, 2)"}
    text = "\n\n".join(
        f"shape {kind}Box:\n    id: Int\n    value: {written.get(kind, kind)} | None\n\n"
        f"source boxed_{kind.lower()}: {kind}Box = "
        + CONNECTORS[target].format(f"boxed_{kind.lower()}")
        for kind in kinds
    )
    return write(
        root,
        {"main.pietto": text + "\n"},
        contract(
            target,
            *(
                source(
                    target,
                    "main.pietto",
                    f"boxed_{kind.lower()}",
                    {"id": "Int", "value": f"{kind}?"},
                    {
                        "value": _BOUNDED
                        if (target, kind) == ("duckdb", "Decimal")
                        else _NARROW.get(kind, {})
                    },
                )
                for kind in kinds
            ),
        ),
    )


def domain_tables(target: str) -> dict[str, tuple[list[str], set[int]]]:
    """For each source of `domains` whose type has a rule of its domain, the statements that make
    and fill its table, and the ids of the rows outside the domain; a NULL is in each domain."""
    tables = {}
    for kind, (column, values) in VALUES[target].items():
        name = f"boxed_{kind.lower()}"
        rows = [*values, ("NULL", True)]
        filled = ", ".join(f"({at}, {value})" for at, (value, _) in enumerate(rows))
        tables[name] = (
            [
                f"CREATE TABLE {name} (id BIGINT, value {column})",
                f"INSERT INTO {name} VALUES {filled}",
            ],
            {at for at, (_, inside) in enumerate(rows) if not inside},
        )
    return tables


# The amounts of `costs`, a DECIMAL(20, 2), and of `rates`, a DECIMAL(20, 10). One key of a hash join
# has the digits of `rates` in MySQL, which reads the first cost as the first rate there.
COSTS = ("25000000000.00", "1.50", "9999999999.99")
RATES = ("9999999999.9999999999", "1.5000000000")
UNRATED = {"25000000000.00", "9999999999.99"}


def keys(
    root: Path,
    target: str,
    digits: tuple[tuple[int, int], tuple[int, int]] = ((20, 2), (20, 10)),
) -> Path:
    """A project whose check `rated` compares Decimals of other digits on a server."""
    held = dict(zip(("costs", "rates"), digits, strict=True))
    text = "".join(
        f"shape {name.title()}:\n    amount: Decimal({precision}, {scale})\n\n"
        f"source {name}: {name.title()} = {CONNECTORS[target].format(name)}\n\n"
        for name, (precision, scale) in held.items()
    )
    text += """relationship Same(c: Costs, r: Rates):
    c.amount == r.amount

check rated:
    from costs
    ensure any(Same(costs, r) for r in rates)
"""
    sources = []
    for name, (precision, scale) in held.items():
        entry = source(target, "main.pietto", name, {"amount": "Decimal"})
        representation = entry["fields"][0]["representation"]
        for part in ("storage", "domain"):
            stated = {"precision": precision, "scale": scale}
            representation[part] = representation[part] | stated
        sources.append(entry)
    return write(root, {"main.pietto": text}, contract(target, *sources))


# The codes of `labels`, a char(6), whose value has no space at its end, and of `prints`, a varchar(6),
# whose value has those that were stored.
CODES = {
    "labels": ("ab", "ab", "cd ", "ef", "", "x"),
    "prints": ("ab", "ab ", "cd", "ef ", " "),
}
_CHARS = """relationship Printed(l: Labels, p: Prints):
    l.code == p.code

relationship Labelled(p: Prints, l: Labels):
    p.code == l.code

check printed:
    from labels
    ensure any(Printed(labels, p) for p in prints)

check labelled:
    from prints
    ensure any(Labelled(prints, l) for l in labels)
"""


def chars(root: Path, target: str) -> Path:
    """A project whose checks `printed` and `labelled` compare a char(6) with a varchar(6)."""
    char, varchar = {
        "postgres": ("pg_char", "pg_varchar"),
        "mysql": ("my_char", "my_varchar"),
    }[target]
    text, sources = "", []
    for name, kind, key in (
        ("labels", char, "    label_key = unique(code)\n"),
        ("prints", varchar, ""),
    ):
        text += f"shape {name.title()}:\n    code: Text\n{key}\n"
        text += f"source {name}: {name.title()} = {CONNECTORS[target].format(name)}\n\n"
        most = {"code": {"max_characters": 6}}
        entry = source(target, "main.pietto", name, {"code": "Text"}, most)
        storage = {"kind": kind, "length": 6}
        entry["fields"][0]["representation"]["storage"] = storage
        sources.append(entry)
    return write(root, {"main.pietto": text + _CHARS}, contract(target, *sources))


RELIED_FIELDS = {
    "customers": {"id": "Int", "region": "Text?"},
    "orders": {"id": "Int", "customer_id": "Int", "amount": "Int?", "placed": "Date"},
    "prices": {"customer_id": "Int", "since": "Date", "price": "Int?"},
    "bills": {"id": "Int", "cost": "Decimal"},
}
_RELIED_KEYS = {
    "customers": "customer_key = unique(id)",
    "orders": "placed_key = unique(customer_id, placed)",
    "prices": "price_key = unique(customer_id, since)",
    "bills": "bill_key = unique(id)",
}
_RELIED_QUERIES = """query plain:
    from orders
    select id, amount

query nothing:
    from orders
    select amount

table averages:
    from orders
    left join customers on orders.customer_id == customers.id
    group by customers.region
    select region = customers.region, mean = avg(orders.amount)

query through:
    from averages
    where region is not None
    select region

query regions:
    from customers
    left join averages on customers.region == averages.region
    select n = avg(customers.id)

query regions_with_none:
    from customers
    left join averages on same_value(customers.region, averages.region)
    select n = avg(customers.id)

query owned_mean:
    from orders
    left join customers on same_value(orders.customer_id, customers.id)
    select mean = avg(orders.amount)

query first_owned:
    from orders
    left join customers on same_value(orders.customer_id, customers.id)
    select amount = orders.amount, region = customers.region
    order by orders.customer_id, orders.placed
    limit 2

query again:
    let other = customers
    from customers
    left join other on customers.id == other.id
    group by customers.region
    select mean = avg(customers.id)

table facts:
    from orders
    inner join customers on orders.customer_id == customers.id
    select customer_id = customers.id, region = customers.region, amount = orders.amount

query facts_mean:
    from facts
    let value = amount
    where region is not None
    select mean = avg(value)

query facts_rows:
    from facts
    select rows = count(), top = max(amount), customers = count_distinct(customer_id)

query priced:
    from orders
    left join prices on prices.customer_id == orders.customer_id and prices.since == "2024-01-01"
    select mean = avg(orders.amount)

query latest:
    from orders
    asof left join prices on orders.customer_id == prices.customer_id and orders.placed >= prices.since
    select amount = orders.amount, price = prices.price

query latest_mean:
    from orders
    asof inner join prices on orders.customer_id == prices.customer_id and orders.placed >= prices.since
    group by orders.customer_id
    select customer_id = orders.customer_id, mean = avg(orders.amount)

query first_amount:
    from orders
    group by customer_id
    select customer_id, amount = first(amount, order by placed)

query newest:
    from orders
    select amount
    order by placed desc, customer_id
    limit 3

query numbered:
    from orders
    select:
        amount
        place = row_number() window(partition by customer_id order by placed)

query earliest:
    from orders
    select placed
    order by placed
    limit 3

query costs:
    from bills
    select total = sum(cost)

query sorted_costs:
    from bills
    select cost
    order by id + 1

query customer_costs:
    from bills
    where any(c.id == bills.id for c in customers)
    select total = sum(cost)

query other_costs:
    from bills
    where not any(p.customer_id == bills.id for p in prices)
    select total = sum(cost)

table kept_bills:
    from bills
    where any(c.id == bills.id for c in customers)
    select:
        id
        cost

query kept_costs:
    from kept_bills
    select total = sum(cost)

query running_costs:
    from bills
    where any(c.id == bills.id for c in customers)
    select:
        id
        total = sum(cost) window(order by id)
"""
# Only a project captures a row or collects rows.
_RELIED_LETS = """
query priced_orders:
    let known:
        capture orders
        from prices
        where prices.since == orders.placed
        select price
    from customers
    inner join orders on orders.customer_id == customers.id
    where exists known
    select region = customers.region

table histories:
    let history:
        capture customers
        from orders
        where orders.customer_id == customers.id
        select amount
        order by customer_id, placed
    from customers
    select id, history = collect history

query like_histories:
    from histories
    group by history
    select history, customers = count()

query distinct_histories:
    from histories
    select distinct history

table joined_histories:
    from histories
    left join customers on histories.id == customers.id
    select history = histories.history

query like_joined_histories:
    from joined_histories
    group by history
    select customers = count()
"""
_READ = ["read"]


def relies(target: str) -> dict[str, dict[str, list[str]]]:
    """The rules that each table and query of `relied` relies on in its SQL for `target`, with
    their roles; a query that the target refuses is left out."""
    joined = {
        "customers.id.not_null": _READ,
        "customers.customer_key": ["fan_out"],
        "orders.customer_id.not_null": _READ,
    }
    groups = {rule: roles for rule, roles in joined.items() if "fan_out" not in roles}
    paired = {
        "orders.customer_id.not_null": _READ,
        "orders.placed.not_null": _READ,
    }
    costs = {"bills.id.not_null": _READ, "bills.cost.not_null": _READ}
    latest = paired | {
        "prices.customer_id.not_null": _READ,
        "prices.since.not_null": _READ,
        "prices.price_key": ["asof"],
    }
    # A list has its rows in one order.
    lists = paired | {"orders.placed_key": ["collect_order"]}
    found = {
        "plain": {"orders.id.not_null": _READ},
        "nothing": {},
        "averages": joined,
        # Their SQL reads the groups of `averages` and none of its values, and a group has one
        # row whatever the data is.
        "through": groups,
        "regions": groups,
        # `same_value` finds one row of a group, that of None too, and one of a key that no
        # row lacks, on which the query relies as with `==`.
        "regions_with_none": groups,
        "owned_mean": joined,
        "first_owned": {
            "customers.id.not_null": _READ,
            "customers.customer_key": ["total_order"],
        }
        | paired
        | {"orders.placed_key": ["total_order"]},
        # One source read twice has each of its rules once.
        "again": {
            "customers.id.not_null": _READ,
            "customers.customer_key": ["fan_out"],
        },
        # Each order is there once by the key of its customer. A count of the rows and what reads a
        # set of values rely on no key.
        "facts": groups,
        "facts_mean": joined,
        "facts_rows": groups,
        # One price of its customer has the date that `on` names.
        "priced": {
            "orders.customer_id.not_null": _READ,
            "prices.customer_id.not_null": _READ,
            "prices.since.not_null": _READ,
            "prices.price_key": ["fan_out"],
        },
        "latest": latest,
        # One latest price repeats no order: the JOIN's key is the aggregate's too.
        "latest_mean": latest,
        "first_amount": paired | {"orders.placed_key": ["ordered_value"]},
        "newest": paired | {"orders.placed_key": ["total_order"]},
        "numbered": paired | {"orders.placed_key": ["total_order"]},
        # The rows that tie show one date, whichever of them come first.
        "earliest": {"orders.placed.not_null": _READ},
        "costs": {"bills.cost.not_null": _READ},
        "sorted_costs": costs,
        "customer_costs": {"customers.id.not_null": _READ} | costs,
        "other_costs": {"prices.customer_id.not_null": _READ} | costs,
        "kept_bills": {"customers.id.not_null": _READ} | costs,
        "kept_costs": {"customers.id.not_null": _READ} | costs,
        "running_costs": {"customers.id.not_null": _READ} | costs,
        # `orders.placed` is read through the captured row alone.
        "priced_orders": {"customers.id.not_null": _READ}
        | paired
        | {"prices.since.not_null": _READ},
        "histories": {"customers.id.not_null": _READ} | lists,
        "like_histories": {"customers.id.not_null": _READ} | lists,
        "distinct_histories": {"customers.id.not_null": _READ} | lists,
        "joined_histories": {"customers.id.not_null": _READ} | lists,
        "like_joined_histories": {"customers.id.not_null": _READ} | lists,
    }
    if target == "sqlite":
        # Its sums need a bound of the number of rows.
        found["costs"] = {
            "bills.id.not_null": ["sum_bound"],
            "bills.cost.not_null": _READ,
            "bills.bill_key": ["sum_bound"],
        }
        # The total through a table counts the rows of its source.
        for name in ("customer_costs", "other_costs", "kept_costs", "running_costs"):
            found[name] |= {
                "bills.id.not_null": ["read", "sum_bound"],
                "bills.bill_key": ["sum_bound"],
            }
    collecting = tuple(name for name in found if "histories" in name)
    refused = {
        "mysql": ("first_amount", *collecting),
        "duckdb": ("priced_orders",),
        "sqlite": ("priced_orders", *collecting),
    }
    return {
        query: rules
        for query, rules in found.items()
        if query not in refused.get(target, ())
    }


def relies_in_file() -> dict[str, dict[str, list[str]]]:
    """`relies` of the PostgreSQL queries of `relied_file`, which has none of `_RELIED_LETS`: there
    a query relies on all that each relation it reads does."""
    found = relies("postgres")
    for name in ("through", "regions", "regions_with_none"):
        found[name] = found["averages"]
    return {name: found[name] for name in found if f" {name}:" not in _RELIED_LETS}


def relied_file(connectors: str) -> str:
    """The sources and queries of `relied` as one file, `bills.cost` an Int."""
    parts = []
    for name, fields in RELIED_FIELDS.items():
        shape = name.removesuffix("s").title()
        written = [
            f"    {field}: {kind.replace('?', ' | None').replace('Decimal', 'Int')}\n"
            for field, kind in fields.items()
        ]
        parts.append(
            f"shape {shape}:\n{''.join(written)}    {_RELIED_KEYS[name]}\n\n"
            f"source {name}: {shape} = {connectors.format(name)}\n"
        )
    return "\n".join([*parts, _RELIED_QUERIES])


def relied(root: Path, target: str) -> Path:
    """A project whose queries rely on the facts that `data.pietto` declares of its sources; a
    `bills.cost` is a Decimal, but on SQLite an Int, whose range its queries rely on."""
    data, queries = relied_file(CONNECTORS[target]).split("query plain:")
    fields = {name: dict(kinds) for name, kinds in RELIED_FIELDS.items()}
    if target == "sqlite":
        fields["bills"]["cost"] = "Int"
    else:
        data = data.replace("    cost: Int", "    cost: Decimal(6, 2)")
    names = ", ".join(f"source {name}" for name in RELIED_FIELDS)
    narrowed = {"id": {"min": "1", "max": "1000"}}
    if target == "sqlite":
        narrowed["cost"] = {"min": "-1000", "max": "1000"}
    return write(
        root,
        {
            "data.pietto": f"export {names}\n\n{data}",
            "main.pietto": f'from "data.pietto" import {names}\n\nquery plain:{queries}{_RELIED_LETS}',
        },
        contract(
            target,
            *(
                source(
                    target,
                    "data.pietto",
                    name,
                    kinds,
                    narrowed if name == "bills" else None,
                )
                for name, kinds in fields.items()
            ),
        ),
    )


RELIED_ROWS = {
    "customers": [(1, "'EU'"), (2, "NULL")],
    "orders": [
        (1, 1, 5, "'2024-01-02'"),
        (2, 1, "NULL", "'2024-01-03'"),
        (3, 2, 7, "'2024-01-03'"),
    ],
    "prices": [(1, "'2024-01-01'", 10), (2, "'2024-01-01'", "NULL")],
    "bills": [(1, 3), (2, 4)],
}


def relied_tables(types: dict[str, str]) -> list[str]:
    """Statements that make and fill the tables of `relied`, where each declared fact holds."""
    statements = []
    for name, fields in RELIED_FIELDS.items():
        columns = ", ".join(
            f"{field} {types[kind.rstrip('?')]}" for field, kind in fields.items()
        )
        rows = ", ".join(f"({', '.join(map(str, row))})" for row in RELIED_ROWS[name])
        statements += [
            f"CREATE TABLE {name} ({columns})",
            f"INSERT INTO {name} VALUES {rows}",
        ]
    return statements


def breaking(rule: str) -> str:
    """The statement that makes one violation of the rule `rule` of `relied`: a second row of the
    key's values, or a row whose field holds a NULL."""
    table, field, *_ = rule.split(".")
    row = dict(zip(RELIED_FIELDS[table], RELIED_ROWS[table][0], strict=True))
    if rule.endswith(".not_null"):
        if "id" in row:
            row["id"] = 9
        row[field] = "NULL"
    return f"INSERT INTO {table} VALUES ({', '.join(map(str, row.values()))})"
