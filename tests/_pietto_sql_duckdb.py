"""A DuckDB project and its contract (docs/spec/duckdb-arrow-route-v1.md):
one `duckdb.arrow("orders")` source of the four tier 1 field types, or of
`Date`, `Timestamp` and `Decimal` fields (TYPED_HEADER), and a contract that
admits every admitted statement over it."""

from __future__ import annotations

import copy
import json
import re
from pathlib import Path
from typing import Any

INT = {
    "storage": {"kind": "arrow_int64"},
    "domain": {"kind": "int_range", "min": str(-(2**63)), "max": str(2**63 - 1)},
}
REPRESENTATIONS = {
    "Int": INT,
    "Text": {
        "storage": {"kind": "arrow_string"},
        "domain": {
            "kind": "text",
            "max_characters": 100,
            "encoding": "UTF8",
            "collation": "C",
            "padding": "NO PAD",
        },
    },
    "Bool": {"storage": {"kind": "arrow_bool"}, "domain": {"kind": "bool01"}},
    "Float": {
        "storage": {"kind": "arrow_float64"},
        "domain": {"kind": "finite_float", "format": "binary64"},
    },
    "Bytes": {"storage": {"kind": "arrow_binary"}, "domain": {"kind": "bytes"}},
    "Json": {"storage": {"kind": "arrow_json_utf8"}, "domain": {"kind": "json"}},
    "UUID": {
        "storage": {"kind": "arrow_uuid_fixed_size_binary_16"},
        "domain": {"kind": "uuid", "encoding": "standard_bytes"},
    },
    "Date": {"storage": {"kind": "arrow_date32"}, "domain": {"kind": "date"}},
    "Timestamp": {
        "storage": {"kind": "arrow_timestamp_us"},
        "domain": {"kind": "timestamp"},
    },
    "Instant": {
        "storage": {"kind": "arrow_timestamp_us_utc"},
        "domain": {"kind": "instant"},
    },
}
FIELDS = (
    ("id", "Int", False),
    ("amount", "Int", False),
    ("note", "Text", True),
    ("ok", "Bool", False),
    ("price", "Float", False),
)
HEADER = """shape Order:
    id: Int
    amount: Int
    note: Text | None
    ok: Bool
    price: Float
    id_key = unique(id)
source orders: Order = duckdb.arrow("orders")
"""
PROJECTION = """table result:
    from orders
    select:
        id
        note
"""
PROJECTION_SQL = 'SELECT "c0" AS "id", "c2" AS "note" FROM temp.main."pietto_arrow_0"'
# Two keys, one nullable, each aggregate and a having on a label that is also
# a capture column's name.
GROUPED = """query result(min_total: Int):
    from orders
    group by note, ok
    select:
        note
        ok
        n = count()
        filled = count(note)
        c1 = sum(amount)
        low = min(price)
        high = max(id)
    having c1 >= min_total
"""
GROUPED_SQL = (
    'SELECT "c2" AS "note", "c3" AS "ok", count(*) AS "n", count("c2") AS "filled",'
    ' CAST(sum("c1") AS BIGINT) AS "c1", min("c4") + 0e0 AS "low", max("c0") AS "high"'
    ' FROM temp.main."pietto_arrow_0"'
    ' GROUP BY "pietto_arrow_0"."c2", "pietto_arrow_0"."c3"'
    ' HAVING CAST(sum("pietto_arrow_0"."c1") AS BIGINT) >= CAST($1 AS BIGINT)'
)

# GROUPED ordered by two aggregates and a key, each restated, then limited.
ORDERED = (
    GROUPED
    + "    order by:\n        c1 desc\n        low\n        note\n        ok\n    limit 4\n"
)
ORDERED_SQL = GROUPED_SQL + (
    ' ORDER BY CAST(sum("pietto_arrow_0"."c1") AS BIGINT) DESC NULLS LAST,'
    ' min("pietto_arrow_0"."c4") ASC NULLS LAST, "pietto_arrow_0"."c2" ASC NULLS LAST,'
    ' "pietto_arrow_0"."c3" ASC NULLS LAST LIMIT 4'
)
# Parameters of the four types, first read in another order than declared and
# one read twice, beside a signed literal, a null test and and, or and not.
PREDICATED = (
    "query result(label: Text, low: Int, flag: Bool, cap: Float):\n"
    "    from orders\n"
    "    where (low <= amount and not (note == label)) or (ok == flag and price"
    " < cap) or (amount != low and note is None and id > -3)\n"
    "    select:\n        id\n        note\n"
)
PREDICATED_SQL = (
    'SELECT "c0" AS "id", "c2" AS "note" FROM temp.main."pietto_arrow_0" WHERE'
    ' ((CAST($1 AS BIGINT) <= "c1" AND (NOT "c2" = CAST($2 AS VARCHAR)))'
    ' OR ("c3" = CAST($3 AS BOOLEAN) AND "c4" < CAST($4 AS DOUBLE)))'
    ' OR (("c1" <> CAST($1 AS BIGINT) AND "c2" IS NULL)'
    ' AND "c0" > CAST(-3 AS BIGINT))'
)


# The tier 2 types: one field of each, two Decimals of other scales.
TYPED_FIELDS = (
    ("id", "Int", False),
    ("day", "Date", True),
    ("at", "Timestamp", False),
    ("cost", "Decimal(12, 2)", True),
    ("big", "Decimal(38, 10)", False),
)
TYPED_HEADER = """shape Event:
    id: Int
    day: Date | None
    at: Timestamp
    cost: Decimal(12, 2) | None
    big: Decimal(38, 10)
    id_key = unique(id)
source orders: Event = duckdb.arrow("orders")
"""


def representation(kind: str) -> dict[str, Any]:
    """The route's representation of a field type; a `Decimal(p, s)` has its
    precision and scale in its storage and its domain."""
    if kind.startswith("Decimal("):
        precision, scale = (int(k) for k in kind[8:-1].split(","))
        pair = {"precision": precision, "scale": scale}
        return {
            "storage": {"kind": "arrow_decimal128"} | pair,
            "domain": {"kind": "decimal"} | pair,
        }
    return copy.deepcopy(REPRESENTATIONS[kind])


DATA_FIELDS = (
    ("id", "Int", False),
    ("payload", "Bytes", True),
    ("other", "Bytes", False),
    ("doc", "Json", True),
)
DATA_HEADER = """shape Packet:
    id: Int
    payload: Bytes | None
    other: Bytes
    doc: Json | None

source orders: Packet = duckdb.arrow("orders")
"""
DATA_BODY = """table result:
    from orders
    select:
        id
        payload
        doc
        equal = payload == other
        different = payload != other
        no_data = payload is None
        no_doc = doc is None
    order by id
"""

UUID_FIELDS = (("id", "Int", False), ("uid", "UUID", True), ("other", "UUID", False))
UUID_HEADER = """shape Entry:
    id: Int
    uid: UUID | None
    other: UUID

source orders: Entry = duckdb.arrow("orders")
"""
UUID_BODY = """query result(chosen: UUID | None):
    from orders
    select:
        id
        uid
        other
        given = chosen
        equal = uid == chosen
        different = other != uid
        missing = uid is None
    order by id
"""
UUID_FILTER = """query result(chosen: UUID | None, min_id: Int):
    from orders
    where (chosen is None or uid == chosen) and id >= min_id
"""
UUID_OPTIONAL = (
    UUID_FILTER
    + """    select id, minimum = min_id, missing = chosen is None, supplied = chosen is not None
    order by id
"""
)


# Two more sources: `customers`, whose shape declares a unique key, and
# `buyers`, a second source of that shape that reads the same Arrow table.
CUSTOMER = (("id", "Int", False), ("name", "Text", False), ("rate", "Float", True))
JOINED_HEADER = (
    HEADER
    + """
shape Customer:
    id: Int
    name: Text
    rate: Float | None
    key = unique(id)

source customers: Customer = duckdb.arrow("customers")
source buyers: Customer = duckdb.arrow("customers")
"""
)
# Orders joined to their customer on two equalities, one written the other
# way round, then left-joined to a buyer, filtered by a parameter.
JOINED = """query result(least: Int):
    from orders
    inner join customers on orders.amount == customers.id and customers.name == orders.note
    left join buyers on buyers.id == orders.id
    where orders.amount >= least
    select:
        id = orders.id
        name = customers.name
        rate = buyers.rate
        buyer = buyers.id
"""
# Aggregates over JOIN rows, each orders row matching one customer by its
# declared key; each qualified read names its own input.
JOINED_GROUPED = """query result(least: Int):
    from orders
    inner join customers on orders.amount == customers.id
    group by customers.name
    select:
        name = customers.name
        n = count()
        total = sum(orders.amount)
        top = max(orders.price)
    having total >= least
    order by:
        total desc
"""


# `orders` read twice through a row-input alias: each order left-joined to
# its parent, the order whose id is its amount. Each read has fields of its
# own, c0 to c4 and c5 to c9, and a registered name of its own.
SELF_JOINED = """table result:
    from orders
    let parent = orders
    left join parent on parent.id == orders.amount
    select:
        id = orders.id
        up = parent.id
        s = orders.amount + parent.amount
        r = parent.price + orders.price
"""
SELF_JOINED_SQL = (
    'SELECT "c0" AS "id", "c5" AS "up", "c1" + "c6" AS "s", CASE WHEN'
    ' isinf("c9" + "c4") THEN error(\'Pietto Float overflow: the result is'
    ' outside binary64\') ELSE ("c9" + "c4") END AS "r"'
    ' FROM temp.main."pietto_arrow_0"'
    ' LEFT JOIN temp.main."pietto_arrow_1" ON "c5" = "c1"'
)
# JOINED_HEADER with `orders` keyed by its id.
KEYED_HEADER = JOINED_HEADER.replace(
    "    price: Float\n", "    price: Float\n    key = unique(id)\n", 1
)
# Orders grouped by their parent's `ok` over KEYED_HEADER: each order
# matches at most one parent by its declared key, and each grouped, having
# and order read names its own read's registered name.
SELF_GROUPED = """query result(least: Int):
    from orders
    let parent = orders
    left join parent on parent.id == orders.amount
    group by parent.ok
    select:
        ok = parent.ok
        n = count()
        total = sum(orders.amount)
        top = max(parent.price)
    having total >= least
    order by:
        total desc
"""
# Each order joined to the orders of its note, a nullable key, filtered by a
# field of the second read.
TWIN_JOINED = """table result:
    from orders
    let twin = orders
    inner join twin on twin.note == orders.note
    where twin.price >= 0.0
    select:
        id = orders.id
        other = twin.id
"""
# A ranked query that two JOIN stages read, as in a percentile by hand: the
# row of each `ok` group that ranks last by amount, found twice. RANKED_FIRST
# finds the same rows with the ranked query on the left of the first JOIN.
_RANKED = """table ranked:
    from orders
    select:
        ok
        amount
        rn = row_number() window(partition by ok order by amount)

table counts:
    from orders
    group by ok
    select ok, n = count()

"""
RANKED_JOINS = (
    _RANKED
    + """table result:
    from counts
    let last = ranked
    inner join last on last.ok == counts.ok and last.rn == counts.n
    let other = ranked
    inner join other on other.ok == counts.ok and other.rn == counts.n
    select:
        ok = counts.ok
        n = counts.n
        high = last.amount
        again = other.amount
"""
)
RANKED_FIRST = (
    _RANKED
    + """table result:
    from ranked
    inner join counts on counts.ok == ranked.ok and counts.n == ranked.rn
    let other = ranked
    inner join other on other.ok == ranked.ok and other.rn == counts.n
    select:
        ok = ranked.ok
        n = counts.n
        high = ranked.amount
        again = other.amount
"""
)


def joined_contract() -> dict[str, Any]:
    """The contract of JOINED_HEADER's three sources."""
    return contract(
        source_entry(),
        source_entry("customers", CUSTOMER),
        source_entry("buyers", CUSTOMER, "customers"),
    )


def narrowed(document: dict[str, Any]) -> dict[str, Any]:
    """`document` with the int_range of every Int field narrowed to -1000 to
    1000, so that Int arithmetic over two fields is proved."""
    for entry in document["sources"]:
        for field in entry["fields"]:
            if field["representation"]["domain"]["kind"] == "int_range":
                field["representation"]["domain"].update(min="-1000", max="1000")
    return document


def filtered(operator: str, parameter: str = "min_amount: Int") -> str:
    return f"""query result({parameter}):
    from orders
    where amount {operator} min_amount
    select:
        id
        price
"""


def set_read_in_part(operation: str) -> str:
    """A set stage before the last over (ok, id) and (ok, amount), which differ
    only in the Int that no later stage reads; a set other than UNION ALL
    compares it, so it keeps both columns."""
    return (
        "table a:\n    from orders\n    select ok, id\n\n"
        "table b:\n    from orders\n    select ok, amount\n\n"
        f"table s:\n    {operation}:\n        from a\n        from b\n\n"
        "table result:\n    from s\n    select ok\n"
    )


def statement(name: str, value: object) -> dict[str, object]:
    return {"key": name, "scope": "statement", "value": value}


def source_entry(
    name: str = "orders",
    fields: tuple[tuple[str, str, bool], ...] = FIELDS,
    relation: str | None = None,
) -> dict[str, Any]:
    return {
        "selector": {"module": "main.pietto", "kind": "source", "name": name},
        "relation": {"namespace": "arrow", "name": relation or name},
        "scan": "arrow_registration",
        "fields": [
            {
                "ordinal": i,
                "name": field,
                "column": field,
                "representation": representation(kind) | {"nullable": nullable},
            }
            for i, (field, kind, nullable) in enumerate(fields)
        ],
        "premises": [
            {"key": key, "scope": "source", "value": True}
            for key in ("row_domain_matches", "read_only_object")
        ],
    }


def contract(*sources: dict[str, Any]) -> dict[str, Any]:
    return {
        "format": "pietto.emission-contract.v1",
        "target": {"family": "duckdb", "release": "2.0.1"},
        "sources": list(sources) or [source_entry()],
        "environment": [
            statement("client_encoding", "UTF8"),
            statement("operator_environment", "builtin_only"),
            statement("parameter_protocol", "duckdb_prepared"),
        ],
    }


def write(
    root: Path, body: str, document: dict[str, Any], header: str = HEADER
) -> Path:
    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (root / "main.pietto").write_text(header + "\n" + body, encoding="utf-8")
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    return root


def generated_project(root: Path, case: Any) -> Path:
    """The project of a generated case (tests/_pietto_harness_generated_forms.py)
    over the inputs ``t`` and ``u``."""
    import _pietto_harness_generated_forms as forms

    text = forms.module_text(case, "postgres")
    document = contract(*(source_entry(name, case.fields) for name in "tu"))
    return write(
        root, "", document, text.replace('postgres.table("app.', 'duckdb.arrow("')
    )


def loses_parameters(tokens: list[tuple[str, str, str]]) -> bool:
    """Whether DuckDB 2.0.1 would copy the rows of a statement with a parameter and no table:
    it joins those of a window with their groups where one value holds for a whole partition."""
    if all(kind != "parameter" for _, kind, _ in tokens) or any(
        text.startswith("temp.main.") for text, _, _ in tokens
    ):
        return False
    whole = "BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING"
    for at, (text, _, role) in enumerate(tokens):
        if role == "window_function" and text in (
            "count(",
            "sum(",
            "avg(",
            "min(",
            "max(",
        ):
            _, _, rest = "".join(t for t, _, _ in tokens[at:]).partition(" OVER (")
            window = rest.partition(")")[0]
            ordered = " ORDER BY " in window and not window.endswith(whole)
            if (
                window.startswith("PARTITION BY ")
                and not ordered
                and "EXCLUDE" not in window
            ):
                return True
    return False


def fenced_ctes(document: dict[str, Any]) -> dict[str, bool]:
    """Each CTE of a staged statement, read from its tokens alone, and whether
    it is `AS MATERIALIZED (`. Asserts the route page's rules for multiple
    stages: a CTE that two or more later tokens read, a JOIN stage over one,
    a stage that numbers its rows or, as "n<n>", tests those of a JOIN for None, the edges
    that each round of a walk reads, one that a
    condition, or an aggregate above a JOIN, reads by values of more than 100 columns,
    and VALUES in a statement that `loses_parameters` is fenced, and no other is; and a
    later token reads every column of a stage, but in a stage of one column and in one
    that keeps its columns:
    DISTINCT, an ordering by position, a set other than UNION ALL, VALUES, and the seeds
    of a walk, which have a None for each edge key."""
    sql = document["sql"].encode()
    tokens = [
        (sql[r["start"] : r["end"]].decode(), r["kind"], r["role"])
        for r in document["ranges"]
    ]
    found = {}
    for i, (text, kind, _) in enumerate(tokens):
        if kind == "syntax" and text in (" AS (", " AS MATERIALIZED ("):
            depth, end = 1, i
            while depth:
                end += 1
                if tokens[end][1] == "syntax":
                    depth += tokens[end][0].count("(") - tokens[end][0].count(")")
            fenced = text == " AS MATERIALIZED ("
            found[tokens[i - 1][0]] = (fenced, tokens[i + 1 : end], end)
    reads = {
        n: sum(t == n and r == "relation" for t, _, r in tokens) - 1 for n in found
    }
    stored, seeds = set(), set()
    for name, (_, body, _) in found.items():
        joined = any(k == "syntax" and " JOIN " in t for t, k, _ in body)
        inputs = [t for t, _, r in body if r == "relation"]
        shared = reads[name] > 1 or joined and any(reads.get(t, 0) > 1 for t in inputs)
        copied = any("(VALUES " in t for t, _, _ in body) and loses_parameters(tokens)
        copied |= name.startswith('"n')
        if shared or copied or any(t.startswith("row_number(") for t, _, _ in body):
            stored.add(name)
        if name in inputs:  # a walk, which joins its edges with what it reached
            stored.add(inputs[inputs.index(name) - 1])
            seeds.add(inputs[0])
    # The stage of a column, and the columns of the stored stages that its value reads, in
    # all and above the lowest JOIN; and the stages with a JOIN in what DuckDB inlines, with
    # the columns that it compares.
    held: dict[str, tuple[str, int, int]] = {}
    over: dict[str, list[str]] = {}

    def width(column: str, above: bool) -> int:
        stage, *columns = held.get(column.split(".")[-1], ("", 1, 1))
        return 1 if stage in stored else columns[above]

    # What stands before each label of a stage, and after the last: its FROM, its JOIN and
    # its conditions, but no ORDER BY, whose keys DuckDB tests by no condition. A nested
    # SELECT has labels of its own.
    stages = {}
    final = tokens[max(end for _, _, end in found.values()) + 1 :]
    for name, body in [*((n, body) for n, (_, body, _) in found.items()), ("", final)]:
        is_set = any(r == "set_operation" for _, _, r in body)
        values: list[tuple[str, list[tuple[str, str, str]]]] = []
        rest: list[tuple[str, str, str]] = []
        depth = 0
        # A sum over rows without a partner reads its value twice, which counts once.
        body = [
            token
            for before, token in zip([("", "", ""), *body], body)
            if before[0] != " IS NOT NULL THEN "
        ]
        for at, token in enumerate(body):
            text, kind, role = token
            if text == " ORDER BY " and not depth:
                body = body[:at]
                break
            if kind == "syntax":
                depth += text.count("(") - text.count(")")
            if role == "label" and (is_set or not depth):
                values.append((text, rest))
                rest = []
            else:
                rest.append(token)
        stages[name] = (is_set, body, values, rest)
    # DuckDB has a condition to push down where a stage has a `where`, or where a JOIN tests
    # anything but a column of the one side against one of the other.
    pair = r'"l"\.\S+ (?:=|<>|<=?|>=?|IS NOT DISTINCT FROM) "r"\.\S+'
    pair += "|" + pair.replace('"l"', '"_"').replace('"r"', '"l"').replace('"_"', '"r"')
    filtered = False
    for _, _, _, rest in stages.values():
        syntax = "|".join(t for t, k, _ in rest if k == "syntax")
        test = re.sub(pair, "", "".join(t for t, _, _ in rest).partition(" ON ")[2])
        filtered |= " WHERE " in syntax or re.search(r'"[lr]"\.', test) is not None
    for name, (is_set, body, values, rest) in stages.items():
        roles = [r for _, _, r in body]
        # DuckDB pushes no part of an aggregate into a set operation.
        inputs = [t for t, _, r in body if r == "relation" and not is_set]
        joins = [t for t in inputs if t in over and t not in stored]
        compared = [t for below in joins for t in over[below]]
        syntax = "|".join(t for t, k, _ in body if k == "syntax")
        # An asof JOIN has a GROUP BY of its own.
        grouped = "aggregate_open" in roles or (
            " GROUP BY " in syntax and " JOIN " not in syntax
        )
        after = [t for t, _, r in rest if r == "column"]
        # Each tested column, and whether it counts above the lowest JOIN alone.
        tested: list[tuple[str, bool]] = []
        if grouped:
            columns = [t for t, _, r in body if r == "column"] + compared
            tested = [(t, True) for t in columns]
        else:
            if filtered:
                tested = [(t, False) for t in after]
            if joins or len(inputs) > 1:
                over[name] = compared + after
        # DuckDB joins the relation that a value reads, such as that of an `any`, and tests
        # what stands after its FROM or beside `in`. A list aggregates what stands before.
        for _, value in [] if grouped or is_set else values:
            inner = {t for t, _, r in value if r == "relation"}
            listed = bool(inner)
            for text, _, role in value:
                listed &= role != "relation" and not text.endswith(" IN ")
                if (
                    role == "column"
                    and held.get(text.split(".")[-1], ("",))[0] in inner
                ):
                    tested.append((text, listed))
        if sum(width(*read) for read in tested) > max(100, 2 * len(tested)):
            deep = [read[0] for read in tested if width(*read) > 1]
            stored |= {held[t.split(".")[-1]][0] for t in deep}
        for label, value in values:
            # No condition on an aggregate goes below it, as one on a key does.
            total = any(r == "aggregate_open" for _, _, r in value)
            columns = [] if total else [t for t, _, r in value if r == "column"]
            every = sum(width(t, False) for t in columns)
            above = sum(width(t, True) for t in columns) if joins and not grouped else 1
            # Each operand of a set operation has the labels of the first.
            same = [held[label]] if label in held and held[label][0] == name else []
            every = max(1, every, *(known[1] for known in same))
            held[label] = (name, every, max(1, above, *(known[2] for known in same)))
    for name, (fenced, body, end) in found.items():
        assert fenced == (name in stored), (name, document["sql"])
        keeps = name in seeds or any(
            r in ("distinct", "order_key")
            or (r == "set_operation" and t.strip() != "UNION ALL")
            or "(VALUES " in t
            for t, _, r in body
        )
        # A column that a nested SELECT computes for its own stage is read there.
        labels, depth = set(), 0
        own = {t.split(".")[-1] for t, _, r in body if r == "column"}
        for text, kind, role in body:
            if kind == "syntax":
                depth += text.count("(") - text.count(")")
            elif (role, kind) == ("label", "identifier"):
                if not depth or text not in own:
                    labels.add(text)
        later = {t.split(".")[-1] for t, _, r in tokens[end:] if r == "column"}
        assert keeps or len(labels) < 2 or labels <= later, (name, document["sql"])
    return {name: fenced for name, (fenced, _, _) in found.items()}


_NAME = r'(?:"[^"]+"\.)?"[^"]+"'
_ASOF = re.compile(
    r" ASOF (INNER|LEFT) JOIN \(SELECT DISTINCT (.*?)"
    r' FROM ((?:temp\.main\.)?"[^"]+")(?: AS "x")? INNER JOIN \(SELECT (.*?)'
    rf'max\(({_NAME})\) AS "hi" FROM (.*?) WHERE ((?:{_NAME} IS NOT NULL(?: AND )?)+)'
    r'((?:\(.*?\)(?: AND )?)*)(?: GROUP BY (.*?))?\) AS "lb" ON (.*?)\) AS "m" ON (.*?)'
    rf' \1 JOIN \3(?: AS "r")? ON ((?:{_NAME} = {_NAME}(?: AND )?)+)'
)


def asof_joins(document: dict[str, Any]) -> int:
    """The number of backward asof JOINs of a DuckDB statement, each read from
    its SQL alone and checked against the route page's form: `"m"` is the
    DISTINCT keys and time of the joined capture, each bounded by `"lb"` (`=`
    its key, `<=` the latest earlier time), which reads the earlier rows again
    (the FROM relation and the JOINs before, or in stages the earlier input,
    as `"e"`), whose reads each skip NULL and group by the keys, and with a WHERE of
    the statement its tests of these rows; the ASOF `ON`
    tests each column of `"m"` once, its time by `>=` or `<=`; the JOIN back,
    of the same kind and capture, tests each with `=` against the joined field
    that `"m"` reads."""
    sql = document["sql"]
    found = list(_ASOF.finditer(sql))
    assert len(found) == sql.count(" ASOF "), sql
    for match in found:
        _, m, _, keys, time, rows, nulls, tests, group, bound, on, back = match.groups()
        assert nulls.endswith(" AND ") == bool(tests), sql
        nulls = nulls.removesuffix(" AND ")
        for test in tests[1:-1].split(") AND ("):
            assert test in sql[match.end() :].partition(" WHERE ")[2], sql
        before = sql[: match.start()].rsplit(" FROM ", 1)[-1]
        assert rows == before.replace(' AS "l"', ' AS "e"'), sql
        reads = [item.rsplit(" AS ", 1) for item in m.split(", ")]
        names = [f'"k{i}"' for i in range(len(reads) - 1)] + ['"t"']
        assert [name for _, name in reads] == names, sql
        earlier = [key.rsplit(" AS ", 1)[0] for key in keys.split(", ") if key]
        tested = nulls.removesuffix(" IS NOT NULL").split(" IS NOT NULL AND ")
        assert tested == [*earlier, time], sql
        assert (group or "").split(", ") == (earlier or [""]), sql
        bounds = [f'{read} = "lb".{name}' for read, name in reads[:-1]]
        assert bound.split(" AND ") == [*bounds, f'{reads[-1][0]} <= "lb"."hi"'], sql
        columns = {f'"m".{name}': read.split(".")[-1] for read, name in reads}
        for test, joined in ((on, False), (back, True)):
            unread = dict(columns)
            for item in test.split(" AND "):
                a, operator, b = item.split(" ")
                column, other = (a, b) if a.startswith('"m".') else (b, a)
                field = unread.pop(column)
                if joined:
                    assert operator == "=" and other.split(".")[-1] == field, sql
                elif column == '"m"."t"':
                    assert operator == ("<=" if column == a else ">="), sql
                else:
                    assert operator == "=", sql
            assert not unread, sql
    return len(found)
