"""Phase71 S10 nested Collect fixtures: a PostgreSQL Collect's authored module
and emission contract, written by hand. The S10 groups that bound them through
the private modules retired with those modules."""

import json

LOW, HIGH = -(2**63), 2**63 - 1
TEXT = {
    "kind": "text",
    "max_characters": 256,
    "encoding": "UTF8",
    "collation": "C",
    "padding": "NO PAD",
}
# Source kind, storage and domain of each flat child leaf.
LEAVES = {
    "Int8": ("Int", "pg_int8", {"kind": "int_range", "min": LOW, "max": HIGH}),
    "Int4": (
        "Int",
        "pg_int4",
        {"kind": "int_range", "min": -(2**31), "max": 2**31 - 1},
    ),
    "Int2": (
        "Int",
        "pg_int2",
        {"kind": "int_range", "min": -(2**15), "max": 2**15 - 1},
    ),
    "Bool": ("Bool", "pg_bool", {"kind": "bool01"}),
    "Text": ("Text", "pg_text", TEXT),
}
# Extended installed-product child descriptors: authored type,
# storage and domain. A Date child is derived: date_of(<label>_at).
UNOPENED = {
    "Float": (
        "Float",
        {"kind": "pg_float8"},
        {"kind": "finite_float", "format": "binary64"},
    ),
    "Decimal": (
        "Decimal(9, 2)",
        {"kind": "pg_numeric", "precision": 9, "scale": 2},
        {"kind": "decimal", "precision": 9, "scale": 2},
    ),
    "Timestamp": (
        "Timestamp",
        {"kind": "pg_timestamp", "fractional_seconds": 6},
        {"kind": "timestamp"},
    ),
    "UUID": (
        "UUID",
        {"kind": "pg_uuid"},
        {"kind": "uuid", "encoding": "standard_bytes"},
    ),
}
IBT = (("i", "Int8", False), ("b", "Bool", True), ("t", "Text", True))


def collected_input(
    p,
    children=IBT,
    *,
    alone=False,
    closed=False,
    ordered=False,
    where=None,
    kid_where=None,
):
    """A PostgreSQL Collect's module text and emission contract bytes: `rows`
    (`renamed`, unless ``alone``) collecting `members`, the `kids` of each row
    (or every kid when ``closed``) in `seq` order; ``ordered`` adds the parent's
    own ORDER BY and LIMIT, ``where`` filters the parent rows and ``kid_where``
    a captured row's kids. The contract bytes are the Collect request's
    accepted bytes."""

    def leaf(key):
        if key.startswith("Decimal(") and key.endswith(")"):
            precision, scale = (int(value.strip()) for value in key[8:-1].split(","))
            return (
                key,
                {"kind": "pg_numeric", "precision": precision, "scale": scale},
                {"kind": "decimal", "precision": precision, "scale": scale},
            )
        return LEAVES.get(key) or UNOPENED[key]

    # The kid column each child reads: a Date child derives from a Timestamp.
    columns = tuple(
        (f"{label}_at", "Timestamp", nullable)
        if key == "Date"
        else (label, key, nullable)
        for label, key, nullable in children
    )
    text = "shape Kid:\n    parent: Int\n    seq: Int\n" + "".join(
        f"    {name}: {leaf(key)[0]}{' | None' if nullable else ''}\n"
        for name, key, nullable in columns
    )
    text += "    kid_key = unique(parent, seq)\n"
    text += (
        "shape Row:\n    id: Int\n    row_key = unique(id)\n"
        'source rows: Row = postgres.table("opaque.result.fixture")\n'
        'source kids: Kid = postgres.table("opaque.result.kids")\n'
        "query result:\n    let members:\n"
        + ("" if closed else "        capture rows\n")
        + "        from kids\n"
        + (
            ""
            if closed
            else "        where kids.parent == rows.id"
            + (f" and {kid_where}" if kid_where else "")
            + "\n"
        )
        + "        select:\n"
        + "".join(
            f"            {label} = date_of({label}_at)\n"
            if key == "Date"
            else f"            {label}\n"
            for label, key, _ in children
        )
        + "        order by:\n"
        + ("            parent\n" if closed else "")
        + "            seq\n"
        + "    from rows\n"
        + (f"    where {where}\n" if where else "")
        + "    select:\n"
        + ("" if alone else "        renamed = id\n")
        + "        c = collect members\n"
        + ("    order by:\n        rows.id desc\n    limit 4\n" if ordered else "")
    )
    document = json.loads(p.emission_input("postgres"))
    rows = document["sources"][0]
    rows["fields"] = rows["fields"][:1]
    rows["fields"][0]["representation"]["nullable"] = False
    kids = json.loads(json.dumps(rows))
    kids["selector"]["name"] = kids["relation"]["name"] = "kids"

    def field(ordinal, name, key, nullable):
        spelling, storage, domain = leaf(key)
        if key in LEAVES:
            del spelling
            storage = {"kind": storage}
            if domain["kind"] == "int_range":
                domain = {
                    **domain,
                    "min": str(domain["min"]),
                    "max": str(domain["max"]),
                }
        return dict(
            ordinal=ordinal,
            name=name,
            column=name,
            representation=dict(storage=storage, nullable=nullable, domain=domain),
        )

    kids["fields"] = [
        field(0, "parent", "Int8", False),
        field(1, "seq", "Int8", False),
        *(field(2 + k, *column) for k, column in enumerate(columns)),
    ]
    document["sources"].append(kids)
    document["environment"].append(
        {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"}
    )
    return text, json.dumps(document).encode()
