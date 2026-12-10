"""GROUPED/GLOBAL aggregation, satisfying and aggregate result representations.

Every artifact below is produced by the installed emission path from an ordinary
authored project, and every verdict is taken from the independent public consumer
reading the published bytes. No production builder, realization function or
renderer is called to decide whether a public document is acceptable.
"""

import json
from typing import Any

import pytest

import _pietto_sql_emission as probe
import _pietto_sql_float_cells as float_cells
from pietto._project import project_sql_emission_aggregation as grouping
from pietto._project.project_sql_emission_ast import SQLRowQuery
from pietto._project.project_sql_emission import serialize_project_sql_emission
from pietto._project.project_sql_emission_verification import (
    verify_project_sql_emission,
)

TARGETS = ("postgres", "mysql")


@pytest.fixture(autouse=True)
def _public_route(request, monkeypatch):
    """Each world builds through `pietto.compiler.compile_sql` (compile_case), but the forged-input tests."""
    if request.function.__name__ not in _FORGED_INPUT:
        monkeypatch.setattr(probe, "build_case", probe.compile_case)


def emit_source(tmp_path, target, body, *, policy="preserve_literals"):
    """One ad-hoc aggregation body over the fixed aggregation source shape."""
    item = probe.aggregate_fixture(target, "X_aggregate_grouped", "hidden")
    contract = json.loads(item["contract"])
    if policy == "bind_safe_literals":
        contract["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "postgres_extended"
                if target == "postgres"
                else "mysql_prepared",
            }
        )
    header = probe.AGGREGATE_HEADER.format(target=target)
    _, data = probe.compile_case(
        tmp_path, header + body, probe.encoded(contract).decode(), policy
    )
    return data


def document(data: bytes) -> dict[str, Any]:
    return json.loads(data)


def public(data: bytes) -> dict[str, Any]:
    """The independent consumer's verdict over the published bytes alone."""
    return probe.decode_public(data)


def column(data, label):
    found = [item for item in data["columns"] if item["label"] == label]
    assert len(found) == 1
    return found[0]


ORDERED_COMPUTED_KEY = """query result:
    from agg
    let bucket = {value}
    group by:
        bucket
    select:
        b = bucket
        total = count()
    order by:
        b desc
"""


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("claim", ("column", "missing_posture", "redundant_posture"))
def test_public_null_claims_over_a_computed_key_follow_its_proof(
    tmp_path, target, claim
):
    """A nullable key keeps its posture; a proven key carries none."""
    value = "1 if key > 1 else 0" if claim == "redundant_posture" else "key + 0"
    data = document(
        emit_source(tmp_path, target, ORDERED_COMPUTED_KEY.format(value=value))
    )
    probe.decode_public(probe.encoded(data))
    requirements = data["requirements"]
    if claim == "column":
        key = column(data, "b")
        key["nullable"] = key["representation"]["nullable"] = False
        message = "NON_NULL claimed over a nullable operand: b"
    else:
        if claim == "missing_posture":
            (posture,) = (r for r in requirements if r["kind"] == "order_null_posture")
            requirements.remove(posture)
        else:
            (item,) = (r for r in requirements if r["kind"] == "order_item")
            requirements.insert(
                requirements.index(item) + 1, {**item, "kind": "order_null_posture"}
            )
        generated = (r for r in requirements if r["denominator"] == "generated")
        for ordinal, requirement in enumerate(generated):
            requirement["ordinal"] = ordinal
        message = "generated requirement denominator"
    with pytest.raises(ValueError, match=message):
        probe.decode_public(probe.encoded(data))


# S05j: the JOIN image, then one LET stage that establishes the determinant from
# both sides once, then GROUP BY that qualified LET column only.
# MIN/MAX read the second LET stage's `level` column; GROUP BY reads `later`.


@pytest.mark.parametrize("target", TARGETS)
def test_a_joined_computed_key_output_filters_and_orders_the_result(tmp_path, target):
    """`having` and grouped ORDER BY name the selected key's output."""
    outcome = emit_source(
        tmp_path,
        target,
        probe.AGGREGATE_COMPUTED_JOIN
        + "    having:\n        b\n    order by:\n        b desc\n",
    )
    data = document(outcome)
    q = '"' if target == "postgres" else "`"
    # The grouped key result c0 is filtered, carried as the ordering column c4
    # and ordered; nothing re-evaluates the LET expression.
    for fragment in (
        f" FROM {q}p3{q} AS {q}t3{q} WHERE {q}t3{q}.{q}c0{q})",
        f", {q}t4{q}.{q}c0{q} AS {q}c4{q} FROM {q}p4{q} AS {q}t4{q})",
    ):
        assert fragment in data["sql"]
    assert data["sql"].endswith(
        f" FROM {q}p5{q} AS {q}t0{q} ORDER BY {q}t0{q}.{q}c4{q} DESC"
    )
    public(outcome)


@pytest.mark.parametrize("target", TARGETS)
def test_a_join_reads_a_having_over_a_repeated_key_beside_a_fixing_where(
    tmp_path, target
):
    """`where value == 1` fixes the other GROUP BY key, so the key alone keys
    `p` and `on r.j == agg.key` repeats no row of `agg`: `result` checks, and
    the `having` over either output of the repeated key reads that key's one
    column `c0`. Before: INPUT_REJECTED `Project planning roots are
    unavailable.`"""
    sql = {}
    for name in ("k", "j"):
        outcome = emit_source(
            tmp_path / name,
            target,
            "query p:\n    from agg\n    where value == 1\n    group by:\n"
            "        key\n        value\n    select:\n        k = key\n"
            "        j = key\n        value\n        total = count()\n"
            f"    having {name} == 2\n"
            "query result:\n    from agg\n    let r = p\n"
            "    inner join r on r.j == agg.key\n    group by agg.value\n"
            "    select:\n        value = agg.value\n        n = count(agg.rid)\n",
        )
        data = public(outcome)
        assert data["status"] == "VERIFIED", data["blockers"]
        sql[name] = data["sql"]
    assert sql["k"] == sql["j"]
    where = '"t2"."c0" = CAST(2 AS pg_catalog.int8)'
    if target == "mysql":
        where = where.replace('"', "`").replace("pg_catalog.int8", "SIGNED")
    assert f" WHERE ({where}))" in sql["k"]


def _query(source, *lines):
    return f"query result:\n    from {source}\n" + "".join(f"    {x}\n" for x in lines)


# H3 (4) beside MySQL's enumerated cells: (world, source, the `let` form, its
# field-spelled twin, the cell's blocker of the `let` form on MySQL).
RENAMED_KEY_BESIDE_MYSQL_CELLS = {
    "g1_sum": (
        "numeric_world",
        "rows",
        ("let g = k", "group by k", "select:", "    g", "    s = sum(c)"),
        ("group by k", "select:", "    g = k", "    s = sum(c)"),
        ("PIE-B1004", "sum_int_aggregate_range_proof_missing"),
    ),
    "e4b_count_of_a_sign": (
        "e4bc_world",
        "csrc",
        ("let h = g", "group by g", "select:", "    h", "    n = count(-x)"),
        ("group by g", "select:", "    h = g", "    n = count(-x)"),
        ("PIE-B1003", "unary_sign_requires_int_operand"),
    ),
    # 78-11: P09's `let` name inside the count's sign beside the renamed key.
    "e4b_count_of_a_let_sign": (
        "e4bc_world",
        "csrc",
        (
            "let h = g",
            "let t = x",
            "group by g",
            "select:",
            "    h",
            "    n = count(-t)",
        ),
        ("group by g", "select:", "    h = g", "    n = count(-x)"),
        ("PIE-B1003", "unary_sign_requires_int_operand"),
    ),
    "s07_float_key": (
        "e4bc_world",
        "csrc",
        ("let z = u", "group by u", "select:", "    z", "    n = count()"),
        ("group by u", "select:", "    z = u", "    n = count()"),
        ("PIE-B1003", "group_key_type_outside_reviewed_comparison_domain"),
    ),
}


@pytest.mark.parametrize("cell", sorted(RENAMED_KEY_BESIDE_MYSQL_CELLS))
def test_a_let_that_renames_a_key_keeps_a_mysql_cell_blocker(tmp_path, cell):
    """H3 (4) on MySQL: the plan keeps a `let` that renames a key field as a
    column of the row stage, so a MySQL cell that admits no other `let`, MC
    G1's guarded `sum` of an `Int`, E4B's `count` of a sign and S07's `Float`
    key, keeps its blocker beside it, where the field-spelled twin emits,
    and beside P09's `count(-t)` of a `let t = x` it is the one blocker
    (78-11); PostgreSQL emits each form and its twin."""
    world, source, form, twin, blocker = RENAMED_KEY_BESIDE_MYSQL_CELLS[cell]
    build = getattr(probe, world)
    _, outcome = build(tmp_path / "mysql", "mysql", _query(source, *form))
    assert document(outcome)["status"] == "BLOCKED"
    assert [
        (item["code"], item["subject"]["detail"])
        for item in document(outcome)["blockers"]
    ] == [blocker]
    _, control = build(tmp_path / "twin", "mysql", _query(source, *twin))
    assert document(control)["status"] == "VERIFIED"
    _, postgres = build(tmp_path / "postgres", "postgres", _query(source, *form))
    assert document(postgres)["status"] == "VERIFIED"
    _, postgres = build(tmp_path / "postgres-twin", "postgres", _query(source, *twin))
    assert document(postgres)["status"] == "VERIFIED"


# --------------------------------------------------------------------------
# Numeric proof boundaries
# --------------------------------------------------------------------------


@pytest.mark.parametrize("target", TARGETS)
def test_an_aggregate_argument_is_a_field_or_a_lowered_row_expression(tmp_path, target):
    """Both targets count a Text field or its lowered value (MySQL
    too)."""
    outcome = emit_source(
        tmp_path,
        target,
        """query result:
    from agg
    select:
        total = count_distinct(label)
        lowered = count(lower(label))
""",
    )
    assert document(outcome)["status"] == "VERIFIED", outcome
    assert (
        'COUNT(DISTINCT "s0"."text `""é") AS "c0", COUNT(lower("s0"."text `""é"))'
        if target == "postgres"
        else 'COUNT(DISTINCT `s0`.`text ``"é`) AS `c0`, COUNT(LOWER(`s0`.`text ``"é`))'
    ) in public(outcome)["sql"]


# Phase77 S05: MySQL emits a Float statistic only in the one cell whose
# primitive the raw qualification ran: one nullable DOUBLE field of one source,
# the only item of a global aggregate with no other clause.
# Each shape beside or around that cell, with its refusal as measured on
# main `e0116e41`.


# --------------------------------------------------------------------------
# Phase77 S02: MySQL sum(Int) in its cells
# --------------------------------------------------------------------------


# MC G1 (Carrier): the public nullability of each form's columns, which only
# a non-null GROUP BY key and a count leave non-null.
# The storage of each form's `min` or `max` column on (PostgreSQL, MySQL):
# a BIGINT one keeps its field's carrier, an INT one is MySQL's cast
# my_signed_int over any source (PL.67, PL.73) and PostgreSQL's int4.


def _unguarded_sum(data):
    """``data`` with its one guarded SUM cut down to a bare SUM(x): the
    first read of x kept, the guard's other tokens and reads gone and
    every later range moved."""
    guard = {
        item["role"]: item
        for item in data["ranges"]
        if item["role"].startswith("aggregate_guard")
    }
    opened, high, closed = (
        guard["aggregate_guard_" + name] for name in ("open", "high", "close")
    )
    start, cut, end = opened["start"], high["start"], closed["end"]
    raw = data["sql"].encode("utf-8")
    data["sql"] = (
        raw[:start] + b"SUM(" + raw[opened["end"] : cut] + b")" + raw[end:]
    ).decode("utf-8")
    inner = len(b"SUM(") - (opened["end"] - start)
    later = inner + len(b")") + cut - end
    kept = []
    for item in data["ranges"]:
        if item is opened:
            item.update(role="aggregate_open", end=start + len(b"SUM("))
        elif item is closed:
            item.update(role="aggregate_close", start=cut + inner, end=cut + inner + 1)
        elif cut <= item["start"] and item["end"] <= end:
            continue
        elif opened["end"] <= item["start"] and item["end"] <= cut:
            item.update(start=item["start"] + inner, end=item["end"] + inner)
        else:
            for name in ("start", "end"):
                item[name] += later if item[name] >= end else 0
        kept.append(item)
    data["ranges"] = kept
    return data


@pytest.mark.parametrize("form", ("I1", "N2"))
def test_the_public_decoder_refuses_an_unguarded_mysql_sum(tmp_path, form):
    """S02, MC G1: the public decoder takes a MySQL SUM only as S02's
    guarded one. A form's public document with its guard cut down to a
    bare SUM(x) and its ranges moved, which no emitter writes and which
    returns MySQL's DECIMAL, is refused for that alone."""
    _, outcome = probe.numeric_world(tmp_path, "mysql", probe.G1_FORMS[form])
    assert public(outcome)["status"] == "VERIFIED"
    forged = _unguarded_sum(document(outcome))
    assert "CASE" not in forged["sql"] and "SUM(" in forged["sql"]
    with pytest.raises(ValueError, match="^unguarded MySQL SUM$"):
        probe.decode_public(probe.encoded(forged))


def test_the_public_decoder_refuses_a_guarded_mysql_sum_of_a_smallint(tmp_path):
    """MC G1: the public decoder takes S02's guarded SUM over a BIGINT or INT
    field only. I1's public document with its nullable INT field `c`
    retexted as a SMALLINT, its declared range with it, which no emitter
    writes, is refused for that alone."""
    _, outcome = probe.numeric_world(tmp_path, "mysql", probe.G1_FORMS["I1"])
    published = outcome
    assert probe.decode_public(published)["status"] == "VERIFIED"
    field = b'"max":"2147483647","min":"-2147483648"},"nullable":true,"storage":'
    assert published.count(field + b'{"kind":"my_int"}') == 1
    forged = published.replace(
        field + b'{"kind":"my_int"}',
        field.replace(b"2147483647", b"32767").replace(b"2147483648", b"32768")
        + b'{"kind":"my_smallint"}',
    )
    with pytest.raises(ValueError, match="^guarded SUM argument$"):
        probe.decode_public(forged)


# MC G2 (Aggregates and grouping): the public nullability of each form's
# columns, which only a non-null GROUP BY key and a count leave non-null.
# A3's `max(c)` reads its INT field straight from the base table, A4's,
# M1's and M2's through `let` and WHERE stages: each is a my_signed_int.


# MC G3 (Later clauses): the public nullability of each form's columns, which
# HAVING, ORDER BY, LIMIT and DISTINCT leave as G2 has them.
# The storage of each G3 form's `min` or `max` column, as G1_EXTREMES.


# MC G4 (Source organization): the public nullability of each form's
# columns, through an upstream the nullability of the field a key carries.
# The storage of each G4 form's `min` or `max` column, as G1_EXTREMES': S3's
# of the BIGINT `a`, U5's of the INT `c` over a plain upstream and A3's of the
# INT key `k` of an aggregating one, each cast to SIGNED on MySQL.


# Phase77 S03: MySQL conditional, JOIN and two-level sums in their forms.
def _s03_blockers(outcome):
    return [
        (
            blocker["code"],
            blocker["subject"]["detail"],
            blocker["location"]["line"],
            blocker["location"]["column"],
        )
        for blocker in json.loads(outcome)["blockers"]
    ]


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize("shape", sorted(probe.S03_REFUSALS))
def test_mysql_sums_outside_the_s03_forms_keep_main_refusal(tmp_path, shape, policy):
    """D77.24: every MySQL statement that is not, names aside, one of the
    nine paired forms, nor in the cells that MC G6 (G6_S03_CELLS) and MC G7
    (G7_CELLS) open, nor one of MC s03n's forms and spellings, keeps main's
    blockers, object for object, under both policies (rule two, D77.37): a
    test outside G7's atoms and a form beside a composed aggregate.
    PostgreSQL emits each as main does."""
    body = probe.S03_REFUSALS[shape]
    _, outcome = probe.s03_world(tmp_path / "mysql", "mysql", body, policy)
    assert document(outcome)["status"] == "BLOCKED"
    assert _s03_blockers(outcome) == probe.S03_REFUSAL_BLOCKERS[shape]
    _, postgres = probe.s03_world(tmp_path / "postgres", "postgres", body, policy)
    assert document(postgres)["status"] == "VERIFIED"


@pytest.mark.parametrize("spelling", sorted(probe.S03_SPELLINGS))
def test_mysql_s03_forms_are_paired_names_aliases_and_item_order_aside(
    tmp_path, spelling
):
    """A `table` declaration, an aliased key, SELECT items in another order
    and a subset of a form's items with one sum at least are the form, and
    every reader accepts them."""
    form, body = probe.S03_SPELLINGS[spelling]
    _, outcome = probe.s03_world(tmp_path, "mysql", body)
    assert "CASE WHEN SUM(" in public(outcome)["sql"]


@pytest.mark.parametrize("form", sorted(probe.S03_FORMS))
def test_mysql_s03_forms_are_paired_under_other_names(tmp_path, form):
    """Relations and fields renamed one to one (their columns kept) are the
    same form: the SQL is the form's with the renamed output names."""
    _, outcome = probe.s03_world(
        tmp_path, "mysql", probe.S03_FORMS[form], names=probe.S03_RENAMES
    )
    expected = probe.S03_FORM_SQL[form, "mysql"]
    for old, new in probe.S03_RENAMES.items():
        expected = expected.replace(" AS `%s`" % old, " AS `%s`" % new)
    assert public(outcome)["sql"] == expected


# MC s03n: S03's neighbours that MC G7 and G8 hand on (the s03n list's Law C
# and Law T). The result columns each form declares non-null on both
# targets: the INT key and, in Law C's forms, the conditional sum (the
# list's non_null).
_S03N_LAW_C = (
    "ctl_c_order_by",
    "r3_order_by",
    "ctl_c_upstream",
    "r7_upstream",
    "c1_having",
)
_S03N_NON_NULL = {
    **{form: {"customer", "paid"} for form in _S03N_LAW_C},
    **{
        form: {"customer"}
        for form in (
            "ctl_t_second_where",
            "t1_upstream_subset",
            "t1_wider_orders",
            "t2_upstream_subset",
            "t2_extra_upstream_count",
        )
    },
    "ctl_t_third_level": set(),
    "t1_third_level": set(),
}


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("form", sorted(probe.S03N_FORMS))
def test_mysql_s03n_forms_emit_the_guarded_sum(tmp_path, form, target, policy):
    """MC s03n: a MySQL project emits each of the list's twelve forms, Law
    C's conditional sum with ORDER BY of its key, a plain upstream or the
    HAVING line `paid >= 0` over the bases each names, and Law T's chains
    over S03's T1 or T2 per-order bottom with `where lines > 0` in T1's
    second level, a key left unselected, an unread `count()`, one more
    field of `orders` or a scalar third level, every sum S02's guarded SUM
    and a conditional one inside S03's COALESCE, with the SQL the list
    predicts under both literal policies, but T-1's form, whose `0` is a
    bind-safe `?` under bind_safe_literals: there MySQL keeps main's
    blockers (the list's control, rule two below) and PostgreSQL binds it
    (S03N_BOUND_SQL). PostgreSQL emits main's SQL, the twelve texts are
    pairwise distinct per target, every reader accepts each (on PostgreSQL
    under preserve_literals, as the G6 to G8 form tests), the INT key's
    column is my_int (pg_int4) and every sum's my_signed_int (pg_int8), and
    only the key and Law C's sum are non-null (the list's Interface)."""
    bound = form in probe.S03N_BOUND_SQL and policy == "bind_safe_literals"
    if bound and target == "mysql":
        pytest.skip("the list's control: rule two pins its refusal")
    _, outcome = probe.s03n_world(tmp_path, target, probe.S03N_FORMS[form], policy)
    if target == "mysql" or policy == "preserve_literals":
        public(outcome)
    assert json.loads(outcome)["sql"] == (
        probe.S03N_BOUND_SQL[form] if bound else probe.S03N_FORM_SQL[form, target]
    )
    document = json.loads(outcome)
    assert {
        column["label"] for column in document["columns"] if not column["nullable"]
    } == _S03N_NON_NULL[form]
    key, total = (
        ("my_int", "my_signed_int") if target == "mysql" else ("pg_int4", "pg_int8")
    )
    assert {
        column["label"]: column["representation"]["storage"]["kind"]
        for column in document["columns"]
    } == {
        column["label"]: key if column["label"] == "customer" else total
        for column in document["columns"]
    }
    texts = [probe.S03N_FORM_SQL[name, target] for name in probe.S03N_FORMS]
    assert len(set(texts)) == len(texts)


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.

_FORGED_INPUT = frozenset(
    {
        "test_a_forged_guarded_mysql_sum_column_is_refused",
        "test_a_forged_mysql_float_statistic_outside_its_cell_fails_every_reader",
        "test_a_mysql_float_group_key_forged_past_its_cell_is_refused",
        "test_a_refused_mysql_float_group_key_cell_reports_main_blockers",
        "test_a_refused_s03_statement_reports_main_blockers_from_a_later_check",
        "test_mysql_s03_forms_are_derived_once_per_aggregation",
        "test_mysql_s03_join_forms_need_the_paired_tables_whole",
        "test_mysql_sum_cells_are_derived_once_per_aggregation",
    }
)


def emit_source_forge(tmp_path, target, body, *, policy="preserve_literals"):
    """One ad-hoc aggregation body over the fixed aggregation source shape."""
    item = probe.aggregate_fixture(target, "X_aggregate_grouped", "hidden")
    contract = json.loads(item["contract"])
    if policy == "bind_safe_literals":
        contract["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "postgres_extended"
                if target == "postgres"
                else "mysql_prepared",
            }
        )
    header = probe.AGGREGATE_HEADER.format(target=target)
    _, outcome = probe.build_case(
        tmp_path, header + body, probe.encoded(contract).decode(), policy
    )
    return outcome


STATISTIC_SELECT = "query result:\n    from agg\n    select:\n"


FLOAT_PROOF = ("PIE-B1004", "float_aggregate_finite_result_proof_missing")


# Each shape beside or around that cell, with its refusal as measured on
# main `e0116e41`.
STATISTIC_SHAPES = {
    "grouped": (
        "query result:\n    from agg\n    group by key\n    select:\n"
        "        key\n        d = stddev(ratio)\n",
        [FLOAT_PROOF],
    ),
    "where": (
        "query result:\n    from agg\n    where rid > 1\n    select:\n"
        "        d = pstdev(ratio)\n",
        [FLOAT_PROOF],
    ),
    "two_statistics": (
        STATISTIC_SELECT + "        d = stddev(ratio)\n        v = variance(ratio)\n",
        [FLOAT_PROOF, FLOAT_PROOF],
    ),
    "beside_count": (
        STATISTIC_SELECT + "        d = variance(ratio)\n        n = count()\n",
        [FLOAT_PROOF],
    ),
    "beside_min": (
        STATISTIC_SELECT + "        n = min(ratio)\n        d = pvariance(ratio)\n",
        [FLOAT_PROOF],
    ),
    "let_alias": (
        "query result:\n    let x = agg\n    from x\n    select:\n"
        "        d = stddev(ratio)\n",
        [FLOAT_PROOF],
    ),
    "let_chain": (
        "query result:\n    let x = agg\n    let y = x\n    from y\n    select:\n"
        "        d = stddev(ratio)\n",
        [FLOAT_PROOF],
    ),
    "let_unused_relation": (
        "query result:\n    from agg\n    let r = agg\n    select:\n"
        "        d = stddev(ratio)\n",
        [FLOAT_PROOF],
    ),
    "let_unused_relation_first": (
        "query result:\n    let r = agg\n    from agg\n    select:\n"
        "        d = stddev(ratio)\n",
        [FLOAT_PROOF],
    ),
    "unused_named_window": (
        "query result:\n    from agg\n    let w = window(order by rid)\n"
        "    select:\n        d = stddev(ratio)\n",
        [FLOAT_PROOF],
    ),
    "upstream_table": (
        "table base:\n    from agg\n    select:\n        ratio\n"
        "query result:\n    from base\n    select:\n        d = stddev(ratio)\n",
        [FLOAT_PROOF],
    ),
    "read_downstream": (
        "query spread:\n    from agg\n    select:\n        d = stddev(ratio)\n"
        "query result:\n    from spread\n    select:\n        d\n",
        [FLOAT_PROOF],
    ),
    "self_join": (
        "query result:\n    from agg\n    let r = agg\n"
        "    inner join r on agg.rid == r.rid\n    select:\n"
        "        d = stddev(r.ratio)\n",
        [FLOAT_PROOF],
    ),
    "limit": (
        STATISTIC_SELECT + "        d = stddev(ratio)\n    limit 1\n",
        [FLOAT_PROOF],
    ),
    "header_parameter": (
        "query result(low: Int):\n    from agg\n    select:\n        d = stddev(ratio)\n",
        [FLOAT_PROOF],
    ),
    "union_all": (
        "query a:\n    from agg\n    select:\n        d = stddev(ratio)\n"
        "query b:\n    from agg\n    select:\n        d = variance(ratio)\n"
        "query result:\n    union all:\n        from a\n        from b\n",
        [FLOAT_PROOF],
    ),
    "inside_coalesce": (
        STATISTIC_SELECT + "        d = coalesce(stddev(ratio), 0.0)\n",
        [("PIE-B1003", "aggregate_composition_not_admitted_on_target")],
    ),
    "float_sum": (STATISTIC_SELECT + "        s = sum(ratio)\n", [FLOAT_PROOF]),
    "float_avg": (STATISTIC_SELECT + "        a = avg(ratio)\n", [FLOAT_PROOF]),
    # Rule two (D77.37): the cell refused for another reason, an output label
    # past 256 characters, reports main's whole list (main `a015afcf`).
    "long_label": (
        STATISTIC_SELECT + "        " + "d" * 257 + " = stddev(ratio)\n",
        [FLOAT_PROOF, ("PIE-B1002", "output_label_unrepresentable")],
    ),
}


def emit_nullable(tmp_path, target, body, policy="preserve_literals"):
    item = probe.nullable_ratio_fixture(target, body, policy)
    _, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    return outcome


# Each forged shape, with the pure reader's and the public decoder's details.
# An observation document does not record an unread header parameter, so the
# pure reader accepts that one forgery; every other reader refuses it, the
# public decoder from the v2 document that a header parameter makes.
FORGED_STATISTICS = {
    "grouped": ("mysql statistic cell", "aggregate argument carrier"),
    "where": ("mysql statistic cell", "aggregate argument carrier"),
    "two_statistics": ("mysql statistic cell", "aggregate argument carrier"),
    "beside_count": ("mysql statistic cell", "aggregate argument carrier"),
    "upstream_table": ("mysql statistic cell", "aggregate argument carrier"),
    "header_parameter": (None, "mysql statistic header parameter"),
    "not_null_field": ("variance or deviation result", "stddev casts"),
}


@pytest.mark.parametrize("shape", sorted(FORGED_STATISTICS))
def test_a_forged_mysql_float_statistic_outside_its_cell_fails_every_reader(
    tmp_path, monkeypatch, shape
):
    """With the plan's cell check bypassed in the producer, its live verifier
    and serializer (for a non-nullable field the argument law too), the live
    verifier refuses from the plan, also by its own aggregate body check, the
    public decoder from the published document and the compiled readers from
    the records; the pure reader refuses from the observation document,
    except an unread header parameter, which that document does not record."""
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_compiled_schema import CompiledError

    pure_detail, public_detail = FORGED_STATISTICS[shape]
    with monkeypatch.context() as patch:
        patch.setattr(grouping, "mysql_spread_cell", lambda *args: True)
        if shape == "not_null_field":
            law = grouping.resolved_argument_problem
            patch.setattr(
                grouping,
                "resolved_argument_problem",
                lambda function, *args, **kwargs: (
                    None
                    if function in grouping.SPREAD_FUNCTIONS
                    else law(function, *args, **kwargs)
                ),
            )
            forged = emit_source_forge(
                tmp_path, "mysql", STATISTIC_SELECT + "        d = stddev(ratio)\n"
            )
        else:
            forged = emit_nullable(tmp_path, "mysql", STATISTIC_SHAPES[shape][0])
        assert forged.status == "VERIFIED"
        published = serialize_project_sql_emission(forged)
        artifact = forged.artifact
        assert artifact is not None
        built = build_compiled(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    with pytest.raises(CompiledError, match="^COMPILED_AGGREGATE_ARGUMENT$"):
        emit_compiled(loaded, ())
    verdict = verify_project_sql_emission(artifact, artifact.request)
    assert not verdict.verified and "plan_ast_correspondence" in verdict.issues
    with monkeypatch.context() as patch:
        # Its own aggregate body check refuses without its re-derived blockers.
        patch.setattr(verification, "_structural_blockers", lambda *args: ())
        assert not verify_project_sql_emission(artifact, artifact.request).verified
    assert json.loads(serialize_project_sql_emission(forged))["status"] == "BLOCKED"
    result = pure.parse_emission_observation(
        portable._Export(artifact, artifact.request).run()
    )
    assert (result.status, result.detail) == (
        (pure.Status.OK, None)
        if pure_detail is None
        else (pure.Status.INVALID_RELATION, pure_detail)
    )
    assert json.loads(published)["status"] == "VERIFIED"
    with pytest.raises(ValueError, match=f"^{public_detail}$"):
        probe.decode_public(published)


def test_a_forged_guarded_mysql_sum_column_is_refused(tmp_path):
    """The guarded SUM renders no DISTINCT and no cast, so the renderer and
    the byte verifier each refuse an S02 column that carries one instead of
    dropping it (no emitted cell holds one)."""
    from pietto._project.project_sql_emission_rendering import render_row_sql
    from pietto._project.project_sql_emission_verification import verify_row_bytes

    _, outcome = probe.numeric_world(
        tmp_path, "mysql", probe.NUMERIC_CELLS["s02_grouped"]
    )
    artifact = outcome.artifact
    assert artifact is not None
    query = artifact.ast
    assert type(query) is SQLRowQuery
    (column,) = (
        column
        for body in query.bodies
        for column in body.columns
        if type(column) is grouping.AggregateValueColumn
    )
    for name, value in (
        ("distinct", True),
        ("argument_cast", "SIGNED"),
        ("result_cast", "SIGNED"),
    ):
        original = getattr(column, name)
        object.__setattr__(column, name, value)
        try:
            with pytest.raises(ValueError, match="^unrenderable MySQL sum$"):
                render_row_sql(query)
            assert not verify_row_bytes(query, artifact.rendered)
        finally:
            object.__setattr__(column, name, original)
    assert verify_row_bytes(query, artifact.rendered)


def test_mysql_sum_cells_are_derived_once_per_aggregation(tmp_path, monkeypatch):
    """Emission and its verification each ask whether an aggregation can hold
    an S02 cell once, however many sums it holds (P76-PERF-2)."""
    from pietto._project import project_sql_emission_rows as rows

    counts = []
    for count in (1, 40):
        calls = []
        original = rows.mysql_sum_query
        with monkeypatch.context() as patch:
            patch.setattr(
                rows,
                "mysql_sum_query",
                lambda plan, stage, keys, columns: (
                    calls.append(plan) or original(plan, stage, keys, columns)
                ),
            )
            sums = "".join(f"        x{index} = sum(a)\n" for index in range(count))
            _, outcome = probe.numeric_world(
                tmp_path / str(count),
                "mysql",
                "query result:\n    from rows\n    group by k\n    select:\n"
                "        k\n" + sums,
            )
        assert outcome.status == "VERIFIED", outcome.blockers
        counts.append(len(calls))
    assert counts[0] == counts[1] > 0


def test_a_refused_mysql_float_group_key_cell_reports_main_blockers(
    tmp_path, monkeypatch
):
    """D77.37: the GROUP BY cell form group.h refused by another check (an
    unreviewed target release, a later correspondence check) reports
    main's whole blocker list."""
    float_cells.assert_refused_key_cell_reports_main(tmp_path, "group.h", monkeypatch)


@pytest.mark.parametrize(
    "name",
    (
        "group.hwh",
        "group_mixed_nullability",
        "group_width_255",
        "group_other_aggregate",
        "group_where",
        "group_select_reordered",
        "group_key_unselected",
        "group_upstream",
    ),
)
def test_a_mysql_float_group_key_forged_past_its_cell_is_refused(
    tmp_path, monkeypatch, name
):
    """Emission forced to admit a GROUP BY outside every cell: the live
    verifier refuses it from its plan and the pure boundary from the
    document."""
    float_cells.assert_forged_key_refused(
        tmp_path, float_cells.KEY_REFUSED[name][0], monkeypatch
    )


# Phase77 S03: MySQL conditional, JOIN and two-level sums in their forms.
def _s03_blockers_forge(outcome):
    return [
        (
            blocker["code"],
            blocker["subject"]["detail"],
            blocker["location"]["line"],
            blocker["location"]["column"],
        )
        for blocker in json.loads(serialize_project_sql_emission(outcome))["blockers"]
    ]


def test_a_refused_s03_statement_reports_main_blockers_from_a_later_check(
    tmp_path, monkeypatch
):
    """A paired JOIN form that a check after emission_blockers refuses (here
    plan correspondence) is derived again with every cell shut and reports
    main's blocker (owner 2026-11-13T00:20Z)."""
    from pietto._project import project_sql_emission as emission

    monkeypatch.setattr(emission, "verify_row_query", lambda request, query: False)
    _, outcome = probe.s03_world(tmp_path, "mysql", probe.S03_FORMS["J2"])
    assert _s03_blockers_forge(outcome) == [
        ("PIE-B1004", "sum_int_aggregate_range_proof_missing", 22, 9)
    ]


def test_mysql_s03_forms_are_derived_once_per_aggregation(tmp_path, monkeypatch):
    """Emission asks whether its statement is a form once per aggregation,
    and compiled replay and the pure boundary derive it a fixed number of
    times per reading, with 1 conditional sum or 40 (P76-PERF-2): with the
    shared form law open, so that both are accepted, every reader reduces
    each statement as many times."""
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_sum_forms as sum_forms

    forty = "".join(
        "        s%d = sum(o.amount for o in group if o.flag)\n" % index
        for index in range(40)
    )
    counts = []
    for index, body in enumerate(
        (
            probe.S03_FORMS["C1"],
            probe.S03_FORMS["C1"].replace(
                "        paid = sum(o.amount for o in group if o.flag)\n", forty
            ),
        )
    ):
        calls = {"emission": 0, "compiled": 0, "pure": 0}
        with monkeypatch.context() as patch:
            patch.setattr(sum_forms, "paired", lambda levels, preserve, *_: True)
            for name, module, attribute in (
                ("emission", rows, "mysql_s03_statement"),
                ("compiled", rows, "mysql_s03_compiled"),
                ("pure", pure, "_mysql_s03"),
            ):
                original = getattr(module, attribute)

                def counted(*arguments, _original=original, _name=name):
                    calls[_name] += 1
                    return _original(*arguments)

                patch.setattr(module, attribute, counted)
            _, outcome = probe.s03_world(tmp_path / str(index), "mysql", body)
            probe.numeric_readers_accept(outcome)
        counts.append(calls)
    assert counts[0] == counts[1]
    assert all(counts[0].values())


_S03_WIDER_BLOCKERS = {
    "t2_wider_orders": [
        ("PIE-B1004", "sum_int_aggregate_range_proof_missing", 24, 9),
    ],
}


@pytest.mark.parametrize("shape", sorted(probe.S03_WIDER))
def test_mysql_s03_join_forms_need_the_paired_tables_whole(tmp_path, shape):
    """A JOIN form's SQL carries every field of both sources, so a source
    with one more field is no form and T2's keeps main's blockers, also in
    plain verification, the live template, compiled replay and the pure
    boundary when forged past emission (J2's is MC G6's, T1's over one more
    nullable BIGINT field of `orders` MC s03n's T-4); a conditional form
    reads only its own fields and stays one."""
    from pietto._project import project_compiled_schema as wire
    import _pietto_sql_emission_portable as portable
    import _pietto_sql_emission_pure_boundary as pure
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled
    from pietto._project.project_execution_template import (
        BindingError,
        prepare_live_template,
    )
    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
    )

    form, extra = probe.S03_WIDER[shape]
    body = probe.S03_FORMS[form]
    _, outcome = probe.s03_world(tmp_path / "mysql", "mysql", body, extra=extra)
    if shape not in _S03_WIDER_BLOCKERS:
        probe.numeric_readers_accept(outcome)
        return
    assert _s03_blockers_forge(outcome) == _S03_WIDER_BLOCKERS[shape]
    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(rows, "mysql_s03_statement", lambda request: True)
        _, forged = probe.s03_world(tmp_path / "forged", "mysql", body, extra=extra)
        artifact = forged.artifact
        assert artifact is not None
        built = build_compiled(artifact)
        observed = portable.export_emission_observation(artifact, artifact.request)
    assert not verify_project_sql_emission(artifact, artifact.request).verified
    with pytest.raises(BindingError, match="^BINDING_ARTIFACT$"):
        prepare_live_template(artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    with pytest.raises(wire.CompiledError, match="^COMPILED_AGGREGATE_ARGUMENT$"):
        emit_compiled(loaded, ())
    assert observed.canonical_bytes is not None
    refused = pure.parse_emission_observation(observed.canonical_bytes)
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "sum result",
    )
