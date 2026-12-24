"""GROUPED/GLOBAL aggregation, satisfying and aggregate result representations.

Every artifact below is produced by the installed emission path from an ordinary
authored project, and every verdict is taken from the independent public consumer
reading the published bytes. No production builder, realization function or
renderer is called to decide whether a public document is acceptable.
"""

import json
import re
from typing import Any

import pytest

import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
import _pietto_sql_emission_worlds as emission_worlds

TARGETS = ("postgres", "mysql")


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
    return emission_public.decode_public(data)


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
    emission_public.decode_public(probe.encoded(data))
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
        emission_public.decode_public(probe.encoded(data))


SET_OF_NAMES = """query result{header}:
    let joined:
        from agg
        {group}
        select names = {names}
    let single:
        from agg
        select names = {other}
    let both:
        {kind} joined, single
    from both
    select names
"""


@pytest.mark.parametrize(
    "kind", ("union all", "union distinct", "intersect all", "except distinct")
)
def test_a_set_column_without_a_text_width_stays_without_one(tmp_path, kind):
    """`string_agg` has no declared width; a set that read it raised a panic."""
    body = SET_OF_NAMES.format(
        header="",
        group="group by key",
        names='string_agg(label, ",", order by rid)',
        kind=kind,
        other="label",
    )
    data = emit_source(tmp_path, "postgres", body)
    assert public(data)["status"] == "VERIFIED"
    text = column(document(data), "names")["representation"]["domain"]
    assert text["kind"] == "text" and text["max_characters"] is None


def test_a_window_default_leaves_text_without_a_width(tmp_path):
    """A default widens a declared width only; without one it raised a panic."""
    body = """query result:
    let joined:
        from agg
        group by key
        select key, names = string_agg(label, ",", order by rid)
    from joined
    select:
        prev = lag(names, 1, "none") window(order by key)
"""
    data = emit_source(tmp_path, "postgres", body)
    assert public(data)["status"] == "VERIFIED"
    text = column(document(data), "prev")["representation"]["domain"]
    assert text["kind"] == "text" and text["max_characters"] is None


@pytest.mark.parametrize("target", TARGETS)
def test_a_set_column_whose_width_awaits_a_binding(tmp_path, target):
    """PostgreSQL has one text storage. MySQL compares the lengths, which two
    bindings can make different."""
    body = SET_OF_NAMES.format(
        header="(first: Text, second: Text)",
        group="where rid > 0",
        names="lower(first)",
        kind="union all",
        other="lower(second)",
    )
    data = emit_source(tmp_path, target, body, policy="bind_safe_literals")
    result = document(data)
    if target == "postgres":
        assert public(data)["status"] == "VERIFIED"
        text = column(result, "names")["representation"]["domain"]
        assert text["max_characters"] is None
        return
    assert [(b["code"], b["subject"]["detail"]) for b in result["blockers"]] == [
        ("PIE-B1003", "set_column_parameter_width_not_admitted")
    ]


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


@pytest.mark.parametrize(
    "window",
    (
        "        place = row_number() window(order by key)\n    qualify place <= 1\n",
        "    qualify row_number() window(order by key) <= 1\n",
    ),
    ids=("selected", "hidden"),
)
def test_a_composition_of_two_aggregates_passes_through_a_qualify(tmp_path, window):
    """One output then has two aggregate analyses. Before: INPUT_REJECTED `Project
    planning roots are unavailable.`"""
    outcome = emit_source(
        tmp_path,
        "postgres",
        "query result:\n    from agg\n    group by key\n    select:\n        key\n"
        "        total = count(value) + count()\n" + window,
    )
    data = document(outcome)
    assert data["status"] == "VERIFIED", data
    assert '("t3"."c1" + "t3"."c2") AS "total"' in data["sql"]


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
        ("PIE-B1004", "sum_range_proof_missing"),
    ),
}


@pytest.mark.parametrize("cell", sorted(RENAMED_KEY_BESIDE_MYSQL_CELLS))
def test_a_let_that_renames_a_key_keeps_a_mysql_cell_blocker(tmp_path, cell):
    """H3 (4) on MySQL: the plan keeps a `let` that renames a key field as a
    column of the row stage, so a MySQL cell that admits no other `let`, MC
    G1's guarded `sum` of an `Int`, keeps its blocker beside it, where the
    field-spelled twin emits; PostgreSQL emits each form and its twin."""
    world, source, form, twin, blocker = RENAMED_KEY_BESIDE_MYSQL_CELLS[cell]
    build = getattr(emission_worlds, world)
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
        else 'COUNT(DISTINCT `s0`.`text ``"é`) AS `c0`, COUNT(LOWER(REPLACE(REPLACE('
        "`s0`.`text ``\"é`, _utf8mb4 X'c8ba', _utf8mb4 X'e2b1a5'), "
        "_utf8mb4 X'c8be', _utf8mb4 X'e2b1a6')))"
    ) in public(outcome)["sql"]


@pytest.mark.parametrize("grouping", ["", "    group by key\n"])
@pytest.mark.parametrize("target", TARGETS)
def test_numeric_extrema_read_the_same_row_values(tmp_path, grouping, target):
    import _pietto_cli_public as cli

    def sql(low, high, bindings):
        body = (
            "query result:\n    from agg\n"
            + bindings
            + grouping
            + f"    select low = min({low}), high = max({high})\n"
        )
        header = probe.AGGREGATE_HEADER.format(target=target).replace(
            "aggregate.locator.not.sql", "shop.agg"
        )
        single = cli.emit_sql(tmp_path, header + body, target, "--format", "json")
        assert single.code == 0, single.out
        project = emit_source(tmp_path, target, body)
        assert document(project)["status"] == "VERIFIED", project
        decoded = public(project)
        assert "MIN(" in decoded["sql"] and "MAX(" in decoded["sql"]
        return single.json["artifacts"][0]["sql"], decoded["columns"]

    inline, columns = sql("value + 1", "agg.value * 2", "")
    through, named = sql(
        "v + 1", "doubled", "    let v = value\n    let doubled = agg.value * 2\n"
    )
    assert inline == through
    assert "MIN(" in inline and "MAX(" in inline
    assert [c["label"] for c in columns] == ["low", "high"]
    for left, right in zip(columns, named, strict=True):
        for key in ("logical_type", "representation", "nullable"):
            assert left[key] == right[key]
        assert left["nullable"]


@pytest.mark.parametrize("grouping", ["", "    group by key\n"])
def test_percentiles_of_renamed_fields_read_the_same_value(tmp_path, grouping):
    import _pietto_cli_public as cli

    def sql(argument, bindings):
        body = (
            "query result:\n    from agg\n"
            + bindings
            + grouping
            + f"    select middle = median({argument}), high = quantile({argument}, 0.9)\n"
        )
        source = (
            probe.AGGREGATE_HEADER.format(target="postgres").replace(
                "aggregate.locator.not.sql", "shop.agg"
            )
            + body
        )
        single = cli.emit_sql(tmp_path, source, "postgres", "--format", "json")
        assert single.code == 0, single.out
        project = emit_source(tmp_path, "postgres", body)
        assert document(project)["status"] == "VERIFIED", project
        decoded = public(project)
        assert decoded["sql"].count("PERCENTILE_CONT") == 2
        columns = decoded["columns"]
        assert [item["label"] for item in columns] == ["middle", "high"]
        return single.json["artifacts"][0]["sql"], columns

    direct, original = sql("agg.value", "")
    renamed, projected = sql("w", "    let v = agg.value\n    let w = v\n")
    assert renamed == direct and direct.count("PERCENTILE_CONT") == 2
    # A project preserves the row stages for v and w. Both aggregate
    # inputs must come from the same projected port and retain their types.
    for before, after in zip(original, projected, strict=True):
        for key in ("logical_type", "representation", "nullable"):
            assert before[key] == after[key]
    inputs = [c["correspondence"]["aggregate_origin"]["inputs"] for c in projected]
    assert inputs[0] == inputs[1]
    assert [p["kind"] for p in inputs[0]] == ["stage_port"]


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


@pytest.mark.parametrize("precision, scale", [(1, 1), (16, 0), (17, 2), (43, 30)])
def test_mysql_decimal_sum_keeps_native_precision_and_scale(tmp_path, precision, scale):
    source, contract = probe.mysql_decimal_sum(precision, scale)
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    assert public(data)["status"] == "VERIFIED"
    result = document(data)
    assert "SUM(" in result["sql"] and "CAST(" not in result["sql"]
    assert column(result, "total")["representation"] == {
        "storage": dict(kind="my_decimal", precision=precision + 22, scale=scale),
        "nullable": True,
        "domain": dict(kind="decimal", precision=precision + 22, scale=scale),
    }
    result["columns"][0]["representation"]["storage"]["precision"] -= 1
    with pytest.raises(ValueError):
        public(probe.encoded(result))


@pytest.mark.parametrize("header", ["(day: Date)", "(a: Int, b: Text | None)"])
def test_mysql_decimal_sum_takes_a_header_that_nothing_reads(tmp_path, header):
    source, contract = probe.mysql_decimal_sum(12, 2)
    sql = []
    for name, declared in (("plain", ""), ("header", header)):
        text = source.replace("query result:", f"query result{declared}:")
        _, data = probe.compile_case(tmp_path / name, text, probe.encoded(contract))
        assert public(data)["status"] == "VERIFIED"
        sql.append(document(data)["sql"])
    assert sql[0] == sql[1]


@pytest.mark.parametrize(
    "case",
    [
        "no_key",
        "nullable_key",
        "other_key",
        "composite",
        "grouped",
        "filtered",
        "mixed",
        "avg",
        "44",
        "46",
        "47",
    ],
)
def test_mysql_decimal_sum_requires_a_bounded_global_input(tmp_path, case):
    precision = int(case) if case.isdigit() else 12
    source, contract = probe.mysql_decimal_sum(precision, 2, nullable=False)
    if case == "no_key":
        source = source.replace("    pk = unique(id)\n", "")
    elif case == "nullable_key":
        source = source.replace("id: Int", "id: Int | None")
        contract["sources"][0]["fields"][0]["representation"]["nullable"] = True
    elif case == "other_key":
        source = source.replace("unique(id)", "unique(money)")
    elif case == "composite":
        source = source.replace("unique(id)", "unique(id, money)")
    elif case == "grouped":
        source = source.replace("from rows", "from rows\n    group by id")
    elif case == "filtered":
        source = source.replace("from rows", "from rows\n    where id > 0")
    elif case == "mixed":
        source = source.replace("sum(money)", "sum(money), n = count()")
    elif case == "avg":
        source = source.replace("sum(money)", "avg(money)")
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    assert public(data)["status"] == "BLOCKED"
    blockers = document(data)["blockers"]
    assert [(b["code"], b["subject"]["detail"]) for b in blockers] == [
        ("PIE-B1004", "decimal_aggregate_range_proof_missing")
    ]
    # The single file that the hint names emits the source within the digits it names.
    assert (
        f"; otherwise, {probe.SINGLE_FILE}. A MySQL single file takes a `sum` or a grouped"
        " `avg` of values of at most 46 digits, and another `avg` of at most 61."
    ) in blockers[0]["suggestion"]
    assert probe.file_emits(source, "mysql") == (precision <= 46)


def test_a_postgres_decimal_total_without_a_proof_emits_by_each_named_way(tmp_path):
    """A computed argument as a column of an earlier query of precision 46 at most, or the
    single file."""
    body = "query result:\n    from {}\n    group by key\n    select key, total = {}\n"
    staged = "table priced:\n    from agg\n    select key, both = amount * amount\n"

    def emitted(name, text, precision):
        item = probe.aggregate_fixture("postgres", "X_aggregate_grouped", "hidden")
        contract = json.loads(item["contract"])
        for field in contract["sources"][0]["fields"]:
            if field["name"] == "amount":
                for part in ("storage", "domain"):
                    field["representation"][part]["precision"] = precision
        source = probe.AGGREGATE_HEADER.format(target="postgres") + text
        source = source.replace("Decimal(9, 2)", f"Decimal({precision}, 2)")
        _, data = probe.compile_case(tmp_path / name, source, probe.encoded(contract))
        return source, public(data)

    for name, text, precision in (
        ("sum", body.format("agg", "sum(amount * amount)"), 23),
        ("avg", body.format("agg", "avg(amount)"), 23),
        ("wide", body.format("agg", "sum(amount)"), 47),
    ):
        source, outcome = emitted(name, text, precision)
        (blocker,) = outcome["blockers"]
        assert blocker["subject"]["detail"] == "decimal_aggregate_range_proof_missing"
        assert (
            "Select a computed argument as a column of an earlier query (a `let` block for a"
            " header parameter) and sum that column where its precision is at most 46; otherwise,"
            f" {probe.SINGLE_FILE}."
        ) in blocker["suggestion"]
        assert probe.file_emits(source, "postgres"), name
    # A computed Decimal has at most 38 digits, whatever its operands declare.
    _, outcome = emitted("staged", staged + body.format("priced", "sum(both)"), 24)
    assert outcome["status"] == "VERIFIED", outcome["blockers"]


@pytest.mark.parametrize("parameter", (False, True), ids=("tables", "let blocks"))
def test_a_mysql_int_total_without_a_proof_emits_by_each_named_way(tmp_path, parameter):
    """Over an earlier query, the sum that MySQL checks at run time and a conditional sum in
    three queries; no single file emits a conditional sum on MySQL."""

    def emitted(name, *queries, first=""):
        *before, last = queries
        if parameter:
            before = [
                f"    let {helper}:\n" + body.replace("    ", "        ")
                for helper, body in before
            ]
            text = f"query result(low: Int):\n{''.join(before)}{last}"
        else:
            before = [f"table {helper}:\n{body}" for helper, body in before]
            text = f"{''.join(before)}query result:\n{last}"
        policy = "bind_safe_literals" if parameter else "preserve_literals"
        return document(
            emit_source(tmp_path / name, "mysql", first + text, policy=policy)
        )

    where = "    where rid > low\n" if parameter else ""
    refused = emitted(
        "refused",
        ("picked", f"    from agg\n{where}    select key, value, flag\n"),
        "    from picked\n    group by key\n    select:\n        key\n"
        "        total = sum(value)\n        paid = sum(x.value for x in group if x.flag)\n",
    )
    assert [b["subject"]["detail"] for b in refused["blockers"]] == [
        "sum_range_proof_missing"
    ] * 2
    hint = (
        "The compiler cannot prove that this Int total fits a signed 64-bit result. Write"
        " `sum(qty)` as `sum(qty * 1)`, which MySQL checks at run time, and `sum(x.qty for x in"
        " group if test)` in three queries (`let` blocks for a header parameter): select `v ="
        " qty if test else None`, then `total = sum(v * 1)`, then `coalesce(total, 0)`. The test"
        " may read a header parameter; a summed value such as `qty + low` may not. Do not invent"
        " a range in the contract. On MySQL, the project sum(Int) forms that emit are listed in"
        " docs/language.md#mysql-project-sumint-forms."
    )
    assert {b["suggestion"] for b in refused["blockers"]} == {hint}
    ways = {"agg": ""}
    if parameter:
        # No `let` block stands beside `any(...)`, which then goes into an earlier query.
        seen = "any(o.rid == agg.rid for o in s)"
        beside = emitted(
            "beside any",
            f"    from agg\n    let s = agg\n    where rid > low and {seen}\n"
            "    group by key\n"
            "    select key, paid = sum(x.value for x in group if x.flag)\n",
        )
        assert [b["suggestion"] for b in beside["blockers"]] == [
            hint + probe.BESIDE_BLOCKS
        ]
        ways["seen"] = (
            f"table seen:\n    from agg\n    let s = agg\n    where {seen}\n"
            "    select rid, key, value, flag\n"
        )
    test = "flag and rid > low" if parameter else "flag"
    for source, first in ways.items():
        way = emitted(
            f"way from {source}",
            (
                "picked",
                f"    from {source}\n{where}"
                f"    select key, value, v = value if {test} else None\n",
            ),
            (
                "totals",
                "    from picked\n    group by key\n"
                "    select key, total = sum(value * 1), paid = sum(v * 1)\n",
            ),
            "    from totals\n    select key, total, paid = coalesce(paid, 0)\n",
            first=first,
        )
        assert way["status"] == "VERIFIED", (source, way["blockers"])


@pytest.mark.parametrize("form", ("I1", "N2"))
def test_the_public_decoder_refuses_an_unguarded_mysql_sum(tmp_path, form):
    """S02, MC G1: the public decoder takes a MySQL Int SUM only as S02's
    guarded one. A form's public document with its guard cut down to a
    bare SUM(x) and its ranges moved, which no emitter writes and which
    returns MySQL's DECIMAL, is refused for that alone."""
    _, outcome = emission_worlds.numeric_world(
        tmp_path, "mysql", emission_worlds.G1_FORMS[form]
    )
    assert public(outcome)["status"] == "VERIFIED"
    forged = _unguarded_sum(document(outcome))
    assert "CASE" not in forged["sql"] and "SUM(" in forged["sql"]
    with pytest.raises(ValueError, match="^unguarded MySQL SUM$"):
        emission_public.decode_public(probe.encoded(forged))


def test_the_public_decoder_refuses_a_guarded_mysql_sum_of_a_smallint(tmp_path):
    """MC G1: the public decoder takes S02's guarded SUM over a BIGINT or INT
    field only. I1's public document with its nullable INT field `c`
    retexted as a SMALLINT, its declared range with it, which no emitter
    writes, is refused for that alone."""
    _, outcome = emission_worlds.numeric_world(
        tmp_path, "mysql", emission_worlds.G1_FORMS["I1"]
    )
    published = outcome
    assert emission_public.decode_public(published)["status"] == "VERIFIED"
    field = b'"max":"2147483647","min":"-2147483648"},"nullable":true,"storage":'
    assert published.count(field + b'{"kind":"my_int"}') == 1
    forged = published.replace(
        field + b'{"kind":"my_int"}',
        field.replace(b"2147483647", b"32767").replace(b"2147483648", b"32768")
        + b'{"kind":"my_smallint"}',
    )
    with pytest.raises(ValueError, match="^guarded SUM argument$"):
        emission_public.decode_public(forged)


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
@pytest.mark.parametrize("shape", sorted(emission_worlds.S03_REFUSALS))
def test_mysql_sums_outside_the_s03_forms_keep_main_refusal(tmp_path, shape, policy):
    """D77.24: every MySQL statement that is not, names aside, one of the
    nine paired forms, nor in the cells that MC G6 (G6_S03_CELLS) and MC G7
    (G7_CELLS) open, nor one of MC s03n's forms and spellings, keeps main's
    blockers, object for object, under both policies (rule two, D77.37): a
    test outside G7's atoms. A form beside a composed aggregate reports each
    sum's own refusal, since MySQL opened compositions (D77.29 R09).
    PostgreSQL emits each as main does."""
    body = emission_worlds.S03_REFUSALS[shape]
    _, outcome = emission_worlds.s03_world(tmp_path / "mysql", "mysql", body, policy)
    assert document(outcome)["status"] == "BLOCKED"
    assert _s03_blockers(outcome) == emission_worlds.S03_REFUSAL_BLOCKERS[shape]
    _, postgres = emission_worlds.s03_world(
        tmp_path / "postgres", "postgres", body, policy
    )
    assert document(postgres)["status"] == "VERIFIED"


@pytest.mark.parametrize("spelling", sorted(emission_worlds.S03_SPELLINGS))
def test_mysql_s03_forms_are_paired_names_aliases_and_item_order_aside(
    tmp_path, spelling
):
    """A `table` declaration, an aliased key, SELECT items in another order
    and a subset of a form's items with one sum at least are the form, and
    every reader accepts them."""
    form, body = emission_worlds.S03_SPELLINGS[spelling]
    _, outcome = emission_worlds.s03_world(tmp_path, "mysql", body)
    assert "CASE WHEN SUM(" in public(outcome)["sql"]


@pytest.mark.parametrize("form", sorted(emission_worlds.S03_FORMS))
def test_mysql_s03_forms_are_paired_under_other_names(tmp_path, form):
    """Relations and fields renamed one to one (their columns kept) are the
    same form: the SQL is the form's with the renamed output names."""
    _, outcome = emission_worlds.s03_world(
        tmp_path,
        "mysql",
        emission_worlds.S03_FORMS[form],
        names=emission_worlds.S03_RENAMES,
    )
    expected = emission_worlds.S03_FORM_SQL[form, "mysql"]
    for old, new in emission_worlds.S03_RENAMES.items():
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
@pytest.mark.parametrize("form", sorted(emission_worlds.S03N_FORMS))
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
    bound = form in emission_worlds.S03N_BOUND_SQL and policy == "bind_safe_literals"
    if bound and target == "mysql":
        pytest.skip("the list's control: rule two pins its refusal")
    _, outcome = emission_worlds.s03n_world(
        tmp_path, target, emission_worlds.S03N_FORMS[form], policy
    )
    if target == "mysql" or policy == "preserve_literals":
        public(outcome)
    assert json.loads(outcome)["sql"] == (
        emission_worlds.S03N_BOUND_SQL[form]
        if bound
        else emission_worlds.S03N_FORM_SQL[form, target]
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
    texts = [
        emission_worlds.S03N_FORM_SQL[name, target]
        for name in emission_worlds.S03N_FORMS
    ]
    assert len(set(texts)) == len(texts)


@pytest.mark.parametrize("variant", ["mixed", "window"])
def test_mysql_counts_and_narrow_window_results(tmp_path, variant):
    source, contract = probe.mysql_analytics(variant)
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    result = document(data)
    assert result["status"] == "VERIFIED", result
    sql = result["sql"]
    if variant == "mixed":
        assert public(data)["status"] == "VERIFIED"
        assert sql.count("COUNT(CASE WHEN ") == 3
        assert "COUNT(DISTINCT " in sql
        assert [c["logical_type"]["name"] for c in result["columns"]] == [
            "Int",
            "Bool",
            "Bool",
            "Int",
        ]
        assert all(c["nullable"] is False for c in result["columns"])
    else:
        assert "CAST(MIN(" in sql and "CAST(MAX(" in sql
        assert sql.count(" AS SIGNED)") == 2
        assert column(result, "id")["representation"]["storage"] == {"kind": "my_int"}
        for label in ("least_qty", "last_id"):
            assert column(result, label)["representation"]["storage"] == {
                "kind": "my_signed_int"
            }
            assert column(result, label)["nullable"] is True


@pytest.mark.parametrize(
    "expression, detail",
    [
        ("count_distinct(label, ratio)", "count_distinct_tuple_not_admitted"),
        ("count_distinct(flag, amount)", "count_distinct_tuple_not_admitted"),
        ("variance(rid)", "variance_int_not_admitted"),
        ("stddev(rid)", "stddev_int_not_admitted"),
    ],
)
def test_mysql_counts_do_not_expand_other_function_domains(
    tmp_path, expression, detail
):
    body = f"query result:\n    from agg\n    select x = {expression}\n"
    result = document(emit_source(tmp_path, "mysql", body))
    assert result["status"] == "BLOCKED"
    assert [(b["code"], b["subject"]["detail"]) for b in result["blockers"]] == [
        ("PIE-B1003", detail)
    ]


def _float_total(target, mean, over=""):
    """The reviewed SQL of a sum or avg of the Float field `ratio`."""
    if target == "postgres":
        field = '"s0"."ratio value"'
        total = f"SUM({field}){over} + 0.0"
        return f"({total}) / COUNT({field}){over}" if mean else total
    field = "`s0`.`ratio value`"
    total = (
        f"CASE WHEN ABS(SUM({field}){over}) < 1e300 THEN SUM({field}){over} "
        f"+ 0e0 ELSE SUM({field} * 0.5e0){over} * 2e0 END"
    )
    return f"{total} / COUNT({field}){over}" if mean else total


OVERFLOW = {"overflow": "target_checked_binary64_overflow"}
UNDERFLOW = {"underflow": "target_checked_binary64_underflow"}
GROUPED_TOTALS = """query result:
    from agg
    group by:
        key
    select:
        k = key
        total = sum(ratio)
        mean = avg(ratio)
    having total > 1.0
    order by:
        total desc
"""
WINDOW_TOTALS = """query result:
    from agg
    let named = window(partition by label order by rid)
    select:
        named_total = sum(ratio) window named
        total = sum(ratio) window(order by rid)
        mean = avg(ratio) window(order by rid rows 2 preceding)
"""


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("body", (GROUPED_TOTALS, WINDOW_TOTALS), ids=("group", "over"))
def test_a_float_sum_and_avg_fail_instead_of_being_wrong(tmp_path, target, body):
    """PostgreSQL's SUM fails by itself; MySQL returns a clamped DOUBLE, which only its
    guard turns into an error. A mean is its sum over its count on both."""
    windows = body is WINDOW_TOTALS
    result = public(emit_source(tmp_path, target, body))
    assert result["status"] == "VERIFIED", result
    sql = result["sql"]
    if not windows:
        wanted = [_float_total(target, mean) for mean in (False, True)]
    elif target == "mysql":
        # One name for each window that its text writes once, after the authored one.
        wanted = [
            _float_total(target, mean, f" OVER `w{number}`")
            for number, mean in ((0, False), (1, False), (2, True))
        ]
        clause = sql.partition(" WINDOW ")[2]
        assert re.findall(r"`(w\d)` AS \(", clause) == ["w0", "w1", "w2"]
    else:
        running = ' OVER (ORDER BY "s0"."row id" ASC {})'
        whole = running.format("RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW")
        near = running.format("ROWS BETWEEN 2 PRECEDING AND CURRENT ROW")
        wanted = [
            _float_total(target, False, ' OVER "w0"'),
            _float_total(target, False, whole),
            _float_total(target, True, near),
        ]
    for total in wanted:
        assert sql.count(f"{total} AS ") == 1, total
    assert sql.count("SET_VAR(windowing_use_high_precision=ON)") == (
        windows and target == "mysql"
    )
    for label in ("total", "mean"):
        assert column(result, label)["representation"] == {
            "storage": {"kind": "pg_float8" if target == "postgres" else "my_double"},
            "nullable": True,
            "domain": {"kind": "finite_float", "format": "binary64"},
        }
    evidence = [
        r["evidence"]
        for r in result["requirements"]
        if r["kind"] == ("window_computation" if windows else "aggregate")
    ]
    mean = [OVERFLOW, UNDERFLOW] if target == "postgres" else [OVERFLOW]
    assert evidence == [[OVERFLOW]] * (1 + windows) + [mean]


@pytest.mark.parametrize(
    ("target", "role", "text"),
    [
        ("postgres", "total_zero", b" - 0.0"),
        ("postgres", "total_zero", b""),
        ("postgres", "mean_divide", b" * "),
        ("mysql", "total_guard_small", b") < 1e9 THEN "),
        ("mysql", "total_guard_else", b" ELSE "),
        ("mysql", "total_guard_half", b" * 1.5e0"),
        ("mysql", "total_guard_close", b" * 1e0 END"),
        ("mysql", "statement_hint", None),
    ],
)
def test_the_public_decoder_refuses_another_float_total(tmp_path, target, role, text):
    """The replay restates every token of a total, and wants the setting for a sliding
    sum exactly in the statement that has one."""
    for body in (GROUPED_TOTALS, WINDOW_TOTALS):
        result = document(emit_source(tmp_path / str(len(body)), target, body))
        public(probe.encoded(result))
        old = next(r for r in result["ranges"] if r["role"] == role)
        start, end = old["start"], old["end"]
        sql = result["sql"].encode()
        if text is None:
            setting = b" SET_VAR(windowing_use_high_precision=ON)"
            hint = sql[start:end]
            new = hint.replace(setting, b"")
            new = hint.replace(b" */", setting + b" */") if new == hint else new
        else:
            new = text
        for item in result["ranges"]:
            for name in ("start", "end"):
                item[name] += len(new) - (end - start) if item[name] >= end else 0
        if not new:
            result["ranges"].remove(old)
        result["sql"] = (sql[:start] + new + sql[end:]).decode()
        with pytest.raises(ValueError):
            public(probe.encoded(result))


@pytest.mark.parametrize("target", TARGETS)
def test_a_float_total_reads_a_computed_column(tmp_path, target):
    body = """table halves:
    from agg
    select:
        label
        half = ratio / 2.0
query result:
    from halves
    group by:
        label
    select:
        label
        total = sum(half)
        mean = avg(half)
"""
    result = public(emit_source(tmp_path, target, body))
    assert result["status"] == "VERIFIED", result
    assert result["sql"].count("SUM(") == (2 if target == "postgres" else 6)


@pytest.mark.parametrize(
    ("argument", "stored"), (("ratio", True), ("value", False)), ids=("Float", "Int")
)
def test_mysql_stores_a_relation_whose_windows_are_float_totals(
    tmp_path, argument, stored
):
    """MySQL merges a relation whose window sum of an Int stands in a derived table, and
    keeps the Float totals of one in a temporary table. It merges the SELECT list over them, whose
    read selects all their rows, once in the text for the three JOINs."""
    joins = "".join(
        f"    let {name} = running\n    left join {name} on {name}.rid == agg.rid\n"
        for name in ("one", "two", "three")
    )
    body = f"""table running:
    from agg
    select:
        rid
        total = sum({argument}) window(order by rid)
query result:
    from agg
{joins}    select:
        rid = agg.rid
        a = one.total
        b = two.total
        c = three.total
"""
    # Not `public`: the replay reads no guarded Int sum in a relation that a JOIN reads.
    result = document(emit_source(tmp_path, "mysql", body))
    assert result["status"] == "VERIFIED", result["blockers"]
    assert result["sql"].count("(SELECT * FROM ") == stored


@pytest.mark.parametrize("target", TARGETS)
def test_numeric_window_extrema_and_counts_preserve_the_field(tmp_path, target):
    body = """query result:
    from agg
    select:
        n = count(ratio) window(order by rid)
        m = count(amount) window(order by rid)
        lo = min(ratio) window(order by rid)
        hi = max(amount) window(order by rid)
"""
    result = public(emit_source(tmp_path, target, body))
    assert result["status"] == "VERIFIED", result
    assert [c["nullable"] for c in result["columns"]] == [False, False, True, True]
    assert column(result, "lo")["representation"]["storage"] == {
        "kind": "pg_float8" if target == "postgres" else "my_double"
    }
    assert column(result, "hi")["representation"]["storage"] == {
        "kind": "pg_numeric" if target == "postgres" else "my_decimal",
        "precision": 9,
        "scale": 2,
    }


def test_mysql_reads_the_argument_of_an_ordered_extremum_through_coalesce(tmp_path):
    """MySQL takes MIN and MAX of their window's own ORDER BY key from the edge of a
    ROWS frame, NULL included. The replay wants COALESCE exactly where the window has
    an order key, its own or inherited, and a ROWS frame, and refuses another function
    in its place."""
    body = """query result:
    from agg
    let whole = window(partition by label)
    let ordered = window whole(order by amount desc)
    select:
        least = min(amount) window(order by amount rows unbounded preceding)
        most = max(ratio) window ordered
        framed = min(ratio) window ordered(rows current row)
        keyless = max(amount) window whole
        present = count(amount) window ordered
"""
    result = public(emit_source(tmp_path / "mysql", "mysql", body))
    assert result["status"] == "VERIFIED", result
    calls = re.findall(r"(\w+\(\w*\(?)`s0`", result["sql"].partition(" FROM ")[0])
    assert calls == [
        "MIN(COALESCE(",
        "MAX(",
        "MIN(COALESCE(",
        "MAX(",
        "COUNT(",
    ]
    postgres = public(emit_source(tmp_path / "postgres", "postgres", body))
    assert "COALESCE" not in postgres["sql"]
    # Equal length, so that every published range still fits.
    result["sql"] = result["sql"].replace("COALESCE(", "GREATEST(", 1)
    with pytest.raises(ValueError):
        public(probe.encoded(result))


@pytest.mark.parametrize(
    ("condition", "misread"),
    [
        ("value <= 5 and key > 1", False),
        ("2 <= value <= 5 or value == 7", False),
        ("amount < 2 or amount == 7", False),
        ("amount in (1, 2) and key > 1", False),
        ("amount in (1, 2) and value > 1", "extremes"),
        ('label in ("a", "bcd")', False),
        (f'label in ("a", "{65 * "b"}")', True),
        ("coalesce(value <= 5, False) and amount > 1", True),
        ("(ratio < 0.5) == (amount > 1)", True),
        ("value <= 5 or key == 1", True),
        ("value is None or value <= 5", True),
        ("not (value is not None and value > 5)", True),
        ("not same_value(value, 5)", True),
        ("-10000000 <= amount <= 2", True),
        ("(value <= 5 if flag else ratio is None)", True),
        ("coalesce(value + 1 <= 5, False)", True),
        ("amount in (1, 2) and (amount == 1 or key == 1)", True),
        ("(amount == 1 or amount == 2) and amount < 2", True),
        ("amount in (7, 10000000)", True),
        ("amount not in (1, 2) and amount != 3", False),
        ("not (amount == 5) and amount is not None", False),
        ("not (amount not in (1, 2)) and amount < 2", True),
        pytest.param(
            " and ".join(f"value != {k}" for k in range(32)), True, id="a long chain"
        ),
    ],
)
def test_mysql_reads_a_group_from_the_rows_where_an_index_can_lose_it(
    tmp_path, condition, misread
):
    """MySQL reads one key of each group from an index for MIN and MAX, for DISTINCT and for
    COUNT(DISTINCT), and tests the conditions on that key alone. Where one is no range of a
    column by itself, through each relation that MySQL merges, it reads the rows for a
    COALESCE or for a GROUP BY that counts them. For MIN and MAX it does so too where one
    column has a list and that of the MIN or MAX a condition."""
    kept = (
        "table kept:\n    from agg\n    let same = +value\n    where {0}\n    select:\n"
        "        key\n        value = same\n        amount\n        ratio\n"
        "query result:\n    from kept\n"
    ).format(condition)
    group = "    group by key\n    select:\n        key\n"
    group += "        value = max(value)\n        amount = min(amount)\n        ratio = max(ratio)\n"
    counts = "        n = count_distinct(key)\n        m = count_distinct(key, value)\n"
    distinct = "    select distinct value, key\n    order by key\n    limit 5\n"
    coalesce = "aggregate_argument_coalesce_open"
    for name, body, role, form, count in (
        ("extremes", group, coalesce, r"M(?:AX|IN)\(COALESCE\(`\w+`\)\)", 3),
        (
            "counts",
            f"    select:\n{counts}",
            coalesce,
            r"COUNT\(DISTINCT COALESCE\(`\w+`\)",
            2,
        ),
        (
            "distinct",
            distinct,
            "distinct_having",
            r"GROUP BY `\w+`, `\w+` HAVING COUNT\(\*\) > 0 ORDER BY `\w+` ASC LIMIT 5",
            1,
        ),
    ):
        result = public(emit_source(tmp_path / f"mysql-{name}", "mysql", kept + body))
        assert result["status"] == "VERIFIED", result
        roles = [item["role"] for item in result["ranges"]]
        rows = misread in (True, name)
        assert roles.count(role) == count * rows
        assert roles.count("distinct") == (name == "distinct" and not rows)
        sql = re.sub(r"`\w+`\.", "", result["sql"])
        assert len(re.findall(form, sql)) == count * rows
        postgres = emit_source(tmp_path / f"postgres-{name}", "postgres", kept + body)
        roles = [item["role"] for item in public(postgres)["ranges"]]
        assert not {role, "distinct_group_by"} & set(roles)


@pytest.mark.parametrize("target", TARGETS)
def test_an_aggregate_window_reads_a_key_by_either_name(tmp_path, target):
    """`agg.key` is the key `key` of the groups, for a selected and a hidden window."""
    body = """query result:
    from agg
    group by agg.key
    select:
        key = agg.key
        n = count()
        last = max({0}) window(order by key)
    qualify count({0}) window(order by key) > 1
"""
    bare, qualified = (
        document(emit_source(tmp_path / str(n), target, body.format(name)))
        for n, name in enumerate(("key", "agg.key"))
    )
    assert bare["status"] == "VERIFIED", bare
    assert qualified["sql"] == bare["sql"]


def test_postgres_numeric_window_sum_uses_the_grouped_result_type(tmp_path):
    body = """query result:
    from agg
    select:
        total = sum(amount) window(order by rid)
        floating = sum(ratio) window(order by rid)
        mean = avg(ratio) window(order by rid)
"""
    result = public(emit_source(tmp_path, "postgres", body))
    assert result["status"] == "VERIFIED", result
    assert " AS pg_catalog.numeric(28, 2))" in result["sql"]
    assert "pg_catalog.int8" not in result["sql"]
    assert column(result, "total")["representation"]["storage"] == {
        "kind": "pg_numeric",
        "precision": 28,
        "scale": 2,
    }
    for name in ("floating", "mean"):
        assert column(result, name)["representation"]["storage"] == {
            "kind": "pg_float8"
        }


def test_mysql_counts_a_double_as_it_is(tmp_path):
    source, contract = probe.mysql_analytics("numeric_count")
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    result = public(data)
    assert result["status"] == "VERIFIED", result
    assert "COUNT(DISTINCT " in result["sql"]
    assert "0e0" not in result["sql"]


# Each program with the number of keys that MySQL compares with one zero.
MYSQL_FLOAT_KEYS = {
    "group": (
        "    group by label, ratio\n"
        "    select ratio, label, n = count(), top = max(amount)\n"
        "    having ratio > 0.5\n    order by ratio desc, label\n",
        1,
    ),
    "hidden group": ("    group by ratio, key\n    select key, n = count()\n", 1),
    "distinct": (
        "    select distinct ratio, label\n    order by ratio, label\n    limit 5\n",
        1,
    ),
    "partition": (
        "    select:\n        rid\n"
        "        n = row_number() window(partition by ratio, key order by rid)\n",
        1,
    ),
    "named partition": (
        "    let by_ratio = window(partition by ratio)\n"
        "    select:\n        rid\n        n = row_number() window by_ratio(order by rid)\n",
        1,
    ),
    "window order": (
        "    select:\n        rid\n"
        "        n = rank() window(partition by key order by ratio desc)\n",
        0,
    ),
    "window result": (
        "    select:\n        rid\n        share = percent_rank() window(order by ratio)\n"
        "query result:\n    from shares\n    group by share\n"
        "    select share, n = count()\n",
        1,
    ),
}


@pytest.mark.parametrize("form", MYSQL_FLOAT_KEYS)
def test_a_mysql_float_key_has_one_zero(tmp_path, form):
    body, zeros = MYSQL_FLOAT_KEYS[form]
    first = "shares" if "query result:" in body else "result"
    body = f"query {first}:\n    from agg\n{body}"
    postgres = public(emit_source(tmp_path / "postgres", "postgres", body))
    assert postgres["status"] == "VERIFIED"
    assert "0e0" not in postgres["sql"] and "ANY_VALUE" not in postgres["sql"]
    result = public(emit_source(tmp_path / "mysql", "mysql", body))
    assert result["status"] == "VERIFIED", result["blockers"]
    sql = result["sql"]
    assert sql.count(" + 0e0") == zeros
    assert "SELECT DISTINCT" not in sql
    roles = [item["role"] for item in result["ranges"]]
    assert roles.count("float_key_zero") == zeros
    assert roles.count("float_key_open") == sql.count("ANY_VALUE(")
    # The independent reader takes no other sum for the key, nor a key without one.
    for wrong in (" + 1e0", " - 0e0") if zeros else ():
        with pytest.raises(ValueError):
            public(probe.encoded(result | {"sql": sql.replace(" + 0e0", wrong)}))


@pytest.mark.parametrize(
    "lines, floats",
    (
        # Beside keys of other types, in any order, with keys that no output shows.
        (
            (
                "let twice = ratio * 2.0",
                "group by flag, amount, twice, key",
                "select n = count(), twice",
            ),
            1,
        ),
        # Two operations over one field, beside the field itself.
        (
            (
                "let less = -ratio",
                "let more = ratio + 1.0",
                "group by more, ratio, label, less",
                "select less, ratio, more, n = count()",
            ),
            3,
        ),
        # No key among the outputs.
        (
            (
                "let less = ratio - 1.0",
                "group by less",
                "select n = count(), m = count()",
            ),
            1,
        ),
    ),
)
def test_mysql_groups_computed_float_keys_beside_any_field(tmp_path, lines, floats):
    body = _query("agg", *lines)
    for target, zeros in (("postgres", 0), ("mysql", floats)):
        result = public(emit_source(tmp_path / target, target, body))
        assert result["status"] == "VERIFIED", result["blockers"]
        assert result["sql"].count(" + 0e0") == zeros


SPREADS = """table spreads:
    from agg
    group by key
    select key, v = {function}(ratio), low = min(rid)
"""
# Each program that reads a deviation as a key, after `spreads`, with the text of the key that is refused.
SPREAD_KEYS = {
    "group": ("    from spreads\n    group by v\n    select v, n = count()\n", "v"),
    "coalesce": (
        "    from spreads\n    let w = coalesce(v, 0.0)\n    group by w\n"
        "    select w, n = count()\n",
        "w",
    ),
    "quotient": (
        "    from spreads\n    let w = v / 2.0\n    group by w\n    select w, n = count()\n",
        "w",
    ),
    "branch": (
        "    from spreads\n    let w = v if low > 1 else 0.0\n    group by w\n"
        "    select w, n = count()\n",
        "w",
    ),
    "test": (
        "    from spreads\n    let w = 1.0 if v > 0.5 else 0.0\n    group by w\n"
        "    select w, n = count()\n",
        "w",
    ),
    "Float of a test": (
        "    from spreads\n    let w = 1 if v > 0.5 else 0\n    select low, w\n"
        "query result:\n    from inner\n    let m = Float(w)\n    group by m\n"
        "    select m, n = count()\n",
        "m",
    ),
    "in a relation": (
        "    from spreads\n    select v\n"
        "table all_rows:\n    from agg\n    select rid, m = 1.0 if ratio in inner else 0.0\n"
        "query result:\n    from all_rows\n    group by m\n    select m, n = count()\n",
        "m",
    ),
    "any": (
        "    from agg\n    select:\n        rid\n"
        "        m = 1.0 if any(s.v > 0.5 for s in spreads) else 0.0\n"
        "query result:\n    from inner\n    group by m\n    select m, n = count()\n",
        "m",
    ),
    "capture": (
        "    let one:\n        capture spreads\n        from agg\n"
        "        where agg.rid == spreads.low\n        select:\n            m = spreads.v\n"
        "    from spreads\n    let o = one\n    cross join o\n    group by o.m\n"
        "    select m = o.m, n = count()\n",
        "o.m",
    ),
    "greatest": (
        "    from spreads\n    group by low\n    select low, m = max(v)\n"
        "query result:\n    from inner\n    group by m\n    select m, n = count()\n",
        "m",
    ),
    "earlier row": (
        "    from spreads\n    select:\n        low\n        m = lag(v) window(order by low)\n"
        "query result:\n    from inner\n    group by m\n    select m, n = count()\n",
        "m",
    ),
    "rank by a test": (
        "    from spreads\n    let wide = v > 0.5\n    select:\n        low\n"
        "        m = percent_rank() window(order by wide)\n"
        "query result:\n    from inner\n    group by m\n    select m, n = count()\n",
        "m",
    ),
    "rank beside a test": (
        "    from spreads\n    let wide = 1 if v > 0.5 else 0\n    select:\n        low\n"
        "        m = row_number() window(partition by wide order by low)\n"
        "query result:\n    from inner\n    let f = Float(m)\n    group by f\n"
        "    select f, n = count()\n",
        "f",
    ),
    "scalar relation": (
        "    from agg\n    select v = stddev(ratio)\n"
        "table all_rows:\n    from agg\n    select rid, m = scalar inner.v\n"
        "query result:\n    from all_rows\n    group by m\n    select m, n = count()\n",
        "m",
    ),
    "join": (
        "    from agg\n    left join spreads on agg.key == spreads.key\n"
        "    group by spreads.v\n    select v = spreads.v, n = count()\n",
        "spreads.v",
    ),
    "union all": (
        "    from agg\n    group by key\n    select key, v = max(ratio), low = min(rid)\n"
        "table both:\n    union all inner, spreads\n"
        "query result:\n    from both\n    select distinct v, low\n",
        "v",
    ),
    "distinct": ("    from spreads\n    select distinct low, v\n", "v"),
    "partition": (
        "    from spreads\n    select:\n        low\n"
        "        n = row_number() window(partition by v order by low)\n",
        "v",
    ),
    "named partition": (
        "    from spreads\n    let w = window(partition by v)\n    select:\n        low\n"
        "        n = row_number() window w(order by low)\n",
        "v",
    ),
    "window order": (
        "    from spreads\n    select:\n        low\n        n = rank() window(order by v)\n",
        "v",
    ),
    "qualify": (
        "    from spreads\n    select low, v\n"
        "    qualify row_number() window(partition by v order by low) == 1\n",
        "v",
    ),
    "same query": (
        "    from agg\n    group by key\n    select:\n        key\n"
        "        v = stddev(ratio)\n        n = rank() window(order by v)\n",
        "v",
    ),
    **{
        form: (
            f"    {form}:\n        from spreads\n        from spreads\n",
            f"{form}:",
        )
        for form in (
            "union distinct",
            "intersect distinct",
            "intersect all",
            "except distinct",
            "except all",
        )
    },
}


@pytest.mark.parametrize("form", SPREAD_KEYS)
def test_a_deviation_is_no_mysql_key(tmp_path, form):
    """The two databases sum the squares in their own ways, so a key computed from a deviation
    or variance could join two rows on one of them only."""
    body, key = SPREAD_KEYS[form]
    first = "table inner" if "query result:" in body else "query result"
    for function in ("stddev", "variance", "pvariance", "pstdev"):
        text = SPREADS.format(function=function) + f"{first}:\n" + body
        postgres = document(emit_source(tmp_path / function / "pg", "postgres", text))
        assert postgres["status"] == "VERIFIED", postgres["blockers"]
        result = document(emit_source(tmp_path / function / "my", "mysql", text))
        assert result["status"] == "BLOCKED"
        (blocker,) = result["blockers"]
        assert (blocker["code"], blocker["subject"]["detail"]) == (
            "PIE-B1003",
            "variance_key_not_admitted",
        )
        assert "GROUP BY key of the relation that computes it" in blocker["suggestion"]
        location = blocker["location"]
        line = (probe.AGGREGATE_HEADER.format(target="mysql") + text).split("\n")[
            location["line"] - 1
        ]
        assert line[location["column"] - 1 :].startswith(key), (line, location)


@pytest.mark.parametrize(
    "body",
    (
        # The key of the relation that computes the deviation.
        "    from spreads\n    group by key\n    select key, m = max(v)\n",
        "    from spreads\n    group by low\n    select low, n = count(v)\n",
        # A test of the deviation is a Bool.
        "    from spreads\n    let wide = v > 0.5\n    group by wide\n    select wide, n = count()\n",
        "    from spreads\n    let wide = 1 if v > 0.5 else 0\n    group by wide\n"
        "    select wide, n = count()\n",
        "    from spreads\n    select key, v\n    order by v, key\n",
        "    from spreads\n    select:\n        low\n        m = lag(v) window(order by low)\n",
        # Each emitted before the other keys did, and does still.
        "    from spreads\n    select distinct v\n",
        "    from spreads\n    select n = count_distinct(v)\n",
        "    union all:\n        from spreads\n        from spreads\n",
    ),
)
def test_mysql_reads_a_deviation_elsewhere(tmp_path, body):
    text = SPREADS.format(function="stddev") + "query result:\n" + body
    result = public(emit_source(tmp_path, "mysql", text))
    assert result["status"] == "VERIFIED", result["blockers"]


def test_mysql_sum_checks_the_same_expression_as_the_result(tmp_path):
    source, contract = probe.mysql_analytics("numeric_sums_bound")
    _, data = probe.compile_case(
        tmp_path, source, probe.encoded(contract), "bind_safe_literals"
    )
    result = public(data)
    assert result["status"] == "VERIFIED"
    assert [use["server_index"] for use in result["parameter_uses"]] == [1, 2]
    sql = result["sql"]
    assert sql.count("SUM(") == 6
    # Keep the SQL offsets and operation width unchanged. Only the second
    # check now adds instead of subtracting the same field.
    op = sql.index(" - ", sql.index("SUM(", sql.index("SUM(") + 1))
    result["sql"] = sql[:op] + " + " + sql[op + 3 :]
    with pytest.raises(ValueError):
        public(probe.encoded(result))


@pytest.mark.parametrize("variant", ["frame_bound", "wide_limits", "spread_grouped"])
def test_mysql_analytics_keep_the_frame_and_checked_result(tmp_path, variant):
    source, contract = probe.mysql_analytics(variant)
    bound = variant == "frame_bound"
    _, data = probe.compile_case(
        tmp_path,
        source,
        probe.encoded(contract),
        "bind_safe_literals" if bound else "preserve_literals",
    )
    result = document(data)
    assert result["status"] == "VERIFIED", result
    sql = result["sql"]
    if variant == "spread_grouped":
        for func in ("VAR_SAMP", "VAR_POP", "STDDEV_SAMP", "STDDEV_POP"):
            assert sql.count(func + "(") == 1
        for item in result["columns"][1:]:
            assert item["nullable"] is True
            assert item["representation"]["storage"] == {"kind": "my_double"}
        return
    # Named prior-row frames and inline running frames each execute once.
    assert sql.count("SUM(") == 2
    assert sql.count(" > 9223372036854775807 THEN ") == 2
    assert sql.count(" < -9223372036854775808 THEN ") == 2
    assert sql.count("AVG(CAST(") == 1 and " AS DOUBLE)) OVER " in sql
    assert sql.count("?") == (2 if bound else 0)
    assert column(result, "total")["representation"]["storage"] == {
        "kind": "my_signed_int"
    }
    assert column(result, "mean")["representation"]["storage"] == {"kind": "my_double"}


VALUES_LET = """    let seed:
        values(id: Int, n: Int | None, k: Text | None):
            1, 2, "a"
            2, None, "A"
            3, 2, None
"""
WALK_LET = """    let walk:
        recursive union all limit 3:
            anchor 1
            step 1, 2
            step 2, 1
"""
# Each input ends in its own relation, whose rows the grouping reads as those of a table.
GROUPED_INPUTS = {
    "values": (TARGETS, VALUES_LET, "from seed", "k", "n"),
    "values, computed key": (
        TARGETS,
        VALUES_LET,
        "from seed\n    let g = coalesce(n, 0) + 1",
        "g",
        "id",
    ),
    "walk": (TARGETS, WALK_LET, "from walk", "depth", "vertex"),
    "set": (
        ("postgres",),
        VALUES_LET
        + "    let own:\n        from agg\n        select id = key, n = value, k = label\n"
        "    let both:\n        union all own, seed\n",
        "from both",
        "k",
        "n",
    ),
    "series": (
        ("postgres",),
        "",
        "from generate_series(1, 9, 1) as n\n    let g = n % 4",
        "g",
        "n",
    ),
}


@pytest.mark.parametrize(
    ("target", "name"),
    [(t, name) for name, (targets, *_) in GROUPED_INPUTS.items() for t in targets],
)
def test_a_group_reads_a_values_set_series_or_walk_input(tmp_path, target, name):
    """Grouped, and as one group without a key, over an input with no known grain."""
    _, lets, source, key, value = GROUPED_INPUTS[name]
    items = f"c = count(), top = max({value})"
    body = f"query result:\n{lets}    {source}\n"
    grouped = public(
        emit_source(
            tmp_path / "grouped",
            target,
            body + f"    group by {key}\n    select {key}, {items}\n",
        )
    )
    assert grouped["status"] == "VERIFIED", grouped
    assert grouped["sql"].count(" GROUP BY ") == 1
    assert [c["label"] for c in grouped["columns"]] == [key, "c", "top"]
    whole = public(
        emit_source(tmp_path / "whole", target, body + f"    select {items}\n")
    )
    assert whole["status"] == "VERIFIED", whole
    assert " GROUP BY " not in whole["sql"]
    assert [c["nullable"] for c in whole["columns"]] == [False, True]
