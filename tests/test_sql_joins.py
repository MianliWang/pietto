"""JOIN and EXISTS emission, its outer nulling and its public consumer.

Every artifact below is produced by the installed emission path from an ordinary
authored project, and every verdict is taken from the independent public consumer
reading the published bytes. No production builder, realization function or
renderer is called to decide whether a public document is acceptable.
"""

import json

import pytest

import _pietto_sql_emission as probe

TARGETS = ("postgres", "mysql")
KINDS = ("cross", "inner", "left", "right", "full", "semi", "anti")
NATIVE = {
    "cross": " CROSS JOIN ",
    "inner": " INNER JOIN ",
    "left": " LEFT JOIN ",
    "right": " RIGHT JOIN ",
    "full": " FULL JOIN ",
}
MEMBERSHIP = {"semi": " WHERE EXISTS (", "anti": " WHERE NOT EXISTS ("}
# A SEMI/ANTI JOIN is written as a JOIN-prefix `[not] any(...)`: before a later
# JOIN it is the hidden SEMI/ANTI JOIN whose membership is under test here.
LATER_JOIN = "    let later = rhs\n    cross join later\n"


def emit(tmp_path, target, body, *, link=False, policy="preserve_literals"):
    """One authored project through parse, completion, plan and emission."""
    item = probe.join_witness(target, body, link=link, policy=policy)
    _, outcome = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    return outcome


def public(outcome):
    """The independent consumer's verdict over the published bytes alone."""
    return probe.decode_public(outcome)


def document(outcome):
    return json.loads(outcome.decode())


def join_line(kind, predicate="lhs.id == r.id", name="r"):
    """The JOIN of ``name`` of ``kind``; SEMI/ANTI as the JOIN-prefix `[not] any`."""
    if kind in MEMBERSHIP:
        negation = "not " if kind == "anti" else ""
        return (
            f"    where {negation}any({predicate} for {name} in {name})\n" + LATER_JOIN
        )
    condition = "" if kind == "cross" else f" on {predicate}"
    return f"    {kind} join {name}{condition}\n"


def kinds_body(kind, *, predicate="lhs.id == r.id", select="        a = lhs.id\n"):
    return f"""query result:
    from lhs
    let r = rhs
{join_line(kind, predicate)}    select:
{select}"""


# --------------------------------------------------------------------------
# The seven kinds, per target, inside their own approved domains
# --------------------------------------------------------------------------


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("kind", KINDS)
def test_each_join_kind_emits_inside_its_own_approved_domain(tmp_path, target, kind):
    """All seven kinds preserve the authored join's bag and nullability."""
    select = (
        "        a = lhs.id\n"
        if kind in MEMBERSHIP
        else "        a = lhs.id\n        b = r.id\n"
    )
    outcome = emit(tmp_path, target, kinds_body(kind, select=select))
    doc = public(outcome)
    assert doc["status"] == "VERIFIED"
    if kind == "full" and target == "mysql":
        assert NATIVE["full"] not in doc["sql"]
        assert doc["sql"].count(" UNION ALL ") == 1
        assert doc["sql"].count(NATIVE["left"]) == 1
        assert doc["sql"].count(NATIVE["right"]) == 1
        assert all(c["nullable"] is True for c in doc["columns"])
    elif kind in MEMBERSHIP:
        # The existence test is a membership filter, never a JOIN of its own:
        # the one JOIN in the SQL is the later CROSS JOIN.
        assert MEMBERSHIP[kind] in doc["sql"]
        assert doc["sql"].count(" JOIN ") == doc["sql"].count(NATIVE["cross"]) == 1
    else:
        assert NATIVE[kind] in doc["sql"]


_HELD = "any(e.id == r.id and e.key > 1 for e in rhs)"
_PAIR = "lhs.id == r.id"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("kind", "on", "compared"),
    [
        ("left", f"{_PAIR} and {_HELD}", 1),
        ("right", _HELD, 1),
        ("left", f"{_PAIR} and not (not {_HELD} or r.key > 1)", 1),
        ("right", f"{_HELD} and {_HELD.replace('rhs', 'lhs')}", 2),
        (
            "left",
            "any(e.id == r.id and any(f.id == e.id for f in lhs) for e in rhs)",
            1,
        ),
        ("left", f"{_PAIR} and not {_HELD}", 1),
        # MySQL took `lhs.id = r.id` from the antijoin and applied it to the JOIN.
        (
            "left",
            f"{_PAIR} and not any(e.id == r.id and e.id == lhs.id for e in rhs)",
            1,
        ),
        ("right", f"not {_HELD}", 1),
        ("left", f"{_PAIR} and ({_HELD} or r.key > 1)", 0),
        ("inner", f"{_PAIR} and {_HELD}", 0),
    ],
)
def test_mysql_compares_an_outer_join_existence_test_with_one(
    tmp_path, target, kind, on, compared
):
    """MySQL makes a semijoin of an existence test that holds whenever the ON does, and
    inside an outer JOIN drops its other conditions or repeats rows."""
    doc = public(emit(tmp_path, target, kinds_body(kind, predicate=on)))
    assert doc["status"] == "VERIFIED"
    assert doc["sql"].count(") = 1)") == (compared if target == "mysql" else 0)


_EXTENDED = {
    # A filter before a RIGHT JOIN, an INNER JOIN's ON and a WHERE below it.
    "pending": f"    from lhs\n    let r = rhs\n    where {_HELD.replace('r.id', 'lhs.id')}\n    right join r on {_PAIR}\n",
    "anti": f"    from lhs\n    let r = rhs\n    where not {_HELD.replace('r.id', 'lhs.id')}\n    right join r on {_PAIR}\n",
    "unheld": f"    from lhs\n    let r = unheld\n    left join r on {_PAIR}\n",
    "inner": f"    from lhs\n    let s = rhs\n    inner join s on s.id == lhs.id and {_HELD.replace('r.id', 's.id')}\n    let r = rhs\n    right join r on {_PAIR}\n",
    "left": f"    from lhs\n    let r = held\n    left join r on {_PAIR}\n",
    "member": f"    from lhs\n    let r = member\n    left join r on {_PAIR}\n",
    "nested": f"    from lhs\n    let r = pair\n    left join r on {_PAIR}\n",
    "lateral": "    from lhs\n    let r = last\n    left join r on True\n",
    "plain": f"    from lhs\n    let r = held\n    inner join r on {_PAIR}\n",
    "limit": f"    from lhs\n    let r = few\n    left join r on {_PAIR}\n",
}
_EXTENDED_READS = """table keys:
    from lhs
    where id > 1
    select id
table held:
    from rhs
    where any(e.id == rhs.id and e.key > 1 for e in lhs)
    select id, key
table unheld:
    from rhs
    where not any(e.id == rhs.id and e.key > 1 for e in lhs)
    select id, key
table member:
    from rhs
    where id in keys and key > 1
    select id, key
table pair:
    from rhs
    let h = held
    inner join h on h.id == rhs.id
    select id = rhs.id, key = h.key
table few:
    from rhs
    where any(e.id == rhs.id and e.key > 1 for e in lhs)
    select id, key
    order by id
    limit 3
"""
_LAST = """    let last:
        capture lhs
        from rhs
        where rhs.key == lhs.id and exists keys
        select id, key
"""


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("shape", _EXTENDED)
def test_mysql_compares_each_test_that_an_outer_join_reaches(tmp_path, target, shape):
    """MySQL merges a CTE and a LATERAL body into their reader, where an outer JOIN
    holds their WHERE and their ON."""
    body = (
        f"{_EXTENDED_READS}query result:\n{_LAST if shape == 'lateral' else ''}"
        f"{_EXTENDED[shape]}    select:\n        a = lhs.id\n        b = r.id\n"
    )
    doc = public(emit(tmp_path, target, body))
    assert doc["status"] == "VERIFIED"
    compared = target == "mysql" and shape not in {"plain", "limit"}
    assert doc["sql"].count(") = 1)") == compared


_ROWLESS = "any(e.key > 1 for e in rhs)"
_ROWLESS_BODY = (
    "table keys:\n    from lhs\n    where id > 1\n    select id\n"
    "query result:\n    from lhs\n    where {}\n    select:\n        a = lhs.id\n"
)


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("where", "compared"),
    [
        (f"{_ROWLESS} and lhs.id in keys", 1),
        ("exists keys and lhs.id in keys", 1),
        ("2 in keys and any(e.id == lhs.id for e in rhs)", 1),
        (f"lhs.id in keys and not (not {_ROWLESS} or lhs.key > 1)", 1),
        (f"not {_ROWLESS} and lhs.id in keys", 0),
        (f"({_ROWLESS} or lhs.key > 1) and lhs.id in keys", 0),
        ("any(e.id == lhs.id for e in rhs) and lhs.id in keys", 0),
        (f"{_ROWLESS}\n{LATER_JOIN}    where lhs.id in keys", 1),
        (f"any(e.id == lhs.id for e in rhs)\n{LATER_JOIN}    where lhs.id in keys", 0),
        (f"not {_ROWLESS}\n{LATER_JOIN}    where lhs.id in keys", 0),
    ],
)
def test_mysql_compares_a_test_that_reads_no_outer_row_with_one(
    tmp_path, target, where, compared
):
    """Beside the semijoin of a test that reads no field of the row it tests, MySQL
    drops the conditions of the other semijoins of the same WHERE."""
    doc = public(emit(tmp_path, target, _ROWLESS_BODY.format(where)))
    assert doc["status"] == "VERIFIED"
    assert doc["sql"].count(") = 1)") == (compared if target == "mysql" else 0)


_CAPTURE_BODY = (
    "table keys:\n    from lhs\n    where id > 1\n    select id\n"
    "query result:\n    let u:\n        capture lhs\n        from keys\n{}"
    "        select id\n    from lhs\n    where {} and lhs.id in keys\n"
    "    select:\n        a = lhs.id\n"
)
_CAPTURED = "        where keys.id == lhs.key\n"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("body", "compared"),
    [
        (_CAPTURE_BODY.format("", "exists u"), 1),
        (_CAPTURE_BODY.format(_CAPTURED, "exists u"), 0),
        (_CAPTURE_BODY.format("", "2 in u and exists keys"), 2),
        (_CAPTURE_BODY.format(_CAPTURED, "2 in u and exists keys"), 1),
    ],
)
def test_mysql_compares_a_capturing_let_that_reads_no_captured_field(
    tmp_path, target, body, compared
):
    """A capturing let whose body reads none of its captured fields reads no outer row."""
    doc = public(emit(tmp_path, target, body))
    assert doc["status"] == "VERIFIED"
    assert doc["sql"].count(") = 1)") == (compared if target == "mysql" else 0)


_EXISTS = ("exists_open", b"EXISTS ("), ("exists_close", b")")
_STAGE = ("membership_open", b" WHERE EXISTS ("), ("membership_close", b")")


@pytest.mark.parametrize(
    ("body", "opening", "closing"),
    [
        (kinds_body("left", predicate=f"{_PAIR} and {_HELD}"), *_EXISTS),
        (
            kinds_body("inner", predicate=f"{_PAIR} and {_HELD}"),
            ("exists_open", b"(EXISTS ("),
            ("exists_close", b") = 1)"),
        ),
        (_ROWLESS_BODY.format(f"{_ROWLESS} and lhs.id in keys"), *_EXISTS),
        (_CAPTURE_BODY.format("", "exists u"), *_EXISTS),
        (
            _ROWLESS_BODY.format(f"{_ROWLESS}\n{LATER_JOIN}    where lhs.id > 1"),
            *_STAGE,
        ),
    ],
)
def test_the_replay_refuses_the_other_form_of_an_existence_test(
    tmp_path, body, opening, closing
):
    doc = public(emit(tmp_path, "mysql", body))
    sql = doc["sql"].encode()
    for role, text in (opening, closing):
        (token,) = [item for item in doc["ranges"] if item["role"] == role]
        end, cut = token["end"], token["end"] - token["start"] - len(text)
        sql = sql[: token["start"]] + text + sql[end:]
        for item in doc["ranges"]:
            item.update({k: item[k] - cut for k in ("start", "end") if item[k] >= end})
    doc["sql"] = sql.decode()
    with pytest.raises(ValueError, match="compare with 1"):
        probe.decode_public(probe.encoded(doc))


_UNMATCHED_HEADER = """shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)
source lhs: Row = {target}.table("lhs")
source rhs: Row = {target}.table("rhs")
relationship link(l: Row, r: Row):
    l.key == r.id
query result:
    from lhs
    let c = rhs
    right join c on link(lhs, c)
    let r = rhs
    {join}
{where}    group by lhs.id
    select:
        lid = lhs.id
        n = count(r.id)
"""


@pytest.mark.parametrize("target", ("postgres",))
@pytest.mark.parametrize(
    ("join", "where", "status"),
    (
        ("cross join r", "", "BLOCKED"),
        ("cross join r", "r.id is None", "VERIFIED"),
        ("cross join r", "lhs.id is not None or r.id is None", "VERIFIED"),
        ("cross join r", "c.id > 5 and c.id < 3", "VERIFIED"),
        ("inner join r on lhs.id == r.id or r.id is None", "", "VERIFIED"),
        ("cross join r", "c.id == 3", "VERIFIED"),
        ("cross join r", "c.id is not None", "BLOCKED"),
        ("cross join r", "c.key == 3", "BLOCKED"),
    ),
)
def test_a_value_that_excludes_unmatched_rows_emits_the_aggregate(
    tmp_path, target, join, where, status
):
    """D-11: an aggregate over a RIGHT JOIN's preserved rows emits VERIFIED
    SQL when that SQL never reads a row that matches no left row twice in a
    group: a never-None field tested `is None`, a vacuous `or` test or
    contradictory bounds (0.1.4 emitted these VERIFIED too), or a key of the
    preserved input held to one value, which leaves one such row. Without
    such a proof the CROSS JOIN repeats those rows in the NULL group and the
    relation stays BLOCKED."""

    source = _UNMATCHED_HEADER.format(
        target=target, join=join, where=f"    where {where}\n" if where else ""
    )
    item = probe.join_witness(target, {"main.pietto": source})
    _, outcome = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    doc = public(outcome)
    assert doc["status"] == status
    if status == "VERIFIED":
        assert " RIGHT JOIN " in doc["sql"] and "COUNT(" in doc["sql"]


_PROVED_HEADER = """shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)
source lhs: Row = {target}.table("lhs")
source rhs: Row = {target}.table("rhs")
"""


# The two-level route: `per_lhs` counts the rhs rows of each lhs row, grouped
# by the declared key of lhs, and `result` sums its rows, one per lhs row.
_TWO_LEVEL = """query per_lhs:
    from lhs
    let r = rhs
    left join r on r.key == lhs.id
    group by:
        lhs.id
        lhs.key
    select:
        id = lhs.id
        key = lhs.key
        n = count(r.id)
query result:
    from per_lhs
    group by key
    select:
        key
        ids = sum(id)
        n = sum(n)
"""


@pytest.mark.parametrize("target", TARGETS)
def test_the_two_level_route_counts_per_key_then_sums_on_postgresql_only(
    tmp_path, target
):
    """PostgreSQL emits the count per lhs key and the checked sums over its
    rows, VERIFIED; MySQL blocks each `sum` of Int (PIE-B1004): this route
    groups by a nullable key and sums a key column, no S03 form (D77.24)."""

    source = _PROVED_HEADER.format(target=target) + _TWO_LEVEL
    item = probe.join_witness(target, {"main.pietto": source})
    _, outcome = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    doc = public(outcome)
    if target == "mysql":
        assert doc["status"] == "BLOCKED" and doc["diagnostics"] == []
        assert [
            (item["code"], item["subject"]["detail"], item["location"]["line"])
            for item in doc["blockers"]
        ] == [
            ("PIE-B1004", "sum_int_aggregate_range_proof_missing", line)
            for line in (23, 24)
        ]
        return
    assert doc["status"] == "VERIFIED", document(outcome)
    int8 = "pg_catalog.int8"
    assert doc["sql"] == (
        'WITH "p0" ("c0", "c1", "c2", "c3") AS (SELECT "m0"."order.id" AS "c0", '
        '"m0"."key value" AS "c1", "m1"."order.id" AS "c2", "m1"."key value" AS '
        '"c3" FROM "public"."phase66 lhs é" AS "m0" LEFT JOIN "public"."phase66 '
        'rhs é" AS "m1" ON ("m1"."key value" = "m0"."order.id")), "p1" ("c0", '
        '"c1", "c2") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", '
        'COUNT("t0"."c2") AS "c2" FROM "p0" AS "t0" GROUP BY "t0"."c0", '
        '"t0"."c1"), "p2" ("c0", "c1", "c2") AS (SELECT "t1"."c0" AS "c0", '
        '"t1"."c1" AS "c1", "t1"."c2" AS "c2" FROM "p1" AS "t1"), "p3" ("c0", '
        '"c1", "c2") AS (SELECT "s2"."c1" AS "c0", '
        f'CAST(SUM(CAST("s2"."c0" AS {int8})) AS {int8}) AS "c1", '
        f'CAST(SUM(CAST("s2"."c2" AS {int8})) AS {int8}) AS "c2" FROM "p2" AS '
        '"s2" GROUP BY "s2"."c1") SELECT "t3"."c0" AS "key", "t3"."c1" AS "ids", '
        '"t3"."c2" AS "n" FROM "p3" AS "t3"'
    )


# --------------------------------------------------------------------------
# Authored literals inside the ON condition, under both policies
# --------------------------------------------------------------------------


@pytest.mark.parametrize("target", TARGETS)
def test_a_preserved_on_literal_is_emitted_inline_with_no_argument(tmp_path, target):
    outcome = emit(
        tmp_path, target, kinds_body("inner", predicate="lhs.id == r.id and r.id > 7")
    )
    doc = public(outcome)
    assert doc["status"] == "VERIFIED"
    assert probe.decoded_arguments(doc) == ()
    assert doc["fixed_values"] == []


# An enum or shape field is outside the initial representation domain of
# project SQL emission, so a source declaring one is BLOCKED whether or not a
# JOIN reads it, whether or not the field's type admits None.
ENUM_TEXT_DOMAIN = {
    "postgres": ({"kind": "pg_text"}, "UTF8", "C"),
    "mysql": ({"kind": "my_varchar", "length": 64}, "utf8mb4", "utf8mb4_0900_bin"),
}
ENUM_STATUS = ("enum Status:\n    active\n    closed\n", "Status")
SHAPE_PAYLOAD = ("shape Payload:\n    a: Int\n", "Payload")


def enum_field_document(directory, target, body, modifier, declared=ENUM_STATUS):
    item = probe.join_witness(target, body)
    declaration, type_name = declared
    source = declaration + item["source"].replace(
        "    key: Int | None\n",
        f"    key: Int | None\n    state: {type_name}{modifier}\n",
    )
    assert f"    state: {type_name}{modifier}\n" in source
    storage, encoding, collation = ENUM_TEXT_DOMAIN[target]
    contract = json.loads(item["contract"])
    for declared in contract["sources"]:
        declared["fields"].append(
            {
                "ordinal": 2,
                "name": "state",
                "column": "state",
                "representation": {
                    "storage": storage,
                    "nullable": modifier == " | None",
                    "domain": {
                        "kind": "text",
                        "max_characters": 64,
                        "encoding": encoding,
                        "collation": collation,
                        "padding": "NO PAD",
                    },
                },
            }
        )
    _, outcome = probe.compile_case(
        directory, source, probe.encoded(contract).decode(), item["policy"]
    )
    return document(outcome)


def state_field(line, type_name, modifier):
    """The authored span of the declared `state` field."""
    end = 5 + len(f"state: {type_name}{modifier}")
    return {"path": "main.pietto", "line": line, "column": 5} | {
        "end_line": line,
        "end_column": end,
    }


@pytest.mark.parametrize("target", TARGETS)
def test_a_window_value_of_a_shape_field_blocks_as_any_window_of_its_source(
    tmp_path, target
):
    """`lag` and `first_value` of a shape field, and a later relation's
    `first_value` of that column, are typed as the shape and blocked as a
    window over the source that reads no shape field is: by the stage input
    and the shape field's source port. Before, `check --project` refused each
    shape window with PIE-S2104 `value type must be concrete`."""
    window = "window(order by id)\n"
    field = state_field(6, "Payload", "")
    blocked = [
        (
            "PIE-B1001",
            {
                "detail": "stage_input_not_bound",
                "reference": {"kind": "stage_port", "position": 2},
            },
            None,
        ),
        (
            "PIE-B1003",
            {
                "detail": "representation_not_in_initial_domain",
                "reference": {"kind": "source_port", "position": 2},
            },
            field,
        ),
    ]
    for name, body in (
        ("integer", f"        p = lag(id) {window}"),
        ("shape", f"        p = lag(state) {window}"),
        ("first", f"        p = first_value(state) {window}"),
        (
            "later",
            f"        p = lag(state) {window}query result:\n    from navigated\n"
            f"    select:\n        id\n        f = first_value(p) {window}",
        ),
    ):
        relation = "table navigated" if name == "later" else "query result"
        published = enum_field_document(
            tmp_path / name,
            target,
            f"{relation}:\n    from lhs\n    select:\n        id\n{body}",
            "",
            SHAPE_PAYLOAD,
        )
        assert (published["status"], published["diagnostics"]) == ("BLOCKED", [])
        assert [
            (b["code"], b["subject"], b["location"]) for b in published["blockers"]
        ] == blocked


@pytest.mark.parametrize("target", TARGETS)
def test_a_window_of_a_join_relation_computed_column_emits(tmp_path, target):
    """A later relation's `last_value` and `lag` of a JOIN relation's computed
    columns, `v = r.id + 1` and `w = k + 1` with `k = r.id`, emit verified
    PostgreSQL; MySQL blocks the integer window result, as for any computed
    integer value. Before, `check --project` refused both windows with
    PIE-S2104 `value type must be concrete`."""
    window = "window(order by id)\n"
    item = probe.join_witness(
        target,
        "table joined:\n    from lhs\n    let r = rhs\n"
        "    inner join r on lhs.key == r.key\n    let k = r.id\n    select:\n"
        "        id = lhs.id\n        v = r.id + 1\n        w = k + 1\n"
        "query result:\n    from joined\n    select:\n        id\n"
        f"        last = last_value(v) {window}"
        f"        previous = lag(w) {window}",
    )
    contract = json.loads(item["contract"])
    for declared in contract["sources"]:
        for field in declared["fields"]:
            # A 32-bit carrier proves `+ 1` inside the 64-bit result.
            field["representation"]["storage"] = {
                "kind": "pg_int4" if target == "postgres" else "my_int"
            }
            field["representation"]["domain"] = {
                "kind": "int_range",
                "min": "-1000",
                "max": "1000",
            }
    _, outcome = probe.compile_case(
        tmp_path, item["source"], probe.encoded(contract).decode(), item["policy"]
    )
    published = public(outcome)

    if target == "mysql":
        assert (published["status"], published["diagnostics"]) == ("BLOCKED", [])
        assert [
            (b["code"], b["subject"]["detail"], b["location"]["line"])
            for b in published["blockers"]
        ] == [
            (
                "PIE-B1002",
                "mysql_window_integer_result_origin_not_supported_in_phase66",
                # The `last = last_value(v) ...` line of the query.
                19,
            )
        ]
        return
    assert published["status"] == "VERIFIED"
    assert published["sql"] == (
        'WITH "p0" ("c0", "c1", "c2", "c3") AS (SELECT "m0"."order.id" AS "c0", '
        '"m0"."key value" AS "c1", "m1"."order.id" AS "c2", "m1"."key value" AS '
        '"c3" FROM "public"."phase66 lhs é" AS "m0" INNER JOIN "public"."phase66 '
        'rhs é" AS "m1" ON ("m0"."key value" = "m1"."key value")), "p1" ("c0", '
        '"c1", "c2", "c3", "c4") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", '
        '"t0"."c2" AS "c2", "t0"."c3" AS "c3", "t0"."c2" AS "c4" FROM "p0" AS '
        '"t0"), "p2" ("c0", "c1", "c2") AS (SELECT "t1"."c0" AS "c0", ("t1"."c2" '
        '+ CAST(1 AS pg_catalog.int8)) AS "c1", ("t1"."c4" + CAST(1 AS '
        'pg_catalog.int8)) AS "c2" FROM "p1" AS "t1"), "p3" ("c0", "c1", "c2", '
        '"c3", "c4") AS (SELECT "s2"."c0" AS "c0", "s2"."c1" AS "c1", "s2"."c2" AS '
        '"c2", LAST_VALUE("s2"."c1") OVER (ORDER BY "s2"."c0" ASC RANGE BETWEEN '
        'UNBOUNDED PRECEDING AND CURRENT ROW) AS "c3", LAG("s2"."c2") OVER (ORDER '
        'BY "s2"."c0" ASC) AS "c4" FROM "p2" AS "s2") SELECT "t3"."c0" AS "id", '
        '"t3"."c3" AS "last", "t3"."c4" AS "previous" FROM "p3" AS "t3"'
    )
    assert [
        (column["label"], column["logical_type"]["name"], column["nullable"])
        for column in published["columns"]
    ] == [("id", "Int", False), ("last", "Int", True), ("previous", "Int", True)]
