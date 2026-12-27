"""Relations whose only JOINs are the antijoins of a `not any(...)`, read inside other tests, and
whether MySQL SQL ends each in a LIMIT (`test_sql_joins.py`, `test_sql_mysql_relations.py`)."""

SHAPES = """shape Row:
    id: Int
    key: Int | None
    id_key = unique(id)
shape Pair:
    id: Int
    key: Int | None
    pair_key = unique(id, key)
source lhs: Row = mysql.table("app.lhs")
source rhs: Row = mysql.table("app.rhs")
source pairs: Pair = mysql.table("app.pairs")
"""

_KEPT = "    where not any(r.id == {0}.key for r in rhs)\n    select {0}.id, {0}.key, seven = 7\n"
_TABLES = f"""table kept:
    from lhs
{_KEPT.format("lhs")}table named:
    from kept
    select n = id, key
table paired:
    from pairs
{_KEPT.format("pairs")}table unkeyed:
    from lhs
    where not any(r.id == lhs.key for r in rhs) and not any(r.key == lhs.id for r in rhs)
    select id, key
table nested:
    from lhs
    where not any(r.id == lhs.key and any(l.id == r.key for l in lhs) for r in rhs)
    select id
table nested_unkeyed:
    from lhs
    where not any(r.id == lhs.key and any(l.key == r.id for l in lhs) for r in rhs)
    select id
table base:
    from lhs
    select id, key
table joined:
    from base
    inner join rhs on rhs.id == base.key
    select id = base.id
table crossed:
    from base
    cross join pairs
    select id = base.id
table extended:
    from base
    left join rhs on rhs.id == base.key
    select id = base.id
table grouped:
    from lhs
    group by id
    select id, n = count()
table over_grouped:
    from lhs
    where not any(g.id == lhs.key for g in grouped)
    select id
table from_grouped:
    from grouped
    where not any(r.id == grouped.id for r in rhs)
    select id
table over_joined:
    from lhs
    where not any(j.id == lhs.key for j in joined)
    select id
table over_crossed:
    from lhs
    where not any(j.id == lhs.key for j in crossed)
    select id
table over_extended:
    from lhs
    where not any(r.id == lhs.key and any(j.id == r.key for j in extended) for r in rhs)
    select id
table latest:
    from rhs
    select id
    order by id
    limit 2
table last:
    from lhs
    where not any(t.id == lhs.key for t in latest)
    select id
table passed:
    from kept
    where kept.id > 1
    select n = kept.id, key
table twice:
    from kept
    where not any(p.id == kept.key for p in kept)
    select id, key
table once:
    from passed
    where not any(r.id == passed.key for r in rhs)
    select id = passed.n
table beside:
    from lhs
    where not any(p.id == lhs.key for p in kept)
    select id
table asked:
    from lhs
    select id, key, known = any(b.id == lhs.key for b in base)
table over_asked:
    from asked
    where not any(a.id == asked.key for a in asked)
    select id, known
table from_asked:
    from asked
    where not any(r.id == asked.key for r in rhs)
    select id, known
"""
# What an `in` reads, in projects alone.
_SETS = """table ids:
    from kept
    select id
table keys:
    from kept
    select key
table without:
    from lhs
    where lhs.key not in joined
    select id
"""
# Relations that pick among tied rows of a `let` with a limit, in projects alone.
_PICKS = """table named_least:
    let least:
        capture lhs
        from base
        where base.id == lhs.key
        select key
        order by key
        limit 1
    from lhs
    select id, key, least = scalar least.key
table over_least:
    from named_least
    where not any(n.id == named_least.key for n in named_least)
    select id, least
table picked:
    let least:
        capture lhs
        from rhs
        where rhs.id == lhs.key
        select key
        order by key
        limit 1
    from lhs
    where lhs.key not in least
    select id, key
table over_picked:
    from picked
    where not any(p.id == picked.key for p in picked)
    select id
table from_picked:
    from picked
    where not any(r.id == picked.key for r in rhs)
    select id
"""


def program(relation: str, test: str, around: str = "any", then: str = "") -> str:
    """A query whose `any(...)` or `not any(...)` holds `test` over the rows `c` of `relation`.
    `then` follows the condition: another condition, or another item of the SELECT."""
    condition, _, item = then.partition("select")
    return (
        f"{_TABLES}query result:\n    from lhs\n"
        f"    where {around}(z.key == lhs.key and {test.format(relation)} for z in rhs)"
        f"{condition}\n    select lhs.id{item}\n"
    )


def again(then: str) -> str:
    """A query that reads `kept` by its key in a test within a test, and then once more."""
    return program("kept", "any(c.id == z.key for c in {})", then=then)


def over(relation: str, then: str = "") -> str:
    """A query that reads `relation`, which reads `kept`, by its key in a test within a test,
    and `kept` so too, and `then` as `again` does."""
    nested = (
        " and any(y.id == lhs.id and any(k.id == y.key for k in kept) for y in rhs)"
    )
    return program(relation, "any(c.id == z.key for c in {})", "not any", nested + then)


# The program and its LIMITs.
CASES = {
    "the key": (program("kept", "any(c.id == z.key for c in {})"), 0),
    "the key, not any": (
        program("kept", "not any(z.key == c.id for c in {})", "not any"),
        0,
    ),
    "the key under another name": (
        program("named", "any(c.n == z.key for c in {})", "not any"),
        0,
    ),
    "the key and a range": (
        program("kept", "any(c.id == z.key and c.key > z.id for c in {})"),
        0,
    ),
    "another field": (
        program("kept", "any(c.key == z.id for c in {})", "not any"),
        1,
    ),
    "a constant": (program("kept", "not any(c.seven == z.id for c in {})"), 1),
    "a range of the key": (program("kept", "any(c.id > z.key for c in {})"), 1),
    "the key beside the relation's own field": (
        program("kept", "any(c.id == c.key + z.id for c in {})"),
        1,
    ),
    "the key or another field": (
        program("kept", "any(c.id == z.key or c.key == z.id for c in {})"),
        1,
    ),
    "both fields of a key": (
        program("paired", "any(c.id == z.id and c.key == z.key for c in {})"),
        0,
    ),
    "one field of a key of two": (
        program("paired", "any(c.id == z.id for c in {})"),
        1,
    ),
    "a not any of its own by another field": (
        program("unkeyed", "any(c.id == z.key for c in {})"),
        1,
    ),
    "an any by the key in a not any of its own": (
        program("nested", "any(c.id == z.key for c in {})"),
        0,
    ),
    "an any by another field in a not any of its own": (
        program("nested_unkeyed", "any(c.id == z.key for c in {})"),
        1,
    ),
    # The rows of a relation with a JOIN are those of two tables, so no key of one finds them.
    "a not any of its own over an inner join": (
        program("over_joined", "any(c.id == z.key for c in {})"),
        1,
    ),
    "a not any of its own over a cross join": (
        program("over_crossed", "any(c.id == z.key for c in {})", "not any"),
        1,
    ),
    # MySQL would run the LEFT JOIN again as well.
    "an any over a left join in a not any of its own": (
        program("over_extended", "any(c.id == z.key for c in {})"),
        2,
    ),
    # MySQL stores the rows of a grouped relation, and no index of the table finds them.
    "a not any of its own over a grouped relation": (
        program("over_grouped", "any(c.id == z.key for c in {})"),
        1,
    ),
    "a not any over the rows of a grouped relation": (
        program("from_grouped", "any(c.id == z.key for c in {})"),
        1,
    ),
    # The rows need this LIMIT: the test that reads `kept` holds a JOIN of its own.
    "the key beside another test": (
        program(
            "kept", "any(c.id == z.key and any(l.key == c.id for l in lhs) for c in {})"
        ),
        1,
    ),
    "a read by the key and one by another field": (
        program(
            "kept",
            "any(c.id == z.key for c in {0}) and any(d.key == z.id for d in {0})",
        ),
        3,
    ),
    # The LIMIT stores the rows for each read, so one that no key finds asks for it, wherever it
    # stands and also through a relation that MySQL merges.
    "a second test by another field": (
        again(" and not any(d.key == lhs.id for d in kept)"),
        3,
    ),
    "an item with a test by another field": (
        again("select, unknown = not any(d.key == lhs.id for d in kept)"),
        3,
    ),
    "a second test by another field of a relation over it": (
        again(" and any(p.key == lhs.id for p in passed)"),
        3,
    ),
    "a filter by another field before a later join": (
        again("").replace(
            "    where any(z",
            "    where any(d.key == lhs.id for d in kept)\n    let p = pairs\n"
            "    inner join p on p.id == lhs.id\n    where any(z",
        ),
        3,
    ),
    "a second test by the key": (
        again(" and not any(d.id == lhs.key for d in kept)"),
        0,
    ),
    "a second test by the key of a relation over it": (
        again(" and any(p.n == lhs.id for p in passed)"),
        0,
    ),
    "a second test of no outer row": (again(" and any(d.key > 5 for d in kept)"), 0),
    # The rows of `twice` need this LIMIT, as its `not any` reads a relation with one.
    "a not any of its own over a relation read by the key": (over("twice"), 1),
    # No key of the table finds a row of a relation that ends in the LIMIT, so one over it ends
    # in the LIMIT too.
    "a not any of its own over a relation read by another field": (
        over("twice", " and any(d.key == lhs.id for d in kept)"),
        6,
    ),
    "a not any of its own over a relation with an item by another field": (
        over("twice", "select, unknown = not any(d.key == lhs.id for d in kept)"),
        6,
    ),
    "a not any over the rows of a relation read by another field": (
        over("once", " and any(d.key == lhs.id for d in kept)"),
        5,
    ),
    "a not any over the rows of a relation read by the key": (over("once"), 0),
    "a not any that reads a relation read by another field": (
        over("beside", " and any(d.key == lhs.id for d in kept)"),
        5,
    ),
    # MySQL stores a relation with a test of its row among the outputs, too.
    "a not any of its own over a relation with a test in its outputs": (
        program("over_asked", "any(c.id == z.key and c.known for c in {})"),
        3,
    ),
    "a not any over the rows of a relation with a test in its outputs": (
        program("from_asked", "any(c.id == z.key and c.known for c in {})"),
        1,
    ),
}
PROJECT_CASES = CASES | {
    "an in of the key": (_SETS + program("ids", "z.key in {}"), 0),
    "a not in of the key": (_SETS + program("ids", "z.id not in {}", "not any"), 0),
    "an in of another field": (_SETS + program("keys", "z.id in {}"), 1),
    "a not in of its own over an inner join": (
        _SETS + program("without", "any(c.id == z.key for c in {})"),
        1,
    ),
    # Its LIMIT lets the statement read `latest` once more, by its name.
    "a not any of its own over a stored relation": (
        program(
            "last", "any(c.id == z.key for c in {0}) and any(d.id == z.id for d in {0})"
        ).replace(
            " for z in rhs)",
            " for z in rhs) and not any(t.id == lhs.id for t in latest)",
        ),
        5,
    ),
    "a not any of its own over a relation with a pick in its outputs": (
        _PICKS
        + program("over_least", "any(c.id == z.key and c.least > 1 for c in {})"),
        3,
    ),
    # A second read could pick other rows, so the relation that picks ends in the LIMIT itself.
    "a not any of its own over a relation that picks tied rows": (
        _PICKS + program("over_picked", "any(c.id == z.key for c in {})"),
        3,
    ),
    "a not any over the rows of a relation that picks tied rows, read twice": (
        _PICKS
        + program(
            "from_picked",
            "any(c.id == z.key for c in {0}) and not any(d.id == z.id for d in {0})",
        ),
        3,
    ),
    "a let by another field": (
        again("").replace("query result:", "table found:")
        + """query result:
    let first_of:
        capture found
        from kept
        where kept.key == found.id
        select id
        order by id
        limit 1
    from found
    let f = first_of
    left join f on True
    select id = found.id, first_id = f.id
""",
        3,
    ),
}


# A declared key of `typed`, the fields compared with it, and the LIMITs of a file and of a project.
# An index finds the rows only where the SQL compares the columns of the key as they stand: not a
# Text, which takes a COLLATE, nor a Float, and in a project no number or time under a CAST.
TYPED_FIELDS = {
    "id": "Int",
    "number": "Int",
    "price": "Decimal(12, 2)",
    "rate": "Decimal(16, 4)",
    "ratio": "Float",
    "code": "Text",
    "flag": "Bool",
    "day": "Date",
    "moment": "Timestamp",
}
TYPED = {
    "an Int beside an Int": ({"id": "number"}, 0, 0),
    "an Int beside a Decimal": ({"id": "price"}, 0, 1),
    "a Decimal beside an Int": ({"price": "number"}, 0, 0),
    "a Decimal beside a larger one": ({"price": "rate"}, 0, 0),
    "a Date": ({"day": "day"}, 0, 0),
    "a Date beside a Timestamp": ({"day": "moment"}, 0, 1),
    "a Timestamp beside a Date": ({"moment": "day"}, 0, 0),
    "an Int and a Bool": ({"id": "number", "flag": "flag"}, 0, 0),
    "a Text": ({"code": "code"}, 1, 1),
    "an Int and a Text": ({"id": "number", "code": "code"}, 1, 1),
    "a Float": ({"ratio": "ratio"}, 1, 1),
    "an Int beside a Float": ({"id": "ratio"}, 1, 1),
    "a Float beside an Int": ({"ratio": "number"}, 1, 1),
}

# Those with one field, which a project also tests by `in`: it takes one type on both sides.
MEMBERS = [
    "an Int beside an Int",
    "a Decimal beside a larger one",
    "a Date",
    "a Text",
    "a Float",
]


def typed(case: str, member: bool = False) -> str:
    """A query whose `not any` holds an `any` by the key, or an `in` of its one field, over rows
    that a `not any` by it kept."""
    pairs = TYPED[case][0]
    fields = "".join(f"    {name}: {kind}\n" for name, kind in TYPED_FIELDS.items())
    test = " and ".join(f"{{0}}.{key} == {{1}}.{other}" for key, other in pairs.items())
    ((key, other), *_) = pairs.items()
    held = (
        f"z.{other} in keys"
        if member
        else f"any({test.format('c', 'z')} for c in kept)"
    )
    return (
        f"shape Typed:\n{fields}    typed_key = unique({', '.join(pairs)})\n"
        'source typed: Typed = mysql.table("app.typed")\n'
        "table kept:\n    from typed\n"
        f"    where not any({test.format('r', 'typed')} for r in typed)\n"
        f"    select {', '.join(TYPED_FIELDS)}\n"
        f"table keys:\n    from kept\n    select {key}\n"
        "query result:\n    from typed\n    where not any(z.number == typed.number\n"
        f"        and {held} for z in typed)\n"
        "    select id\n"
    )
