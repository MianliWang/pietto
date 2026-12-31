"""Where MySQL reads a table once and looks no row of it up: a hidden key.

The choice between `k` and `COALESCE(k)` is about time alone, so each program here has the
same rows either way; `pietto_sql::sql::mysql_lookups` tests the reasons."""

from __future__ import annotations

from copy import deepcopy
import json
import re

import pytest

import _pietto_cli_public as cli_public
import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
from pietto import execution

SOURCES = """shape User:
    id: Int
    country: Int | None
    user_key = unique(id)
shape Event:
    id: Int
    user_id: Int | None
    kind: Int | None
    amount: Int | None
    paid: Bool | None
    note: Text | None
    score: Float | None{}
    event_key = unique(id)
shape Line:
    order_id: Int
    line_no: Int
    qty: Int | None
    line_key = unique(order_id, line_no)
shape Bare:
    user_id: Int
    amount: Int | None
source users: User = mysql.table("users")
source events: Event = mysql.table("events")
source lines: Line = mysql.table("lines")
source bare: Bare = mysql.table("bare")
"""
FIELDS = {
    "users": ["id", "country"],
    "events": ["id", "user_id", "kind", "amount", "paid", "note", "score"],
    "lines": ["order_id", "line_no", "qty"],
    "bare": ["user_id", "amount"],
}
TYPES = {
    "paid": {"storage": {"kind": "my_bool01"}, "domain": {"kind": "bool01"}},
    "score": {
        "storage": {"kind": "my_double"},
        "domain": {"kind": "finite_float", "format": "binary64"},
    },
    "note": {
        "storage": {"kind": "my_varchar", "length": 20},
        "domain": {
            "kind": "text",
            "max_characters": 20,
            "encoding": "utf8mb4",
            "collation": "utf8mb4_0900_bin",
            "padding": "NO PAD",
        },
    },
}
NEVER_NONE = {"id", "order_id", "line_no"}
CHECK = """relationship Owner(e: Event, u: User):
    e.user_id == u.id
check events_have_users:
    from events
    ensure events.user_id is None or any(Owner(events, u) for u in users)
"""
FIRST = "not any(e.user_id == events.user_id and e.id < events.id for e in events)"
WANTED = "table wanted:\n    values(user_id: Int):\n        5\n        7\n"
BY_WANTED = "    inner join wanted on wanted.user_id == events.user_id\n"
BOUNDS = "table bounds:\n    values(low: Int):\n        5\n        9\n"
SPANS = "table spans:\n    values(low: Int, high: Int):\n        5, 9\n        7, 12\n"
BESIDE = (
    BOUNDS + "query result:\n    from events\n    cross join bounds\n"
    "    where {}(e.user_id == events.user_id and {} for e in events)\n"
    "    select id = events.id\n"
)
PARENT = """    from users
    left join events on events.user_id == users.id
"""
BY_USER = "    group by user_id\n    select user_id, total = sum(amount)\n"
# A program, the columns that its SQL hides, and how many more with the check.
PROGRAMS = {
    "a row beside the others of its key": (
        f"query result:\n    from events\n    where {FIRST}\n    select id, amount\n",
        4,
        0,
    ),
    "a test of the rows outside": (
        f"query result:\n    from events\n    where kind == 1 and {FIRST}\n"
        "    select id, amount\n",
        0,
        0,
    ),
    "a test above": (
        f"query firsts:\n    from events\n    where {FIRST}\n"
        "    select id, user_id\n"
        "query result:\n    from firsts\n    where user_id == 5\n    select id\n",
        0,
        0,
    ),
    "the first rows": (
        f"query result:\n    from events\n    where {FIRST}\n    select id, amount\n"
        "    order by id\n    limit 10\n",
        0,
        0,
    ),
    "a question that is a value": (
        f"query result:\n    from events\n    select id, first = {FIRST}\n",
        0,
        0,
    ),
    "one row that a test asks for": (
        "query result:\n    from events\n    where any("
        "e.user_id == events.user_id and e.id == 4711 for e in events)\n"
        "    select id, amount\n",
        0,
        0,
    ),
    "few rows that a test reads": (
        "query rare:\n    from events\n    where kind == 1\n    select user_id\n"
        "query result:\n    from events\n"
        "    where any(r.user_id == events.user_id for r in rare)\n    select id\n",
        0,
        0,
    ),
    "a later row of a rare one": (
        "query result:\n    from events\n    where any(e.user_id == events.user_id"
        " and e.kind == 1 and e.id < events.id for e in events)\n"
        "    select id, amount\n",
        0,
        0,
    ),
    "another row of its key": (
        "query result:\n    from events\n    where any("
        "e.user_id == events.user_id and e.id != events.id for e in events)\n"
        "    select id, amount\n",
        0,
        0,
    ),
    "the keys of a list": (
        f"{WANTED}query result:\n    from events\n{BY_WANTED}    where {FIRST}\n"
        "    select id = events.id, amount\n",
        0,
        0,
    ),
    "the keys of a list, below": (
        f"{WANTED}query mine:\n    from events\n{BY_WANTED}"
        "    select id = events.id, user_id = events.user_id\n"
        "query result:\n    from mine\n    where not any("
        "e.user_id == mine.user_id and e.id < mine.id for e in events)\n    select id\n",
        0,
        0,
    ),
    "the keys of a list, above": (
        f"{WANTED}query firsts:\n    from events\n    where {FIRST}\n"
        "    select id, user_id, amount\n"
        "query result:\n    from firsts\n"
        "    inner join wanted on wanted.user_id == firsts.user_id\n"
        "    select id = firsts.id, amount\n",
        0,
        0,
    ),
    "the keys of a list, by a test": (
        f"{WANTED}query result:\n    from events\n"
        "    where any(w.user_id == events.user_id for w in wanted)"
        f" and {FIRST}\n    select id, amount\n",
        0,
        0,
    ),
    "the keys of a list, joined to the table twice": (
        f"{WANTED}query result:\n    from events\n    let e = events\n{BY_WANTED}"
        "    left join e on e.user_id == events.user_id and e.id > events.id\n"
        "    select id = events.id, other = e.id\n",
        0,
        0,
    ),
    "the row before those of a list": (
        f"{WANTED}query result:\n    from events\n    let e = events\n{BY_WANTED}"
        "    left join e on e.user_id == events.user_id and e.id == events.id - 1\n"
        "    select id = events.id, other = e.id\n",
        0,
        0,
    ),
    "the keys of a list, which the query begins with": (
        f"{WANTED}query result:\n    from wanted\n"
        "    inner join events on wanted.user_id == events.user_id\n"
        f"    where {FIRST}\n    select id = events.id, amount\n",
        0,
        0,
    ),
    # The bounds of a list may leave a few rows or the whole table, and MySQL can look the rows up by them.
    "a bound of a list": (BESIDE.format("any", "e.id > bounds.low"), 0, 0),
    "an earlier row above a bound of a list": (
        BESIDE.format("any", "e.id > bounds.low and e.id < events.id"),
        6,
        0,
    ),
    "a bound of a list outside": (
        f"{BOUNDS}query result:\n    from events\n"
        "    inner join bounds on events.id > bounds.low\n"
        f"    where {FIRST}\n    select id = events.id\n",
        0,
        0,
    ),
    "an earlier row of a value of a list": (
        BESIDE.format("any", "e.kind == bounds.low and e.id < events.id"),
        0,
        0,
    ),
    "no earlier row of a value of a list": (
        BESIDE.format("not any", "e.kind == bounds.low and e.id < events.id"),
        0,
        0,
    ),
    "an earlier row in a range of a list": (
        (
            BESIDE.replace("bounds", "spans").replace(
                BOUNDS.replace("bounds", "spans"), SPANS
            )
        ).format("any", "spans.low <= e.id <= spans.high and e.id < events.id"),
        0,
        0,
    ),
    "a range of a list outside": (
        f"{SPANS}query result:\n    from events\n"
        "    inner join spans on spans.low <= events.id <= spans.high\n"
        f"    where {FIRST}\n    select id = events.id\n",
        0,
        0,
    ),
    "a bound of a list in the where": (
        f"{BOUNDS}query result:\n    from events\n    cross join bounds\n"
        f"    where events.id > bounds.low and {FIRST}\n    select id = events.id\n",
        0,
        0,
    ),
    "the keys of a list in the where": (
        f"{WANTED}query result:\n    from events\n    cross join wanted\n"
        f"    where wanted.user_id == events.user_id and {FIRST}\n"
        "    select id = events.id\n",
        0,
        0,
    ),
    "a test beside the bound of a list in the where": (
        f"{BOUNDS}query result:\n    from events\n    cross join bounds\n"
        f"    where events.id > bounds.low and events.kind == 1 and {FIRST}\n"
        "    select id = events.id\n",
        0,
        0,
    ),
    "a computed value of a list": (
        BESIDE.format("any", "e.kind == bounds.low + 1 and e.id < events.id"),
        0,
        0,
    ),
    "a computed value that a list names": (
        BESIDE.format("any", "e.kind + 1 == bounds.low and e.id < events.id"),
        0,
        0,
    ),
    "a computed value that a list names, alone": (
        BESIDE.format("any", "e.kind + 1 == bounds.low"),
        0,
        0,
    ),
    "no row of a value of a list": (
        BESIDE.format("not any", "e.kind == bounds.low"),
        0,
        0,
    ),
    "a row of a value of a list in a LEFT JOIN": (
        f"{BOUNDS}query result:\n    from events\n    let e = events\n    cross join bounds\n"
        "    left join e on e.user_id == events.user_id and e.kind == bounds.low\n"
        "    select id = events.id, other = e.id\n",
        0,
        0,
    ),
    "no earlier row of those of a list, below": (
        f"{BOUNDS}query part:\n    from events\n"
        "    inner join bounds on events.kind == bounds.low\n"
        "    select id = events.id, user_id = events.user_id\n"
        "query result:\n    from events\n"
        f"    where {FIRST.replace('in events', 'in part')}\n    select id\n",
        0,
        0,
    ),
    # A list says how far the other row may be: MySQL would look up by the `<` alone.
    "a row at a distance of a list": (
        f"{BOUNDS}query result:\n    from events\n    let e = events\n    cross join bounds\n"
        "    left join e on e.user_id == events.user_id and e.id < events.id + bounds.low\n"
        "    select id = events.id, other = e.id\n",
        0,
        0,
    ),
    "a row at a distance of a list, in the `on` of the list": (
        f"{BOUNDS}query result:\n    from events\n    let e = events\n"
        "    left join e on e.user_id == events.user_id\n"
        "    inner join bounds on e.id < events.id + bounds.low\n"
        "    select id = events.id, other = e.id\n",
        0,
        0,
    ),
    # The months of a cohort: each row has every number of the list, and MySQL looks none up by it.
    "a computed value that a list names in a LEFT JOIN": (
        f"{BOUNDS}query result:\n    from events\n    let e = events\n    cross join bounds\n"
        "    left join e on e.user_id == events.user_id and e.kind - events.kind == bounds.low\n"
        "    select id = events.id, other = e.id\n",
        0,
        0,
    ),
    "a computed text that a list names": (
        BESIDE.replace("low: Int", "low: Text")
        .replace("        5\n        9\n", '        "a"\n')
        .format("any", "lower(e.note) == bounds.low and e.id < events.id"),
        0,
        0,
    ),
    "rows that a test leaves, below": (
        "query paid:\n    from events\n    where amount > 0\n    select user_id\n"
        "query result:\n    from events\n"
        "    where any(p.user_id == events.user_id for p in paid)\n    select id\n",
        0,
        0,
    ),
    "a list beside the rows": (
        f"{WANTED}query result:\n    from events\n    cross join wanted\n"
        f"    where {FIRST}\n    select id = events.id, wanted.user_id\n",
        0,
        0,
    ),
    "another column": (
        "query result:\n    from events\n"
        "    where any(e.user_id == events.kind for e in events)\n    select id\n",
        0,
        0,
    ),
    "a JOIN of the table with itself": (
        "query result:\n    from events\n    let e = events\n"
        "    left join e on e.user_id == events.user_id and e.kind == 1\n"
        "    select id = events.id, other = e.amount\n",
        0,
        0,
    ),
    "groups": (f"query result:\n    from events\n{BY_USER}", 1, 0),
    "groups of chosen rows": (
        f"query result:\n    from events\n    where kind == 1\n{BY_USER}",
        0,
        0,
    ),
    "groups of one key": (
        f"query result:\n    from events\n    where user_id == 5\n{BY_USER}",
        0,
        0,
    ),
    "one group, chosen above": (
        f"query totals:\n    from events\n{BY_USER}"
        "query result:\n    from totals\n    where user_id == 5\n    select total\n",
        0,
        0,
    ),
    "groups that are counted": (
        "query result:\n    from events\n    group by user_id\n"
        "    select user_id, n = count()\n",
        0,
        0,
    ),
    "the greatest of each group": (
        "query result:\n    from events\n    group by user_id\n"
        "    select user_id, top = max(amount)\n",
        0,
        0,
    ),
    "groups by the first field of a key": (
        "query result:\n    from lines\n    group by order_id\n"
        "    select order_id, total = sum(qty)\n",
        0,
        0,
    ),
    "groups of a table without a key": (
        f"query result:\n    from bare\n{BY_USER}",
        0,
        0,
    ),
    "children of every parent": (
        f"query result:\n{PARENT}    group by users.id\n"
        "    select users.id, total = sum(amount)\n",
        0,
        2,
    ),
    "children of some parents": (
        f"query result:\n{PARENT}    where country == 1\n    group by users.id\n"
        "    select users.id, total = sum(amount)\n",
        0,
        0,
    ),
    "children of a list of parents": (
        f"{WANTED}query result:\n    from users\n"
        "    inner join wanted on wanted.user_id == users.id\n"
        "    left join events on events.user_id == users.id\n"
        "    group by users.id\n    select users.id, total = sum(amount)\n",
        0,
        0,
    ),
    # MySQL makes that JOIN an inner one, which asks for no parent without a child.
    "children above a bound of a list": (
        f"{BOUNDS}query result:\n{PARENT}    cross join bounds\n"
        "    where events.amount > bounds.low\n"
        "    select users.id, events.amount\n",
        0,
        0,
    ),
    # The parents may be many more than those that have a child.
    "every child with its parent": (
        "query result:\n    from events\n"
        "    inner join users on events.user_id == users.id\n"
        "    group by country\n    select country, total = sum(amount)\n",
        0,
        0,
    ),
    # By an index of the kind MySQL can find these sooner than by one read of all.
    "children of one kind": (
        f"query result:\n{PARENT[:-1]} and events.kind == 1\n    group by users.id\n"
        "    select users.id, total = sum(amount)\n",
        0,
        0,
    ),
    "children of many kinds": (
        f"query result:\n{PARENT[:-1]} and events.kind > 1\n    group by users.id\n"
        "    select users.id, total = sum(amount)\n",
        0,
        0,
    ),
    "no earlier row of a kind beside the keys of a list": (
        f"{WANTED}query result:\n    from events\n{BY_WANTED}    where "
        f"{FIRST.replace(' for e', ' and e.kind > 1 for e')}\n    select id = events.id\n",
        0,
        0,
    ),
    "children by a chain of parents": (
        f"query viewed:\n{PARENT}    group by users.id, country\n"
        "    select users.id, country, first = min(amount)\n"
        "query result:\n    from viewed\n"
        "    left join events on events.user_id == viewed.id\n"
        "    group by viewed.id, country, first\n"
        "    select viewed.id, country, first, total = sum(amount)\n",
        0,
        4,
    ),
}


def emitted(tmp_path, body, index=""):
    """The document of `result` as it is written."""
    base = json.loads(probe.join_witness("mysql", "")["contract"])
    template = base["sources"][0]
    base["sources"] = []
    for name, fields in FIELDS.items():
        source = deepcopy(template)
        source["selector"]["name"] = source["relation"]["name"] = name
        source["fields"] = []
        for ordinal, field in enumerate(fields):
            item = deepcopy(template["fields"][field not in NEVER_NONE])
            item["representation"].update(TYPES.get(field, {}))
            if name == "bare" and field == "user_id":
                item = deepcopy(template["fields"][0])
            item.update(ordinal=ordinal, name=field, column=field)
            source["fields"].append(item)
        base["sources"].append(source)
    _, document = probe.compile_case(
        tmp_path, SOURCES.format(index) + body, probe.encoded(base).decode()
    )
    return document


def project(tmp_path, body, index=""):
    """The document of `result`, read by the independent consumer too."""
    return emission_public.decode_public(emitted(tmp_path, body, index))


def single_file(tmp_path, body, index=""):
    run = cli_public.emit_sql(
        tmp_path, SOURCES.format(index) + body, "mysql", "--format", "json"
    )
    assert run.code == 0, run.json
    return next(a["sql"] for a in run.json["artifacts"] if a["name"] == "result")


def roles(doc, name):
    return sum(item["role"] == name for item in doc["ranges"])


def hidden_keys(sql):
    """The keys that a COALESCE of one column hides; that of a sum has a 0."""
    return len(re.findall(r"COALESCE\(((?:`\w+`\.)?`\w+`)(?:, \1)?\)", sql))


@pytest.mark.parametrize("name", PROGRAMS)
@pytest.mark.parametrize("checked", [False, True])
def test_mysql_hides_the_keys_of_a_table_that_it_reads_whole(tmp_path, name, checked):
    body, hidden, more = PROGRAMS[name]
    body = CHECK * checked + body
    hidden += more * checked
    doc = project(tmp_path, body)
    assert roles(doc, "lookup_key_open") == hidden_keys(doc["sql"]) == hidden
    grouped = " GROUP BY COALESCE(" in doc["sql"]
    assert roles(doc, "hidden_key_open") == doc["sql"].count("ANY_VALUE(") == grouped
    assert hidden_keys(single_file(tmp_path, body)) == hidden


def plain_lower(sql):
    """The SQL without the COALESCE that a file writes for `lower` itself."""
    return sql.replace("COALESCE(LOWER(", "(LOWER(")


def counts(tmp_path, body):
    """Count hidden columns separately from the zero of each sum over nullable amounts."""
    doc, sql = project(tmp_path, body), plain_lower(single_file(tmp_path, body))
    sums = body.count("sum(amount)")
    assert roles(doc, "aggregate_zero_open") == sql.count("COALESCE(SUM(") == sums
    hidden = hidden_keys(doc["sql"])
    assert roles(doc, "lookup_key_open") == hidden
    assert doc["sql"].count("COALESCE(") == hidden + sums
    written = re.findall(r"COALESCE\(((?:`\w+`\.)?`\w+`), \1\)", sql)
    assert sql.count("COALESCE(") == len(written) + sums, sql
    return hidden, len(written)


@pytest.mark.parametrize(
    ("test", "known"),
    [
        ("e.kind == 1", True),
        ("1 == e.kind", True),
        ("e.kind in (1, 2)", True),
        ("1 <= e.kind <= 9", True),
        ("e.kind > 1 and 9 > e.kind", True),
        ("e.note like 'a%'", True),
        ("(e.kind == 1 or e.kind > 5 and e.kind < 9)", False),
        # Most rows may meet these.
        ("e.kind != 1", True),
        ("e.kind not in (1, 2)", True),
        ("e.kind is not None", False),
        ("e.kind == e.amount", False),
        ("e.paid == True", True),
        ("e.paid in (True, False)", True),
        ("e.kind > 1", True),
        ("e.kind > 1 and e.amount < 9", True),
        ("e.note like '%a'", True),
        ("e.note not like 'a%'", True),
        ("(e.kind == 1 or e.amount > 5)", False),
        # MySQL expects each row to have a computed value.
        ("1 == e.kind + 1", False),
        ("e.kind + 1 in (1, 2)", False),
        ("1 <= e.kind + 1 <= 9", False),
        ("lower(e.note) == 'a'", False),
        ("lower(e.note) like 'a%'", False),
    ],
)
def test_a_test_of_an_any_names_few_rows_by_its_form(tmp_path, test, known):
    """Both tests keep the index beside even a known filter of the second row."""
    test = test.replace("'", '"')
    body = (
        "query result:\n    from events\n    where any(e.user_id == events.user_id"
        f" and {test} for e in events)\n    select id\n"
    )
    for sql in (project(tmp_path, body)["sql"], single_file(tmp_path, body)):
        assert "COALESCE(" not in (plain_lower(sql) if "lower(" in test else sql), sql
    body = body.replace("where any(", "where not any(")
    assert counts(tmp_path, body) == (0, 0), (test, known)


@pytest.mark.parametrize(
    ("test", "hidden"),
    [
        ("e.id > 5", 4),
        ("e.id != 5", 4),
        ("e.id not in (5, 6)", 4),
        ("e.id not in (5, e.kind, e.amount)", 0),
        ("not (5 <= e.id <= 10)", 0),
        ("(e.id < 5 or e.id > 10)", 0),
        ("e.note != 'a'", 4),
        ("e.kind > 5 and e.amount != e.kind", 0),
        ("e.kind + 1 > 5", 0),
        ("e.note like '%a'", 4),
        # MySQL reads the rows of one value again for each row outside, by an index of its column.
        ("e.kind == 1 and e.id > 5", 5),
        ("e.paid == True", 5),
    ],
)
def test_an_any_hides_its_tests_beside_a_comparison_of_the_two_rows(
    tmp_path, test, hidden
):
    """An extra test rules out the two-field test for an earlier row, wherever it stands."""
    test = test.replace("'", '"')

    def program(kind, less):
        return (
            f"query result:\n    from events\n    where {kind}(e.user_id == events.user_id"
            f" and {test}{less} for e in events)\n    select id\n"
        )

    less = " and e.id < events.id"
    assert counts(tmp_path, program("any", less)) == (0, 0)
    assert counts(tmp_path, program("any", "")) == (0, 0)
    assert counts(tmp_path, program("not any", less)) == (0, 0), (test, hidden)
    assert counts(tmp_path, program("not any", "")) == (0, 0)
    joined = (
        "query result:\n    from events\n    let e = events\n    left join e on"
        f" e.user_id == events.user_id and {test}\n    select id = events.id, other = e.id\n"
    )
    assert counts(tmp_path, joined) == (0, 0)
    # The same test in the relation that the test reads.
    for kind, wanted in (("any", 0), ("not any", 0)):
        below = (
            f"query part:\n    from events\n    where {test.replace('e.', '')}\n"
            "    select id, user_id\n"
            "query result:\n    from events\n"
            f"    where {kind}(e.user_id == events.user_id and e.id < events.id for e in part)\n"
            "    select id\n"
        )
        assert counts(tmp_path, below) == (wanted, wanted), kind


# Known values, single values and unclassified tests all exclude a filtered self join.
TESTS = {
    "e.kind == 1": "value",
    "1 == e.kind": "value",
    "e.kind in (1,)": "value",
    # One row by a declared key, which MySQL reads once.
    "e.id == 5": "other",
    "e.id == 5 and e.kind > 1": "other",
    "e.note == 'a'": "value",
    # MySQL reads a range of one value as an equality.
    "1 <= e.kind <= 1": "value",
    "e.paid == True": "value",
    "e.kind in (1, 2)": "known",
    "1 <= e.kind <= 9": "known",
    "e.kind > 1 and 9 > e.kind": "known",
    "e.id in (5, 6) and e.kind > 1": "known",
    # MySQL sees in the plain text alone that no row meets both.
    "e.kind == 1 and e.kind > 9": "other",
    "e.kind != 1": "known",
    "e.id > 5": "known",
    "e.id not in (5, 6)": "known",
    "e.kind > 1 and e.amount < 9": "known",
    "e.note != 'a'": "known",
    "e.note like 'a%'": "known",
    "e.note not like '%a'": "known",
    "e.kind is None": "other",
    "e.kind is not None": "other",
    "e.kind == 1 and e.amount is None": "other",
    # A test of the key names the rows outside, too.
    "e.user_id == 5": "other",
    "e.user_id > 5": "other",
    "e.user_id in (5, 6) and e.kind == 1": "other",
    "e.paid": "other",
    "not e.paid": "other",
    "not (e.kind != 1)": "other",
    "not (5 <= e.id <= 10)": "other",
    "same_value(e.kind, 1)": "other",
    "e.score == 1.5": "other",
    "e.score > 1.5": "other",
    "(e.kind == 1 or e.kind == 2)": "other",
    "(e.kind == 1 or e.kind is None)": "other",
    "e.kind == e.amount": "other",
    "e.id not in (5, e.kind)": "other",
    # MySQL has no estimate for a computed value.
    "1 == e.kind + 1": "other",
    "e.kind + 1 in (1, 2)": "other",
    "1 <= e.kind + 1 <= 9": "other",
    "lower(e.note) == 'a'": "other",
}


@pytest.mark.parametrize("test", TESTS)
def test_a_key_is_hidden_beside_the_conditions_of_a_list_alone(tmp_path, test):
    """A test that stays plain beside a hidden key can make MySQL read its rows again for each row
    outside, so with any other one the statement is as it was."""
    of, test = TESTS[test], test.replace("'", '"')

    def hidden(body):
        found, written = counts(tmp_path, body)
        assert found == written
        return found

    def tested(kind, less, rows="events", test=f" and {test}"):
        return (
            f"query result:\n    from events\n    where {kind}(e.user_id == events.user_id"
            f"{test}{less} for e in {rows})\n    select id\n"
        )

    less = " and e.id < events.id"
    assert hidden(tested("any", less)) == 0
    assert hidden(tested("any", "")) == 0
    assert hidden(tested("not any", less)) == 0, of
    assert hidden(tested("not any", "")) == 0, of
    joined = (
        "query result:\n    from events\n    let e = events\n    left join e on"
        f" e.user_id == events.user_id and {test}\n    select id = events.id, other = e.id\n"
    )
    assert hidden(joined) == 0, of
    # The same test in the relation that the `any` reads.
    part = (
        f"query part:\n    from events\n    where {test.replace('e.', '')}\n"
        "    select id, user_id\n"
    )
    assert hidden(part + tested("any", less, "part", "")) == 0
    assert hidden(part + tested("not any", less, "part", "")) == 0, of


@pytest.mark.parametrize(
    ("index", "hidden"),
    [
        ("user_id", 1),
        # It holds all that is read.
        ("user_id, amount", 0),
        ("user_id, id, amount", 0),
        ("user_id, kind", 1),
        ("amount, user_id", 1),
        ("user_id, amount) when amount > (0", 1),
    ],
)
def test_a_declared_index_keeps_the_key_that_it_answers(tmp_path, index, hidden):
    body = PROGRAMS["groups"][0]
    index = f"\n    by_user = index({index})"
    assert hidden_keys(project(tmp_path, body, index)["sql"]) == hidden
    assert hidden_keys(single_file(tmp_path, body, index)) == hidden


def test_an_index_whose_next_field_a_test_reads_keeps_the_key(tmp_path):
    body = PROGRAMS["groups of chosen rows"][0]
    index = "\n    by_user = index(user_id, kind)"
    assert not hidden_keys(project(tmp_path, body, index)["sql"])
    assert not hidden_keys(single_file(tmp_path, body, index))


def test_the_rows_that_a_total_counts_are_no_reason_against_the_check(tmp_path):
    """Their test stands in the JOIN as a CASE, which no index answers."""
    body = (
        f"{CHECK}query result:\n{PARENT}"
        "    let bought = amount if kind == 1 and amount > country else None\n"
        "    group by users.id, country\n    select users.id, total = sum(bought)\n"
    )
    for sql in (
        json.loads(emitted(tmp_path, body))["sql"],
        single_file(tmp_path, body),
    ):
        assert " AND (CASE WHEN " in sql
        # The third one gives a sum over no rows its 0.
        assert sql.count("COALESCE(") == 2 + sql.count("COALESCE(SUM("), sql


@pytest.mark.parametrize(
    "matches",
    [
        "e.user_id == u.id",
        "e.user_id == u.id and e.kind == u.country",
        # Each names a field of one side twice.
        "e.user_id == u.id and e.kind == u.id",
        "e.user_id == u.id and e.user_id == u.country",
        "e.user_id == u.id and e.user_id == u.id",
    ],
)
def test_a_check_leaves_each_query_of_its_two_sources_executable(tmp_path, matches):
    """No query depends on a check, whatever its relationship names."""
    checked = CHECK.replace("e.user_id == u.id", matches)
    body = checked + PROGRAMS["children of every parent"][0]
    sql = json.loads(emitted(tmp_path, body))["sql"]
    query = execution.compile_query(
        tmp_path,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="mysql",
        emission_contract="contract.json",
    )
    assert json.loads(query.emission or "")["sql"] == sql
    # The check chooses between two texts where it names the fields of the JOIN and no other.
    assert hidden_keys(sql) == (2 if matches == "e.user_id == u.id" else 0)


@pytest.mark.parametrize(
    ("own", "order", "hidden"),
    [
        ("", "e.id < events.id", 4),
        ("", "events.id > e.id", 4),
        ("", "e.id <= events.id", 0),
        ("", "e.id != events.id", 0),
        ("", "e.id < events.amount", 0),
        ("", "e.id + 1 < events.id", 0),
        ("", "e.user_id < events.user_id", 0),
        (" and e.amount > 0", "e.id < events.id", 0),
        (" and e.kind == events.kind", "e.id < events.id", 0),
    ],
)
def test_mysql_matches_both_fields_of_an_earlier_row(tmp_path, own, order, hidden):
    body = (
        "query result:\n    from events\n"
        f"    where not any(e.user_id == events.user_id{own} and {order} for e in events)\n"
        "    select id\n"
    )
    assert counts(tmp_path, body) == (hidden, hidden)


@pytest.mark.parametrize(
    ("key", "ordered", "hidden"),
    [
        ("user_id", "id", 4),
        ("kind", "id", 0),
        ("user_id", "amount", 0),
        ("user_id", "id + 0", 0),
    ],
)
def test_mysql_traces_the_two_fields_through_renaming(tmp_path, key, ordered, hidden):
    body = (
        "query part:\n    from events\n"
        f"    select k = {key}, earlier = {ordered}\n"
        "query result:\n    from events\n"
        "    where not any(e.k == events.user_id and e.earlier < events.id for e in part)\n"
        "    select id\n"
    )
    assert counts(tmp_path, body) == (hidden, hidden)


@pytest.mark.parametrize("merged", [False, True])
@pytest.mark.parametrize("more", ["", " and e.id < events.id"])
def test_mysql_keeps_the_key_beside_a_case_in_either_place(tmp_path, merged, more):
    case = "(e.kind == 1 if e.id > 5 else e.kind == 2)"
    part, test, rows = "", f" and {case}", "events"
    if merged:
        part = (
            f"query part:\n    from events\n    where {case.replace('e.', '')}\n"
            "    select user_id, id\n"
        )
        test, rows = "", "part"
    body = (
        f"{part}query result:\n    from events\n"
        f"    where not any(e.user_id == events.user_id{test}{more} for e in {rows})\n"
        "    select id\n"
    )
    assert counts(tmp_path, body) == (0, 0)


@pytest.mark.parametrize("joined", [True, False])
def test_mysql_keeps_keys_when_only_the_list_is_filtered(tmp_path, joined):
    body = (
        f"{BOUNDS}query result:\n    from events\n    let e = events\n    cross join bounds\n"
        "    left join e on e.user_id == events.user_id\n    where bounds.low is not None\n"
        "    select id = events.id, other = e.id\n"
        if joined
        else f"{CHECK}{BOUNDS}query result:\n    from users\n    cross join bounds\n"
        "    left join events on events.user_id == users.id\n    where bounds.low is not None\n"
        "    select users.id, events.amount\n"
    )
    assert counts(tmp_path, body) == (0, 0)


@pytest.mark.parametrize("in_on", [True, False])
def test_mysql_list_distance_keeps_the_join_key_in_both_places(tmp_path, in_on):
    distance = "e.id > events.id - bounds.low and e.id < events.id"
    body = (
        f"{BOUNDS}query result:\n    from events\n    let e = events\n    cross join bounds\n"
        "    inner join e on e.kind == events.kind"
        + (" and " if in_on else "\n    where ")
        + distance
        + "\n    select id = events.id, other = e.id\n"
    )
    assert counts(tmp_path, body) == (0, 0)


@pytest.mark.parametrize(
    "extra, hidden",
    [
        ("e.amount > 0 and e.id > 5 and e.id != events.id", 6),
        ("events.id != e.id and 5 < e.id", 5),
        ("e.id > 5 and e.id < 10 and e.id != events.id", 0),
        ("e.amount == 1 and e.id > 5 and e.id != events.id", 0),
        ("e.id > 5 and e.id != events.amount", 0),
        ("e.amount > 0 and e.id != events.id", 0),
        ("e.id > bounds.low and e.id < events.id", 6),
        ("events.id > e.id and bounds.low < e.id", 6),
        ("e.amount > bounds.low and e.id < events.id", 0),
        ("not e.paid and e.id != events.id", 0),
    ],
)
def test_mysql_looks_for_a_different_row_above_a_bound(tmp_path, extra, hidden):
    listing = "bounds" in extra
    body = (
        f"{BOUNDS * listing}query result:\n    from events\n"
        + ("    cross join bounds\n" if listing else "")
        + f"    where any(e.user_id == events.user_id and {extra} for e in events)\n"
        "    group by kind\n    select kind, n = count()\n"
    )
    assert counts(tmp_path, body) == (hidden, hidden)


@pytest.mark.parametrize(
    "test, hidden",
    [
        ("u.id == lines.order_id", 1),
        ("lines.order_id == u.id", 1),
        ("u.id == lines.line_no", 0),
        ("u.id == lines.qty", 0),
        ("u.id == lines.order_id or u.id == 1", 0),
    ],
)
def test_mysql_preserves_both_group_lookup_keys_in_nested_any(tmp_path, test, hidden):
    body = f"""query counts:
    from events
    group by user_id, kind
    select user_id, kind, n = count()

query eligible:
    from lines
    inner join counts on lines.order_id == counts.user_id and lines.line_no == counts.kind
    where any(({test}) and u.country >= 1 for u in users) and lines.qty * 2 > counts.n
    select line_no = lines.line_no

query result:
    from users
    where any(e.line_no == users.id for e in eligible)
    select id
"""
    doc = project(tmp_path, body)
    assert roles(doc, "lookup_key_open") == hidden
    if hidden:
        assert re.search(r"COALESCE\(`t\d+`\.`c\d+`\)", doc["sql"])


@pytest.mark.parametrize("merged", [True, False])
def test_mysql_keeps_a_checked_key_beside_an_arbitrary_case(tmp_path, merged):
    test = "(events.kind == 1 if events.id > 5 else events.kind == 2)"
    part, where, rows = "", " and " + test, "events"
    if merged:
        part = (
            f"query part:\n    from events\n    where {test}\n"
            "    select user_id, amount\n"
        )
        where, rows = "", "part"
    body = (
        f"{CHECK}{part}query result:\n    from users\n"
        f"    left join {rows} on {rows}.user_id == users.id{where}\n"
        "    group by users.id\n    select users.id, total = sum(amount)\n"
    )
    assert counts(tmp_path, body) == (0, 0)


@pytest.mark.parametrize("merged", [True, False])
def test_mysql_uses_the_checked_parent_key_for_excluded_text(tmp_path, merged):
    test = 'events.note not like "%x%"'
    part, where, rows = "", " and " + test, "events"
    if merged:
        part = (
            f"query part:\n    from events\n    where {test}\n"
            "    select user_id, amount\n"
        )
        where, rows = "", "part"
    body = (
        f"{CHECK}{part}query result:\n    from users\n"
        f"    left join {rows} on {rows}.user_id == users.id{where}\n"
        "    group by users.id\n    select users.id, total = sum(amount)\n"
    )
    assert counts(tmp_path, body) == (2, 2)


@pytest.mark.parametrize(
    ("predicate", "hidden"),
    [
        ("kind > 1", 0),
        ("kind > 1 and amount < 10", 0),
        ("kind > 1 and kind < 10", 1),
        ("1 <= kind <= 10", 1),
    ],
)
def test_mysql_groups_a_whole_interval_of_one_field(tmp_path, predicate, hidden):
    body = f"query result:\n    from events\n    where {predicate}\n{BY_USER}"
    assert counts(tmp_path, body) == (hidden, hidden)


RANGE = "query result:\n    from events\n    let e = {}\n    {} join e on e.kind == events.kind{}\n{}    select id = events.id, other = e.id\n"
NEWEST = (
    "table newest:\n    from events\n    select:\n        id\n        kind\n"
    "        place = row_number() window(order by id)\n"
)


@pytest.mark.parametrize(
    ("other", "join", "on", "where", "hidden"),
    [
        # Both sides are fields of tables.
        ("bare", "inner", " and e.amount < events.id", "", 2),
        ("bare", "inner", "", "    where events.id >= e.amount\n", 2),
        ("bare", "inner", " and not e.amount >= events.id", "", 2),
        # Bounds on both sides, one of them behind a NOT.
        (
            "bare",
            "inner",
            " and e.amount < events.id and not e.amount < events.id - 9",
            "",
            0,
        ),
        # MySQL stores the one relation, and searches the table by its field alone.
        ("newest", "inner", " and e.id < events.id", "", 2),
        ("newest", "inner", " and e.id < events.id < e.id + 9", "", 0),
        ("newest", "inner", " and events.id < e.id < events.kind + 9", "", 2),
        ("newest", "inner", " and e.id < events.id + 1", "", 0),
        # No range of a field, no hash, or a JOIN that keeps the order of its sides.
        ("newest", "inner", " and e.id != events.id", "", 0),
        ("newest", "inner", " and events.id > 7", "", 0),
        ("newest", "left", " and e.id < events.id", "", 0),
    ],
)
def test_mysql_hides_a_range_beside_an_equality(
    tmp_path, other, join, on, where, hidden
):
    """Else MySQL looks the rows of a range up anew for each row of the other relation, most of the
    table each time, where no index serves the equality."""
    body = RANGE.format(other, join, on, where)
    if other == "newest":
        body = NEWEST + body.replace("other = e.id", "other = e.id, place = e.place")
    else:
        body = body.replace("e.kind", "e.user_id").replace("e.id", "e.amount")
    doc = project(tmp_path, body)
    assert roles(doc, "lookup_key_open") == doc["sql"].count("COALESCE(") == hidden, (
        doc["sql"]
    )


@pytest.mark.parametrize(
    ("first", "column", "hidden"),
    [
        ("left", "l", 0),
        ("left", "events", 2),
        ("inner", "l", 2),
        ("right", "events", 0),
    ],
)
def test_mysql_hides_no_range_of_the_rows_that_an_outer_join_fills(
    tmp_path, first, column, hidden
):
    """MySQL makes that JOIN an inner one for the plain comparison, and not for a COALESCE, so the
    rule for equalities below an outer JOIN would count on a test that is not there."""
    body = (
        "query result:\n    from events\n    let l = events\n    let r = events\n"
        f"    {first} join l on l.id == events.kind\n"
        f"    inner join r on r.kind == events.kind and r.amount < {column}.amount\n"
        "    select id = events.id, near = l.id, other = r.id\n"
    )
    assert project(tmp_path, body)["sql"].count("COALESCE(") == hidden


LATER = (
    "    let e = events\n"
    "    inner join e on e.user_id == events.kind and e.id > events.id\n"
)
PAIRS = "query result:\n    from events\n" + LATER
IDS = "    select id = events.id, other = e.id\n"
STAGE = "table one:\n    from events\n    where {}\n    select id, kind\n"
AFTER = (
    "query result:\n    from {0}\n    let e = events\n"
    "    inner join e on e.kind == {0}.kind and e.id > {0}.id\n"
    "    select id = {0}.id, other = e.id\n"
)
COUNTS = (
    "table later:\n    from events\n" + LATER + "    group by events.id\n"
    "    select id = events.id, n = count()\n"
    "query result:\n    from later\n    where {}\n    select id, n\n"
)
FOUND = "table found:\n    from events\n" + LATER + IDS
FOUND_ONCE = FOUND.replace(
    IDS, "    group by events.id\n    select id = events.id, other = count()\n"
)
BY_LIST = (
    WANTED + "query result:\n    from wanted\n"
    "    inner join found on found.id == wanted.user_id\n    select id = found.id, found.other\n"
)
FILTERED = "table above:\n    from found\n    where id == 5\n    select id, other\n"
ABOVE = FOUND_ONCE + FILTERED
MEMBERS = (
    ABOVE.replace("select id, other", "select id")
    + "query result:\n    from events\n    where {}\n    select id\n"
)
MASKED = (
    ABOVE.replace("select id, other", "select id")
    + "table masked:\n    from events\n    where {}\n    select id, kind\n"
    "query result:\n    from events\n"
    "    where not any(x.id == events.user_id and x.kind > events.kind for x in masked)\n"
    "    select id\n"
)
NULLABLE_MEMBERS = (
    FOUND.replace(IDS, "    select distinct id = events.id, other = e.kind\n")
    + FILTERED.replace("select id, other", "select other")
    + "query result:\n    from events\n    where {}\n    select id\n"
)
LEFT_ABOVE = (
    "query result:\n    from events\n    left join above on above.id == events.user_id\n"
    "    select id = events.id, above.other\n"
)
PLACES = (
    "table later:\n    from events\n" + LATER + "    select:\n        id = events.id\n"
    "        place = row_number() window({})\n"
    "query result:\n    from later\n    where id == 5\n    select id, place\n"
)
PARTS = (
    "query result:\n    from lines\n    let l = lines\n"
    "    inner join l on l.qty == lines.qty and l.order_id > lines.order_id\n"
    "    where {}\n    select id = lines.order_id, other = l.order_id\n"
)
# Which rows of the two relations a program names, and whether these are few.
NAMED = {
    "all": (PAIRS + IDS, False),
    "a key": (PAIRS + "    where events.id == 5\n" + IDS, True),
    "a key of the other side": (PAIRS + "    where e.id == 5\n" + IDS, True),
    "keys": (PAIRS + "    where events.id in (5, 7)\n" + IDS, True),
    "a key or a key": (
        PAIRS + "    where (events.id == 5 or events.id == 7)\n" + IDS,
        True,
    ),
    "a key or a field": (
        PAIRS + "    where (events.id == 5 or events.kind == 7)\n" + IDS,
        False,
    ),
    "no key": (PAIRS + "    where events.id not in (5, 7)\n" + IDS, False),
    "a field": (PAIRS + "    where events.kind == 5\n" + IDS, False),
    "a remainder": (PAIRS + "    where events.id % 7 == 5\n" + IDS, False),
    "a part of a key": (PARTS.format("lines.order_id == 5"), False),
    "a key of two": (PARTS.format("lines.order_id == 5 and lines.line_no == 1"), True),
    "a stage by a key": (STAGE.format("id == 5") + AFTER.format("one"), True),
    "a stage by bounds": (STAGE.format("5 < id < 9") + AFTER.format("one"), True),
    "a stage by a bound": (STAGE.format("id > 5") + AFTER.format("one"), False),
    "a stage by a field": (STAGE.format("kind == 5") + AFTER.format("one"), False),
    "a list": (
        "table one:\n    values(id: Int, kind: Int):\n        5, 1\n        7, 2\n"
        + AFTER.format("one"),
        True,
    ),
    "a total": (
        "table one:\n    from events\n    select id = max(id), kind = min(kind)\n"
        + AFTER.format("one"),
        True,
    ),
    "keys of a list": (
        WANTED + "query result:\n    from wanted\n"
        "    inner join events on events.id == wanted.user_id\n" + LATER + IDS,
        True,
    ),
    "fields of a list": (
        WANTED + "query result:\n    from wanted\n"
        "    inner join events on events.user_id == wanted.user_id\n" + LATER + IDS,
        False,
    ),
    "one row of another table": (
        "table one:\n    from users\n    where id == 5\n    select country\n"
        "query result:\n    from events\n    cross join one\n"
        + LATER
        + "    select id = events.id, other = e.id, country = one.country\n",
        False,
    ),
    "a group": (COUNTS.format("id == 5"), True),
    "a count": (COUNTS.format("n == 5"), False),
    "a window beside the key": (PLACES.format("order by events.id"), False),
    "a window of the key": (
        PLACES.format("partition by events.id order by e.id"),
        True,
    ),
    # MySQL passes the key of a JOIN only into a relation that it merges.
    "a relation by a list": (FOUND + BY_LIST, True),
    "a group by a list": (FOUND_ONCE + BY_LIST, False),
    "distinct rows by a list": (
        FOUND.replace("select", "select distinct") + BY_LIST,
        False,
    ),
    "a group in an any": (
        FOUND_ONCE + "query result:\n    from events\n"
        "    where events.id == 5 and any(f.id == events.user_id for f in found)\n    select id\n",
        False,
    ),
    # A WHERE that MySQL merges into the ON of an outer JOIN or of a `not any` goes no further.
    "a group that a left join can miss": (ABOVE + LEFT_ABOVE, False),
    "a merged join that a left join can miss": (FOUND + FILTERED + LEFT_ABOVE, True),
    "a group across two merged filters": (
        ABOVE
        + "table top:\n    from above\n    where other > 0\n    select id, other\n"
        + LEFT_ABOVE.replace("above", "top"),
        False,
    ),
    "distinct rows in a list on the right join's missing side": (
        FOUND.replace("select", "select distinct")
        + FILTERED.replace("id == 5", "id in (5, 7)")
        + LEFT_ABOVE.replace(
            "from events\n    left join above", "from above\n    right join events"
        ),
        False,
    ),
    "a group in a full join": (ABOVE + LEFT_ABOVE.replace("left", "full"), False),
    "a group in a not exists": (
        ABOVE
        + "query result:\n    let near:\n        capture events\n        from above\n"
        "        where id == events.user_id\n        select id\n    from events\n"
        "    where not exists near\n    select id\n",
        False,
    ),
    "a group in a not any": (
        ABOVE + "query result:\n    from events\n"
        "    where not any(a.id == events.user_id for a in above)\n    select id\n",
        False,
    ),
    "a group in a not in": (MEMBERS.format("id not in above"), False),
    "a negated membership": (MEMBERS.format("not (id in above)"), False),
    "a positive membership": (MEMBERS.format("id in above"), True),
    "a negated not in": (MEMBERS.format("not (id not in above)"), True),
    "a group in a negative any under any": (
        MEMBERS.format(
            "any(z.id == events.id and not any(a.id == z.id for a in above) for z in events)"
        ),
        False,
    ),
    "a group in a negative membership under any": (
        MEMBERS.format("any(z.id == events.id and z.id not in above for z in events)"),
        False,
    ),
    "a group in a negated membership under any": (
        MEMBERS.format(
            "any(z.id == events.id and not (z.id in above) for z in events)"
        ),
        False,
    ),
    "a group in a positive membership under any": (
        MEMBERS.format("any(z.id == events.id and z.id in above for z in events)"),
        True,
    ),
    "a group in a positive any under any": (
        MEMBERS.format(
            "any(z.id == events.id and any(a.id == z.id for a in above) for z in events)"
        ),
        True,
    ),
    "a nullable key compared by not in": (MEMBERS.format("user_id not in above"), True),
    "a negated membership on a nullable key": (
        MEMBERS.format("not (user_id in above)"),
        True,
    ),
    "a non-key filter drops missing rows": (
        ABOVE
        + LEFT_ABOVE.replace("    select", "    where above.other > 0\n    select"),
        True,
    ),
    "an any in a projected value on the missing side": (
        ABOVE + "table masked:\n    from events\n"
        "    select id, flag = 1 if not any(a.id == events.user_id for a in above) else 0\n"
        "query result:\n    from events\n    left join masked on events.id == masked.id\n"
        "    select id = events.id, flag = masked.flag\n",
        True,
    ),
    "a membership inside an antijoin": (
        MEMBERS.format(
            "not any(z.id == events.id and z.user_id in above for z in events)"
        ),
        False,
    ),
    "a positive any inside an antijoin": (
        MEMBERS.format(
            "not any(z.id == events.id and any(a.id == z.id for a in above) for z in events)"
        ),
        False,
    ),
    "an independent membership inside an antijoin": (
        MEMBERS.format(
            "not any(z.id == events.id and (z.kind == 3 or z.id in above) for z in events)"
        ),
        True,
    ),
    "a semijoin merged into an antijoin": (
        MASKED.format("any(a.id == events.user_id for a in above)"),
        False,
    ),
    "a positive membership merged into an antijoin": (
        MASKED.format("events.user_id in above"),
        False,
    ),
    "a double negative membership merged into an antijoin": (
        MASKED.format("not (events.id not in above)"),
        False,
    ),
    "a nullable negative membership under an antijoin": (
        MASKED.format("events.user_id not in above"),
        True,
    ),
    "a disjunction under an antijoin": (
        MASKED.format("events.id == 3 or events.id in above"),
        True,
    ),
    "a disjunction on the missing side": (
        ABOVE + "table masked:\n    from events\n"
        "    where events.id == 3 or not any(a.id == events.user_id for a in above)\n"
        "    select id\n"
        "query result:\n    from events\n    left join masked on events.id == masked.id\n"
        "    select id = events.id, ref = masked.id\n",
        True,
    ),
    "a nullable column of a negative membership": (
        NULLABLE_MEMBERS.format("id not in above"),
        True,
    ),
    "a nullable column of a negated membership": (
        NULLABLE_MEMBERS.format("not (id in above)"),
        True,
    ),
    "a nullable membership inside an any": (
        MEMBERS.format(
            "any(z.id == events.id and z.user_id not in above for z in events)"
        ),
        True,
    ),
    "an antijoin inside a value": (
        MEMBERS.replace(
            "    where {}\n    select id", "    select id, flag = {}"
        ).format(
            "1 if any(z.id == events.id and z.id not in above for z in events) else 0"
        ),
        False,
    ),
    "a negative membership beside a positive test inside an any": (
        MEMBERS.format(
            "any(z.id not in above and any(y.id == z.id for y in events) for z in events)"
        ),
        True,
    ),
    "a disjunction that can keep missing rows": (
        ABOVE
        + LEFT_ABOVE.replace(
            "    select", "    where above.other > 0 or events.id == 7\n    select"
        ),
        False,
    ),
    "a disjunction that drops all missing rows": (
        ABOVE
        + LEFT_ABOVE.replace(
            "    select", "    where above.other > 0 or above.id < 7\n    select"
        ),
        True,
    ),
    "a right join without missing rows": (
        ABOVE
        + LEFT_ABOVE.replace(
            "from events\n    left join above", "from above\n    right join events"
        ).replace("    select", "    where above.other is not None\n    select"),
        True,
    ),
    "a missing match kept by a null test": (
        ABOVE
        + LEFT_ABOVE.replace("    select", "    where above.other is None\n    select"),
        False,
    ),
    "a non-key filter through a projection": (
        ABOVE
        + "table paired:\n"
        + LEFT_ABOVE.split(":\n", 1)[1]
        + "query result:\n    from paired\n    where not (other <= 0)\n    select id, other\n",
        True,
    ),
    "another reader keeps the missing rows": (
        ABOVE
        + LEFT_ABOVE.replace("query result:", "table paired:")
        + "query result:\n    from paired\n    let p = paired\n"
        "    inner join p on p.id == paired.id\n    where paired.other > 0\n"
        "    select id = p.id, n = p.other\n",
        False,
    ),
    "a non-key filter across a limit": (
        ABOVE
        + "table paired:\n"
        + LEFT_ABOVE.split(":\n", 1)[1]
        + "    order by events.id\n    limit 10\n"
        "query result:\n    from paired\n    where other > 0\n    select id, other\n",
        False,
    ),
    "a group in an any with a filter": (
        ABOVE + "query result:\n    from events\n"
        "    where any(a.id == events.user_id for a in above)\n    select id\n",
        True,
    ),
    "a group by a where over a left join": (
        ABOVE + LEFT_ABOVE.replace("    select", "    where above.id == 5\n    select"),
        True,
    ),
    "rows of an any": (
        FOUND + "query result:\n    from bare\n"
        "    where any(f.id == bare.user_id for f in found)\n    select amount\n",
        False,
    ),
    "a value of each row": (
        FOUND + "query result:\n    from bare\n"
        "    select amount, near = 1 if any(f.id == bare.user_id for f in found) else 2\n",
        True,
    ),
    # Its key, that of a table beside itself, stays plain too.
    "a let of each row": (
        FOUND.replace("user_id", "kind")
        + "query result:\n    let near:\n        capture bare\n        from found\n"
        "        where id == bare.user_id\n        select other\n"
        "        order by other\n        limit 1\n"
        "    from bare\n    let l = near\n    left join l on True\n"
        "    select amount = bare.amount, other = l.other\n",
        True,
    ),
}


@pytest.mark.parametrize("rows", NAMED)
def test_mysql_hides_no_range_beside_the_few_rows_that_a_program_names(tmp_path, rows):
    """For them MySQL finds the range at once by an index, and it would read the whole table. A test of
    a field that is no key can leave most of a table."""
    body, few = NAMED[rows]
    sql = project(tmp_path, body)["sql"]
    assert sql.count("COALESCE(") == (0 if few else 2), sql


@pytest.mark.parametrize(
    ("day", "hidden"),
    [
        # Both dimensions are joined by a declared key, for which MySQL has an index.
        ("inner join l on l.id == events.kind", 1),
        ("inner join l on l.id + 0 == events.kind", 2),
        # One is joined by a field: MySQL would read a range of it for each fact.
        ("inner join l on l.kind == events.kind", 2),
        # The two are partners themselves.
        ("inner join l on l.id == events.kind and l.amount == r.amount", 2),
    ],
)
def test_mysql_keeps_a_range_between_two_dimensions_of_a_star(tmp_path, day, hidden):
    body = (
        "query result:\n    from events\n    let l = events\n    let r = events\n"
        f"    inner join r on r.id == events.user_id\n    {day}\n"
        "    where l.amount > r.id\n    select id = events.id, near = l.id, other = r.id\n"
    )
    doc = project(tmp_path, body)
    assert roles(doc, "lookup_key_open") == doc["sql"].count("COALESCE(") == hidden
    if hidden == 1:
        assert re.search(r"COALESCE\([^()]+\) > `", doc["sql"])


@pytest.mark.parametrize("left", ["l.id", "l.id + 1"])
@pytest.mark.parametrize("right", ["r.id + 1", "r.id - 1", "r.id + 0"])
def test_mysql_requires_bare_dimension_keys_on_both_sides(tmp_path, left, right):
    body = (
        "query result:\n    from events\n    let l = events\n    let r = events\n"
        f"    inner join r on {right} == events.user_id\n"
        f"    inner join l on events.kind == {left}\n"
        "    where l.amount < r.id\n    select id = events.id, near = l.id, other = r.id\n"
    )
    doc = project(tmp_path, body)
    assert roles(doc, "lookup_key_open") == doc["sql"].count("COALESCE(") == 2
    assert "COALESCE(" not in single_file(tmp_path, body)


@pytest.mark.parametrize(
    ("last", "hidden"),
    [
        ("", 2),
        (" and l.line_no == events.amount", 1),
        (" and l.line_no + 0 == events.amount", 2),
    ],
)
def test_mysql_checks_every_field_of_a_dimension_key(tmp_path, last, hidden):
    body = (
        "query result:\n    from events\n    let l = lines\n    let r = events\n"
        "    inner join r on r.id == events.user_id\n"
        f"    inner join l on l.order_id == events.kind{last}\n"
        "    where r.amount >= l.qty\n    select id = events.id, near = l.line_no, other = r.id\n"
    )
    doc = project(tmp_path, body)
    assert roles(doc, "lookup_key_open") == doc["sql"].count("COALESCE(") == hidden


def test_mysql_requires_both_dimensions_to_join_the_same_input(tmp_path):
    body = (
        "query result:\n    from events\n    let l = events\n    let r = events\n    let f = events\n"
        "    inner join r on r.id == events.user_id\n"
        "    inner join f on f.kind == events.kind\n"
        "    inner join l on l.id == f.user_id\n"
        "    where l.amount < r.id\n    select id = events.id, near = l.id, other = r.id\n"
    )
    doc = project(tmp_path, body)
    assert roles(doc, "lookup_key_open") == doc["sql"].count("COALESCE(") == 2


def test_mysql_keeps_a_range_alone_plain(tmp_path):
    """Without an equality there is no hash, and the range may be all that chooses the rows."""
    body = RANGE.format("bare", "inner", "", "").replace(
        "e.kind == events.kind", "e.amount < events.id"
    )
    body = body.replace("other = e.id", "other = e.amount")
    assert "COALESCE(" not in project(tmp_path, body)["sql"]


def reworded(doc, tokens):
    """The document with another text, or none, for each of these `ranges`."""
    sql, ranges = doc["sql"].encode(), doc["ranges"]
    for token, text in tokens:
        end, cut = token["end"], token["end"] - token["start"] - len(text)
        sql = sql[: token["start"]] + text.encode() + sql[end:]
        ranges = [item for item in ranges if text or item is not token]
        for item in ranges:
            item.update({k: item[k] - cut for k in ("start", "end") if item[k] >= end})
    return probe.encoded({**doc, "sql": sql.decode(), "ranges": ranges})


def test_the_replay_takes_a_key_that_is_hidden_on_both_sides_or_on_none(tmp_path):
    doc = project(tmp_path, PROGRAMS["a row beside the others of its key"][0])
    tokens = [item for item in doc["ranges"] if item["role"].startswith("lookup_key")]
    assert len(tokens) == 8
    plain = reworded(deepcopy(doc), [])
    assert emission_public.decode_public(plain) == doc

    def without(count):
        copy = deepcopy(doc)
        found = [item for item in copy["ranges"] if item in tokens][:count]
        return reworded(copy, [(token, "") for token in found])

    assert "COALESCE" not in emission_public.decode_public(without(8))["sql"]
    for count in (2, 6):
        with pytest.raises(ValueError, match="hides each of its columns or none"):
            emission_public.decode_public(without(count))


def test_the_replay_asks_the_select_for_the_key_that_its_group_by_hides(tmp_path):
    doc = project(tmp_path, PROGRAMS["groups"][0])
    shown = [item for item in doc["ranges"] if item["role"].startswith("hidden_key")]
    assert len(shown) == 2
    with pytest.raises(ValueError, match="shows a hidden key by ANY_VALUE"):
        emission_public.decode_public(reworded(doc, [(token, "") for token in shown]))


WINDOW = (
    "query result:\n    from events\n    select id, least = min({0}) window("
    "partition by kind order by id rows between {1})\n"
)


@pytest.mark.parametrize(
    ("field", "frame", "call"),
    [
        ("id", "unbounded preceding and current row", "MIN("),
        ("id", "2 preceding and 1 following", "MIN("),
        ("id", "current row and unbounded following", "MIN("),
        # A None may stand at the edge of the frame.
        ("amount", "2 preceding and current row", "MIN(COALESCE("),
        # No row may stand there, which FIRST_VALUE says.
        ("id", "3 preceding and 1 preceding", "FIRST_VALUE("),
        ("id", "1 following and 2 following", "FIRST_VALUE("),
    ],
)
def test_mysql_finds_the_extreme_of_a_frame_at_its_edge_where_a_value_stands_there(
    tmp_path, field, frame, call
):
    body = WINDOW.format(field, frame)
    for sql in (project(tmp_path, body)["sql"], single_file(tmp_path, body)):
        assert re.findall(r"((?:MIN|FIRST_VALUE)\((?:COALESCE\()?)", sql) == [call]
