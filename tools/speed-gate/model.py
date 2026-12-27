"""The tables of the speed gate: what a compiler reads of them (types, sources, contract), their DDL, and their rows.

`model/*.pietto` is the one authority for names, types, widths, keys and relationships. The rows are made here by DuckDB
from hashes of the row numbers, so every run has the same ones and nothing is downloaded. They follow TPC-H's published
distributions where a program depends on them; they are not dbgen's, and no time of this tool is a TPC-H result."""

import json
import pathlib
import re

HERE = pathlib.Path(__file__).resolve().parent
DATASETS = ("tpch", "shop", "own")

# How a contract names a column's storage, and its type in a CREATE TABLE, for each engine.
# SQLite has no exact Decimal, so money is a Float there.
STORAGE = {
    "Int": {
        "postgres": ("pg_int8", "bigint"),
        "mysql": ("my_bigint", "bigint"),
        "duckdb": ("arrow_int64", "BIGINT"),
        "sqlite": ("sqlite_integer", "INTEGER"),
    },
    "Text": {
        "postgres": ("pg_text", "text"),
        "mysql": ("my_varchar", "varchar({0})"),
        "duckdb": ("arrow_string", "VARCHAR"),
        "sqlite": ("sqlite_text", "TEXT"),
    },
    "Decimal": {
        "postgres": ("pg_numeric", "numeric({0}, {1})"),
        "mysql": ("my_decimal", "decimal({0}, {1})"),
        "duckdb": ("arrow_decimal128", "DECIMAL({0}, {1})"),
        "sqlite": ("sqlite_real", "REAL"),
    },
    "Date": {
        "postgres": ("pg_date", "date"),
        "mysql": ("my_date", "date"),
        "duckdb": ("arrow_date32", "DATE"),
        "sqlite": ("sqlite_date_text", "TEXT"),
    },
    "Timestamp": {
        "postgres": ("pg_timestamp", "timestamp(6)"),
        "mysql": ("my_datetime", "datetime(6)"),
        "duckdb": ("arrow_timestamp_us", "TIMESTAMP"),
        "sqlite": ("sqlite_timestamp_text_us", "TEXT"),
    },
}
# Text's encoding and collation, the driver's protocol, the namespace of a table, and how a source names it.
TARGET = {
    "postgres": ("UTF8", "C", "postgres_extended", "public", 'postgres.table("{1}")'),
    "mysql": (
        "utf8mb4",
        "utf8mb4_0900_bin",
        "mysql_prepared",
        "{0}",
        'mysql.table("{0}.{1}")',
    ),
    "duckdb": ("UTF8", "C", "duckdb_prepared", "arrow", 'duckdb.arrow("{1}")'),
    "sqlite": ("UTF-8", "BINARY", "sqlite_prepared", "main", 'sqlite.table("{1}")'),
}
IDENTIFIER_CASE = {"postgres": "quoted_exact", "mysql": "lower_case_table_names=0"}
RELEASE = {
    "duckdb": "2.0.1",
    "sqlite": "3.53.1",
}  # what a contract for them says; PostgreSQL's and MySQL's come from the pins

# The indexes beside the keys. A design "" has both, "keys" the declared keys alone, "bare" none.
INDEXES = [
    ("lineitem", "l_partkey, l_suppkey"),
    ("lineitem", "l_suppkey"),
    ("orders", "o_custkey"),
    ("partsupp", "ps_suppkey"),
    ("events", "user_id, event_time"),
    ("events", "event_id, ingest_id"),
    ("visits", "person_id"),
    ("visits", "status"),
]

# Rows that come after PostgreSQL's ANALYZE, as those of today do in a table that grows: it runs by itself when a tenth is new.
LATE = {"visits": "day = '2026-03-31'"}


def tables(db):
    """{table: (shape, [(column, type, its numbers, nullable)], [key columns])} of a dataset."""
    text = (HERE / f"model/{db}.pietto").read_text()
    alias = {
        m[1]: (m[2], (int(m[3]), int(m[4])))
        for m in re.finditer(r"^type (\w+) = (\w+)\((\d+), (\d+)\)", text, re.M)
    }
    found = {}
    for part in re.split(r"^# table ", text, flags=re.M)[1:]:
        table, shape = re.match(r"(\w+)\nshape (\w+):", part).groups()
        columns = []
        for m in re.finditer(
            r"^    (\w+): (\w+)( \| None)?(?:  # (\d+))?$", part, re.M
        ):
            kind, numbers = alias.get(m[2], (m[2], (int(m[4]),) if m[4] else ()))
            columns.append((m[1], kind, numbers, bool(m[3])))
        found[table] = (
            shape,
            columns,
            re.search(r"= unique\((.*)\)", part)[1].split(", "),
        )
    return found


def types(db, engine):
    text = (HERE / f"model/{db}.pietto").read_text()
    return re.sub(r"Decimal\(.*?\)", "Float", text) if engine == "sqlite" else text


def binding(db, engine):
    named = tables(db)
    lines = [
        f'from "types.pietto" import {", ".join(f"shape {shape}" for shape, *_ in named.values())}'
    ]
    lines.append("export " + ", ".join(f"source {t}" for t in named))
    for table, (shape, *_) in named.items():
        lines += [
            "",
            f"source {table}: {shape} = {TARGET[engine][4].format(db, table)}",
        ]
    return "\n".join(lines) + "\n"


def contract(db, engine, release):
    encoding, collation, protocol, namespace, _ = TARGET[engine]

    def field(at, column, kind, numbers, nullable):
        storage = {"kind": STORAGE[kind][engine][0]}
        domain = {"kind": kind.lower()}
        if kind == "Int":
            domain = {"kind": "int_range", "min": "0", "max": str(2**63 - 1)}
        elif kind == "Text":
            storage |= {"length": numbers[0]} if engine == "mysql" else {}
            domain |= {
                "max_characters": numbers[0],
                "encoding": encoding,
                "collation": collation,
                "padding": "NO PAD",
            }
        elif kind == "Decimal" and engine == "sqlite":
            domain = {"kind": "finite_float", "format": "binary64"}
        elif kind == "Decimal":
            size = dict(zip(("precision", "scale"), numbers))
            storage, domain = storage | size, domain | size
        elif kind == "Timestamp" and engine in ("postgres", "mysql"):
            storage["fractional_seconds"] = 6
        shown = {"storage": storage, "nullable": nullable, "domain": domain}
        return {
            "ordinal": at,
            "name": column,
            "column": column,
            "representation": shown,
        }

    sources = [
        {
            "selector": {"module": "binding.pietto", "kind": "source", "name": table},
            "relation": {"namespace": namespace.format(db), "name": table},
            "scan": "arrow_registration" if engine == "duckdb" else "relation_rows",
            "fields": [field(at, *column) for at, column in enumerate(columns)],
            "premises": [
                {"key": k, "scope": "source", "value": True}
                for k in ("row_domain_matches", "read_only_object")
            ],
        }
        for table, (_, columns, _) in tables(db).items()
    ]
    known = {
        "client_encoding": encoding,
        "operator_environment": "builtin_only",
        "parameter_protocol": protocol,
    }
    if engine in IDENTIFIER_CASE:
        known["identifier_case"] = IDENTIFIER_CASE[engine]
    return {
        "format": "pietto.emission-contract.v1",
        "target": {"family": engine, "release": RELEASE.get(engine, release)},
        "sources": sources,
        "environment": [
            {"key": k, "scope": "statement", "value": v} for k, v in known.items()
        ],
    }


def create(table, name, engine, design=""):
    """The CREATE TABLE of `table`, which belongs to one dataset only, under the name NAME."""
    _, columns, key = next(
        found[table] for found in map(tables, DATASETS) if table in found
    )
    lines = [
        f"{c} {STORAGE[kind][engine][1].format(*numbers)}{'' if null else ' NOT NULL'}"
        for c, kind, numbers, null in columns
    ]
    if design != "bare":
        lines.append(f"PRIMARY KEY ({', '.join(key)})")
    return f"CREATE TABLE {name} ({', '.join(lines)})"


def indexes(table, design=""):
    return [columns for t, columns in INDEXES if t == table and not design]


# ---- the rows ----

NATIONS = {
    "ALGERIA": 0, "ARGENTINA": 1, "BRAZIL": 1, "CANADA": 1, "EGYPT": 4, "ETHIOPIA": 0, "FRANCE": 3, "GERMANY": 3, "INDIA": 2,
    "INDONESIA": 2, "IRAN": 4, "IRAQ": 4, "JAPAN": 2, "JORDAN": 4, "KENYA": 0, "MOROCCO": 0, "MOZAMBIQUE": 0, "PERU": 1,
    "CHINA": 2, "ROMANIA": 3, "SAUDI ARABIA": 4, "VIETNAM": 2, "RUSSIA": 3, "UNITED KINGDOM": 3, "UNITED STATES": 1,
}  # fmt: skip
WORDS = """above according accounts across after along among bold brave busy careful carefully close courts daring deposits
 dogged even excuses express final foxes furious furiously grouches ideas instructions ironic packages pearls pending pinto
 platelets quick quickly quiet regular requests ruthless silent slow slyly special theodolites thin unusual warhorses"""


def rows(db, scale):
    """{table: SELECT} in DuckDB's SQL, after MACROS; SCALE 1 is TPC-H's scale factor 1. shop and own have one size."""
    n = {
        t: max(100, round(size * scale))
        for t, size in {
            "supplier": 10_000,
            "customer": 150_000,
            "part": 200_000,
            "orders": 1_500_000,
        }.items()
    }
    if scale < 0.01:  # for tests: a hundredth of the shop too
        n |= {"users": 100, "events": 10_000, "people": 200, "visits": 10_000}
    else:
        n |= {
            "users": 10_000,
            "events": 1_000_000,
            "people": 20_000,
            "visits": 1_000_000,
        }
    number = lambda t: f"range(1, {n[t] + 1}) AS s(i)"  # noqa: E731
    supplier_of = f"(part + nth * ({n['supplier']} // 4 + (part - 1) // {n['supplier']})) % {n['supplier']} + 1"
    price = (
        "(90000 + (part // 10) % 20001 + 100 * (part % 1000))"  # of a part, in cents
    )
    if db == "tpch":
        nations = ", ".join(
            f"({i}, '{name}', {region})"
            for i, (name, region) in enumerate(NATIONS.items())
        )
        order = f"""SELECT i, (i - 1) // 8 * 32 + (i - 1) % 8 + 1 AS orderkey, DATE '1992-01-01' + r(i, 'odate', 2406)::INTEGER AS odate FROM {number("orders")}"""
        line = f"""SELECT o.*, nth_line AS line, o.i * 8 + nth_line AS l, 1 + r(o.i * 8 + nth_line, 'part', {n["part"]}) AS part, r(o.i * 8 + nth_line, 'nth', 4) AS nth
            FROM ({order}) AS o, range(1, 8) AS x(nth_line) WHERE nth_line <= 1 + r(o.i, 'lines', 7)"""
        full = f"""SELECT *, 1 + r(l, 'qty', 50) AS qty, (1 + r(l, 'qty', 50)) * {price} AS cents, r(l, 'disc', 11) AS disc, r(l, 'tax', 9) AS tax,
            odate + (1 + r(l, 'ship', 121))::INTEGER AS shipped, odate + (1 + r(l, 'ship', 121) + 1 + r(l, 'receipt', 30))::INTEGER AS received FROM ({line})"""
        return {
            "region": "SELECT i, one(['AFRICA', 'AMERICA', 'ASIA', 'EUROPE', 'MIDDLE EAST'], i), words(i, 'region', 12, 152) FROM range(5) AS s(i)",
            "nation": f"SELECT i, name, region, words(i, 'nation', 10, 152) FROM (VALUES {nations}) AS s(i, name, region)",
            "supplier": f"""SELECT i, printf('Supplier#%09d', i), junk(i, 'saddr'), r(i, 'snation', 25), phone(i, 'snation'), money(r(i, 'sbal', 1099999) - 99999),
                words(i, 'supp', 8, 80) || CASE WHEN r(i, 'complaint', 1000) < 5 THEN ' Customer Complaints' ELSE '' END FROM {number("supplier")}""",
            "customer": f"""SELECT i, printf('Customer#%09d', i), junk(i, 'caddr'), r(i, 'cnation', 25), phone(i, 'cnation'), money(r(i, 'cbal', 1099999) - 99999),
                one(['AUTOMOBILE', 'BUILDING', 'FURNITURE', 'HOUSEHOLD', 'MACHINERY'], r(i, 'segment', 5)), words(i, 'cust', 10, 117) FROM {number("customer")}""",
            "part": f"""SELECT i, colour(r(i, 'name1', 92)) || ' ' || colour(r(i, 'name2', 92)) || ' ' || colour(r(i, 'name3', 92)) || ' ' || colour(r(i, 'name4', 92)) || ' ' || colour(r(i, 'name5', 92)),
                'Manufacturer#' || (1 + r(i, 'mfgr', 5)), 'Brand#' || (1 + r(i, 'mfgr', 5)) || (1 + r(i, 'brand', 5)),
                one(['STANDARD', 'SMALL', 'MEDIUM', 'LARGE', 'ECONOMY', 'PROMO'], r(i, 'type1', 6)) || ' ' || one(['ANODIZED', 'BURNISHED', 'PLATED', 'POLISHED', 'BRUSHED'], r(i, 'type2', 5)) || ' '
                || one(['TIN', 'NICKEL', 'BRASS', 'STEEL', 'COPPER'], r(i, 'type3', 5)), 1 + r(i, 'size', 50),
                one(['SM', 'LG', 'MED', 'JUMBO', 'WRAP'], r(i, 'box1', 5)) || ' ' || one(['CASE', 'BOX', 'BAG', 'JAR', 'PKG', 'PACK', 'CAN', 'DRUM'], r(i, 'box2', 8)),
                money({price}), words(i, 'part', 2, 23) FROM (SELECT i, i AS part FROM {number("part")})""",
            "partsupp": f"""SELECT part, {supplier_of}, 1 + r(part * 4 + nth, 'avail', 9999), money(100 + r(part * 4 + nth, 'cost', 99901)), words(part * 4 + nth, 'ps', 18, 199)
                FROM range(1, {n["part"] + 1}) AS p(part), range(4) AS s(nth) ORDER BY 1, 2""",
            "orders": f"""SELECT orderkey, 1 + r(i, 'cust', {n["customer"]} * 2 // 3) // 2 * 3 + r(i, 'cust', {n["customer"]} * 2 // 3) % 2, CASE min(shipped > DATE '1995-06-17') WHEN true THEN 'O' ELSE CASE max(shipped > DATE '1995-06-17') WHEN true THEN 'P' ELSE 'F' END END,
                (sum(cents * (100 - disc) * (100 + tax)) / 1000000)::DECIMAL(15, 2), odate, one(['1-URGENT', '2-HIGH', '3-MEDIUM', '4-NOT SPECIFIED', '5-LOW'], r(i, 'priority', 5)),
                printf('Clerk#%09d', 1 + r(i, 'clerk', {max(1, round(1000 * scale))})), 0, words(i, 'order', 7, 79) FROM ({full}) GROUP BY i, orderkey, odate ORDER BY orderkey""",
            "lineitem": f"""SELECT orderkey, part, {supplier_of}, line, qty::DECIMAL(15, 2), money(cents), money(disc), money(tax),
                CASE WHEN received <= DATE '1995-06-17' THEN one(['R', 'A'], r(l, 'flag', 2)) ELSE 'N' END, CASE WHEN shipped > DATE '1995-06-17' THEN 'O' ELSE 'F' END,
                shipped, odate + (30 + r(l, 'commit', 61))::INTEGER, received, one(['DELIVER IN PERSON', 'COLLECT COD', 'NONE', 'TAKE BACK RETURN'], r(l, 'instruct', 4)),
                one(['REG AIR', 'AIR', 'RAIL', 'SHIP', 'TRUCK', 'MAIL', 'FOB'], r(l, 'mode', 7)), words(l, 'line', 4, 44) FROM ({full}) ORDER BY orderkey, line""",
        }
    if db == "shop":
        # A user's class: 40 of 100 only view, 25 view and cart, the others buy too. Sessions of seven events, spread over 180 days;
        # every thirtieth event has the time of the one before it. 2 % of the events come a second time, later and now and then changed.
        event = f"""SELECT i, 1 + (pow(u(i, 'user'), 1.6) * {n["users"] * 9 // 10})::BIGINT AS who FROM range(1, {n["events"] * 98 // 100 + 1}) AS s(i)"""
        event = f"SELECT *, row_number() OVER (PARTITION BY who ORDER BY i) - (r(i, 'tie', 30) = 0)::INTEGER AS nth FROM ({event})"
        event = f"""SELECT *, signup(who) + to_seconds(r(who * 100000 + nth // 7, 'session', 180 * 86400) - 86400 + (nth % 7) * 700 + r(who * 100000 + nth, 'gap', 600)) AS moment,
            CASE WHEN r(who, 'class', 100) < 40 THEN 'view' WHEN r(who, 'class', 100) < 65 THEN one(['view', 'view', 'view', 'cart'], r(i, 'kind', 4))
            ELSE one(['view', 'view', 'view', 'view', 'view', 'view', 'view', 'cart', 'cart', 'buy'], r(i, 'kind', 10)) END AS kind FROM ({event})"""
        event = f"""SELECT *, CASE WHEN kind <> 'view' AND r(i, 'unknown', 20) > 0 THEN 100 + r(i, 'amount', 49901) END AS amount,
            CASE WHEN kind <> 'view' THEN one(['USD', 'EUR', 'GBP', 'EUR', 'JPY', 'BRL', 'INR', 'CAD'], r(who, 'country', 8)) END AS currency FROM ({event})"""
        event = f"""SELECT *, moment + to_seconds(r(i, 'delay', 300)) AS came FROM ({event})
            UNION ALL SELECT * REPLACE (amount + r(i, 'again', 10) // 9 AS amount), moment + to_seconds(3600 + r(i, 'late', 172800)) FROM ({event}) WHERE i % 49 = 0"""
        rate = "SELECT unnest(['USD', 'EUR', 'GBP', 'JPY', 'BRL', 'INR', 'CAD']) AS currency, unnest([1.0, 1.08, 1.27, 0.0067, 0.2, 0.012, 0.74]) AS usd, unnest([0, 0, 0, 0, 364, 306, 0]) AS first"
        return {
            "users": f"SELECT i, signup(i), CASE WHEN r(i, 'none', 20) > 0 THEN one(['US', 'DE', 'GB', 'FR', 'JP', 'BR', 'IN', 'CA'], r(i, 'country', 8)) END FROM {number('users')}",
            "events": f"""SELECT 1 + (i * 7919) % {n["events"] * 98 // 100}, who, moment, kind, amount, currency, row_number() OVER (ORDER BY came, i) FROM ({event}) ORDER BY 7""",
            "rates": f"""SELECT currency, TIMESTAMP '2023-12-01' + to_hours(6 * k), (usd * (1 + 0.05 * sin(k / 90.0 + usd * 10)))::DECIMAL(12, 6)
                FROM ({rate}), range(3044) AS s(k) WHERE k >= first ORDER BY 1, 2""",
        }
    same = "(i * 31) % 50"
    tested = {
        "campaign": "p3",
        "channel": "web",
        "device": "phone",
        "status": "done",
        "segment": "new",
    }
    said = ", ".join(
        f"CASE WHEN {same} = 3 THEN '{hit}' ELSE '{c[:3]}' || {same} END"
        for c, hit in tested.items()
    )
    return {
        "people": f"SELECT i, 'c' || (i * 7) % 100, 'r' || (i * 7) % 100, 'n' || (i * 7) % 100, 'z' || (i * 7) % 100 FROM {number('people')}",
        "visits": f"""SELECT i, 1 + (i * 7919 + i // {n["people"]}) % {n["people"]}, DATE '2026-01-01' + (i % 90)::INTEGER, {said}, i % 1000 FROM {number("visits")}""",
    }


MACROS = f"""
CREATE TEMP MACRO r(i, salt, n) AS (hash(i, salt) % n)::BIGINT;
CREATE TEMP MACRO u(i, salt) AS r(i, salt, 1000003) / 1000003;
CREATE TEMP MACRO one(list, i) AS list[i + 1];
CREATE TEMP MACRO money(cents) AS (cents / 100)::DECIMAL(15, 2);
CREATE TEMP MACRO junk(i, salt) AS left(md5(salt || i), 10 + r(i, salt, 20)::INTEGER);
CREATE TEMP MACRO phone(i, salt) AS (10 + r(i, salt, 25)) || '-' || (100 + r(i, salt || 1, 900)) || '-' || (100 + r(i, salt || 2, 900)) || '-' || (1000 + r(i, salt || 3, 9000));
CREATE TEMP MACRO words(i, salt, n, most) AS left(array_to_string([one({WORDS.split()}, r(i * 32 + k, salt, {len(WORDS.split())})) for k in range(n)], ' '), most);
CREATE TEMP MACRO colour(i) AS CASE i WHEN 0 THEN 'forest' WHEN 1 THEN 'green' ELSE 'tint' || i END;
CREATE TEMP MACRO signup(i) AS TIMESTAMP '2024-01-01' + to_seconds(r(i, 'signup', 366 * 86400));
"""


if (
    __name__ == "__main__"
):  # python model.py DATASET ENGINE RELEASE: what a compiler reads, to look at
    import sys

    dataset, engine, release = sys.argv[1:]
    print(
        types(dataset, engine),
        binding(dataset, engine),
        json.dumps(contract(dataset, engine, release), indent=1),
        sep="\n",
    )
