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


def quantiles(data: bytes, target: str) -> dict[str, Any]:
    """The document with quantiles; the independent consumer reads no ranked rows of MySQL."""
    return public(data) if target == "postgres" else document(data)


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
    # The key compares two fields that the JOIN proves, so it is never None.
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


_OVER_GROUPS = {
    "conditional_label": 'label if label != "" else "(empty)"',
    "conditional_none": "key if key == 1 else None",
    "conditional_aggregate": "sum(value) if count(value) > 1 else 0",
    "conditional_decimal": "sum(amount) if count() > 1 else None",
    "comparison": "count(value) > 1",
    "null_test": "max(value) is not None",
    "membership": "key in (1, 2)",
    "logic": "key == 1 and count() > 1 or not (key is None)",
    "nested": "count() + (1 if key is None else 2)",
    "group_test": "1 if any(o.value > 1 for o in group) else 0",
    "group_tests": "any(o.value > key for o in group) and not all(o.amount > 1 for o in group)",
    "group_sum": "sum(o.value for o in group if o.value > 1) + count()",
}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("form", _OVER_GROUPS)
def test_a_project_computes_any_value_over_its_groups(tmp_path, form, target):
    """The public consumer reads the bytes of what the emission and the live route verified."""
    body = "query result:\n    from agg\n    group by key, label\n    select:\n        key\n        label\n"
    body += f"        value_of = {_OVER_GROUPS[form]}\n        n = count()\n"
    data = public(emit_source(tmp_path, target, body))
    assert data["status"] == "VERIFIED", data


@pytest.mark.parametrize("target", TARGETS)
def test_a_project_puts_a_constant_beside_an_aggregate_of_all_rows(tmp_path, target):
    body = (
        'query result:\n    from agg\n    select level = 2, name = "all", n = count()\n'
    )
    data = public(emit_source(tmp_path, target, body))
    assert data["status"] == "VERIFIED", data


def _query(source, *lines):
    return f"query result:\n    from {source}\n" + "".join(f"    {x}\n" for x in lines)


def test_mysql_sums_an_int_beside_a_let_that_renames_the_key(tmp_path):
    lines = ("let g = k", "group by k", "select:", "    g", "    s = sum(c)")
    _, outcome = emission_worlds.numeric_world(
        tmp_path, "mysql", _query("rows", *lines)
    )
    assert public(outcome)["status"] == "VERIFIED"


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


@pytest.mark.parametrize("grouping", ["", "    group by key\n"])
def test_a_float_quantile_never_subtracts_its_two_values(tmp_path, grouping):
    """PERCENTILE_CONT adds a part of the difference of two values, which passes
    binary64 where the value between them does not."""
    data = emit_source(
        tmp_path,
        "postgres",
        "query result:\n    from agg\n"
        + grouping
        + "    select middle = median(ratio), high = quantile(ratio, 0.9)\n",
    )
    assert document(data)["status"] == "VERIFIED", document(data)["blockers"]
    decoded = public(data)
    assert "PERCENTILE_CONT" not in decoded["sql"]
    assert decoded["sql"].count("GREATEST(") == 2
    assert [
        item["evidence"]
        for item in decoded["requirements"]
        if item["kind"] == "aggregate"
    ] == [[UNDERFLOW], [UNDERFLOW]]
    for item in decoded["columns"]:
        assert item["logical_type"]["name"] == "Float" and item["nullable"]


@pytest.mark.parametrize("grouping", ["", "    group by key\n"])
def test_a_conversion_to_float_composes_with_aggregates(tmp_path, grouping):
    data = emit_source(
        tmp_path,
        "postgres",
        "query result:\n    from agg\n"
        + grouping
        + "    select total = Float(count(value)), more = Float(count(value)) + 0.5\n",
    )
    assert document(data)["status"] == "VERIFIED", document(data)["blockers"]
    for item in public(data)["columns"]:
        assert item["logical_type"]["name"] == "Float"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "call",
    (
        "sum(Float(amount) * 2.0)",
        "avg(Float(amount))",
        "stddev(Float(amount))",
        "pvariance(Float(amount))",
        "median(Float(amount))",
        "quantile(Float(value), 0.9)",
        "Float(sum(amount)) / Float(count())",
    ),
)
def test_an_aggregate_reads_and_becomes_a_conversion_to_float(tmp_path, target, call):
    data = emit_source(
        tmp_path,
        target,
        f"query result:\n    from agg\n    group by key\n    select key, x = {call}\n",
    )
    assert document(data)["status"] == "VERIFIED", document(data)["blockers"]
    ranked = call.startswith(("median", "quantile"))
    decoded = quantiles(data, target) if ranked else public(data)
    assert column(decoded, "x")["logical_type"]["name"] == "Float"


DECIMAL_QUANTILES = {"middle": (10, 3), "high": (11, 4), "fine": (14, 7), "top": (9, 2)}


@pytest.mark.parametrize("grouping", ["", "    group by key\n"])
@pytest.mark.parametrize("target", TARGETS)
def test_a_decimal_quantile_is_exact(tmp_path, target, grouping):
    data = emit_source(
        tmp_path,
        target,
        "query result:\n    from agg\n" + grouping + "    select:\n"
        "        middle = median(amount)\n"
        "        high = quantile(amount, 0.99)\n"
        "        fine = quantile(amount, 0.33333)\n"
        "        top = quantile(amount, 1.0)\n",
    )
    assert document(data)["status"] == "VERIFIED", document(data)["blockers"]
    columns = quantiles(data, target)["columns"]
    assert {
        item["label"]: tuple(
            item["logical_type"]["parameters"][name] for name in ("precision", "scale")
        )
        for item in columns
    } == DECIMAL_QUANTILES
    assert all(item["nullable"] for item in columns)


@pytest.mark.parametrize("target", TARGETS)
def test_a_decimal_quantile_whose_type_may_be_too_small_is_checked(tmp_path, target):
    """The value can need more digits than its type has: the statement fails there."""
    data = emit_source(
        tmp_path,
        target,
        "table wide:\n    from agg\n    select w = Decimal(amount, 38, 2)\n"
        "query result:\n    from wide\n    select x = median(w)\n",
    )
    assert document(data)["status"] == "VERIFIED", document(data)["blockers"]
    decoded = quantiles(data, target)
    assert column(decoded, "x")["logical_type"]["parameters"] == {
        "precision": 38,
        "scale": 3,
    }
    assert "target_checked_decimal_overflow" in json.dumps(decoded["requirements"])


ROUNDED = "table result_rows:\n    from agg\n    select r = round(amount, 1)\n"


@pytest.mark.parametrize(
    ("target", "fraction"),
    [
        ("mysql", "0.12345678901234567890123456789"),
        # MySQL has no such literal, and no target a result of so many places.
        ("mysql", "0.1234567890123456789012345678901234567"),
        ("postgres", "0.1234567890123456789012345678901234567"),
    ],
)
def test_a_quantile_of_more_decimal_places_than_a_decimal_is_refused(
    tmp_path, target, fraction
):
    """At the fraction, with ways that the target takes."""

    def emit(name, call, before=""):
        source = "result_rows" if before else "agg"
        line = f"    select x = {call}"
        body = f"{before}query result:\n    from {source}\n{line}\n"
        (tmp_path / name).mkdir()
        return document(emit_source(tmp_path / name, target, body)), line

    data, line = emit("refused", f"quantile(amount, {fraction})")
    [blocker] = data["blockers"]
    assert (blocker["code"], blocker["subject"]["detail"]) == (
        "PIE-B1002",
        "decimal_scale_limit_exceeded",
    )
    assert blocker["location"]["column"] == line.index(fraction) + 1
    unheld = target == "mysql" and len(fraction) > 32
    assert blocker["suggestion"] == (
        "Write the number with fewer digits: MySQL holds at most 30 decimal places in a "
        "Decimal."
        if unheld
        else "Write fewer digits in q, convert the argument with Float(...), or select "
        "round(x, n) with fewer decimal places in an earlier query."
    )
    for name, call, before in (
        ("fewer", f"quantile(amount, {fraction[:20]})", ""),
        ("float", f"quantile(Float(amount), {fraction[:20]})", ""),
        ("rounded", f"quantile(r, {fraction[:28]})", ROUNDED),
    ):
        assert emit(name, call, before)[0]["status"] == "VERIFIED", name


@pytest.mark.parametrize("sign", ["", "-"])
@pytest.mark.parametrize("beside", ["", ", b = amount * 2"])
def test_a_selected_number_of_more_places_than_mysql_holds_is_refused_at_it(
    tmp_path, sign, beside
):
    number = f"0.{'1' * 37}"
    line = f"    select a = {sign}{number}{beside}"
    data = document(
        emit_source(tmp_path, "mysql", f"query result:\n    from agg\n{line}\n")
    )
    [blocker] = data["blockers"]
    assert blocker["subject"]["detail"] == "decimal_scale_limit_exceeded"
    assert blocker["location"]["column"] == line.index(number) + 1
    assert blocker["suggestion"].startswith("Write the number with fewer digits: MySQL")


def test_mysql_ranks_the_rows_of_two_quantiles_of_one_argument_once(tmp_path):
    decoded = document(
        emit_source(
            tmp_path,
            "mysql",
            "query result:\n    from agg\n    group by key\n    select key,"
            " m = median(amount), h = quantile(amount, 0.9), n = median(ratio)\n",
        )
    )
    assert decoded["sql"].count("ROW_NUMBER() OVER (") == 2
    assert decoded["sql"].count("COUNT(*) OVER (") == 2


@pytest.mark.parametrize("argument", ["value", "ratio"])
def test_mysql_reads_a_quantile_from_ranked_rows(tmp_path, argument):
    data = emit_source(
        tmp_path,
        "mysql",
        "query result:\n    from agg\n    group by key\n"
        f"    select key, m = median({argument}), n = count({argument})\n",
    )
    decoded = document(data)
    assert decoded["status"] == "VERIFIED", decoded["blockers"]
    assert "ROW_NUMBER() OVER (PARTITION BY " in decoded["sql"]
    assert column(decoded, "m")["logical_type"]["name"] == "Float"
    assert column(decoded, "m")["nullable"]


def test_mysql_carries_the_test_of_a_row_through_the_ranked_rows(tmp_path):
    """The groups read `kept`, which the quotient above asks, from the table of the ranks."""
    data = emit_source(
        tmp_path,
        "mysql",
        "query chosen:\n    from agg\n    where value > 3\n"
        "    select key, value, ratio\n"
        "query middles:\n    from chosen\n    group by key, ratio\n"
        "    select key, ratio, m = median(value)\n"
        "query result:\n    from middles\n    where 100.0 / ratio > 1.0\n"
        "    select key, m\n",
    )
    decoded = document(data)
    assert decoded["status"] == "VERIFIED", decoded["blockers"]
    ranked = (
        decoded["sql"].partition("ROW_NUMBER() OVER (")[0].rpartition("(SELECT ")[2]
    )
    assert ranked.endswith(".`kept`, "), decoded["sql"]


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
    """``data`` with its one Int total cut down to a bare SUM(x), the DIV that
    fails for a total outside signed 64 bits gone and every later range moved."""
    (closed,) = (r for r in data["ranges"] if r["role"] == "aggregate_guard_close")
    end = closed["end"]
    raw = data["sql"].encode("utf-8")
    data["sql"] = (raw[: closed["start"] + 1] + raw[end:]).decode("utf-8")
    closed.update(role="aggregate_close")
    for item in data["ranges"]:
        for name in ("start", "end"):
            item[name] -= len(b" DIV 1") if item[name] >= end else 0
    return data


@pytest.mark.parametrize("precision, scale", [(1, 1), (16, 0), (17, 2), (43, 30)])
def test_mysql_decimal_sum_publishes_its_cast_precision_and_scale(
    tmp_path, precision, scale
):
    source, contract = probe.mysql_decimal_sum(precision, scale)
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    assert public(data)["status"] == "VERIFIED"
    result = document(data)
    digits = min(precision + 19, max(38, precision))
    end = " ERROR ON ERROR)" if precision > 19 else ")"
    assert f" DECIMAL({digits},{scale}){end}" in result["sql"]
    assert column(result, "total")["representation"] == {
        "storage": dict(kind="my_decimal", precision=digits, scale=scale),
        "nullable": False,
        "domain": dict(kind="decimal", precision=digits, scale=scale),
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
        "44",
        "46",
        "47",
    ],
)
def test_mysql_decimal_sum_needs_no_key_and_no_global_query(tmp_path, case):
    """The number of rows is below 2**63 and a total has 65 digits, so an
    argument of at most 46 digits needs no other proof; an average keeps its
    refusal."""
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
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    refused = "decimal_sum_limit_exceeded" if case == "47" else None
    assert public(data)["status"] == ("BLOCKED" if refused else "VERIFIED")
    blockers = document(data).get("blockers", [])
    assert [(b["code"], b["subject"]["detail"]) for b in blockers] == (
        [("PIE-B1004", refused)] if refused else []
    )


@pytest.mark.parametrize("target", TARGETS)
def test_a_decimal_average_takes_each_argument_that_a_sum_takes(tmp_path, target):
    """A computed value over a group, and over a JOIN whose rows a key does not repeat."""
    joined = "    let a = agg\n    inner join a on a.rid == agg.rid\n"
    for name, rows, value, mean, total in (
        ("group", "", "amount * (1 - amount)", (27, 12), (38, 4)),
        ("join", joined, "agg.amount * a.amount", (26, 12), (37, 4)),
    ):
        body = (
            f"query result:\n    from agg\n{rows}    group by agg.key\n"
            f"    select key = agg.key, mean = avg({value}), total = sum({value})\n"
        )
        result = document(emit_source(tmp_path / name, target, body))
        assert result["status"] == "VERIFIED", result["blockers"]
        assert [c["logical_type"].get("parameters") for c in result["columns"][1:]] == [
            {"precision": precision, "scale": scale}
            for precision, scale in (mean, total)
        ]


@pytest.mark.parametrize("smallint", (False, True), ids=("int", "smallint"))
@pytest.mark.parametrize(
    "lines",
    (
        ("where k > 3", "select:", "    s = sum(c)"),
        ("group by k", "select:", "    k", "    n = count(c)", "    s = sum(c)"),
        (
            "group by k",
            "select:",
            "    k",
            "    s = sum(c)",
            "having s > 3",
            "order by k",
            "limit 2",
        ),
    ),
    ids=("global", "group", "having"),
)
def test_mysql_sums_a_small_int_in_any_query_shape(tmp_path, lines, smallint):
    _, outcome = emission_worlds.numeric_world(
        tmp_path, "mysql", _query("rows", *lines), smallint=smallint
    )
    result = public(outcome)
    assert result["status"] == "VERIFIED"
    assert re.search(r"\) DIV 1(?:, 0\))? AS ", result["sql"])


def test_mysql_sums_an_int_in_any_query_shape(tmp_path):
    """The total of an earlier query that only an `any(...)` reads: 0.2.3's list had none."""
    item = probe.aggregate_fixture("mysql", "V_aggregate_blocked", "sum_hidden_right")
    _, data = probe.compile_case(tmp_path, item["source"], item["contract"].encode())
    result = public(data)
    assert result["status"] == "VERIFIED"
    assert result["sql"].count(") DIV 1, 0) AS ") == 1


def test_mysql_sums_a_column_that_a_parameter_reached(tmp_path):
    """A total and a conditional total over columns that a `?` computes."""
    result = document(
        emit_source(
            tmp_path,
            "mysql",
            "query result(low: Int):\n    let part:\n        from agg\n        select:\n"
            "            key\n            value\n            moved = value + low\n"
            "            high = value > low\n    from part\n    group by key\n    select:\n"
            "        key\n        total = sum(moved)\n"
            "        paid = sum(x.value for x in group if x.high)\n",
            policy="bind_safe_literals",
        )
    )
    assert result["status"] == "VERIFIED", result["blockers"]
    assert result["sql"].count("?") == 2


@pytest.mark.parametrize("form", ("I1", "N2"))
def test_the_public_decoder_refuses_an_unguarded_mysql_sum(tmp_path, form):
    """S02, MC G1: the public decoder takes a MySQL Int SUM only as S02's
    `SUM(x) DIV 1`. A form's public document with a bare SUM(x) in its place
    and its ranges moved, which no emitter writes and which returns MySQL's
    DECIMAL, is refused for that alone."""
    _, outcome = emission_worlds.numeric_world(
        tmp_path, "mysql", emission_worlds.G1_FORMS[form]
    )
    assert public(outcome)["status"] == "VERIFIED"
    forged = _unguarded_sum(document(outcome))
    assert " DIV 1" not in forged["sql"] and "SUM(" in forged["sql"]
    with pytest.raises(ValueError, match="^unguarded MySQL SUM$"):
        emission_public.decode_public(probe.encoded(forged))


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
@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize("shape", sorted(emission_worlds.S03_OTHER_TESTS))
def test_a_mysql_conditional_sum_takes_any_test_of_fields(tmp_path, shape, policy):
    """The check of the total needs no list of tests, and a literal of one stays in the SQL."""
    body = emission_worlds.S03_OTHER_TESTS[shape]
    _, outcome = emission_worlds.s03_world(tmp_path, "mysql", body, policy)
    data = public(outcome)
    assert data["status"] == "VERIFIED", data
    assert data["sql"].count("COALESCE(SUM(CASE WHEN ") == body.count("sum(")
    assert "?" not in data["sql"]


@pytest.mark.parametrize("target", ("mysql", "postgres"))
def test_a_conditional_sum_stands_beside_a_computed_aggregate(tmp_path, target):
    body = emission_worlds.C1_BESIDE_COMPOSED
    data = public(emission_worlds.s03_world(tmp_path, target, body)[1])
    assert data["status"] == "VERIFIED", data
    # MySQL checks both totals.
    checks = data["sql"].count(") DIV 1")
    assert checks == (2 if target == "mysql" else 0)


@pytest.mark.parametrize("spelling", sorted(emission_worlds.S03_SPELLINGS))
def test_mysql_s03_forms_are_paired_names_aliases_and_item_order_aside(
    tmp_path, spelling
):
    """A `table` declaration, an aliased key, SELECT items in another order
    and a subset of a form's items with one sum at least are the form, and
    every reader accepts them."""
    form, body = emission_worlds.S03_SPELLINGS[spelling]
    _, outcome = emission_worlds.s03_world(tmp_path, "mysql", body)
    assert ") DIV 1" in public(outcome)["sql"]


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
# and Law T).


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
    no column is ever None: a sum over no rows is 0 since 0.2.9."""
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
    # The INT key, the sums and the counts.
    assert not any(column["nullable"] for column in document["columns"])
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
        assert "CAST(MIN(" in sql and "CAST(LAST_VALUE(" in sql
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
            "nullable": label == "mean",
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


@pytest.mark.parametrize("target", TARGETS)
def test_the_public_decoder_reads_a_window_aggregate_of_an_int(tmp_path, target):
    postgres = target == "postgres"
    body = (
        """query result:
    from agg
    select:
        mean = avg(rid) window(partition by label)
        moving = avg(rid) window(order by rid rows between 2 preceding and current row)
        lo = min(rid) window(order by rid)
        hi = max(rid) window(partition by label order by rid rows 1 preceding)
"""
        + "        total = sum(rid) window(order by rid)\n" * postgres
    )
    result = public(emit_source(tmp_path, target, body))
    assert result["status"] == "VERIFIED", result
    storage = {"kind": "pg_float8" if postgres else "my_double"}
    for name in ("mean", "moving"):
        assert column(result, name)["representation"]["storage"] == storage
        assert column(result, name)["nullable"] is True
    cast, other = (
        ("pg_catalog.float8", "pg_catalog.float4")
        if postgres
        else (" AS DOUBLE)", " AS SIGNED)")
    )
    assert result["sql"].count(cast) == 2
    result["sql"] = result["sql"].replace(cast, other, 1)
    with pytest.raises(ValueError, match="AVG input cast"):
        public(probe.encoded(result))


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "call", ("lag(rid)", "lead(rid, 1, 0)", "first_value(rid)", "nth_value(rid, 2)")
)
def test_the_public_decoder_refuses_a_cast_that_only_an_aggregate_has(
    tmp_path, target, call
):
    body = f"""query result:
    from agg
    select:
        rid
        near = {call} window(order by rid)
"""
    result = public(emit_source(tmp_path, target, body))
    assert result["status"] == "VERIFIED", result
    ranges = result["ranges"]
    at = [item["role"] for item in ranges].index("window_argument_scope")
    column = next(r for r in ranges if r["role"] == "window_argument_column")
    token = next(r for r in ranges if r["role"] == "window_argument_qualifier")
    cast = " AS pg_catalog.int2)" if target == "postgres" else " AS CHAR(1))"
    start, end = ranges[at]["start"], column["end"]
    sql = result["sql"].encode()
    sql = sql[:start] + b"CAST(" + sql[start:end] + cast.encode() + sql[end:]
    moved = [
        item
        | {
            "start": item["start"]
            + 5 * (item["start"] >= start)
            + len(cast) * (item["start"] >= end),
            "end": item["end"]
            + 5 * (item["end"] > start)
            + len(cast) * (item["end"] > end),
        }
        for item in ranges
    ]
    opened = token | {
        "role": "window_argument_cast_open",
        "start": start,
        "end": start + 5,
    }
    closed = token | {
        "role": "window_argument_cast_close",
        "start": end + 5,
        "end": end + 5 + len(cast),
    }
    moved.insert(ranges.index(column) + 1, closed)
    moved.insert(at, opened)
    tampered = result | {"sql": sql.decode(), "ranges": moved}
    with pytest.raises(ValueError, match="only an aggregate casts its window argument"):
        public(probe.encoded(tampered))


def test_mysql_reads_the_argument_of_an_ordered_extremum_through_coalesce(tmp_path):
    """MySQL takes MIN and MAX of their window's own ORDER BY key from the edge of a
    ROWS frame, NULL included, and one value for both from the current row. The replay
    wants COALESCE exactly where that can be wrong, for a value that is never None from
    the current row alone, and refuses another function in its place."""
    body = """query result:
    from agg
    let whole = window(partition by label)
    let ordered = window whole(order by amount desc, rid)
    select:
        least = min(amount) window(order by amount, rid rows between 2 preceding and 1 preceding)
        most = max(ratio) window ordered
        framed = min(ratio) window ordered(rows current row)
        keyless = max(amount) window whole
        present = count(amount) window whole
"""
    result = public(emit_source(tmp_path / "mysql", "mysql", body))
    assert result["status"] == "VERIFIED", result
    calls = re.findall(r"(\w+\(\w*\(?)`s0`", result["sql"].partition(" FROM ")[0])
    assert calls == [
        "FIRST_VALUE(",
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
        # Two tests, of which one reads the column in a CAST.
        ("9007199254740993 <= value <= Float(9007199254740999)", True),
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
    distinct = "    select distinct value, key\n    order by key, value\n    limit 5\n"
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
            r"GROUP BY `\w+`, `\w+` HAVING COUNT\(\*\) > 0 ORDER BY .+ LIMIT 5",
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


@pytest.mark.parametrize(
    ("condition", "rounded", "policy"),
    [
        ("value <= 4.5", True, "preserve_literals"),
        ("value <= 4.5", True, "bind_safe_literals"),
        ("4.5 < value and key == 1", True, "preserve_literals"),
        ("not (value < 4.4) and flag", True, "preserve_literals"),
        ("value <= 4.5000000000000000001 <= Float(9)", True, "preserve_literals"),
        ("Float(0) <= 0.4999999999999999999 <= value", True, "preserve_literals"),
        # MySQL works a relation that reads no row of this one out first.
        ("value <= scalar one.v", True, "preserve_literals"),
        ("value > coalesce(scalar mean.v, 3.5)", True, "bind_safe_literals"),
        ("value <= (4.5 if exists one else 0.5)", True, "preserve_literals"),
        ("value <= scalar one.whole", False, "preserve_literals"),
        (
            "value <= (4.5 if any(o.rid == agg.rid for o in agg) else 0.5)",
            False,
            "preserve_literals",
        ),
        # MySQL knows a column that a condition makes equal to a constant.
        ("key == 1 and value <= key + 3.5", True, "preserve_literals"),
        ("amount in (4.5) and value <= amount", True, "bind_safe_literals"),
        ("key > 1 and value <= key + 3.5", False, "preserve_literals"),
        # A column of a row that the test reads is none of this SELECT.
        ("any(o.value <= 4.5 for o in agg)", False, "preserve_literals"),
        (
            "any(o.value <= 4.5 and o.rid == agg.rid for o in agg)",
            False,
            "bind_safe_literals",
        ),
        ("ratio <= scalar one.v", False, "preserve_literals"),
        ("value <= 4", False, "preserve_literals"),
        ("value <= 4", False, "bind_safe_literals"),
        ("value <= 9223372036854775807", False, "preserve_literals"),
        ("amount <= 0.045", False, "preserve_literals"),
        ("ratio <= 4.5", False, "preserve_literals"),
        ('label < "b"', False, "preserve_literals"),
    ],
)
def test_mysql_reads_an_extreme_without_groups_from_the_rows_where_it_rounds_a_key(
    tmp_path, condition, rounded, policy
):
    """MySQL looks a MIN or MAX without GROUP BY up in an index and tests no condition on the row
    that it finds, so `MAX(value)` where `value <= 4.5` was 5. It does so beside other aggregates
    and over an outer or a cross JOIN too, and in each relation that it merges."""
    kept = (
        "table one:\n    from agg\n    where rid == 1\n    select v = amount, whole = value\n"
        "table mean:\n    from agg\n    select v = avg(amount)\n"
        "table kept:\n    from agg\n    where {}\n    select:\n"
        "        rid\n        value\n        amount\nquery result:\n    from kept\n{}"
        "    select:\n        low = min(kept.value)\n        high = max(kept.amount)\n"
    )
    counts = "        total = sum(kept.rid)\n        n = count_distinct(kept.rid)\n"
    joined = "    left join agg on agg.rid == kept.rid\n"
    for name, join, more in (
        ("alone", "", counts),
        ("left", joined, counts),
        ("cross", "    cross join agg\n", ""),
    ):
        body = kept.format(condition, join) + more
        result = public(emit_source(tmp_path / name, "mysql", body, policy=policy))
        assert result["status"] == "VERIFIED", result
        sql = re.sub(r"`\w+`\.", "", result["sql"])
        assert len(re.findall(r"M(?:AX|IN)\(COALESCE\(`\w+`\)\)", sql)) == 2 * rounded
        assert len(re.findall(r"M(?:AX|IN)\(`\w+`\)", sql)) == 2 * (not rounded)
        assert "COUNT(DISTINCT COALESCE(" not in sql
    postgres = emit_source(tmp_path / "postgres", "postgres", body, policy=policy)
    assert not re.search(r"M(?:AX|IN)\(COALESCE", public(postgres)["sql"])


@pytest.mark.parametrize(
    ("join", "condition", "rounded"),
    [
        ("inner join one on agg.value <= abs(one.v)", "agg.rid > 0", True),
        ("inner join one on one.v + 0.1 > agg.value", "agg.rid > 0", True),
        ("inner join one on agg.value <= one.whole", "agg.rid > 0", False),
        ("inner join one on agg.value <= abs(one.amount)", "agg.rid > 0", False),
        ("inner join one on agg.value <= abs(one.amount)", "one.amount == 4.5", True),
    ],
)
def test_mysql_reads_an_extreme_from_the_rows_beside_a_constant_of_another_relation(
    tmp_path, join, condition, rounded
):
    """MySQL merges the relation, whose column it then knows as the constant."""
    body = (
        "table one:\n    from agg\n    where rid == 1\n    select v = 4.5, whole = 4, amount\n"
        f"query result:\n    from agg\n    {join}\n    where {condition}\n"
        "    select high = max(agg.value)\n"
    )
    result = public(emit_source(tmp_path, "mysql", body))
    assert result["status"] == "VERIFIED", result
    assert ("MAX(COALESCE(" in result["sql"]) == rounded


@pytest.mark.parametrize(
    ("rest", "written"),
    [
        pytest.param(
            "    select distinct value, rid\n    order by rid desc, value\n",
            "SELECT #c0 AS value, #c1 AS rid FROM p# AS t# GROUP BY #c1, #c0"
            " ORDER BY #c1 DESC, #c0 IS NULL, #c0 ASC",
            id="rows with a key, as groups",
        ),
        pytest.param(
            "    select distinct value, key\n    order by key desc, value\n",
            "SELECT z.c0 AS value, z.c1 AS key FROM (SELECT DISTINCT #c0 AS c0, #c1 AS c1"
            " FROM p# AS t# ORDER BY #c1 DESC, #c0 IS NULL, #c0 ASC) AS z"
            " ORDER BY z.c1 DESC, z.c0 IS NULL, z.c0 ASC",
            id="outside the table",
        ),
        pytest.param(
            "    let other = agg\n    inner join other on other.key == agg.rid\n"
            "    select distinct:\n        one = agg.rid\n        name = agg.label\n"
            "    order by one\n",
            "SELECT z.c0 AS one, z.c1 AS name FROM (SELECT DISTINCT #c0 AS c0, #c1 AS c1"
            " FROM p# AS t# ORDER BY #c0 ASC) AS z ORDER BY z.c0 ASC",
            id="a key beside many rows",
        ),
        pytest.param(
            "    select distinct value, key\n    order by key desc, value\n    limit 5\n",
            "SELECT z.c0 AS value, z.c1 AS key FROM (SELECT DISTINCT #c0 AS c0, #c1 AS c1"
            " FROM p# AS t# ORDER BY #c1 DESC, #c0 IS NULL, #c0 ASC LIMIT 5) AS z"
            " ORDER BY z.c1 DESC, z.c0 IS NULL, z.c0 ASC",
            id="outside the table with the limit",
        ),
        pytest.param(
            "    select distinct:\n        first = value\n        First = key\n"
            "    order by First, first desc\n    limit 5\n",
            "SELECT z.c0 AS first, z.c1 AS First FROM (SELECT DISTINCT #c0 AS c0, #c1 AS c1"
            " FROM p# AS t# ORDER BY #c1 IS NULL, #c1 ASC, #c0 DESC LIMIT 5) AS z"
            " ORDER BY z.c1 IS NULL, z.c1 ASC, z.c0 DESC",
            id="names that differ in case",
        ),
        pytest.param(
            "    select distinct value\n",
            "SELECT DISTINCT #c0 AS value FROM p# AS t#",
            id="no order",
        ),
        pytest.param(
            "    select rid, key\n    order by key, rid\n    limit 5\n",
            "SELECT #c0 AS rid, #c1 AS key FROM p# AS t#"
            " ORDER BY #c2 IS NULL, #c2 ASC, #c3 ASC LIMIT 5",
            id="no distinct",
        ),
    ],
)
def test_mysql_sorts_distinct_rows_after_it_has_them(tmp_path, rest, written):
    """MySQL can read DISTINCT rows in the order of an index and drop the equal ones in a
    temporary table, whose own order it returns once that table is on disk. The last SELECT
    sorts them after, outside a derived table: MySQL then still skips the rows that a DISTINCT
    does not need, of the other table of a JOIN or between the keys of an index. Rows with a
    key are its groups, which need no table. A relation that another one reads stays as it is."""

    def shape(sql):
        sql = sql.replace("`__pietto_order`", "z").replace("`", "")
        return re.sub(r"t\d\.", "#", re.sub(r"\b([pt])\d\b(?!\.)", r"\1#", sql))

    query = "query result:\n    from agg\n" + rest
    result = public(emit_source(tmp_path / "mysql", "mysql", query))
    assert result["status"] == "VERIFIED", result
    sql = re.sub(r"/\*.*?\*/ ", "", result["sql"])
    assert shape(sql).endswith(written)
    relation = query.replace("query result", "table below")
    reader = "query result:\n    from below\n    select n = count()\n"
    result = public(emit_source(tmp_path / "below", "mysql", relation + reader))
    assert "__pietto_order" not in result["sql"]
    assert "GROUP BY" not in result["sql"]
    result = public(emit_source(tmp_path / "postgres", "postgres", query))
    assert "__pietto_order" not in result["sql"]
    assert "GROUP BY" not in result["sql"]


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


# Each program with the number of Float keys that MySQL compares with one zero, and of the
# values that every target shows with one.
FLOAT_KEYS = {
    "group": (
        "    group by label, ratio\n"
        "    select ratio, label, n = count(), top = max(amount)\n"
        "    having ratio > 0.5\n    order by ratio desc, label\n",
        1,
        1,
    ),
    # Nothing reads the key, so no column shows it.
    "hidden group": ("    group by ratio, key\n    select key, n = count()\n", 1, 0),
    "distinct": (
        "    select distinct ratio, label\n    order by ratio, label\n    limit 5\n",
        1,
        1,
    ),
    "extremes": (
        "    group by label\n"
        "    select label, low = min(ratio), top = max(ratio), n = count(ratio)\n",
        0,
        2,
    ),
    "window extremes": (
        "    select:\n        rid\n"
        "        low = min(ratio) window(partition by label)\n"
        "        top = max(ratio) window(partition by label order by rid)\n"
        "        last = lag(ratio) window(order by rid)\n",
        0,
        2,
    ),
    "partition": (
        "    select:\n        rid\n"
        "        n = row_number() window(partition by ratio, key order by rid)\n",
        1,
        0,
    ),
    "named partition": (
        "    let by_ratio = window(partition by ratio)\n"
        "    select:\n        rid\n        n = row_number() window by_ratio(order by rid)\n",
        1,
        0,
    ),
    "window order": (
        "    select:\n        rid\n"
        "        n = rank() window(partition by key order by ratio desc)\n",
        0,
        0,
    ),
    "window result": (
        "    select:\n        rid\n        share = percent_rank() window(order by ratio)\n"
        "query result:\n    from shares\n    group by share\n"
        "    select share, n = count()\n",
        1,
        1,
    ),
}


@pytest.mark.parametrize("form", FLOAT_KEYS)
def test_a_float_that_stands_for_equal_rows_has_one_zero(tmp_path, form):
    body, keys, shown = FLOAT_KEYS[form]
    first = "shares" if "query result:" in body else "result"
    body = f"query {first}:\n    from agg\n{body}"
    for target in ("postgres", "mysql"):
        result = public(emit_source(tmp_path / target, target, body))
        assert result["status"] == "VERIFIED", result["blockers"]
        sql = result["sql"]
        roles = [item["role"] for item in result["ranges"]]
        if target == "mysql":
            assert "SELECT DISTINCT" not in sql
            assert roles.count("float_key_zero") == keys
            assert roles.count("one_zero") == shown
        else:
            # Its ORDER BY repeats the column of a DISTINCT.
            assert roles.count("one_zero") == shown + (form == "distinct")
            assert "float_key_zero" not in roles and "ANY_VALUE" not in sql
        zeros = sum(role in ("float_key_zero", "one_zero") for role in roles)
        assert sql.count(" + 0e0") == zeros
        assert roles.count("float_key_open") == sql.count("ANY_VALUE(")
        # The independent reader takes no other sum for the value, nor one without it.
        for wrong in (" + 1e0", " - 0e0") if zeros else ():
            with pytest.raises(ValueError):
                public(probe.encoded(result | {"sql": sql.replace(" + 0e0", wrong)}))


@pytest.mark.parametrize(
    "lines, shown, keys",
    (
        # Beside keys of other types, in any order, with keys that no output shows.
        (
            (
                "let twice = ratio * 2.0",
                "group by flag, amount, twice, key",
                "select n = count(), twice",
            ),
            1,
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
            3,
        ),
        # No key among the outputs.
        (
            (
                "let less = ratio - 1.0",
                "group by less",
                "select n = count(), m = count()",
            ),
            0,
            1,
        ),
    ),
)
def test_mysql_groups_computed_float_keys_beside_any_field(
    tmp_path, lines, shown, keys
):
    body = _query("agg", *lines)
    for target in ("postgres", "mysql"):
        result = public(emit_source(tmp_path / target, target, body))
        assert result["status"] == "VERIFIED", result["blockers"]
        # MySQL groups by the sum as well, PostgreSQL by the value.
        written = shown + (keys if target == "mysql" else 0)
        assert result["sql"].count(" + 0e0") == written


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
        "    from spreads\n    let w = Float(1.0) if v > 0.5 else Float(0.0)\n    group by w\n"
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
        "table all_rows:\n    from agg\n    select rid, m = Float(1.0) if ratio in inner else Float(0.0)\n"
        "query result:\n    from all_rows\n    group by m\n    select m, n = count()\n",
        "m",
    ),
    "any": (
        "    from agg\n    select:\n        rid\n"
        "        m = Float(1.0) if any(s.v > 0.5 for s in spreads) else Float(0.0)\n"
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
        "    from spreads\n    select:\n        low\n        m = lag(v) window(order by low, key)\n"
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
        "    from spreads\n    select:\n        low\n        m = lag(v) window(order by low, key)\n",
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


def test_a_mysql_int_total_reads_the_written_sum_once(tmp_path):
    source, contract = probe.mysql_analytics("numeric_sums_bound")
    _, data = probe.compile_case(
        tmp_path, source, probe.encoded(contract), "bind_safe_literals"
    )
    result = public(data)
    assert result["status"] == "VERIFIED"
    assert [use["server_index"] for use in result["parameter_uses"]] == [1, 2]
    sql = result["sql"]
    assert sql.count("SUM(") == len(re.findall(r"\) DIV 1(?:, 0\))? AS ", sql)) == 2
    # Keep the SQL offsets and operation width unchanged.
    for written, other in ((" - ", " + "), (" DIV 1", " DIV 2"), (" DIV 1", " MOD 1")):
        changed = {**result, "sql": sql.replace(written, other, 1)}
        with pytest.raises(ValueError):
            public(probe.encoded(changed))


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
