"""JOIN and EXISTS emission, its outer nulling and its public consumer.

Every artifact below is produced by the installed emission path from an ordinary
authored project, and every verdict is taken from the independent public consumer
reading the published bytes. No production builder, realization function or
renderer is called to decide whether a public document is acceptable.
"""

import json

import pytest

import _pietto_sql_emission as probe
from pietto._project.project_sql_emission import (
    serialize_project_sql_emission,
)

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
    """PostgreSQL admits all seven; MySQL FULL stays a typed non-support."""
    select = (
        "        a = lhs.id\n"
        if kind in MEMBERSHIP
        else "        a = lhs.id\n        b = r.id\n"
    )
    outcome = emit(tmp_path, target, kinds_body(kind, select=select))
    doc = public(outcome)
    if kind == "full" and target == "mysql":
        # R10: a typed non-support with NO usable SQL, never a blanket refusal.
        assert doc["status"] == "BLOCKED"
        assert "sql" not in doc and "columns" not in doc
        assert [item["code"] for item in doc["blockers"]] == ["PIE-B1003"]
        assert (
            doc["blockers"][0]["subject"]["detail"]
            == "mysql_full_join_approved_non_support"
        )
        return
    assert doc["status"] == "VERIFIED"
    if kind in MEMBERSHIP:
        # The existence test is a membership filter, never a JOIN of its own:
        # the one JOIN in the SQL is the later CROSS JOIN.
        assert MEMBERSHIP[kind] in doc["sql"]
        assert doc["sql"].count(" JOIN ") == doc["sql"].count(NATIVE["cross"]) == 1
    else:
        assert NATIVE[kind] in doc["sql"]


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


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.


def public_forge(outcome):
    """The independent consumer's verdict over the published bytes alone."""
    return probe.decode_public(serialize_project_sql_emission(outcome))


def document_forge(outcome):
    return json.loads(serialize_project_sql_emission(outcome).decode())


# An INNER JOIN's own ON narrows a nullable Bool field that is an AND conjunct
# of its own, or the operand of an `is not None` conjunct, as a single file
# does; the same test in WHERE narrows nothing (docs/language.md).
NULLABLE_BOOL_ON = (
    "query result:\n    from rows\n    let o = rows\n"
    "    inner join o on {on}\n{where}    select:\n"
    "        a = rows.id\n        f = o.flag\n"
)


@pytest.mark.parametrize("target", TARGETS)
def test_a_narrowing_its_own_on_does_not_prove_is_blocked(
    tmp_path, monkeypatch, target
):
    """Emission narrows a port only where its own ON proves it: with that proof
    grafted away, the semantic NON NULL of `o.flag` is refused, never published."""
    from pietto._project import project_sql_emission_joins as joining

    monkeypatch.setattr(joining, "null_rejected_ports", lambda *args: frozenset())
    item = probe.join_fixture(target, "W_join_shapes", "inner")
    header = item["source"].split("query result:", 1)[0]
    body = NULLABLE_BOOL_ON.format(on="rows.id == o.id and o.flag", where="")
    _, outcome = probe.build_case(
        tmp_path, header + body, item["contract"], item["policy"]
    )
    published = document_forge(outcome)
    assert (published["status"], published["diagnostics"]) == ("BLOCKED", [])
    assert [
        (b["code"], b["subject"]["detail"], b["location"])
        for b in published["blockers"]
    ] == [("PIE-B1002", "join_output_nullability_drift", None)]


def _float_rows(tmp_path, target, body):
    """A self JOIN or correlated read of the published source's Float field."""
    item = probe.parameterized_fixture(target, body, protocol=False)
    _, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    return outcome


def located(outcome):
    """Each public blocker's code, detail and (line, column, end line, end
    column) in main.pietto, or None when it has no location."""
    found = []
    for blocker in document_forge(outcome)["blockers"]:
        where = blocker["location"]
        if where is not None:
            assert where["path"] == "main.pietto"
            where = (
                where["line"],
                where["column"],
                where["end_line"],
                where["end_column"],
            )
        found.append((blocker["code"], blocker["subject"]["detail"], where))
    return found


# Each site: its lines after `from rows`, the PostgreSQL SQL spelling, and the
# MySQL blocker's location, the enclosing ON clause or WHERE filter. `query
# result:` is line 8 of the source, so the last authored line is 11 or 12.
FLOAT_ROW_READS = {
    "inner_on": (
        "    let o = rows\n    inner join o on rows.ratio == o.ratio\n",
        " INNER JOIN ",
        (11, 18, 11, 42),
    ),
    "left_on": (
        "    let o = rows\n    left join o on rows.ratio == o.ratio\n",
        " LEFT JOIN ",
        (11, 17, 11, 41),
    ),
    "where_across_inputs": (
        "    let o = rows\n    inner join o on rows.id == o.id\n"
        "    where rows.ratio == o.ratio\n",
        " INNER JOIN ",
        (12, 5, 12, 32),
    ),
    "correlated_any": (
        "    let z = rows\n    where any(z.ratio == rows.ratio for z in z)\n",
        " WHERE EXISTS (",
        (11, 5, 11, 48),
    ),
    "correlated_not_any": (
        "    let z = rows\n    where not any(z.ratio == rows.ratio for z in z)\n",
        "NOT EXISTS (",
        (11, 5, 11, 52),
    ),
    # MySQL's parser turns NOT (x <> y) into x = y, so `!=` is gated too.
    "negated_inequality_on": (
        "    let o = rows\n    inner join o on not (rows.ratio != o.ratio)\n",
        " INNER JOIN ",
        (11, 18, 11, 48),
    ),
    "negated_inequality_across_inputs": (
        "    let o = rows\n    inner join o on rows.id == o.id\n"
        "    where not (rows.ratio != o.ratio)\n",
        " INNER JOIN ",
        (12, 5, 12, 38),
    ),
    "negated_inequality_any": (
        "    let z = rows\n    where any(not (z.ratio != rows.ratio) for z in z)\n",
        " WHERE EXISTS (",
        (11, 5, 11, 54),
    ),
}


@pytest.mark.parametrize("site", tuple(FLOAT_ROW_READS))
def test_the_verifier_reads_the_rows_of_a_mysql_float_equality_itself(
    tmp_path, monkeypatch, site
):
    """Builder and verifier each find the row reads: with the builder made to
    see none, the MySQL equality reaches the verifier, which refuses it from
    the SQL operands alone."""
    from pietto._project import project_sql_emission_rows as rows

    monkeypatch.setattr(rows, "_reads_row", lambda value: False)
    outcome = _float_rows(
        tmp_path,
        "mysql",
        "query result:\n    from rows\n"
        + FLOAT_ROW_READS[site][0]
        + "    select:\n        a = rows.ratio\n",
    )
    assert outcome.status == "BLOCKED" and outcome.artifact is None
    assert [(b.code, b.detail) for b in outcome.blockers] == [
        ("PIE-B1008", "plan_ast_correspondence")
    ]


FLOAT_ROW_MEMBERSHIPS = {
    "same_row_not_in": (
        "    where ratio not in (ratio)\n",
        " NOT IN (",
        (10, 5, 10, 31),
    ),
    "correlated_any_in": (
        "    let z = rows\n    where any(z.ratio in (rows.ratio, 1.0) for z in z)\n",
        " WHERE EXISTS (",
        (11, 5, 11, 55),
    ),
    "correlated_any_in_beside_text": (
        "    let z = rows\n"
        "    where any(z.ratio in (rows.ratio) and z.text == rows.text for z in z)\n",
        " WHERE EXISTS (",
        (11, 5, 11, 74),
    ),
}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("site", tuple(FLOAT_ROW_MEMBERSHIPS))
def test_a_float_membership_between_two_row_reads_is_postgres_only(
    tmp_path, monkeypatch, target, site
):
    """Each option of a literal list stands for an `==` with its value, so on
    MySQL a value and an option that both read rows keep the membership
    blocker at their WHERE filter; PostgreSQL emits the plain IN. With the
    builder made to see no row read, the verifier refuses it itself."""
    from pietto._project import project_sql_emission_rows as rows

    lines, spelling, location = FLOAT_ROW_MEMBERSHIPS[site]
    body = (
        "query result:\n    from rows\n"
        + lines
        + "    select:\n        a = rows.ratio\n"
    )
    outcome = _float_rows(tmp_path / "law", target, body)
    if target == "postgres":
        assert outcome.status == "VERIFIED", outcome.blockers
        assert spelling in public_forge(outcome)["sql"]
        return
    assert outcome.status == "BLOCKED" and outcome.artifact is None
    assert located(outcome) == [
        ("PIE-B1003", "membership_type_pair_not_admitted", location)
    ]
    monkeypatch.setattr(rows, "_reads_row", lambda value: False)
    forged = _float_rows(tmp_path / "forged", target, body)
    assert forged.status == "BLOCKED" and forged.artifact is None
    assert [(b.code, b.detail) for b in forged.blockers] == [
        ("PIE-B1008", "plan_ast_correspondence")
    ]
