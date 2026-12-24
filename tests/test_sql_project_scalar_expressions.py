"""Closed project-SQL witnesses for the adopted scalar expression surface."""

import json
import re
from pathlib import Path

import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
import pytest
from _pietto_sql_emission_document import MYSQL_HINT


TARGETS = ("postgres", "mysql")


def emit(tmp_path, target, body, policy="preserve_literals", *, imported=None):
    """Run one ordinary selected relation through the installed project path;
    ``imported`` moves the source beside it into module `a.pietto`."""
    item = probe.parameterized_fixture(
        target, body, policy, protocol=policy == "bind_safe_literals"
    )
    source: str | dict[str, str] = item["source"]
    if imported is not None:
        source = {
            "a.pietto": item["source"].removesuffix(body) + imported,
            "main.pietto": body,
        }
        contract = json.loads(item["contract"])
        contract["sources"][0]["selector"]["module"] = "a.pietto"
        item["contract"] = probe.encoded(contract).decode()
    return probe.compile_case(tmp_path, source, item["contract"], policy)


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_signed_minimum_survives_predicate_and_replay(tmp_path, target, policy):
    body = """query result:
    from rows
    where id >= -(9_223_372_036_854_775_808)
    select id
"""
    _, data = emit(tmp_path, target, body, policy)
    document = json.loads(data)
    assert document["status"] == "VERIFIED"
    physical = "pg_catalog.int8" if target == "postgres" else "SIGNED"
    assert f">= CAST(-9223372036854775808 AS {physical})" in document["sql"]
    assert document["fixed_values"] == document["parameter_uses"] == []
    assert _verify_execution_replay(tmp_path, target, "query", policy).slots == ()


@pytest.mark.parametrize("target", TARGETS)
def test_signed_minimum_keeps_neighbouring_slot_order_and_sign(tmp_path, target):
    body = """query result:
    from rows
    where id >= -9223372036854775808 and id > -1
    select id, high = 7
"""
    policy = "bind_safe_literals"
    _, data = emit(tmp_path, target, body, policy)
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED"
    assert [(v["slot"], v["value"]) for v in doc["fixed_values"]] == [
        (0, "1"),
        (1, "7"),
    ]
    first = "$1" if target == "postgres" else "?"
    assert f"> (-CAST({first} AS " in doc["sql"]
    assert _verify_execution_replay(tmp_path, target, "query", policy).slots == (
        "Int",
        "Int",
    )


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize(
    ("expression", "negations"),
    [
        ("-2", 0),
        ("-(-2)", 1),
        ("-(-(-2))", 2),
        ("-(1 - 3)", 1),
        # The source may be a view whose column is a constant.
        ("-id", 1),
        ("-abs(id)", 1),
        ("id * -(-2)", 1),
    ],
)
def test_mysql_negates_all_but_a_literal_from_zero(
    tmp_path, policy, expression, negations
):
    """MySQL types `-x` of a constant below zero as a DECIMAL, which passes the end of a
    signed 64-bit Int without an error."""
    body = f"""query result:
    from rows
    select id, n = {expression}
"""
    _, data = emit(tmp_path, "mysql", body, policy)
    doc = emission_public.decode_public(data)
    assert doc["status"] == "VERIFIED"
    assert doc["sql"].count("(CAST(0 AS SIGNED) - ") == negations
    assert doc["sql"].count("(-") == doc["sql"].count("(-CAST(")
    _verify_execution_replay(tmp_path, "mysql", "query", policy)


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "value",
    [
        "9223372036854775808",
        "-9223372036854775809",
        "-(+9223372036854775808)",
        "-(-9223372036854775808)",
    ],
)
def test_signed_minimum_does_not_admit_overflow(tmp_path, target, value):
    body = f"query result:\n    from rows\n    where id >= {value}\n    select id\n"
    _, data = emit(tmp_path, target, body, "bind_safe_literals")
    document = json.loads(data)
    assert document["status"] == "BLOCKED"
    assert "sql" not in document
    assert [b["code"] for b in document["blockers"]] == ["PIE-B1002"]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_the_signed_minimum_divides_by_minus_one(tmp_path, target, policy):
    # Both databases fail it when it runs (22003): the quotient is not an Int.
    body = """query result:
    from rows
    select id, n = -9223372036854775808 / -1
"""
    _, data = emit(tmp_path, target, body, policy)
    document = json.loads(data)
    assert document["status"] == "VERIFIED"
    assert "CAST(-9223372036854775808 AS " in document["sql"]
    assert ("THEN CAST(" in document["sql"]) is (
        target == "mysql" and policy == "bind_safe_literals"
    )


def _verify_execution_replay(tmp_path, target, kind, policy="preserve_literals"):
    from pietto import execution

    query = execution.compile_query(
        tmp_path,
        module="main.pietto",
        kind=kind,
        name="result",
        dialect=target,
        emission_contract="contract.json",
        literal_policy="preserve" if policy == "preserve_literals" else "bind-safe",
    )
    bundle = execution.export_bundle(query)
    loaded = execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    assert execution.export_bundle(loaded).payload == bundle.payload
    assert query.slots == loaded.slots
    return loaded


@pytest.mark.parametrize(
    ("target", "policy"),
    [
        ("postgres", "preserve_literals"),
        ("postgres", "bind_safe_literals"),
        ("mysql", "preserve_literals"),
    ],
)
def test_joined_string_agg_preserves_delimiters_and_order_keys(
    tmp_path, target, policy
):
    body = """query result:
    from rows
    let c = rows
    inner join c on rows.id == c.id
    where rows.id >= 1
    select:
        labels = string_agg(rows.text, c.text, order by c.id desc, rows.id, c.id)
        other = string_agg(c.text, ",", order by rows.id)
"""
    item = probe.parameterized_fixture(target, body, policy)
    source = item["source"].replace(
        "    id: Int\n", "    id: Int\n    row_key = unique(id)\n"
    )
    _, data = probe.compile_case(tmp_path, source, item["contract"], policy)
    doc = json.loads(data)
    if target == "mysql":
        assert doc["status"] == "BLOCKED" and "sql" not in doc
        # Each refusal is at its call, not at the item that names it.
        assert [
            (b["code"], b["subject"]["detail"], b["location"]["column"])
            for b in doc["blockers"]
        ] == [
            ("PIE-B1003", "aggregate_function_not_admitted", 18),
            ("PIE-B1003", "aggregate_function_not_admitted", 17),
        ]
        return
    assert doc["status"] == "VERIFIED"
    # Rows and c each contribute five fields. The first value comes from
    # the left and its delimiter from the right. Keep the repeated key.
    assert (
        'string_agg("t1"."c2", "t1"."c7" ORDER BY "t1"."c5" DESC, '
        '"t1"."c0" ASC, "t1"."c5" ASC)'
    ) in doc["sql"]
    # Only the WHERE literal binds. The delimiter stays in the aggregate.
    assert (
        """string_agg("t1"."c7", CAST(E'\\054' AS pg_catalog.text) """
        'COLLATE "C" ORDER BY "t1"."c0" ASC)'
    ) in doc["sql"]
    expected = ("Int",) if policy == "bind_safe_literals" else ()
    assert _verify_execution_replay(tmp_path, target, "query", policy).slots == expected


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize(
    ("storage", "width"), (("my_smallint", 16), ("my_int", 32), ("my_bigint", 64))
)
def test_a_mysql_decimal_expression_has_one_type_for_every_int_storage(
    tmp_path, policy, storage, width
):
    source, contract = probe.mysql_arithmetic(policy)
    key = contract["sources"][0]["fields"][0]["representation"]
    key["storage"]["kind"] = storage
    key["domain"].update(min=str(-(1 << (width - 1))), max=str((1 << (width - 1)) - 1))
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract), policy)
    result = json.loads(data)
    assert result["status"] == "VERIFIED"
    assert result["sql"].count("?") == (2 if policy == "bind_safe_literals" else 0)
    assert emission_public.decode_public(data) == result
    fields = [c["representation"] for c in result["columns"][1:]]
    # An Int field has 19 digits and the literal the ones it writes.
    expected = [
        (11, 3),
        (11, 3),
        (28, 2),
        (22, 2),
        (9, 2),
        (9, 2),
        (10, 2),
        (10, 2),
    ]
    for field, (precision, scale) in zip(fields, expected, strict=True):
        assert field["storage"] == dict(
            kind="my_decimal", precision=precision, scale=scale
        )
        assert field["domain"] == dict(kind="decimal", precision=precision, scale=scale)
    # Binary arithmetic retains the semantic unknown. Signs preserve the
    # source's declared nullability, and both map to nullable Arrow fields.
    assert [field["nullable"] for field in fields] == ["unknown"] * 4 + [True, True] + [
        "unknown"
    ] * 2


@pytest.mark.parametrize(
    ("precision", "factor", "product"), ((45, "2", 45), (47, "id", 47), (9, "id", 38))
)
def test_a_mysql_decimal_product_past_its_type_fails_instead_of_a_clamp(
    tmp_path, precision, factor, product
):
    scale = min(precision, 30)
    source, contract = probe.mysql_decimal_sum(precision, scale)
    source = source.replace("sum(money)", f"{factor} * money * id")
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    result = json.loads(data)
    assert result["status"] == "VERIFIED", result
    assert result["columns"][0]["representation"]["storage"] == dict(
        kind="my_decimal", precision=product, scale=scale
    )
    # MySQL's CAST gives the largest value of a type for a larger one, and
    # JSON_VALUE fails there.
    returning = f"'$' RETURNING DECIMAL({product},{scale}) ERROR ON ERROR)"
    assert result["sql"].count(f" AS JSON), {returning}") >= 1
    assert emission_public.decode_public(data) == result


@pytest.mark.parametrize(
    ("precision", "scale", "expression", "code", "detail"),
    (
        # MySQL multiplies in nine words of nine digits and past them drops
        # decimal places without an error.
        (65, 30, "id * money", "PIE-B1004", "decimal_digits_limit_exceeded"),
        (30, 30, "money * money", "PIE-B1002", "decimal_scale_limit_exceeded"),
        # So it does in a sum of a value that it computed.
        (
            *(50, 0, "money - money + round(money, 30)"),
            *("PIE-B1004", "decimal_digits_limit_exceeded"),
        ),
        # The other side may be the largest DECIMAL(65,30), which a clamped one equals.
        (
            *(65, 0, "money == round(money, 30)"),
            *("PIE-B1004", "decimal_digits_limit_exceeded"),
        ),
    ),
)
def test_mysql_refuses_a_decimal_operation_that_it_cannot_hold(
    tmp_path, precision, scale, expression, code, detail
):
    source, contract = probe.mysql_decimal_sum(precision, scale)
    source = source.replace("sum(money)", expression)
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    result = json.loads(data)
    assert result["status"] == "BLOCKED"
    assert [(b["code"], b["subject"]["detail"]) for b in result["blockers"]] == [
        (code, detail)
    ]


def test_mysql_compares_decimals_that_no_type_holds_in_its_widest(tmp_path):
    source, contract = probe.mysql_decimal_sum(50, 0)
    source = source.replace("sum(money)", "money == round(money, 30)")
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    document = json.loads(data)
    assert document["status"] == "VERIFIED"
    assert document["sql"].count("(CAST(`s0`.`money` AS DECIMAL(65,30)) = ") == 1
    assert emission_public.decode_public(data) == document


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("precision,scale", [(30, 30), (31, 31), (65, 65)])
def test_decimal_scale_is_checked_against_the_selected_target(
    tmp_path, target, precision, scale
):
    source, contract = probe.fractional_decimal(target, precision, scale)
    _, raw = probe.compile_case(tmp_path, source, probe.encoded(contract))
    document = json.loads(raw)
    if target == "mysql" and scale > 30:
        assert document["status"] == "BLOCKED"
        assert [
            b["subject"]["detail"]
            for b in document["blockers"]
            if b["code"] == "PIE-B1003"
        ] == ["parameter_type_not_admitted"] * 2
        return
    assert document["status"] == "VERIFIED"
    assert emission_public.decode_public(raw) == document
    for column in document["columns"]:
        assert column["representation"]["domain"] == dict(
            kind="decimal", precision=precision, scale=scale
        )


def test_mysql_checks_even_unread_decimal_declarations(tmp_path):
    body = """query result(unread: Decimal(31, 31)):
    from rows
    select id
"""
    item = probe.parameterized_fixture("mysql", body)
    _, raw = probe.compile_case(tmp_path, item["source"], item["contract"])
    document = json.loads(raw)
    assert document["status"] == "BLOCKED"
    assert [b["subject"]["detail"] for b in document["blockers"]] == [
        "parameter_type_not_admitted"
    ]


@pytest.mark.parametrize(
    ("policy", "digits", "precisions"),
    (
        ("preserve_literals", (9, 2), (22, 28, 11)),
        ("preserve_literals", (38, 4), (38, 38, 38)),
        ("bind_safe_literals", (38, 4), (38, 38, 38)),
    ),
)
def test_a_mysql_decimal_meets_an_int_parameter_and_a_bound_literal(
    tmp_path, policy, digits, precisions
):
    """An Int parameter has 19 digits; a bound literal, one that the policy sends, has
    the ones it writes. Neither is written twice where the result may pass its type."""
    source, contract = probe.mysql_decimal_sum(*digits)
    source = source.replace("query result:", "query result(factor: Int):").replace(
        "total = sum(money)",
        "a = money + factor, b = factor * money, c = money * 12",
    )
    contract["environment"].append(
        dict(key="parameter_protocol", scope="statement", value="mysql_prepared")
    )
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract), policy)
    result = json.loads(data)
    assert result["status"] == "VERIFIED", result["blockers"]
    bound = policy == "bind_safe_literals"
    assert result["sql"].count("CAST(? AS SIGNED)") == 2 + bound
    assert (
        tuple(c["representation"]["storage"]["precision"] for c in result["columns"])
        == precisions
    )
    assert result["sql"].count("RETURNING DECIMAL(38,4)") == 3 * (digits == (38, 4))
    assert emission_public.decode_public(data) == result


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_mysql_decimal_round_anchors_scale_and_float_round_handles_ties(
    tmp_path, policy
):
    source, contract = probe.mysql_rounding(policy)
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract), policy)
    result = json.loads(data)
    assert result["status"] == "VERIFIED"
    sql = result["sql"]
    assert sql.count("CAST(ROUND(") == 4
    assert sql.count("TRUNCATE(") == 9
    assert sql.count("(-CAST(2.5e0 AS DOUBLE))") == 5
    assert sql.count("(+CAST(3.5e0 AS DOUBLE))") == 5
    assert emission_public.decode_public(data) == result
    # The scale is structural, even in a bind-safe query.
    assert "?" not in sql
    fields = [c["representation"] for c in result["columns"][1:]]
    assert all(f["nullable"] is True for f in fields[:5])
    assert all(f["nullable"] is False for f in fields[5:])
    assert all(f["storage"] == {"kind": "my_double"} for f in fields[4:])
    for field, (p, s) in zip(
        fields[:4], [(8, 0), (9, 1), (8, 0), (37, 30)], strict=True
    ):
        assert field["storage"] == dict(kind="my_decimal", precision=p, scale=s)
        assert field["domain"] == dict(kind="decimal", precision=p, scale=s)
        assert f" AS DECIMAL({p},{s}))" in sql


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_mysql_float_round_reuses_one_literal_site(tmp_path, policy):
    source, contract = probe.mysql_rounding(policy)
    source = source.replace("round(ratio)", "round(1.5)")
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract), policy)
    result = emission_public.decode_public(data)
    assert result["status"] == "VERIFIED"
    assert result["sql"].count("CAST(1.5e0 AS DOUBLE)") == 5
    assert not result["parameter_uses"]


@pytest.mark.parametrize(
    ("value", "policy", "copies"),
    [
        ("round(ratio)", "preserve_literals", 5),
        ("coalesce(ratio, 2.0)", "preserve_literals", 5),
        ("round(coalesce(ratio, 2.0))", "preserve_literals", 25),
        ("ratio / 2.0", "preserve_literals", 6),
        ("ratio * ratio / ratio / 2.0", "preserve_literals", 15),
        ("round(round(coalesce(ratio, 2.0)))", "preserve_literals", None),
        ("coalesce(ratio, 2.0)", "bind_safe_literals", 5),
    ],
)
def test_a_mysql_float_round_writes_no_slot_and_no_deeper_round(
    tmp_path, value, policy, copies
):
    """MySQL's round writes a computed operand five times, so its literals stay
    inline, and rounds nested three deep would multiply the statement."""
    source, contract = probe.mysql_rounding(policy)
    source = source.replace("round(ratio)", f"round({value})")
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract), policy)
    document = json.loads(data)
    if copies is None:
        assert [b["subject"]["detail"] for b in document["blockers"]] == [
            "call_signature_not_admitted"
        ]
        return
    assert document["status"] == "VERIFIED", document["blockers"]
    assert "?" not in document["sql"]
    # The first copy of a quotient holds its guard, which divides twice.
    calls = document["sql"].count("COALESCE(") + document["sql"].count(" / ")
    assert calls == (0 if value == "round(ratio)" else copies)


def _arithmetic_evidence(document):
    """The failures that each arithmetic requirement records, in order."""
    return [
        [key for item in requirement["evidence"] for key in item if key != "operator"]
        for requirement in document["requirements"]
        if requirement["denominator"] == "generated"
        and requirement["kind"] == "arithmetic"
    ]


RAISES = "CAST(9223372036854775807 AS SIGNED) + CAST({} AS SIGNED)"


@pytest.mark.parametrize(
    ("operator", "guard", "evidence"),
    [
        (
            "*",
            f"CASE WHEN ({{0}}) = 0 AND {{x}} <> 0 AND {{y}} <> 0 THEN "
            f"{RAISES.format(1)} ELSE ({{0}}) END",
            ["overflow", "underflow"],
        ),
        (
            "/",
            f"CASE WHEN ({{0}}) = 0 AND {{x}} <> 0 THEN {RAISES.format(1)} "
            f"WHEN {{x}} IS NOT NULL AND {{y}} = 0 THEN {RAISES.format(4)} "
            f"ELSE ({{0}}) END",
            ["overflow", "underflow", "division_by_zero"],
        ),
    ],
)
def test_a_mysql_float_product_or_quotient_fails_as_postgresqls_does(
    tmp_path, operator, guard, evidence
):
    body = (
        f"query result:\n    from rows\n    select id, r = ratio {operator} Float(id)\n"
    )
    documents = {}
    for target in TARGETS:
        directory = tmp_path / target
        directory.mkdir()
        _, data = emit(directory, target, body)
        documents[target] = emission_public.decode_public(data)
        assert documents[target]["status"] == "VERIFIED"
    x, y = "`s0`.`ratio value`", "CAST(`s0`.`order.id` AS DOUBLE)"
    assert guard.format(f"{x} {operator} {y}", x=x, y=y) in documents["mysql"]["sql"]
    postgres, mysql = (_arithmetic_evidence(documents[t]) for t in TARGETS)
    assert postgres == mysql == [evidence]


FLOAT_VALUES = (
    "ratio + 0.1",
    "ratio - ratio",
    "ratio * ratio",
    "-ratio",
    "+ratio",
    "-(ratio * 2.0) - ratio",
    "ratio / ratio",
)


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("value", FLOAT_VALUES)
@pytest.mark.parametrize(
    "body",
    [
        "    select r = {} if ratio != 0.0 else None",
        "    let v = {}\n    let w = v * v\n    where v > 1.0 and w < 9.0\n    select v, w",
        "    let v = {}\n    select id, v\n    order by v desc, id\n    limit 3",
        "    let v = {}\n    group by id\n    select id, n = count(v), most = max(v)\n"
        "    having most > 0.5",
        "    select r = coalesce({0}, 2.0) / Float(id), s = abs({0}), t = ({0}) is None",
        "    where {0} in (0.5, 1.5) or 0.0 <= {0} <= 2.0\n    select id",
        "    let k = id\n    let v = ratio\n    group by id\n"
        "    select k, n = count({}), m = count(-v)",
        "    select r = {0} * scalar tops.h, s = scalar tops.h / {0}",
        "    let o = rows\n    left join o on o.id == rows.id and o.{} > 0.5\n"
        "    select id = rows.id, other = o.id",
    ],
)
def test_float_arithmetic_verifies_wherever_a_value_is_read(
    tmp_path, target, value, body
):
    if "/" in value and "group by" in body:
        pytest.skip("check takes no quotient as an aggregate argument")
    if "o.{}" in body:
        body = body.replace(
            "o.{}", value.replace("ratio", "o.ratio").replace("id", "o.id")
        )
    text = f"query result:\n    from rows\n{body.format(f'({value})')}\n"
    tops = "table tops:\n    from rows\n    select h = max(ratio)\n"
    _, data = emit(tmp_path, target, tops + text)
    # The decoder reads statements over one scan.
    decode = json.loads if "scalar" in body else emission_public.decode_public
    assert decode(data)["status"] == "VERIFIED"


PARAMETER_OPERAND = "float_operand_parameter_not_admitted"
RELATION_OPERAND = "float_operand_relation_not_admitted"


BIND = "bind_safe_literals"


def _refusal(tmp_path, name, body, policy="preserve_literals"):
    """(detail, suggestion) of a MySQL statement's one blocker, None where it emits;
    PostgreSQL emits each."""
    documents = {}
    for target in TARGETS:
        directory = tmp_path / f"{name}-{target}"
        directory.mkdir()
        documents[target] = json.loads(emit(directory, target, body, policy)[1])
    assert documents["postgres"]["status"] == "VERIFIED", name
    document = documents["mysql"]
    if document["status"] == "VERIFIED":
        return None
    (blocker,) = document["blockers"]
    assert blocker["code"] == "PIE-B1003"
    return blocker["subject"]["detail"], blocker["suggestion"]


@pytest.mark.parametrize(
    ("header", "value"),
    [
        ("(z: Float)", "ratio / z"),
        ("", "ratio / 2.0"),
        ("(z: Float)", "ratio * z"),
        ("(z: Float)", "(ratio - z) * ratio"),
        ("", "ratio * 2.0"),
    ],
)
def test_a_mysql_float_guard_repeats_no_slot(tmp_path, header, value):
    """MySQL's guard writes each operand again, and a `?` is one read; a `let` binds
    it once."""
    body = "query result{}:\n    from rows\n{}    select id, r = {}\n"
    slot = "z" if header else "2.0"
    refused = _refusal(tmp_path, "slot", body.format(header, "", value), BIND)
    assert refused is not None
    assert refused[0] == PARAMETER_OPERAND
    assert "name it in a `let` first" in refused[1]
    named = body.format(header, f"    let s = {slot}\n", value.replace(slot, "s"))
    assert _refusal(tmp_path, "let", named, BIND) is None


OTHER = "table other:\n    from rows\n    select id, ratio\n\n"
JOIN_ON = """    from rows
    {} join {{0}} on {{0}}.id == rows.id and {{1}}
    select id = rows.id
"""


@pytest.mark.parametrize("operator", ("*", "/"))
@pytest.mark.parametrize(
    "body",
    [
        JOIN_ON.format("left"),
        JOIN_ON.format("inner"),
        "    from {0}\n    select:\n        id\n"
        "        k = row_number() window(order by id)\n    qualify {1}\n",
        "    let top:\n        capture rows\n        from {0}\n"
        "        where {0}.id == rows.id and {1}\n        select h = {0}.id\n"
        "    from rows\n    where exists top\n    select id\n",
    ],
    ids=("left join", "inner join", "qualify", "capture"),
)
def test_a_mysql_float_guard_reads_a_parameter_through_a_relation_let(
    tmp_path, operator, body
):
    """These places read no row `let`; the way that the refusal names, a column of a
    relation `let`, emits."""
    head = f"{OTHER}query result(z: Float):\n"
    written = body.format("other", f"other.ratio {operator} z > 0.5")
    refused = _refusal(tmp_path, "written", head + written, BIND)
    assert refused is not None
    assert refused[0] == PARAMETER_OPERAND
    assert "A JOIN `on`, a `qualify` and a relation `let` with `capture`" in refused[1]
    assert "select it there as a column of a relation `let`" in refused[1]
    way = "    let w:\n        from other\n        select id, ratio, r = z\n"
    way += body.format("w", f"w.ratio {operator} w.r > 0.5")
    assert _refusal(tmp_path, "way", head + way, BIND) is None


def test_the_page_s_ways_to_divide_by_a_parameter_emit_on_mysql(tmp_path):
    page = (Path(__file__).parents[1] / "docs/language.md").read_text(encoding="utf-8")
    section = page.partition('<a id="float-division"></a>')[2]
    section = section.partition('<a id="int-division"></a>')[0]
    examples = re.findall(r"```pietto PIE[^\n]*\n(query \w+(.*?))```", section, re.S)
    assert len(examples) == 2
    for number, (_, rest) in enumerate(examples):
        body = re.sub(r"\by\b", "ratio", rest).replace("samples", "rows")
        assert _refusal(tmp_path, str(number), f"query result{body}", BIND) is None


@pytest.mark.parametrize("operator", ("*", "/"))
@pytest.mark.parametrize(
    ("written", "way"),
    [
        ("other.ratio {} 2.0 > 0.5", "two.ratio {} two.s > 0.5"),
        (
            "any(e.ratio {} 2.0 > 0.5 for e in other)",
            "any(e.ratio {} e.s > 0.5 for e in two)",
        ),
    ],
    ids=("on", "any"),
)
def test_a_mysql_float_guard_in_an_on_reads_a_literal_from_a_table(
    tmp_path, operator, written, way
):
    two = "table two:\n    from rows\n    select id, ratio, s = 2.0\n\n"
    head = f"{OTHER}{two}query result:\n"
    body = JOIN_ON.format("left").format("other", written.format(operator))
    refused = _refusal(tmp_path, "written", head + body, BIND)
    assert refused is not None
    assert refused[0] == PARAMETER_OPERAND
    assert "A literal can also be a column of a table" in refused[1]
    body = JOIN_ON.format("left").format("two", way.format(operator))
    assert _refusal(tmp_path, "way", head + body, BIND) is None


SELECTED = "{} {}:\n    from rows\n"
CAPTURED = """{} {}:
    let top:
        capture rows
        from other
        where other.id == rows.id
        select h = ratio
    from rows
"""


@pytest.mark.parametrize("operator", ("*", "/"))
@pytest.mark.parametrize(
    ("read", "head"),
    [
        ("2.0 if id in ids else 1.0", SELECTED),
        ("2.0 if any(e.id > rows.id for e in other) else 1.0", SELECTED),
        ("scalar top.h", CAPTURED),
        ("2.0 if exists top else 1.0", CAPTURED),
    ],
)
def test_a_mysql_float_guard_repeats_no_test_of_a_relation(
    tmp_path, operator, read, head
):
    """The way that the refusal names, the read as a column of a table, emits."""
    ids = "table ids:\n    from rows\n    select k = id\n\n"
    ids += "table other:\n    from rows\n    group by id\n"
    ids += "    select id, ratio = max(ratio)\n\n"
    query = head.format("query", "result")
    for name, value in (
        ("right", f"ratio {operator} ({read})"),
        ("left", f"({read}) {operator} ratio"),
    ):
        body = f"{ids}{query}    select id, r = {value}\n"
        refused = _refusal(tmp_path, name, body)
        assert refused is not None
        assert refused[0] == RELATION_OPERAND
        assert "select the read as a column of a table first" in refused[1]
    table = f"{head.format('table', 'w')}    select id, ratio, k = {read}\n\n"
    over = f"    from w\n    select id, r = ratio {operator} k\n"
    assert _refusal(tmp_path, "table", f"{ids}{table}query result:\n{over}") is None
    # A relation `let` holds the `in`, but no `any` and no relation with `capture` lines.
    block = f"{query.removesuffix('    from rows\n')}    let w:\n        from rows\n"
    block += f"        select id, ratio, k = {read}\n"
    (tmp_path / "let").mkdir()
    document = json.loads(emit(tmp_path / "let", "mysql", f"{ids}{block}{over}")[1])
    assert (document.get("status") == "VERIFIED") == ("in ids" in read)


def test_a_mysql_float_guard_in_a_def_takes_the_literal_as_an_argument(tmp_path):
    written = "def twice(a: Float) -> Float: return a * 2.0\n\n"
    written += "query result:\n    from rows\n    select id, v = twice(ratio)\n"
    refused = _refusal(tmp_path, "written", written, BIND)
    assert refused is not None
    assert refused[0] == PARAMETER_OPERAND
    assert "In a `def`, which holds no `let`, take the literal as an arg" in refused[1]
    way = "def by(a: Float, b: Float) -> Float: return a * b\n\nquery result:\n"
    way += "    from rows\n    let r = 2.0\n    select id, v = by(ratio, r)\n"
    assert _refusal(tmp_path, "way", way, BIND) is None


@pytest.mark.parametrize("operator", ("*", "/"))
@pytest.mark.parametrize("group", ("", "    group by id\n"), ids=("global", "grouped"))
@pytest.mark.parametrize(
    ("header", "where", "factor"),
    [("", "", "2.0"), ("(n: Int, p: Float)", "    where id > n\n", "p")],
    ids=("literal", "parameters"),
)
def test_a_mysql_float_guard_beside_an_aggregate_reads_a_relation_let(
    tmp_path, operator, group, header, where, factor
):
    """No relation reads a query with a header parameter, so a `let` of the query holds an
    aggregate over rows that a parameter chooses."""
    rows = f"    from rows\n{where}{group}"
    written = (
        f"query result{header}:\n{rows}    select v = sum(ratio) {operator} {factor}\n"
    )
    refused = _refusal(tmp_path, "written", written, BIND)
    assert refused is not None
    assert refused[0] == PARAMETER_OPERAND
    assert "select it under a name in a relation `let`" in refused[1]
    block = "".join(f"    {line}\n" for line in rows.splitlines())
    way = f"query result{header}:\n    let w:\n{block}        select s = sum(ratio)\n"
    way += f"    from w\n    let r = {factor}\n    select v = s {operator} r\n"
    assert _refusal(tmp_path, "way", way, BIND) is None


@pytest.mark.parametrize("operator", ("*", "/"))
@pytest.mark.parametrize(
    "relation",
    [
        "    select h = ratio\n    order by id\n    limit 1\n",
        "    where id == 1\n    select distinct:\n        h = id\n",
        "    where id == 1\n    group by id\n    select id, h = max(ratio)\n",
    ],
    ids=("limit", "distinct", "grouped"),
)
def test_a_mysql_float_guard_reads_a_stored_scalar_through_a_table(
    tmp_path, operator, relation
):
    """MySQL keeps such a relation in one temporary table, which a statement may read
    once or twice; the guard reads its operand three or four times."""
    read = "scalar tops.h" if "ratio" in relation else "Float(scalar tops.h)"
    tops = f"table tops:\n    from rows\n{relation}\n"
    query = "query result:\n    from {}\n    select id, r = ratio {} {}\n"
    refused = _refusal(tmp_path, "guard", tops + query.format("rows", operator, read))
    assert refused is not None
    assert refused[0] == "relation_read_limit_exceeded"
    assert (
        "select the `scalar` as a column of a table or a relation `let`" in refused[1]
    )
    table = f"table w:\n    from rows\n    select id, ratio, k = {read}\n\n"
    over = query.format("w", operator, "k")
    assert _refusal(tmp_path, "table", tops + table + over) is None


@pytest.mark.parametrize("operator", ("*", "/"))
@pytest.mark.parametrize(
    ("relation", "written", "way", "detail"),
    [
        (
            "    let top:\n        from other\n        where ratio > z\n"
            "        select k = id\n",
            "ratio {} (ratio if id in top else Float(id))",
            "ratio if id in top else Float(id)",
            RELATION_OPERAND,
        ),
        (
            "    let top:\n        from other\n        where ratio > z\n"
            "        select h = ratio\n        order by id\n        limit 1\n",
            "ratio {} scalar top.h",
            "scalar top.h",
            "relation_read_limit_exceeded",
        ),
        (
            "    let top:\n        capture rows\n        from other\n"
            "        where other.id == rows.id and other.ratio > z\n"
            "        select h = other.ratio\n",
            "ratio {} (ratio if exists top else Float(id))",
            None,
            RELATION_OPERAND,
        ),
    ],
    ids=("in", "stored scalar", "capture"),
)
def test_a_mysql_float_guard_and_a_relation_that_reads_a_parameter(
    tmp_path, operator, relation, written, way, detail
):
    """A table reads no parameter: a relation `let` holds the read, and beside a
    relation with `capture` lines each branch holds the operation."""
    head = f"{OTHER}query result(z: Float):\n{relation}"
    body = f"    from rows\n    select id, r = {written.format(operator)}\n"
    refused = _refusal(tmp_path, "written", head + body, BIND)
    assert refused is not None
    assert refused[0] == detail
    if way is None:
        assert "write the operation in each branch" in refused[1]
        value = f"ratio {operator} ratio if exists top else ratio {operator} Float(id)"
        body = f"    from rows\n    select id, r = {value}\n"
        assert _refusal(tmp_path, "branches", head + body, BIND) is None
        assert "that of a `scalar` inside the relation" in refused[1]
        inside = head.replace(
            "h = other.ratio", f"h = rows.ratio {operator} other.ratio"
        )
        body = "    from rows\n    select id, r = scalar top.h\n"
        assert _refusal(tmp_path, "inside", inside + body, BIND) is None
        return
    named = {
        RELATION_OPERAND: "A relation `let` can hold it in place of the table",
        "relation_read_limit_exceeded": "of a table or a relation `let` first",
    }
    assert named[detail] in refused[1]
    body = (
        f"    let w:\n        from rows\n        select id, ratio, k = {way}\n"
        f"    from w\n    select id, r = ratio {operator} k\n"
    )
    assert _refusal(tmp_path, "way", head + body, BIND) is None


def test_a_float_carrier_refusal_does_not_speak_of_the_mysql_guard(tmp_path):
    """MySQL refuses arithmetic over a stored window distribution for its carrier,
    which no `let` changes; PostgreSQL computes with it."""
    ranked = (
        "table ranked:\n    from rows\n    select:\n        id\n"
        "        f = percent_rank() window(order by id)\n\n"
        "query result:\n    from ranked\n    select id, r = {}\n"
    )
    for name, value, detail in (
        ("sum", "f + 1.0", "float_operand_not_admitted"),
        ("product", "f * 2.0", "float_operand_not_admitted"),
        ("quotient", "f / 2.0", "float_division_not_admitted"),
    ):
        results = {}
        for target in TARGETS:
            directory = tmp_path / f"{name}-{target}"
            directory.mkdir()
            results[target] = json.loads(
                emit(directory, target, ranked.format(value))[1]
            )
        assert results["postgres"]["status"] == "VERIFIED"
        (blocker,) = results["mysql"]["blockers"]
        assert blocker["subject"]["detail"] == detail
        assert blocker["suggestion"].startswith("Use an already supported scalar form")


@pytest.mark.parametrize("operator", ("*", "/"))
def test_a_chain_of_mysql_float_operations_grows_by_one_guard_a_step(
    tmp_path, operator
):
    """A guard computes its operation first, where an inner operation has its own
    guard; the operands that it repeats stand bare."""
    lengths = []
    for steps in (25, 50):
        directory = tmp_path / str(steps)
        directory.mkdir()
        chain = "ratio" + f" {operator} ratio" * steps
        _, data = emit(
            directory,
            "mysql",
            f"query result:\n    from rows\n    select r = {chain}\n",
        )
        result = emission_public.decode_public(data)
        assert result["status"] == "VERIFIED"
        assert result["sql"].count("CASE WHEN") == steps
        lengths.append(len(result["sql"]))
    assert lengths[1] < 4 * lengths[0]


@pytest.mark.parametrize("joined", (False, True))
@pytest.mark.parametrize(
    ("detail", "header", "dividend", "operand"),
    [
        (PARAMETER_OPERAND, "low: Float", "ratio", "low"),
        ("binary_operator_not_admitted", "low: Int", "id", "id if id > low else None"),
    ],
)
def test_a_mysql_quotient_where_no_let_names_its_operand_reads_an_earlier_query(
    tmp_path, joined, detail, header, dividend, operand
):
    """Without a JOIN, QUALIFY reads no `let` whose value reads no field, and a `let`
    with `capture` lines takes no `let`: a column of an earlier query, or of a `let` block,
    holds the operand. An ORDER BY key names the whole quotient."""
    columns = f"        from rows\n        select id, {dividend}, part = {operand}\n"
    columns = columns.replace("id, id,", "id,")

    def document(name, target, body, source):
        directory = tmp_path / f"{name} {target}"
        directory.mkdir()
        head = f"query result({header}):\n" if header else "query result:\n"
        if source == "t" and header:
            head += f"    let t:\n{columns}"
        elif source == "t":
            head = "table t:\n" + columns.replace(" " * 8, " " * 4) + head
        body = head + body.replace("$", source)
        # The contract of `bind_safe_literals` admits a query parameter.
        policy = ("preserve_literals", "bind_safe_literals")[bool(header)]
        return json.loads(emit(directory, target, body, policy)[1])

    join = "    let o = rows\n    left join o on o.id == $.id\n" if joined else ""
    value = operand.replace("id", "$.id").replace("ratio", "$.ratio")
    lets = f"    let part = {value}\n"
    tail = f"    from $\n{join}{{}}    select:\n        k = $.id\n"
    qualify = "        n = row_number() window(order by $.id)\n"
    qualify = f"{tail}{qualify}    qualify n < 9 and $.{dividend} / {{}} > {{}}\n"
    one = "1.0" if dividend == "ratio" else "1"
    direct = qualify.format("", f"({value})", one)
    assert document("direct", "postgres", direct, "rows")["status"] == "VERIFIED"
    (blocker,) = document("direct", "mysql", direct, "rows")["blockers"]
    assert blocker["subject"]["detail"] == detail
    if detail == PARAMETER_OPERAND:
        assert (
            "select it there as a column of a relation `let`" in blocker["suggestion"]
        )
    order = f"{lets}    let share = $.{dividend} / part\n"
    order = f"{tail.format(order)}    order by share, $.id\n"
    capture = f"""    let r:
        capture rows
        from $
        where $.id == rows.id
        select share = $.{dividend} / $.part
        order by $.id
        limit 1
    from rows
    left join r on True
    select id = rows.id, r.share
"""
    for target in TARGETS:
        named = document("let", target, qualify.format(lets, "part", one), "rows")
        if operand == "low" and not joined:
            (unknown,) = named["diagnostics"]
            assert unknown["message"] == "Unknown QUALIFY reference: part"
        else:
            assert named["status"] == "VERIFIED"
        for name, body, source in (
            ("qualify", qualify.format("", "$.part", one), "t"),
            ("order", order, "rows"),
            ("capture", capture, "t"),
        ):
            assert document(name, target, body, source)["status"] == "VERIFIED", name


# Relations that a query reads by `scalar`, `exists` or `in`, each read as a Float and
# the check's refusal of it in a row `let`.
_RELATION_READS = "table big:\n    from rows\n    select most = max(ratio)\n"
_RELATION_READS += "table some:\n    from rows\n    where ratio > 1.0\n    select id\n"
_READS = {
    "scalar": ("scalar big.most", "PIE-S2348"),
    "exists": ("1.0 if exists some else 2.0", "PIE-S2349"),
    "in": ("1.0 if id in some else 2.0", "PIE-S2350"),
    "not in": ("1.0 if id not in some else 2.0", "PIE-S2350"),
}


@pytest.mark.parametrize("read", _READS)
def test_a_mysql_float_quotient_over_a_relation_read_names_the_earlier_query(
    tmp_path, read
):
    """No row `let` takes a `scalar`, `exists` or `in` read, so the hint sends such an
    operand to a column of an earlier query, or of a `let` block. A `scalar` of a
    named relation needs neither."""
    value, code = _READS[read]
    query = "query result:\n    from {}\n{}"
    items = "    select id, r = ratio / {}\n"
    test = "    where ratio / {} > 1.0\n    select id\n"
    columns = f"select id, ratio, rate = {value}\n"
    table = f"table rated:\n    from rows\n    {columns}"
    block = "query result(low: Int):\n    let rated:\n        from rows\n"
    block += f"        where id > low\n        {columns}    from rated\n"

    def document(name, target, body):
        directory = tmp_path / name
        directory.mkdir()
        # The contract of `bind_safe_literals` admits a query parameter.
        policy = ("preserve_literals", "bind_safe_literals")["(low:" in body]
        return json.loads(emit(directory, target, _RELATION_READS + body, policy)[1])

    for place, body in {"select": items, "where": test}.items():
        direct = query.format("rows", body.format(f"({value})"))
        assert document(f"{place} pg", "postgres", direct)["status"] == "VERIFIED"
        written = document(place, "mysql", direct)
        if read == "scalar":
            assert written["status"] == "VERIFIED"
        else:
            (blocker,) = written["blockers"]
            assert blocker["subject"]["detail"] == RELATION_OPERAND
            assert (
                "select the read as a column of a table first" in blocker["suggestion"]
            )
        named = query.format("rows", f"    let rate = {value}\n{body.format('rate')}")
        (refused,) = document(f"{place} let", "mysql", named)["diagnostics"]
        assert refused["code"] == code
        read_back = body.format("rate")
        for way, text in {
            "table": table + query.format("rated", read_back),
            "block": block + read_back,
        }.items():
            assert document(f"{place} {way}", "mysql", text)["status"] == "VERIFIED"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("joined", (False, True))
@pytest.mark.parametrize("read", (None, *_READS))
def test_a_key_that_names_a_computed_output_names_the_ways_that_emit(
    tmp_path, target, joined, read
):
    """A project cannot order by such an output. PIE-S2102 names the earlier query, which
    emits for each; the blocker's hint names the `let` too, which takes no relation read.
    The expression written again as the key emits only where the SELECT also lists each
    field that it reads."""
    value, code = _READS[read] if read else ("lower(rows.text)", None)
    value = value.replace("if id", "if rows.id")
    join = "    let o = rows\n    left join o on o.id == rows.id\n" if joined else ""
    query = f"query result:\n    from rows\n{join}{{}}"

    def document(name, body):
        directory = tmp_path / name
        directory.mkdir()
        return json.loads(emit(directory, target, _RELATION_READS + body)[1])

    select = f"    select k = rows.id, out = {value}"
    refused = document("output", query.format(f"{select}\n    order by out\n"))
    if joined:
        (told,) = refused["diagnostics"]
        assert told["code"] == "PIE-S2102"
        told = told["message"]
        assert "bind" not in told
    else:
        (told,) = refused["blockers"]
        assert told["subject"]["detail"] == "order_by_evidence_missing"
        told = told["suggestion"]
        assert "a `let` name" in told
    assert "an earlier query" in told and "restate" not in told
    named = f"    let v = {value}\n    select k = rows.id, out = v\n    order by v\n"
    named = document("let", query.format(named))
    if code is None:
        assert named["status"] == "VERIFIED"
        for listed, status in (("", "BLOCKED"), (", rows.text", "VERIFIED")):
            body = f"{select}{listed}\n    order by {value}\n"
            assert document(f"again{listed}", query.format(body))["status"] == status
    else:
        assert named["diagnostics"][0]["code"] == code
    earlier = query.format(f"{select}\n").replace("query result", "table t")
    body = "query result:\n    from t\n    select k, out\n    order by out, k\n"
    assert document("earlier", earlier + body)["status"] == "VERIFIED"


MYSQL_INT_ZERO = "CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED)"
WIDE = "CAST({} AS DECIMAL(19, 0))"


@pytest.mark.parametrize(
    ("value", "policy", "sql"),
    [
        # A literal that is not 0, and for `/` not 1, can neither fail nor wrap.
        ("id / 2", "preserve_literals", "(`i` DIV CAST(2 AS SIGNED))"),
        ("id % -3", "preserve_literals", "(`i` % (-CAST(3 AS SIGNED)))"),
        ("id % 1", "preserve_literals", "(`i` % CAST(1 AS SIGNED))"),
        (
            "100 / id",
            "preserve_literals",
            "CASE WHEN `i` = 0 AND CAST(100 AS SIGNED) IS NOT NULL THEN {fail}"
            " WHEN `i` = 1 THEN CAST(100 AS SIGNED)"
            " ELSE (CAST(100 AS SIGNED) DIV `i`) END",
        ),
        (
            "id % id",
            "preserve_literals",
            "CASE WHEN `i` = 0 AND `i` IS NOT NULL THEN {fail} ELSE (`i` % `i`) END",
        ),
        # Each operand stands in full once, and bare where the guard reads it again.
        (
            "id / id / id",
            "preserve_literals",
            "CASE WHEN `i` = 0 AND (`i` DIV "
            + WIDE.format("`i`")
            + ") IS NOT NULL THEN {fail} ELSE (CASE WHEN `i` = 0 AND `i` IS NOT NULL"
            " THEN {fail} WHEN `i` = 1 THEN `i` ELSE (`i` DIV `i`) END DIV "
            + WIDE.format("`i`")
            + ") END",
        ),
        # MySQL does not read a DECIMAL divisor of a NULL: the test for zero does.
        (
            "id / (id % id)",
            "preserve_literals",
            "CASE WHEN CASE WHEN `i` = 0 AND `i` IS NOT NULL THEN {fail}"
            " ELSE (`i` % `i`) END = 0 AND `i` IS NOT NULL THEN {fail} ELSE (`i` DIV "
            + WIDE.format("(`i` % `i`)")
            + ") END",
        ),
        # A `?` stands once: the quotient first, and what a NULL quotient means.
        (
            "id % 2",
            "bind_safe_literals",
            "COALESCE((`i` % CAST(? AS SIGNED)),"
            " CASE WHEN `i` IS NOT NULL THEN {fail} END)",
        ),
        (
            "7 / 2",
            "bind_safe_literals",
            "COALESCE((CAST(? AS SIGNED) DIV "
            + WIDE.format("CAST(? AS SIGNED)")
            + "), {fail})",
        ),
    ],
)
def test_a_mysql_int_division_fails_as_postgresqls_does(tmp_path, value, policy, sql):
    body = f"query result:\n    from rows\n    select id, r = {value}\n"
    _, data = emit(tmp_path, "mysql", body, policy)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    text = document["sql"].replace("`s0`.`order.id`", "`i`")
    assert f", {sql.format(fail=MYSQL_INT_ZERO)} AS `r` FROM " in text
    loaded = _verify_execution_replay(tmp_path, "mysql", "query", policy)
    assert loaded.slots == ("Int",) * text.count("?")


@pytest.mark.parametrize(
    "value", ("7 / 2", "rows.id % 2", "7 % (1 if rows.flag else 2)")
)
def test_a_mysql_int_division_of_bound_values_verifies_beside_an_outer_join(
    tmp_path, value
):
    """There the guard stands in one more bracket, also where no operand can be NULL."""
    body = (
        "query result:\n    from rows\n    let o = rows\n"
        f"    left join o on o.id == rows.id\n    select rows.id, r = {value}\n"
    )
    _, data = emit(tmp_path, "mysql", body, "bind_safe_literals")
    # The reader takes no conditional between two `?`.
    read = json.loads if " if " in value else emission_public.decode_public
    result = read(data)
    assert result["status"] == "VERIFIED"
    assert MYSQL_INT_ZERO in result["sql"]
    _verify_execution_replay(tmp_path, "mysql", "query", "bind_safe_literals")


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("operator", ("/", "%"))
@pytest.mark.parametrize(
    "body",
    [
        "    let q = 100 {} id\n    where q > 1\n    select id, q\n    order by q, id",
        "    where 100 {} id == 2\n    select id",
        "    let q = 100 {} id\n    group by q\n    select q, n = count()",
        "    let q = 100 {} id\n"
        "    select:\n        id\n"
        "        n = row_number() window(partition by q order by id)",
        "    let r = rows\n    left join r on r.id == rows.id {} rows.id\n"
        "    select rows.id, other = r.id",
        "    where id in (1, 100 {} id)\n    select id",
        "    where any(r.id == rows.id {} r.id for r in rows)\n    select id",
        "    select distinct q = coalesce(100 {} id, 0) if id > 0 else None",
        "    select a = id {} None, b = None {} id, c = abs(-id {} (id + 1))",
    ],
)
def test_an_int_division_verifies_wherever_a_value_is_read(
    tmp_path, target, operator, body
):
    text = body.replace("{}", operator)
    _, data = emit(tmp_path, target, f"query result:\n    from rows\n{text}\n")
    result = emission_public.decode_public(data)
    assert result["status"] == "VERIFIED"
    assert (MYSQL_INT_ZERO in result["sql"]) is (target == "mysql")
    _verify_execution_replay(tmp_path, target, "query")


KEPT = " AS `kept` FROM "


@pytest.mark.parametrize(
    ("value", "policy", "fails"),
    [
        ("100 / id", policy, True)
        for policy in ("preserve_literals", "bind_safe_literals")
    ]
    + [("100 % id", "preserve_literals", True)]
    + [("coalesce(1.5 / ratio, 0.5)", "preserve_literals", True)]
    + [('len(lpad(text, 300, "0"))', "preserve_literals", True)]
    + [("coalesce(id, 1)", "preserve_literals", False)]
    # MySQL alone fails these: the least Int has no quotient by -1.
    + [("id * id", "preserve_literals", False), ("id / -1", "preserve_literals", False)]
    # A divisor in a `?` has a guard, which cannot tell that it is no zero.
    + [("id / 3", "preserve_literals", False), ("id / 3", "bind_safe_literals", True)],
)
def test_mysql_computes_a_tested_value_only_for_the_rows_of_its_relation(
    tmp_path, value, policy, fails
):
    """MySQL merges `g` and tests `v > 5` before the WHERE of `g`."""
    body = (
        f"query g:\n    from rows\n    where flag\n    select id, v = {value}\n"
        "query result:\n    from g\n    where {} > {}\n    select id\n"
    )
    counts = []
    for tested, bound in (("v", "0.5" if "ratio" in value else "5"), ("id", "5")):
        text = body.format(tested, bound)
        _, data = emit(tmp_path / tested, "mysql", text, policy)
        document = json.loads(data)
        assert document["status"] == "VERIFIED"
        counts.append(document["sql"].count(f"`s0`.`flag value` IS TRUE{KEPT}"))
        _verify_execution_replay(tmp_path / tested, "mysql", "query", policy)
    assert counts == [fails, False]


NO_ZERO = (
    "query g:\n    from rows\n    where id != 0\n    select id, v = 100 / id\n"
    "query result:\n    from rows\n"
)
OUTER_ON = (
    "query f:\n    from rows\n    select id, v = 100 / id\n"
    "query g:\n    from rows\n    {} join f on f.id == rows.id and {}\n"
    "    select n = rows.id, f.v\n"
)
ABOVE_FIVE = "query result:\n    from g\n    where v > 5\n    select n\n"


@pytest.mark.parametrize(
    ("body", "guarded", "asked"),
    [
        # The filter stands one relation below the value and in its own, then one above.
        (
            "query f:\n    from rows\n    where id != 0\n    select id, flag, c = id\n"
            "query g:\n    from f\n    where flag\n    select id, v = 100 / c\n"
            "query result:\n    from g\n    where v > 5\n    select id\n",
            1,
            True,
        ),
        (
            "query f:\n    from rows\n    select id, w = 100 / id\n"
            "query g:\n    from f\n    where id != 0\n    select id, v = w\n"
            "query result:\n    from g\n    where v > 5\n    select id\n",
            1,
            False,
        ),
        # A value that stands in the condition itself, in a JOIN, `any` and `in`.
        (
            "query g:\n    from rows\n    where id != 0\n    select id\n"
            "query result:\n    from g\n    where 100 / id > 5\n    select id\n",
            1,
            True,
        ),
        (
            "query g:\n    from rows\n    where id != 0\n    select id, v = 100 / id\n"
            "query result:\n    from rows\n    inner join g on g.v == rows.id\n"
            "    select rows.id\n",
            1,
            True,
        ),
        (
            "query g:\n    from rows\n    where id != 0\n    select id, v = 100 / id\n"
            "query result:\n    from rows\n    where any(o.v == rows.id for o in g)\n"
            "    select id\n",
            1,
            True,
        ),
        (
            "query g:\n    from rows\n    where id != 0\n    select v = 100 / id\n"
            "query result:\n    from rows\n    where id in g\n    select id\n",
            1,
            True,
        ),
        (
            "query g:\n    from rows\n    let o = rows\n"
            "    inner join o on o.id == rows.id and o.id != 0\n"
            "    select rows.id, v = 100 / o.id\n"
            "query result:\n    from g\n    where v > 5\n    select id\n",
            1,
            True,
        ),
        # MySQL merges a relation with an `any` among its columns.
        (
            "query g:\n    from rows\n    where id != 0\n    select id\n"
            "query h:\n    from g\n    select id, seen = not any(o.id == 3 for o in rows)\n"
            "query result:\n    from h\n    where 100 / id > 5\n    select id, seen\n",
            1,
            True,
        ),
        # An outer JOIN after it, one that compares the value, and one of a filtered relation.
        (
            "query f:\n    from rows\n    select id, w = id\n"
            "query g:\n    from rows\n    let o = rows\n"
            "    inner join o on o.id == rows.id and o.id != 0\n"
            "    left join f on f.id == rows.id\n"
            "    select rows.id, v = 100 / o.id, f.w\n"
            "query result:\n    from g\n    where v > 5\n    select id, w\n",
            1,
            True,
        ),
        (
            f"{NO_ZERO}    full join g on g.v == rows.id\n    select rows.id, o = g.id\n",
            1,
            True,
        ),
        (
            f"{NO_ZERO}    full join g on g.id == rows.id and g.v == rows.id\n"
            "    select rows.id, o = g.id\n",
            1,
            True,
        ),
        (
            "query f:\n    from rows\n    where flag\n    select id, c = id\n"
            "query g:\n    from rows\n    left join f on f.id == rows.id\n"
            "    select rows.id, v = 100 / f.c\n"
            "query result:\n    from g\n    where v > 5\n    select id\n",
            1,
            True,
        ),
        # The ON of a LEFT or RIGHT JOIN tests the input that it leaves out, for its values.
        # The guard's second value reads a column of `f` without failures.
        (f"{OUTER_ON.format('left', 'f.id != 0')}{ABOVE_FIVE}", 1, True),
        (
            "query g:\n    from rows\n    let o = rows\n"
            "    left join o on o.id == rows.id and o.id != 0\n"
            f"    select n = rows.id, v = 100 / o.id\n{ABOVE_FIVE}",
            1,
            True,
        ),
        (f"{OUTER_ON.format('left', 'rows.id != 0')}{ABOVE_FIVE}", 0, False),
        (f"{OUTER_ON.format('right', 'f.id != 0')}{ABOVE_FIVE}", 0, False),
        (f"{OUTER_ON.format('right', 'rows.id != 0')}{ABOVE_FIVE}", 0, False),
        # MySQL stores this first, or no filter tells of the value.
        (
            "query g:\n    from rows\n    where id != 0\n    select id, v = 100 / id\n"
            "    order by id\n    limit 5\n"
            "query result:\n    from g\n    where v > 5\n    select id\n",
            0,
            False,
        ),
        (
            "query g:\n    from rows\n    where any(o.id == rows.id for o in rows)\n"
            "    select id, v = 100 / id\n"
            "query result:\n    from g\n    where v > 5\n    select id\n",
            0,
            False,
        ),
    ],
)
def test_mysql_tests_what_a_relation_keeps_before_its_values(
    tmp_path, body, guarded, asked
):
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    roles = [item["role"] for item in document["ranges"]]
    assert roles.count("kept_open") == roles.count("kept_close") == guarded
    # A CASE that is NULL without a row could keep MySQL from an inner JOIN.
    outer = re.search("(left|right|full) join", body)
    assert roles.count("kept_else") == (guarded if outer else 0)
    assert not outer or "CASE" not in document["sql"]
    assert ("kept_item" in roles) is asked
    _verify_execution_replay(tmp_path, "mysql", "query")


@pytest.mark.parametrize("later", ["inner", "left", "right", "full", "cross"])
@pytest.mark.parametrize("filtered", [False, True])
def test_mysql_asks_in_an_on_only_what_is_joined_before_it(tmp_path, later, filtered):
    """The ON computes a value of `o`; `t`, whose rows a filter removes too, comes after it."""
    on = "" if later == "cross" else " on t.id == o.id"
    body = (
        "query f:\n    from rows\n    select id, c = id\n"
        "query g:\n    from rows\n    where flag\n    select id, c = id\n"
        f"query result:\n    from rows\n    let o = {'g' if filtered else 'f'}\n    let t = g\n"
        "    inner join o on o.id == rows.id and 100 / o.c == 2\n"
        f"    {later} join t{on}\n    select rows.id, i = o.id, k = t.id\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    asked = re.findall(r"(`m\d`)\.`kept`(?! AS)", document["sql"])
    assert asked == ["`m1`"] * filtered
    _verify_execution_replay(tmp_path, "mysql", "query")


@pytest.mark.parametrize("join", ["inner", "left", "right", "full", "cross", "let"])
@pytest.mark.parametrize("above", [False, True])
def test_mysql_asks_nothing_of_a_table_that_a_value_does_not_read(
    tmp_path, join, above
):
    """MySQL tests the value of `rows` before it joins the filtered relation, not after."""
    on = "" if join == "cross" else " on o.id == rows.id"
    joined = f"    let o = g\n    from rows\n    {join} join o{on}\n"
    if join == "let":
        joined = (
            "    let sub:\n        capture rows\n        from g\n"
            "        where g.id == rows.id\n        select id\n"
            "    from rows\n    let o = sub\n    left join o on True\n"
        )
    where = "    where 100 / {}id == 5\n"
    shown = "    select id = rows.id, i = o.id\n"
    body = "query g:\n    from rows\n    where flag\n    select id\n" + (
        f"query j:\n{joined}{shown}query result:\n    from j\n{where.format('')}    select id, i\n"
        if above
        else f"query result:\n{joined}{where.format('rows.')}{shown}"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    assert "`kept`" not in document["sql"]
    assert document["sql"].count(" DIV ") == 1
    _verify_execution_replay(tmp_path, "mysql", "query")


def test_mysql_writes_no_second_question_mark_in_a_guard(tmp_path):
    """The second value of a guard is one of a row that a filter removes."""
    body = (
        "query f:\n    from rows\n    where flag\n    select id, c = id\n"
        "query g:\n    from rows\n    left join f on f.id == rows.id\n"
        "    select rows.id, v = 100 / f.c + 3\n"
        "query result:\n    from g\n    where v > 5\n    select id\n"
    )
    _, data = emit(tmp_path, "mysql", body, "bind_safe_literals")
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    assert document["sql"].count("?") == 3
    assert (
        ", ((CAST(NULL AS SIGNED) * 0 + `t0`.`c6` * 0) * 0"
        " + CAST(NULL AS SIGNED) * 0)) AS `c1`"
    ) in document["sql"]
    _verify_execution_replay(tmp_path, "mysql", "query", "bind_safe_literals")


def test_mysql_sorts_by_a_value_without_a_guard(tmp_path):
    """MySQL can sort `rows` by the key before it joins `o`, but tests `rows` first."""
    body = (
        "query g:\n    from rows\n    let o = rows\n    inner join o on o.id == rows.id\n"
        "    where o.id > rows.id and rows.id != 0\n    select rows.id, v = 100 / rows.id\n"
        "query result:\n    from g\n    select id, v\n    order by v\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    assert "kept_open" not in [item["role"] for item in document["ranges"]]


ARMS = (
    "query other:\n    from rows\n    select id, c = id, v = id\n"
    "query kept:\n    from g\n    select id, c, v\n"
)
FLOAT_ARMS = ARMS.replace("v = id", "v = id, ratio").replace("c, v\n", "c, v, ratio\n")
WINDOW = (
    "query h:\n    from g\n    select:\n        id\n        c\n        v\n        n = "
)


@pytest.mark.parametrize(
    ("stored", "value", "of_columns"),
    [
        # Whether MySQL computes `v`, or a value over `id` and `c`, for a condition on `h`.
        ("query h:\n    from g\n    select distinct id, c, v\n", 1, 1),
        # One with a Float is groups.
        ("query h:\n    from g\n    select distinct id, c, v, ratio\n", 1, 1),
        (f"{ARMS}query h:\n    union all kept, other\n", 1, 1),
        (f"{ARMS}query h:\n    union distinct kept, other\n", 1, 1),
        (f"{ARMS}query h:\n    except distinct kept, other\n", 0, 0),
        # Those of a Float are groups over UNION ALL.
        (f"{FLOAT_ARMS}query h:\n    except distinct kept, other\n", 1, 1),
        (f"{FLOAT_ARMS}query h:\n    intersect all kept, other\n", 1, 1),
        (
            "query h:\n    from g\n    group by id, c, v\n"
            "    select id, c, v, n = count()\n",
            1,
            1,
        ),
        (
            "query h:\n    from g\n    group by id\n"
            "    select id, c = max(c), v = max(v)\n",
            0,
            0,
        ),
        (f"{WINDOW}rank() window(partition by v, c, id order by id)\n", 1, 1),
        (f"{WINDOW}rank() window(partition by c order by id)\n", 0, 0),
        (
            "query h:\n    from g\n    select id, c, v\n    order by id\n    limit 5\n",
            0,
            0,
        ),
    ],
)
def test_mysql_guards_a_value_below_a_relation_that_it_stores(
    tmp_path, stored, value, of_columns
):
    """MySQL pushes a condition on `h` to its rows, after the WHERE of `g`. It can read an index
    of `id` first, where only the first test needs another column."""
    values = "id, c = id, v = 100 / id" + ", ratio" * ("ratio" in stored)
    for where, tested, guarded in (
        ("flag", "v", value),
        ("flag", "c / id", of_columns),
        ("id != 0", "v", 0),
        ("id != 0", "c / id", 0),
    ):
        body = (
            f"query g:\n    from rows\n    where {where}\n    select {values}\n"
            f"{stored}query result:\n    from h\n    where {tested} > 5\n    select id\n"
        )
        _, data = emit(tmp_path, "mysql", body)
        document = emission_public.decode_public(data)
        assert document["status"] == "VERIFIED"
        roles = [item["role"] for item in document["ranges"]]
        assert roles.count("kept_open") == roles.count("kept_close") == guarded
        assert ("kept_item" in roles) is bool(guarded)
        # `kept` is a key of the groups and windows, or no condition on it reaches the rows.
        grouped = any(s in stored for s in ("group", "window", "distinct id, c, v, r"))
        is_keyed = guarded and tested != "v" and grouped
        assert roles.count("kept_key") == bool(is_keyed)
        _verify_execution_replay(tmp_path, "mysql", "query")


CAPTURE = (
    "query g:\n    from rows\n    where flag\n    select id, c = id, v = 100 / id\n"
    "query result:\n    let sub:\n        capture rows\n        from g\n"
    "        where {}\n        select {}\n{}    from rows\n    {}\n"
)
TOP = "        order by id\n        limit 2\n"
JOIN_SUB = "let o = sub\n    {} join o{}\n    select rows.id, o.i"


@pytest.mark.parametrize(
    ("let", "reader", "own"),
    [
        # A test in the let that reads the value, or computes it.
        (("g.v > 5 and g.id == rows.id", "id"), "where exists sub\n    select id", 0),
        (
            ("g.c / g.id > 5 and g.id == rows.id", "id"),
            "where exists sub\n    select id",
            0,
        ),
        (("g.v == rows.id", "id"), "where not exists sub\n    select id", 0),
        (("g.v > 5 and g.id == rows.id", "m = id"), "select id, m = scalar sub.m", 0),
        (("g.v > 5 and g.id == rows.id", "i = id"), JOIN_SUB.format("cross", ""), 0),
        (
            ("g.v > 5 and g.id == rows.id", "i = id", TOP),
            JOIN_SUB.format("cross", ""),
            0,
        ),
        (
            ("g.v > 5 and g.id == rows.id", "i = id"),
            JOIN_SUB.format("inner", " on True"),
            0,
        ),
        (
            ("g.v > 5 and g.id == rows.id", "i = id"),
            JOIN_SUB.format("left", " on True"),
            0,
        ),
        # One outside the let: a CASE there too has the let's tests of `g`, but none of the row
        # around, with which the value would be no key of `g`.
        (("g.id == rows.id", "v"), "where id in sub\n    select id", 0),
        (("g.id == rows.id", "v"), "where id not in sub\n    select id", 0),
        (("g.id == rows.id", "i = v"), JOIN_SUB.format("inner", " on o.i > 5"), 0),
        (("g.c != 9 and g.id == rows.id", "v"), "where id in sub\n    select id", 1),
        (
            ("g.id == rows.id and g.c != 9", "i = v"),
            JOIN_SUB.format("inner", " on o.i > 5"),
            1,
        ),
        (
            ("g.id == rows.id and 100 / rows.id > 5", "v"),
            "where id not in sub\n    select id",
            0,
        ),
        (
            ("g.id == rows.id", "i = 100 / g.c"),
            JOIN_SUB.format("inner", " on o.i > 5"),
            0,
        ),
    ],
)
def test_mysql_guards_a_value_that_a_let_with_a_capture_reads(
    tmp_path, let, reader, own
):
    """MySQL merges the let into the relation around it, and `g` into the let."""
    where, columns, *top = let
    body = CAPTURE.format(where, columns, "".join(top), reader)
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    roles = [item["role"] for item in document["ranges"]]
    assert roles.count("kept_open") == roles.count("kept_close") == 1 + own
    assert document["sql"].count("CASE WHEN (`s1`.`c1` <> CAST(9 AS SIGNED))") == own
    assert f"`s0`.`flag value` IS TRUE{KEPT}" in document["sql"]
    _verify_execution_replay(tmp_path, "mysql", "query")


def test_mysql_asks_a_let_with_a_capture_for_what_it_keeps(tmp_path):
    """The value is computed above the LATERAL, and with a LEFT JOIN there it has no CASE, which
    would keep MySQL from an inner JOIN."""
    let = ("query result:", "query h:")
    above = "let o = sub\n    cross join o\n    select rows.id, v = o.i / o.c"
    reader = "query result:\n    from h\n    where v > 5\n    select id\n"
    where = "g.id == rows.id and g.c != 9"
    body = CAPTURE.format(where, "i = id, c", "", above).replace(*let)
    _, data = emit(tmp_path, "mysql", body + reader)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    sql = document["sql"]
    assert re.search(
        r"`m1`.`kept` AS `kept` FROM \S+ source é` AS `m0` CROSS JOIN LATERAL", sql
    )
    assert "`s1`.`kept` AND (`s1`.`c1` <> CAST(9 AS SIGNED)) AS `kept` FROM `p1`" in sql
    assert sql.count("CASE WHEN `t0`.`kept` THEN CASE WHEN") == 1
    _verify_execution_replay(tmp_path, "mysql", "query")
    body = body.replace("cross join o", "left join o on True")
    _, data = emit(tmp_path / "left", "mysql", body + reader)
    assert "`kept`" not in emission_public.decode_public(data)["sql"]


def test_mysql_tells_a_row_left_out_from_one_that_a_filter_removes(tmp_path):
    """MySQL merges `f` into the LEFT JOIN, and computes 100 / 0 for a row whose `flag` is
    false. A row left out has no `kept`, but the value of its reader."""
    body = (
        "query f:\n    from rows\n    where flag\n    select id, c = id, w = 200 / id\n"
        "query g:\n    from rows\n    left join f on f.id == rows.id\n"
        "    select rows.id, v = 100 / coalesce(f.c, 1), f.w\n"
        "query result:\n    from g\n    where v > 5\n    select id, w\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    sql = document["sql"]
    assert "(`m1`.`c0` IS NULL OR `m1`.`kept`) AS `kept` FROM" in sql
    assert "IF(`t0`.`kept`, (IF(COALESCE(`t0`.`c6`, CAST(1 AS SIGNED)) = 0 AND " in sql
    assert "CASE" not in sql
    _verify_execution_replay(tmp_path, "mysql", "query")


@pytest.mark.parametrize(
    ("value", "test", "other"),
    [
        (
            "add_months(d, n)",
            "> d",
            "DATE_ADD(`t1`.`c1`, INTERVAL `t1`.`c2` * 0 MONTH)",
        ),
        ('lpad(t, n, "0")', '!= "a"', "LEFT(`t1`.`c3`, `t1`.`c2` * 0)"),
        ("m * m * m * m * m", "> 1", " * `t1`.`c4`) * 0 AS DECIMAL(38,10))"),
    ],
)
def test_mysql_has_no_warning_for_a_row_that_a_filter_removes(
    tmp_path, value, test, other
):
    """`mysql_rows` refuses a result with a warning, which MySQL gives of a value past its
    type. A guard has that value in its test, and in its second value computes with zeros."""
    fields = (
        *(("id", "Int", False), ("d", "Date", False), ("n", "Int", False)),
        *(("t", "Text", False), ("m", "Decimal(9, 2)", False)),
    )
    relations = (
        f"table g:\n    from rows\n    where id < 5\n    select id, d, n, v = {value}\n"
        "table h:\n    from rows\n    left join g on g.id == rows.id\n"
        f"    where g.v {test.replace('d', 'g.d')}\n"
        "    select rows.id, w = (100 / g.n if g.v is not None else 100 / g.id)\n"
        "table result:"
    )
    body = "    from h\n    where w > 5\n    select id\n"
    _, data = probe.temporal_case(
        tmp_path, "mysql", body, fields=fields, entry=relations
    )
    # The reader takes no `add_months` and no guarded `lpad`.
    read = emission_public.decode_public if value.startswith("m") else json.loads
    document = read(data)
    assert document["status"] == "VERIFIED"
    sql = document["sql"]
    assert sql.count(other) == 2 and f"{other} AS `bare4`" in sql
    # The test of a guard reads `v`, not `bare4`, which has another value.
    assert "`t0`.`kept` IS TRUE AND (`t0`.`c8` " in sql
    zeros = (
        "THEN (CAST(100 AS SIGNED) * 0 + `t3`.`c7` * 0) ELSE (CAST(100 AS SIGNED) * 0"
    )
    assert f"CASE WHEN (`t3`.`bare9` IS NOT NULL) {zeros}" in sql
    _verify_execution_replay(tmp_path, "mysql", "table")
    if read is not json.loads:
        for changed in (other.replace(" * 0", zero) for zero in ("    ", " * 1")):
            text = sql.replace(other, changed, 1)
            with pytest.raises(ValueError, match="a row that is not kept"):
                emission_public.decode_public(probe.encoded({**document, "sql": text}))


def test_mysql_guards_nothing_in_the_test_of_a_guard(tmp_path):
    """The tests before it have held where it is computed."""
    body = (
        "query f:\n    from rows\n    where id != 0\n    select id\n"
        "query g:\n    from f\n    where 100 / id < 9\n    select id, w = 7 % id\n"
        "query result:\n    from g\n    where w > 5\n    select id\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    sql = emission_public.decode_public(data)["sql"]
    # The guard of the filter, and its test again in the `kept` of `g`.
    assert sql.count("CASE WHEN `s1`.`kept`") == 1
    assert "`s1`.`kept` IS TRUE AND (CASE WHEN `s1`.`c0` = 0 AND " in sql


@pytest.mark.parametrize("later", ["", "    inner join f on f.id == rows.id\n"])
@pytest.mark.parametrize(
    ("where", "guarded"),
    [("g.flag", False), ("rows.flag", True), ("g.flag and rows.flag", True)],
)
def test_mysql_asks_of_a_full_join_only_the_input_of_a_value(
    tmp_path, later, where, guarded
):
    """MySQL pushes a condition on a FULL JOIN into its halves: one that reads both inputs waits
    there for the JOIN."""
    body = (
        "query g:\n    from rows\n    select id, flag\n"
        "query f:\n    from rows\n    select id, text\n"
        f"query h:\n    from rows\n    full join g on g.id == rows.id\n{later}"
        f"    where {where}\n    select id = rows.id, other = g.id, v = 100 / rows.id\n"
        "query result:\n    from h\n    where v == 5\n    select id, other\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    roles = [item["role"] for item in document["ranges"]]
    assert roles.count("kept_open") == guarded
    assert "kept_and" not in roles
    _verify_execution_replay(tmp_path, "mysql", "query")


@pytest.mark.parametrize("between", ("", "query j:\n    from h\n    select id, b\n"))
def test_mysql_guards_a_value_above_a_full_join(tmp_path, between):
    """The `kept` of the FULL JOIN's CTE holds the tests of one input, for a value that a
    later relation computes of it."""
    body = (
        "query g:\n    from rows\n    select id\n"
        "query h:\n    from rows\n    full join g on g.id == rows.id\n"
        "    where rows.flag\n    select rows.id, b = rows.id\n"
        f"{between}query k:\n    from {'j' if between else 'h'}\n"
        "    select id, v = 100 / b\n"
        "query result:\n    from k\n    where v == 5\n    select id\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    assert [item["role"] for item in document["ranges"]].count("kept_open") == 1
    _verify_execution_replay(tmp_path, "mysql", "query")


@pytest.mark.parametrize(
    ("value", "test", "other"),
    [
        ("-(f.id / rows.id)", "7", "(CAST(0 AS SIGNED) - {} * 0)"),
        ("abs(f.id / rows.id)", "7 / f.id + 1", "ABS({} * 0)"),
    ],
)
def test_mysql_computes_the_sign_of_a_removed_row_with_zeros(
    tmp_path, value, test, other
):
    """The least Int has no minus and no `abs`. The guard in the ON of the JOIN has two
    values as well, of which the ON tests the first."""
    body = (
        "query f:\n    from rows\n    where flag\n    select id\n"
        "query g:\n    from rows\n"
        f"    left join f on f.id == rows.id and {test} > 0\n"
        f"    select rows.id, v = {value}\n"
        "query result:\n    from g\n    where v != 5\n    select id\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    zeros = other.format("(`t0`.`c5` * 0 + `t0`.`c0` * 0)")
    assert document["sql"].count(f", {zeros}) AS ") == 1, document["sql"]
    _verify_execution_replay(tmp_path, "mysql", "query")


@pytest.mark.parametrize(
    ("where", "is_column"),
    [("flag", True), ("flag and text != text", False), ("text != text", False)],
)
def test_mysql_has_one_value_for_the_rows_that_a_relation_keeps(
    tmp_path, where, is_column
):
    """A `tinyint` can hold 2: it is as true as 1, and makes another group."""
    for stored in (
        "group by c, b\n    select c, b, n = count()",
        "select:\n        c\n        b\n        n = rank() window(partition by c, b order by id)",
    ):
        body = (
            f"query g:\n    from rows\n    where {where}\n    select id, c = id, b = id * 1\n"
            f"query h:\n    from g\n    {stored}\n"
            "query result:\n    from h\n    where c / b > 5\n    select n\n"
        )
        _, data = emit(tmp_path, "mysql", body)
        document = emission_public.decode_public(data)
        assert document["status"] == "VERIFIED"
        assert (f"`flag value` IS TRUE{KEPT}" in document["sql"]) is is_column
        assert document["sql"].count("IS TRUE") == is_column
        assert [item["role"] for item in document["ranges"]].count("kept_key") == 1
        _verify_execution_replay(tmp_path, "mysql", "query")


def test_mysql_keys_the_windows_of_each_relation_by_what_that_one_keeps(tmp_path):
    """The rows of a JOIN and those of a relation can have one name in two CTEs."""
    window = "        n = rank() window(partition by {} order by rows.id)\n"
    joined = (
        "    from rows\n    let o = rows\n    inner join o on o.id == rows.id\n{}"
        "    select:\n        rows.id\n        c = rows.id\n        b = o.id\n"
    )
    body = (
        f"query g:\n{joined.format('    where o.text > rows.text' + chr(10))}{window.format('rows.id, o.id')}"
        f"query h:\n{joined.format('')}{window.format('rows.id')}"
        "query result:\n    from g\n    inner join h on g.id == h.id\n"
        "    where g.c / g.b > 5\n    select g.id, h.n\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    assert [item["role"] for item in document["ranges"]].count("kept_key") == 1
    assert len(re.findall(r"PARTITION BY [^()]*`kept`", document["sql"])) == 1
    _verify_execution_replay(tmp_path, "mysql", "query")


def test_mysql_tells_of_no_more_sets_of_tables_than_a_join_can_have(tmp_path):
    """Relations that each join the last one to itself doubled them: eleven took minutes."""
    body = "query r0:\n    from rows\n    where flag\n    select id, v = 100 / id\n"
    for i in range(10):
        body += (
            f"query r{i + 1}:\n    from r{i}\n    let o = r{i}\n"
            f"    inner join o on o.id == r{i}.id\n    where r{i}.id > {i}\n"
            f"    select r{i}.id, v = o.v\n"
        )
    body += "query result:\n    from r10\n    where v > 5\n    select id\n"
    _, data = emit(tmp_path, "mysql", body)
    document = json.loads(data)
    assert document["status"] == "VERIFIED"
    kept = {name for name in re.findall(r"`(kept\d*)`", document["sql"])}
    assert len(kept) < 40


def test_mysql_tests_an_upper_over_a_left_join_without_a_case(tmp_path):
    """Through a CASE, MySQL would not join `f` as an inner one."""
    body = (
        "query f:\n    from rows\n    select id, text\n"
        "query result:\n    from rows\n    left join f on f.id == rows.id\n"
        '    where upper(f.text) == "A"\n    select rows.id\n'
    )
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    assert "IF(CHAR_LENGTH(UPPER(" in document["sql"] and "CASE" not in document["sql"]
    _verify_execution_replay(tmp_path, "mysql", "query")


def test_mysql_asks_nothing_of_a_group_without_a_key(tmp_path):
    """It is there without a row as well, where no test would hold."""
    body = (
        "query h:\n    from rows\n    where flag\n    select n = count(), m = count(ratio)\n"
        "query g:\n    from h\n    where n > 1\n    select n, v = n / m\n"
        "query result:\n    from g\n    where v >= 0\n    select n\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    assert document["sql"].count(" AS `kept` FROM ") == 1
    assert "(`s1`.`c0` > CAST(1 AS SIGNED)) AS `kept` FROM " in document["sql"]
    _verify_execution_replay(tmp_path, "mysql", "query")


def test_mysql_asks_a_sum_window_for_what_its_derived_table_keeps(tmp_path):
    body = (
        "query g:\n    from rows\n    where flag\n    select id, c = id, v = id\n"
        f"{WINDOW}sum(id) window(partition by c, id)\n"
        "query result:\n    from h\n    where c / id > 5\n    select id\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = json.loads(data)
    assert document["status"] == "VERIFIED"
    (table,) = re.findall(
        r", `kept`\) AS \((SELECT .* OVER .*?`p1` AS `s1`\) AS `s1`)\)", document["sql"]
    )
    assert table.count("`s1`.`kept` AS `kept`") == 2


def test_mysql_tests_nothing_that_can_fail_without_the_test_before_it(tmp_path):
    """The CASE around a value has no test of the value itself, nor what that guards."""
    body = (
        "query f:\n    from rows\n    select id, flag, w = 100 / id\n"
        "query g:\n    from f\n    where w > 0 and id % id > 1 and flag\n    select id, v = w\n"
        "query result:\n    from g\n    where v > 5\n    select id\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    sql = emission_public.decode_public(data)["sql"]
    assert "CASE WHEN `s1`.`c1` THEN `s1`.`c2` END AS `c2`" in sql
    _verify_execution_replay(tmp_path, "mysql", "query")


def test_mysql_tests_no_quotient_of_a_row_that_a_filter_below_removes(tmp_path):
    """The guard of a column that a relation passes on has the relation's own filter, which can
    fail for such a row."""
    body = (
        "query f:\n    from rows\n    where id != 0\n    select id, w = 7 % id\n"
        "query g:\n    from f\n    where 100 / id < 9\n    select id, w\n"
        "query result:\n    from g\n    where w > 5\n    select id\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    guard = "CASE WHEN `s1`.`kept` IS TRUE AND (CASE WHEN `s1`.`c0` = 0 AND "
    assert guard in document["sql"]
    _verify_execution_replay(tmp_path, "mysql", "query")


def test_mysql_stops_at_a_null_before_a_test_that_can_fail(tmp_path):
    """In a CASE, MySQL computes what stands after a NULL and an AND; in a WHERE it
    does not. The quotient fails there as in the WHERE: NULL would hide that."""
    body = (
        "query g:\n    from rows\n    where flag and 100 / id < 9 and id != 3\n"
        "    select id, v = 100 / id\n"
        "query result:\n    from g\n    where v > 5\n    select id\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    sql = emission_public.decode_public(data)["sql"].replace("`s0`.`order.id`", "`i`")
    test = sql.split(" WHERE ((`s0`.`flag value` AND ")[1].split(") AND (`i` <> ")[0]
    assert "CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED)" in test
    assert (
        f"`s0`.`flag value` IS TRUE AND {test} AND (`i` <> CAST(3 AS SIGNED)){KEPT}"
    ) in sql


@pytest.mark.parametrize(
    ("header", "value", "verified"),
    [
        ("query result(n: Int)", "id / n", True),
        ("query result(n: Int)", "n % (id - n)", True),
        ("query result(n: Int)", "id / n / n", True),
        ("query result(n: Int)", "id % (n if n > id else None)", False),
        ("query result", "(id if id > 5 else None) / 2", False),
        ("query result(n: Int)", "nullif(id, id) / (id - n)", False),
        ("query result(n: Int)", "(nullif(id, id) + n) / (id % id)", False),
        ("query result(n: Int)", "nullif(id, id) % (id % n)", True),
        ("query result(n: Int)", "nullif(id, id) / coalesce(id, n)", True),
        ("query result(n: Int)", "-(id + n) / (id % n)", True),
    ],
)
def test_a_mysql_int_division_refuses_a_slot_that_can_hide_a_null(
    tmp_path, header, value, verified
):
    """A NULL quotient beside a `?` means a zero divisor only when no part that
    holds the `?` can be NULL, and it hides a divisor that fails, as MySQL does not
    read the DECIMAL divisor of a NULL dividend."""
    body = f"{header}:\n    from rows\n    select id, r = {value}\n"
    _, data = emit(tmp_path, "mysql", body, "bind_safe_literals")
    document = emission_public.decode_public(data)
    if verified:
        assert document["status"] == "VERIFIED"
        assert document["sql"].count(MYSQL_INT_ZERO) == value.count("/") + value.count(
            "%"
        )
        _verify_execution_replay(tmp_path, "mysql", "query", "bind_safe_literals")
    else:
        (blocker,) = document["blockers"]
        assert blocker["subject"]["detail"] == "binary_operator_not_admitted"
        assert blocker["suggestion"].startswith("Use an already supported scalar form")


TOP = (
    "query top:\n    from rows\n    select m = id\n    order by id desc\n    limit 1\n"
    "query seen:\n    from rows\n    select distinct id\n"
    "query last:\n    from rows\n    select m = max(id)\n"
)


@pytest.mark.parametrize("operator", ("/", "%"))
@pytest.mark.parametrize(
    ("value", "stored"),
    [
        ("id {} scalar top.m", None),
        ("(scalar top.m) {} id", None),
        ("id {} (7 if id in top else 3)", None),
        # The CTE and the copy of it that each read has.
        ("id {} (id if id in seen else 2)", ("SELECT DISTINCT", 3)),
        (
            "id {} (id if any(s.id > rows.id for s in seen) else 2)",
            ("SELECT DISTINCT", 3),
        ),
        # A relation of one row is read by its name.
        ("(scalar last.m) {} id", ("MAX(", 1)),
    ],
)
def test_a_mysql_int_division_reads_each_operand_twice(
    tmp_path, operator, value, stored
):
    """The guard writes an operand twice, and so reads a relation that MySQL stores
    twice: through copies, which may not pick among tied rows."""
    value = value.format(operator)
    body = f"{TOP}query result:\n    from rows\n    select id, r = {value}\n"
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    if stored is None:
        (blocker,) = document["blockers"]
        assert blocker["code"] == "PIE-B1003"
        assert blocker["subject"]["detail"] == "relation_read_limit_exceeded"
        assert blocker["suggestion"].endswith(
            "select what an operand reads from this relation as an output of another "
            "relation, and use that output in the / or %."
        )
    else:
        text, copies = stored
        assert document["status"] == "VERIFIED"
        assert document["sql"].count(text) == copies
        _verify_execution_replay(tmp_path, "mysql", "query")


@pytest.mark.parametrize("operator", ("/", "%"))
@pytest.mark.parametrize(
    ("header", "read", "lines"),
    [
        ("query result", "scalar top.m", ["select id, r = id {} m"]),
        ("query result", "scalar top.m", ["select id, r = m {} id"]),
        ("query result", "7 if id in top else 3", ["select id, r = id {} m"]),
        # No `let` holds a scalar read, and a relation read takes no parameter.
        (
            "query result(n: Int)",
            "scalar top.m",
            ["let d = m + n", "select id, r = id {} d"],
        ),
        ("query result(n: Int)", "scalar top.m", ["select id, r = (id + n) {} m"]),
    ],
)
def test_a_mysql_int_division_takes_an_output_that_reads_a_relation(
    tmp_path, operator, header, read, lines
):
    text = "".join(f"    {line.format(operator)}\n" for line in lines)
    body = (
        f"{TOP}query first:\n    from rows\n    select id, m = {read}\n"
        f"{header}:\n    from first\n{text}"
    )
    _, data = emit(tmp_path, "mysql", body, "bind_safe_literals")
    assert emission_public.decode_public(data)["status"] == "VERIFIED"
    _verify_execution_replay(tmp_path, "mysql", "query", "bind_safe_literals")


_HALF = (
    "query half:\n    from rows\n    where id > 0\n    select m = 5 if id > 1 else 6\n"
)
_CHAIN = (
    "query chain:\n    from rows\n    let o = rows\n    left join o on o.id == rows.id\n"
    "    let p = rows\n    inner join p on p.id == rows.id\n    select id = o.id\n"
)


@pytest.mark.parametrize("operator", ("/", "%"))
@pytest.mark.parametrize(
    ("detail", "read", "join", "value", "policy"),
    [
        # `bind-safe` writes a `?` for the divisor, so the guard reads the dividend again.
        ("relation", "scalar top.m", "", "({m}) {op} 7", "bind_safe_literals"),
        (
            "relation",
            "rows.id if rows.id in seen else 2",
            "",
            "{t}.id {op} ({t}.id {op} ({m}))",
            "preserve_literals",
        ),
        (
            "outer_relation",
            "rows.id if rows.id in half else 2",
            "    let h = half\n    left join h on h.m == {t}.id\n",
            "h.m {op} ({m})",
            "preserve_literals",
        ),
        (
            "outer_join_chain",
            "rows.id if any(c.id == rows.id for c in chain) else 2",
            "",
            "{t}.id {op} ({t}.id {op} ({m}))",
            "preserve_literals",
        ),
    ],
)
def test_a_mysql_int_division_that_reads_a_relation_too_often_names_the_output(
    tmp_path, operator, detail, read, join, value, policy
):
    """Each refusal of a further read, whichever relation it names, says that a guard
    repeats its operands and that an output of another relation is read once."""

    def document(name, first, table, operand):
        item = value.format(t=table, m=operand, op=operator)
        body = (
            f"{TOP}{_HALF}{_CHAIN}{first}query result:\n    from {table}\n"
            f"{join.format(t=table)}    select id = {table}.id, r = {item}\n"
        )
        (tmp_path / name).mkdir()
        return json.loads(emit(tmp_path / name, "mysql", body, policy)[1])

    (blocker,) = document("inline", "", "rows", read)["blockers"]
    assert blocker["subject"]["detail"] == f"{detail}_read_limit_exceeded"
    assert blocker["suggestion"].endswith(
        " An Int / or % writes each operand twice, and one inside another more often, unless"
        " the SQL holds its divisor as a literal such as 7, which bind-safe binds instead:"
        " select what an operand reads from this relation as an output of another relation,"
        " and use that output in the / or %."
    )
    first = f"query first:\n    from rows\n    select id, m = {read}\n"
    assert document("output", first, "first", "first.m")["status"] == "VERIFIED"


# The letters whose lower-case or upper-case pair is longer in UTF-8, each with the pair.
LONGER_LOWER = "Ⱥⱥ Ⱦⱦ"
LONGER_UPPER = "ȿⱾ ɀⱿ ɐⱯ ɑⱭ ɒⱰ ɜꞫ ɡꞬ ɥꞍ ɦꞪ ɪꞮ ɫⱢ ɬꞭ ɱⱮ ɽⱤ ʇꞱ ʝꞲ ʞꞰ"


def _replaced(function, value, pairs):
    for pair in pairs.split():
        letter, longer = (f"_utf8mb4 X'{c.encode().hex()}'" for c in pair)
        value = f"REPLACE({value}, {letter}, {longer})"
    return f"{function}({value})"


def _copied(value):
    return f"CAST({value} AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"


def _raised(column):
    return (
        f"CASE WHEN CHAR_LENGTH(UPPER({column})) < CHAR_LENGTH({column}) THEN "
        f"{_replaced('UPPER', column, LONGER_UPPER)} ELSE UPPER({_copied(column)}) END"
    )


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_mysql_lower_and_upper_return_the_whole_text(tmp_path, policy):
    """MySQL's functions cut a text at a letter whose pair is longer in UTF-8, so the
    SQL replaces each by its pair first, for upper() of a column only where it was cut."""
    body = """query result(low: Text):
    from rows
    select:
        lowered = lower(text)
        raised = upper(text)
        header = lower(low)
        raised_header = upper(low)
        nested = upper(lower(text))
        twice = lower(trim(lower(text)))
        plain = lower("ɐ")
        raised_plain = upper(trim("Ⱥ"))
        cut = lower("ȾB")
"""
    item = probe.parameterized_fixture("mysql", body, policy)
    _, data = probe.compile_case(tmp_path, item["source"], item["contract"], policy)
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    assert emission_public.decode_public(data) == doc

    def text(value):
        return _copied(value if value == "?" else f"X'{value.encode().hex()}'")

    column = '`s0`.`text ``"é`'
    lowered = _replaced("LOWER", column, LONGER_LOWER)
    assert doc["sql"].split(" FROM ")[0] == f"SELECT {MYSQL_HINT} " + ", ".join(
        [
            f"{lowered} AS `lowered`",
            f"{_raised(column)} AS `raised`",
            f"{_replaced('LOWER', text('?'), LONGER_LOWER)} AS `header`",
            f"{_replaced('UPPER', text('?'), LONGER_UPPER)} AS `raised_header`",
            f"{_replaced('UPPER', lowered, LONGER_UPPER)} AS `nested`",
            f"LOWER(TRIM({lowered})) AS `twice`",
            f"LOWER({text('ɐ')}) AS `plain`",
            f"UPPER(TRIM({text('Ⱥ')})) AS `raised_plain`",
            f"{_replaced('LOWER', text('ȾB'), LONGER_LOWER)} AS `cut`",
        ]
    )
    # A header parameter stands once in each call.
    assert doc["sql"].count("?") == len(doc["parameter_uses"]) == 2
    _verify_execution_replay(tmp_path, "mysql", "query", policy)


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_mysql_lower_and_upper_write_over_a_copy_of_a_computed_column(tmp_path, policy):
    """MySQL's functions write over the text that they read, and all reads of a column
    that MySQL merged share it: `UPPER(y) = y` was true for every `y`."""
    body = """table result:
    from rows
    let y = lower(text)
    let k = "a"
    where upper(y) != y
    select:
        same = upper(y) == y
        raised = upper(k)
        lowered = lower(k)
        trimmed = upper(trim(k))
        filled = upper(coalesce(upper(text), k))
"""
    item = probe.parameterized_fixture("mysql", body, policy)
    _, data = probe.compile_case(tmp_path, item["source"], item["contract"], policy)
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    assert emission_public.decode_public(data) == doc

    text, y, k = (f"`t3`.`c{index}`" for index in (2, 5, 6))
    tested = y.replace("t3", "t2")
    assert f" WHERE ({_raised(tested)} <> {tested})) SELECT " in doc["sql"]
    assert doc["sql"].rsplit(f") SELECT {MYSQL_HINT} ", 1)[1] == (
        f"({_raised(y)} = {y}) AS `same`, "
        f"UPPER({_copied(k)}) AS `raised`, "
        f"LOWER({_copied(k)}) AS `lowered`, "
        f"UPPER({_copied(f'TRIM({k})')}) AS `trimmed`, "
        f"UPPER({_copied(f'COALESCE({_raised(text)}, {k})')}) AS `filled` "
        "FROM `p2` AS `t3`"
    )
    _verify_execution_replay(tmp_path, "mysql", "table", policy)


TEXT_GROWTH_BODY = """table result:
    from rows
    let joined = concat(text, "雪é", text)
    select:
        growing = replace(text, text, text)
        reverse_coalesced = coalesce("x", text)
        joined
        nulled = concat(text, None)
"""


@pytest.mark.parametrize(
    ("body", "widths"),
    (
        (TEXT_GROWTH_BODY, (130, 64)),
        (
            'table result:\n    from rows\n    where concat(text, "-") == "x"\n'
            "    select:\n        id\n",
            (65,),
        ),
        (
            'def tag(x: Text) -> Text: return concat(x, "-")\n'
            "table result:\n    from rows\n    select:\n        tagged = tag(text)\n",
            (65,),
        ),
    ),
    ids=("let_and_select", "where", "def_body"),
)
@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
def test_mysql_concat_declares_the_sum_of_character_bounds(
    tmp_path, body, widths, policy
):
    """A UTF-8 literal can take several bytes per character. The cast gives
    the declared character bound even when the storage is wider."""
    _, data = emit(tmp_path, "mysql", body, policy)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert document["sql"].count("CAST(CONCAT(") == len(widths)
    for width in widths:
        assert (
            f"AS CHAR({width}) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
            in document["sql"]
        )
    if body == TEXT_GROWTH_BODY:
        joined, nulled = [
            column["representation"] for column in document["columns"][-2:]
        ]
        assert [r["domain"]["max_characters"] for r in (joined, nulled)] == [130, 64]
        assert [r["storage"] for r in (joined, nulled)] == [
            {"kind": "my_varchar", "length": width} for width in widths
        ]


def mysql_text(tmp_path, value, length, name="result", rest=""):
    """`select item = value` over a `text` of ``length`` characters, as the table
    ``name``, with ``rest`` after it."""
    body = f"table {name}:\n    from rows\n    select item = {value}\n{rest}"
    item = probe.parameterized_fixture(
        "mysql", body, "preserve_literals", protocol=False
    )
    contract = json.loads(item["contract"])
    text = contract["sources"][0]["fields"][2]["representation"]
    text["storage"]["length"] = text["domain"]["max_characters"] = length
    _, data = probe.compile_case(tmp_path, item["source"], json.dumps(contract))
    return emission_public.decode_public(data)


@pytest.mark.parametrize(
    ("value", "length", "width"),
    [
        ("concat(text, text)", 8191, 16382),
        ("concat(text, text)", 8192, 16384),
        ("replace(text, text, text)", 127, 16129),
        ("replace(text, text, text)", 128, 16384),
        ("replace(text, text, text)", 4096, 16777216),
        ("lower(replace(text, text, text))", 4096, 16777216),
    ],
)
def test_a_mysql_text_past_a_varchar_is_a_text(tmp_path, value, length, width):
    """A computed text of up to 16,383 characters is a VARCHAR, a longer one a
    TEXT, up to what a packet of 64 MiB holds."""
    document = mysql_text(tmp_path, value, length)
    assert document["status"] == "VERIFIED", document["blockers"]
    (column,) = document["columns"]
    assert column["representation"]["domain"]["max_characters"] == width
    assert column["representation"]["storage"] == (
        {"kind": "my_varchar", "length": width}
        if width <= 16383
        else {"kind": "my_utf8mb4_text"}
    )
    cast = f" AS CHAR({width}) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
    assert cast in document["sql"]


@pytest.mark.parametrize(
    ("value", "code", "detail"),
    [
        (
            "replace(text, text, text)",
            "PIE-B1002",
            "text_replace_result_out_of_range",
        ),
        (
            'concat(replace(text, "a", text), text)',
            "PIE-B1002",
            "text_replace_result_out_of_range",
        ),
    ],
)
def test_a_mysql_text_past_its_packet_is_refused(tmp_path, value, code, detail):
    document = mysql_text(tmp_path, value, 4097)
    assert document["status"] == "BLOCKED"
    assert [(b["code"], b["subject"]["detail"]) for b in document["blockers"]] == [
        (code, detail)
    ]


@pytest.mark.parametrize(
    ("operation", "length", "admitted"),
    [
        ("union distinct", 128, True),
        ("intersect distinct", 127, True),
        ("intersect distinct", 128, False),
        ("intersect all", 128, False),
        ("except distinct", 128, False),
        ("except all", 128, False),
    ],
)
def test_mysql_compares_no_texts_past_a_varchar_in_intersect_and_except(
    tmp_path, operation, length, admitted
):
    """MySQL can end these with error 1037 where a row of the set holds a TEXT."""
    document = mysql_text(
        tmp_path,
        "replace(text, text, text)",
        length,
        "one",
        "\ntable two:\n    from rows\n    select item = replace(text, text, text)\n"
        f"\ntable result:\n    {operation} one, two\n",
    )
    assert document["status"] == ("VERIFIED" if admitted else "BLOCKED")
    assert [
        (b["code"], b["subject"]["detail"]) for b in document.get("blockers", ())
    ] == ([] if admitted else [("PIE-B1003", "set_text_width_limit_exceeded")])


@pytest.mark.parametrize("operation", ["union all", "union distinct", "except all"])
@pytest.mark.parametrize(
    ("other", "varchar"),
    [
        ("varchar", True),
        ("char", True),
        ('concat("x", "y")', True),
        ("substr(replace(long, long, long), 1, 5)", True),
        ('"x"', False),
        ("text", False),
    ],
)
def test_a_mysql_union_takes_a_long_text_beside_a_short_one_that_is_no_varchar(
    tmp_path, operation, other, varchar
):
    """The storage decides, not the length: each other text here is short."""
    columns = {
        "long": probe.text_column("my_varchar", length=250, most=250),
        "varchar": probe.text_column("my_varchar", length=8),
        "char": probe.text_column("my_char", length=8),
        "text": probe.text_column("my_text", length=65535),
    }
    _, data = probe.temporal_case(
        tmp_path,
        "mysql",
        f"    {operation} one, two\n\n"
        "table one:\n    from rows\n    select item = replace(long, long, long)\n\n"
        f"table two:\n    from rows\n    select item = {other}\n",
        fields=[(name, "Text", False) for name in columns],
        representations=columns,
    )
    document = json.loads(data)
    refusal = []
    if varchar:
        refusal = [("PIE-B1002", "set_column_storage_mismatch")]
    elif operation == "except all":
        refusal = [("PIE-B1003", "set_text_width_limit_exceeded")]
    assert [
        (b["code"], b["subject"]["detail"]) for b in document.get("blockers", ())
    ] == refusal
    assert document["status"] == ("BLOCKED" if refusal else "VERIFIED")


def test_a_mysql_concat_past_its_packet_is_refused(tmp_path):
    document = mysql_text(tmp_path, "concat(replace(text, text, text), text)", 4096)
    assert [(b["code"], b["subject"]["detail"]) for b in document["blockers"]] == [
        ("PIE-B1003", "call_signature_not_admitted")
    ]


@pytest.mark.parametrize(
    ("value", "width"),
    [
        ('replace(text, "a", "bc")', 128),
        ("replace(text, text, text)", 4096),
        ('replace(text, "ab", "c")', None),
        ('replace(text, "a", "")', None),
    ],
)
def test_a_mysql_replace_that_can_grow_is_typed_by_its_bound(tmp_path, value, width):
    """MySQL types REPLACE too short where a character becomes several, and
    cuts the value in a stored table."""
    _, data = emit(
        tmp_path, "mysql", f"table result:\n    from rows\n    select item = {value}\n"
    )
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    assert document["sql"].count("CAST(REPLACE(") == (width is not None)
    if width is not None:
        close = f" AS CHAR({width}) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
        assert document["sql"].count(close) == 1


def grown(levels, by="text"):
    """`text` with ``levels`` nested `replace` calls, each by ``by``."""
    return "replace(" * levels + "text" + f", text, {by})" * levels


@pytest.mark.parametrize(
    "value",
    [
        # Each call multiplies the bound of 64 by 64, and by 268,435,454.
        grown(20),
        grown(21),
        grown(40),
        grown(5, 'lpad(text, id, "0")'),
        f"concat({grown(20)}, {grown(20)})",
    ],
)
def test_a_postgres_text_bound_past_every_integer_stands(tmp_path, value):
    """PostgreSQL fails a text of more than 1 GB itself, so the bound of a nested
    `replace` stops at the largest one that the document holds."""
    _, data = emit(
        tmp_path,
        "postgres",
        f"table wide:\n    from rows\n    select:\n        id\n        w = {value}\n"
        "\ntable both:\n    union all wide, wide\n"
        "\ntable result:\n    from both\n    select:\n        w\n"
        '        before = lag(w, 1, "none") window(order by id)\n',
    )
    # The reader takes no guarded `lpad`.
    read = json.loads if "lpad" in value else emission_public.decode_public
    document = read(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    w, before = [c["representation"]["domain"] for c in document["columns"]]
    assert w == before
    assert w["max_characters"] == (64**21 if value == grown(20) else 2**127 - 1)


def test_a_window_default_past_every_integer_is_refused(tmp_path):
    for target in TARGETS:
        for default in (2**63, 2**127, 10**60):
            body = (
                "table result:\n    from rows\n"
                f"    select item = lag(id, 1, {default}) window(order by id)\n"
            )
            _, data = emit(tmp_path / f"{target}{default}", target, body)
            assert [
                (b["code"], b["subject"]["detail"])
                for b in json.loads(data)["blockers"]
            ] == [("PIE-B1002", "window_default_out_of_range")]


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_mysql_writes_an_int_as_a_text_of_twenty_characters(tmp_path, policy):
    _, data = emit(
        tmp_path,
        "mysql",
        'query result:\n    from rows\n    where Text(id) != "0"\n'
        "    select item = Text(id), size = len(Text(id))\n",
        policy,
    )
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    cast = " AS CHAR(20) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
    assert document["sql"].count(cast) == 3
    item, size = [c["representation"] for c in document["columns"]]
    assert item == {
        "storage": {"kind": "my_varchar", "length": 20},
        "nullable": False,
        "domain": {
            "kind": "text",
            "max_characters": 20,
            "encoding": "utf8mb4",
            "collation": "utf8mb4_0900_bin",
            "padding": "NO PAD",
        },
    }
    assert size["domain"] == {"kind": "int_range", "min": "0", "max": "20"}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("value", "form"),
    [
        ("coalesce(d2, d)", {"postgres": "COALESCE(", "mysql": "COALESCE("}),
        (
            "nullif(d, d2)",
            {"postgres": "NULLIF(", "mysql": "CAST(CAST(NULLIF("},
        ),
        ("d if id > 0 else d2", {"postgres": "CASE WHEN", "mysql": "CASE WHEN"}),
        ("max(d, d2)", {"postgres": "CASE WHEN", "mysql": "CASE WHEN"}),
        ("min(d, d2)", {"postgres": "CASE WHEN", "mysql": "CASE WHEN"}),
    ],
)
def test_two_dates_make_one_date(tmp_path, target, value, form):
    """MySQL types NULLIF of two Dates as a text; the cast gives the Date."""
    body = f"    from rows\n    where ({value}) >= d\n    select item = {value}\n"
    _, data = probe.temporal_case(tmp_path, target, body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert document["sql"].count(form[target]) >= 2
    if value.startswith("nullif") and target == "mysql":
        assert document["sql"].count(") AS CHAR) AS DATE)") == 2
    (column,) = document["columns"]
    assert column["representation"] == {
        "storage": {"kind": "pg_date" if target == "postgres" else "my_date"},
        "nullable": not value.startswith("coalesce"),
        "domain": {"kind": "date"},
    }


def test_a_postgres_lpad_width_past_int4_is_guarded(tmp_path):
    """The width of a `bigint` is cast only where the server can pad to it;
    another one above the text's length fails by name."""
    body = 'query result:\n    from rows\n    select item = lpad({}, id, "0")\n'
    _, data = emit(tmp_path, "postgres", body.format("text"))
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    text, width = '"s0"."text `""é"', '"s0"."order.id"'
    assert (
        f"(CASE WHEN length({text}) >= {width} THEN {text} ELSE lpad({text}, "
        f"CASE WHEN {width} BETWEEN 0 AND 268435454"
        f" THEN CAST({width} AS pg_catalog.int4)"
        f" WHEN length({text}) < {width} THEN CAST('Pietto lpad result limit"
        " exceeded: the width is above 268435454 characters; use a smaller"
        f" width' || left({text}, CAST({width} * 0 AS pg_catalog.int4))"
        " AS pg_catalog.int4) END, "
    ) in document["sql"]
    (column,) = document["columns"]
    assert column["representation"]["domain"]["max_characters"] == 268435454


def test_a_nested_postgres_lpad_writes_its_failure_once(tmp_path):
    body = "query result:\n    from rows\n    select item = {}\n"
    value = 'lpad(lpad(text, id, "0"), id, "1")'
    _, data = emit(tmp_path, "postgres", body.format(value))
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert document["sql"].count("Pietto lpad result limit") == 2


@pytest.mark.parametrize(
    ("width", "admitted"),
    [("2147483647", True), ("id if id < 5 else 5", True), ("-3000000000", False)],
)
def test_a_postgres_lpad_needs_a_width_of_int4(tmp_path, width, admitted):
    body = f'query result:\n    from rows\n    select item = lpad(text, {width}, "0")\n'
    _, data = emit(tmp_path, "postgres", body)
    document = json.loads(data)
    assert document["status"] == ("VERIFIED" if admitted else "BLOCKED")
    if not admitted:
        assert [
            (b["code"], b["subject"]["detail"]) for b in document.get("blockers", [])
        ] == [("PIE-B1002", "lpad_width_out_of_range")]


RANKED_BODY = """query ranked:
    from rows
    select:
        id
        f = cume_dist() window(order by id)
query result:
    from ranked
    where f * 2.0 > 0.5
    select:
        id
        g = {}
"""


@pytest.mark.parametrize(
    "value", ["f * 2.0", "f + f", "1.0 - f", "-f", "f / 2.0", "f % 2.0", "f / f"]
)
@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_postgres_computes_over_a_window_distribution(tmp_path, value, policy):
    _, data = emit(tmp_path, "postgres", RANKED_BODY.format(value), policy)
    # The replay has no PostgreSQL remainder.
    read = json.loads if "%" in value else emission_public.decode_public
    document = read(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    domain = document["columns"][1]["representation"]["domain"]
    assert domain == probe.FINITE_FLOAT


ADD_MONTHS_BODY = """    from rows
    select:
        later = add_months(d, 1)
        moved = add_months(d2, id)
        stamped = add_months(date_of(ts), -1)
"""


@pytest.mark.parametrize(
    ("target", "call", "failure", "storage"),
    (
        (
            "postgres",
            "make_interval(years => 8000, months => CASE WHEN ",
            "CAST((SELECT 'Pietto Date out of range: ",
            "pg_date",
        ),
        (
            "mysql",
            "DATE_ADD(DATE_SUB(DATE_SUB(",
            "INTERVAL 9223372036854775801 + (DATEDIFF(DATE_SUB(",
            "my_date",
        ),
    ),
)
def test_project_sql_guards_the_months_from_literals_and_fields(
    tmp_path, target, call, failure, storage
):
    _, dated = probe.temporal_case(tmp_path, target, ADD_MONTHS_BODY)
    result = json.loads(dated)
    assert result["status"] == "VERIFIED"
    assert result["sql"].count(call) == result["sql"].count(failure) == 3
    for column in result["columns"]:
        assert column["representation"]["storage"] == {"kind": storage}


@pytest.mark.parametrize(("target", "quote"), (("postgres", '"'), ("mysql", "`")))
def test_nested_project_month_shifts_read_their_date_once(tmp_path, target, quote):
    nested = "add_months(" * 12 + "d" + ", 1)" * 12
    _, dated = probe.temporal_case(
        tmp_path, target, f"    from rows\n    select r = {nested}\n"
    )
    result = json.loads(dated)
    assert result["status"] == "VERIFIED"
    assert result["sql"].count(f"{quote}d{quote}") == 1


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_mysql_calendar_calls_keep_each_operand_once(tmp_path, policy):
    body = """    from rows
    select:
        yr = date_trunc("year", d)
        mo = date_trunc("month", d2)
        dy = date_trunc("day", d)
        start = date_trunc("year", ts)
        mid = date_trunc("month", ts)
        midnight = date_trunc("day", ts)
        hr = date_trunc("hour", ts2)
        mn = date_trunc("minute", ts2)
        nested = date_trunc("day", date_trunc("minute", ts))
"""
    protocol = dict(key="parameter_protocol", scope="statement", value="mysql_prepared")
    _, data = probe.temporal_case(
        tmp_path,
        "mysql",
        body,
        policy,
        environment=(protocol,) if policy == "bind_safe_literals" else (),
    )
    result = json.loads(data)
    assert result["status"] == "VERIFIED"
    sql = result["sql"]
    assert sql.count("DATE_FORMAT(") == 10
    assert sql.count(" AS DATE) END") == 3
    assert sql.count(" AS DATETIME(6)) END") == 7
    # The unit is structural, including under the bind-safe policy.
    assert sql.count("CASE CAST(X'") == 10 and "?" not in sql
    assert [column["representation"]["nullable"] for column in result["columns"]] == [
        False,
        True,
        False,
        False,
        False,
        False,
        True,
        True,
        False,
    ]


def _value_sql(tmp_path, body, world="rows"):
    """The SQL of output ``v``, the item after ``n`` and the last one of
    ``body``'s query."""
    _, data = probe.lpad_now_world(tmp_path, world, "mysql", body)
    document = json.loads(data)
    assert document["status"] == "VERIFIED"
    return document["sql"].rpartition(" AS `n`, ")[2]


@pytest.mark.parametrize(
    "value,sql",
    [
        ("count() + 1", "(`t1`.`c2` + CAST(1 AS SIGNED))"),
        ("-max(id)", "(CAST(0 AS SIGNED) - `t1`.`c2`)"),
        ("max(id) * 2", "(`t1`.`c2` * CAST(2 AS SIGNED))"),
        (
            "max(id) % count()",
            "CASE WHEN `t1`.`c3` = 0 AND `t1`.`c2` IS NOT NULL"
            " THEN CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED)"
            " ELSE (`t1`.`c2` % `t1`.`c3`) END",
        ),
    ],
)
def test_a_mysql_value_over_aggregates_reads_their_columns(tmp_path, value, sql):
    """D77.29 R09: MySQL computes the value over the grouped columns."""
    body = f"""query result:
    from rows
    group by text
    select:
        text
        n = count()
        v = {value}
"""
    assert _value_sql(tmp_path, body) == f"{sql} AS `v` FROM `p0` AS `t1`"


@pytest.mark.parametrize(
    "aggregates,value,world",
    [
        (("max(id)",), "{0} * 2", "rows"),
        (("max(id)", "min(id)"), "{0} * {1}", "rows"),
        (("max(id)", "count()"), "{0} % {1}", "rows"),
        (("max(id)",), "{0} % 0", "rows"),
        (("max(id)", "min(id)"), "nullif({0}, {1} + 1)", "rows"),
        (("count(id * 100)", "count()"), "{0} - {1}", "rows"),
        (("max(id * 2)",), "{0} + 1", "rows"),
        (("avg(id)",), "coalesce({0}, 0.0)", "rows"),
        (("stddev(ratio)",), "coalesce({0}, 0.0)", "rows"),
        (("max(money)",), "round({0}, 1)", "rows"),
        (("max(d)",), "add_months({0}, 1)", "temporal"),
        (("min(d)",), "add_months({0}, -11989)", "temporal"),
        ((), "lower(text)", "rows"),
        ((), "upper(text)", "rows"),
        ((), 'matches(text, "a.b")', "rows"),
        (("count_distinct(lower(text))",), "{0} + 1", "rows"),
    ],
)
def test_a_mysql_value_over_aggregates_is_a_second_querys(
    tmp_path, aggregates, value, world
):
    """V5-4: a value over aggregates has no rule of its own. A second query
    over the aggregates computes it by the same SQL, so a function that
    answers by its target does so in both forms."""
    key = "u" if world == "temporal" else "text"
    one = f"""query result:
    from rows
    group by {key}
    select:
        {key}
        n = count()
        v = {value.format(*aggregates)}
"""
    names = [f"a{index}" for index, _ in enumerate(aggregates)]
    items = "".join(
        f"        {name} = {item}\n" for name, item in zip(names, aggregates)
    )
    two = f"""table parts:
    from rows
    group by {key}
    select:
        {key}
        n = count()
{items}
query result:
    from parts
    select:
        {key}
        n
        v = {value.format(*names)}
"""
    composed = _value_sql(tmp_path / "one", one, world)
    direct = _value_sql(tmp_path / "two", two, world)
    assert composed.endswith(" AS `v` FROM `p0` AS `t1`")
    assert composed == direct.replace("`p1` AS `s1`", "`p0` AS `t1`").replace(
        "`s1`.", "`t1`."
    )


# Each body exercises the same operand and result rules in a different clause.
LPAD_NOW_CASES = probe.LPAD_NOW_CASES
LPAD_NOW_REFUSAL_BLOCKERS = {
    "order_names_the_item": [("order", 13, 5, 13, 15, "selected_plan", 0)],
}
# The PostgreSQL refusals of the same bodies (every other one is VERIFIED).
LPAD_NOW_REFUSAL_POSTGRES = {
    "grouped_without_aggregate": [
        ("PIE-B1003", "semantic_check_failed"),
        ("PIE-B1003", "output_evidence_missing"),
        ("PIE-B1003", "group_by_evidence_missing"),
    ],
    "order_names_the_item": [("PIE-B1003", "order_by_evidence_missing")],
    "having_ungrouped": [
        ("PIE-B1003", "semantic_check_failed"),
        ("PIE-B1003", "output_evidence_missing"),
        ("PIE-B1003", "group_test_evidence_missing"),
    ],
    "global_aggregate": [
        ("PIE-B1003", "semantic_check_failed"),
        ("PIE-B1003", "output_evidence_missing"),
    ],
    "global_aggregate_window": [
        ("PIE-B1003", "semantic_check_failed"),
        ("PIE-B1003", "output_evidence_missing"),
    ],
    "grouped_window": [
        ("PIE-B1003", "semantic_check_failed"),
        ("PIE-B1003", "output_evidence_missing"),
        ("PIE-B1003", "group_by_evidence_missing"),
    ],
}
# Diagnostics both families report at check (code, line, column).
LPAD_NOW_REFUSAL_DIAGNOSTICS = {
    "grouped_without_aggregate": [("PIE-S2319", 13, 13)],
    "having_ungrouped": [("PIE-S2323", 13, 5)],
    "global_aggregate": [("PIE-S2312", 11, 13)],
    "global_aggregate_window": [("PIE-S2312", 11, 13)],
    "grouped_window": [("PIE-S2319", 14, 13)],
}
_RERUN = (
    "Run check --project and resolve the declaration diagnostics or missing "
    "planning prerequisite, then emit again. Keep a still-unsupported "
    "declaration in check/plan rather than fabricating plan evidence."
)
# Each PIE-B1003 blocker's detail, reason and suggestion.
_LPAD_NOW_BLOCKERS = {
    "order": (
        "order_by_evidence_missing",
        "UNSUPPORTED_RULE",
        "without GROUP BY, order by an input field or a `let` name, of a type that "
        "orders; a value that reads a relation by `scalar`, `exists` or `in`, which no "
        "such `let` takes, is selected in an earlier query and ordered by its column",
    ),
    "unsuccessful": ("semantic_check_failed", "UNSUPPORTED_RULE", _RERUN),
    "unavailable": ("output_evidence_missing", "UNSUPPORTED_RULE", _RERUN),
    "group": ("group_by_evidence_missing", "UNSUPPORTED_RULE", _RERUN),
    "satisfying": ("group_test_evidence_missing", "UNSUPPORTED_RULE", _RERUN),
}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("name", LPAD_NOW_CASES)
def test_project_lpad_and_now_keep_other_blockers(tmp_path, name, target):
    """Check the remaining blockers and each successful emission."""
    world, policy, body = LPAD_NOW_CASES[name]
    _, data = probe.lpad_now_world(tmp_path, world, target, body, policy)
    document = json.loads(data)
    assert [
        (item["code"], item["location"]["line"], item["location"]["column"])
        for item in document["diagnostics"]
    ] == LPAD_NOW_REFUSAL_DIAGNOSTICS.get(name, [])
    if name in LPAD_NOW_REFUSAL_DIAGNOSTICS:
        # The public route stops at the semantic error: no emission, no blocker.
        assert (document["status"], document["blockers"]) == ("BLOCKED", [])
        return
    if target == "mysql" and name == "width_field":
        expected = [("PIE-B1002", "lpad_width_out_of_range")]
    else:
        expected = LPAD_NOW_REFUSAL_POSTGRES.get(name, [])
    if target == "postgres" or name == "width_field":
        assert document["status"] == ("BLOCKED" if expected else "VERIFIED")
        assert [
            (item["code"], item["subject"]["detail"])
            for item in document.get("blockers", [])
        ] == expected
        return
    if name not in LPAD_NOW_REFUSAL_BLOCKERS:
        assert document["status"] == "VERIFIED"
        if "now()" in body:
            assert "UTC_TIMESTAMP(6)" in document["sql"]
        if "lpad(" in body:
            assert "LPAD(" in document["sql"]
        assert document["sql"]
        return
    assert document["status"] == "BLOCKED" and "sql" not in document
    assert document["blockers"] == [
        {
            "code": "PIE-B1003",
            "location": {
                "column": column,
                "end_column": end_column,
                "end_line": end_line,
                "line": line,
                "path": "main.pietto",
            },
            "reason": _LPAD_NOW_BLOCKERS[key][1],
            "related": [],
            "subject": {
                "detail": _LPAD_NOW_BLOCKERS[key][0],
                "reference": {"kind": kind, "position": at},
            },
            "suggestion": _LPAD_NOW_BLOCKERS[key][2],
        }
        for key, line, column, end_line, end_column, kind, at in (
            LPAD_NOW_REFUSAL_BLOCKERS[name]
        )
    ]


# A computed width whose bound MySQL's smallest packet may not hold, and the end of
# the form that checks it.
_WIDE = "sign(id) * 300"
_PAD_GUARD = (
    " IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED) + CAST(6 AS SIGNED) END) END"
)


def _pad_document(tmp_path, item, target="mysql"):
    """The emission of one selected `p`, verified or refused."""
    _, data = emit(
        tmp_path, target, f"query result:\n    from rows\n    select p = {item}\n"
    )
    return json.loads(data)


def _pad_item(tmp_path, item, target="mysql"):
    """The verified emission of one selected `p` and the SQL of its value."""
    document = _pad_document(tmp_path, item, target)
    assert document["status"] == "VERIFIED", document
    rest = document["sql"].split("*/ " if target == "mysql" else "SELECT ", 1)[1]
    return document, rest.split(" AS `p` FROM " if target == "mysql" else ' AS "p"')[0]


def test_mysql_project_lpad_computes_its_text_and_width_once(tmp_path):
    column = '`s0`.`text ``"é`'
    zero = "CAST(X'30' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
    lower, five = _replaced("LOWER", column, LONGER_LOWER), "CAST(5 AS SIGNED)"
    _, text = _pad_item(tmp_path / "text", 'lpad(lower(text), 5, "0")')
    assert text == (
        f"(SELECT CASE WHEN CHAR_LENGTH(`pad`.`text`) >= {five} THEN `pad`.`text` "
        f"ELSE LPAD(`pad`.`text`, {five}, {zero}) END FROM (SELECT {lower} AS `text`) AS `pad`)"
    )
    _, both = _pad_item(tmp_path / "both", f'lpad(lower(text), {_WIDE}, "0")')
    _, width = _pad_item(tmp_path / "width", f'lpad(text, {_WIDE}, "0")')
    computed = width.removeprefix(
        f"(SELECT CASE WHEN CHAR_LENGTH({column}) >= `pad`.`width` THEN {column} "
        f"ELSE COALESCE(LPAD({column}, `pad`.`width`, {zero}), CASE WHEN {column} "
        f"IS NOT NULL AND `pad`.`width`{_PAD_GUARD} FROM (SELECT "
    ).removesuffix(" AS `width`) AS `pad`)")
    assert "`pad`" not in computed and computed.count("300") == 1
    assert both == (
        "(SELECT CASE WHEN CHAR_LENGTH(`pad`.`text`) >= `pad`.`width` THEN `pad`.`text` "
        f"ELSE COALESCE(LPAD(`pad`.`text`, `pad`.`width`, {zero}), CASE WHEN `pad`.`text` "
        f"IS NOT NULL AND `pad`.`width`{_PAD_GUARD} "
        f"FROM (SELECT {lower} AS `text`, {computed} AS `width`) AS `pad`)"
    )


@pytest.mark.parametrize(
    ("width", "characters"),
    [("-3", 64), ("0", 64), ("256", 256), ("5 if id > 1 else 256", 256)]
    + [("257", 257), ("16383", 16383), ("16384", 16384), (_WIDE, 300)]
    + [("2147483647", 2147483647), ("300 if id > 1 else 5", 300)],
)
def test_mysql_project_lpad_checks_a_text_that_may_pass_the_packet(
    tmp_path, width, characters
):
    # LPAD() is NULL past max_allowed_packet, whose least value holds 256
    # characters: a wider call fails there, and its requirement says so.
    guarded = characters > 256
    for target in TARGETS:
        document, sql = _pad_item(
            tmp_path / target, f'lpad(text, {width}, "é")', target
        )
        checked = [
            item["evidence"][1:]
            for item in document["requirements"]
            if {"callable": "lpad", "namespace": "callable"} in item["evidence"]
        ]
        (column,) = document["columns"]
        text = column["representation"]
        assert text["domain"]["max_characters"] == characters
        if target == "mysql":
            assert sql.count("CAST(6 AS SIGNED)") == guarded
            assert checked == [
                [{"limit_exceeded": "target_checked_text_packet"}] if guarded else []
            ]
            assert text["storage"] == (
                {"kind": "my_varchar", "length": characters}
                if characters <= 16383
                else {"kind": "my_utf8mb4_text"}
            )
        else:
            assert checked == [[]]


@pytest.mark.parametrize(
    ("item", "refusal"),
    [
        ("coalesce({}, text)", None),
        ("nullif({}, text)", None),
        ("{} if id > 1 else text", None),
        ("trim({})", None),
        ("substr({}, 2, 3)", None),
        ("upper(substr({}, 1, 40))", None),
        ("len({})", None),
        ("{} == text", None),
        ('starts_with({}, "0")', None),
        ("lower({})", ("PIE-B1004", "text_case_result_bound_missing")),
        ("upper({})", ("PIE-B1004", "text_case_result_bound_missing")),
        (
            'replace({}, "0", "1")',
            ("PIE-B1002", "text_replace_result_out_of_range"),
        ),
        ("concat({}, text)", ("PIE-B1003", "call_signature_not_admitted")),
    ],
)
def test_mysql_project_reads_a_text_wider_than_a_varchar(tmp_path, item, refusal):
    # A route checks the last four against the server's packet by the bound of
    # their result, which this text passes; a narrower one reads it by substr().
    for width, expected in ((16384, None), (16777216, None), (16777217, refusal)):
        document = _pad_document(
            tmp_path / str(width), item.format(f'lpad(text, {width}, "0")')
        )
        if item.startswith("concat") and width > 16384:
            expected = refusal  # 64 characters more
        assert [
            (blocker["code"], blocker["subject"]["detail"])
            for blocker in document.get("blockers", [])
        ] == ([expected] if expected else []), width


def test_mysql_project_case_of_a_wide_lpad_names_two_ways(tmp_path):
    def padded(text):
        return f'lpad({text}, sign(id) * 20_000_000, "0")'

    for function in ("lower", "upper"):
        document = _pad_document(tmp_path / function, f"{function}({padded('text')})")
        (blocker,) = document["blockers"]
        assert blocker["subject"]["detail"] == "text_case_result_bound_missing"
        assert blocker["suggestion"].endswith(
            'Cut a longer one first, such as `upper(substr(lpad(code, width, "0"), 1, 100))`,'
            ' or pad the changed text: `lpad(upper(code), width, "0")`.'
        )
        for way in (
            f"{function}(substr({padded('text')}, 1, 100))",
            padded(f"{function}(text)"),
        ):
            _pad_item(tmp_path / function / str(len(way)), way)


# One character more than the case functions of a MySQL route take.
_PAST_CASE = 'lpad(text, 16777217, "0")'


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("body", "refused"),
    [
        (f"    select p = upper(coalesce({_PAST_CASE}, low))\n", True),
        (f"    select p = lower({_PAST_CASE} if id > 1 else low)\n", True),
        (f"    let v = coalesce(low, {_PAST_CASE})\n    select p = upper(v)\n", True),
        (
            f"    let v = coalesce(low, {_PAST_CASE})\n"
            "    select p = upper(trim(coalesce(text, v)))\n",
            True,
        ),
        ("    select p = upper(coalesce(text, low))\n", False),
        (f"    select p = upper(nullif(low, {_PAST_CASE}))\n", False),
        (f"    select p = coalesce({_PAST_CASE}, low)\n", False),
    ],
)
def test_a_binding_beside_a_wide_text_leaves_the_width_that_is_proven(
    tmp_path, target, body, refused
):
    """A width that waits for a binding is at least the one that its other operands have
    already: `mysql_rows` can run no such `upper`, whatever it binds."""
    item = probe.parameterized_fixture(
        target, f"query result(low: Text):\n    from rows\n{body}"
    )
    _, data = probe.compile_case(tmp_path, item["source"], item["contract"])
    document = json.loads(data)
    refused = refused and target == "mysql"
    assert document["status"] == ("BLOCKED" if refused else "VERIFIED"), document
    assert [
        (blocker["code"], blocker["subject"]["detail"])
        for blocker in document.get("blockers", [])
    ] == [("PIE-B1004", "text_case_result_bound_missing")] * refused


def test_mysql_project_nested_lpad_grows_by_one_table_a_level(tmp_path):
    # Every level reads the text below it from one derived table: two SELECTs a
    # level, up to the 64 that a MySQL statement nests here.
    def nested(levels):
        item = "lpad(" * levels + "text" + ', 5, "0")' * levels
        return tmp_path / str(levels), item

    lengths = [len(_pad_item(*nested(levels))[1]) for levels in (2, 3, 4)]
    assert lengths[1] - lengths[0] == lengths[2] - lengths[1]
    assert _pad_item(*nested(32))[1].count("AS `pad`") == 31
    document = _pad_document(*nested(33))
    assert [
        (blocker["code"], blocker["subject"]["detail"])
        for blocker in document.get("blockers", [])
    ] == [("PIE-B1007", "select_nesting_limit_exceeded")]


_PADDED = f'lpad(lower(text), {_WIDE}, "0")'
_LPAD_CLAUSES = {
    "where": f'    from rows\n    where {_PADDED} != "x"\n    select id\n',
    "where_in": f'    from rows\n    where {_PADDED} in ("x", "y")\n    select id\n',
    "order": f"    from rows\n    let p = {_PADDED}\n    select id, p\n"
    "    order by p desc, id\n    limit 5\n",
    "group": f"    from rows\n    let p = {_PADDED}\n    group by p\n"
    "    select p, n = count()\n",
    "distinct": f"    from rows\n    select distinct:\n        p = {_PADDED}\n",
    "window": f"    from rows\n    let p = {_PADDED}\n    select:\n        id\n"
    "        n = row_number() window(partition by p order by id)\n"
    "        m = row_number() window(order by p, id)\n",
    "qualify": f"    from rows\n    select:\n        id\n        p = {_PADDED}\n"
    "    qualify row_number() window(order by id) < 5\n",
    "join": "    let r = rows\n    from rows\n    left join r on r.id == rows.id\n"
    '    select p = lpad(lower(r.text), sign(rows.id) * 300, "0")\n',
    "on": "    let r = rows\n    from rows\n    left join r on r.id == rows.id "
    f"and r.text == {_PADDED.replace('text', 'rows.text').replace('(id', '(r.id')}\n"
    "    select id = rows.id, other = r.id\n",
    "any": '    from rows\n    where any(lpad(lower(r.text), 3, "0") == rows.text '
    "for r in rows)\n    select id\n",
    "scalar": "    let m:\n        capture rows\n        from inner\n"
    f"        where inner.id == rows.id\n        select p = {_PADDED}\n"
    "    from rows\n    select id, p = scalar m.p\n",
}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
@pytest.mark.parametrize("name", _LPAD_CLAUSES)
def test_lpad_of_computed_operands_stands_in_every_clause(
    tmp_path, name, policy, target
):
    before = (
        "table inner:\n    from rows\n    select id, text\n\n"
        if name == "scalar"
        else ""
    )
    body = f"{before}query result:\n{_LPAD_CLAUSES[name]}"
    _, data = emit(tmp_path, target, body, policy)
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document
    assert (" AS `pad`)" in document["sql"]) == (target == "mysql")
    _verify_execution_replay(tmp_path, target, "query", policy)


def public_blockers(data):
    document = emission_public.decode_public(data)
    return [
        (
            item["code"],
            item["subject"]["detail"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in document["blockers"]
    ]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
def test_bool_equality_and_null_safe_comparison_keep_distinct_nullability(
    tmp_path, target, policy
):
    _, data = emit(
        tmp_path,
        target,
        "table result:\n    from rows\n    where flag == True\n"
        "    select eq = flag == flag, ne = flag != False, safe = same_value(flag, flag)\n",
        policy,
    )
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc["blockers"]
    assert [c["representation"]["nullable"] for c in doc["columns"]] == [
        "unknown",
        "unknown",
        False,
    ]
    assert ("IS NOT DISTINCT FROM" if target == "postgres" else "<=>") in doc["sql"]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
def test_project_boolean_order_and_one_null_bound_replay(tmp_path, target, policy):
    _, data = emit(
        tmp_path,
        target,
        "table result:\n    from rows\n"
        "    select lo = None <= id <= 1, hi = 1 <= id <= None, "
        "inside = False <= flag <= True, lt = flag < True, le = flag <= False, "
        "gt = flag > False, ge = flag >= True\n",
        policy,
    )
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    assert doc["sql"].count(" BETWEEN ") == 3
    _verify_execution_replay(tmp_path, target, "table", policy)


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
def test_a_let_that_is_one_any_emits_in_both_spellings(tmp_path, target, policy):
    """The plan reads the type of a `let` by identity. One that is a whole
    `any(...)` had another type record than its `any(...)`: the written test was
    refused, and the relationship call gave a plan that its own check refused."""
    statements = []
    for spelling, value in (
        ("written", "any(other.id == rows.id and other.id > 1 for other in rows)"),
        ("called", "any(Later(other, rows) for other in rows)"),
    ):
        _, data = emit(
            tmp_path / spelling,
            target,
            f"""relationship Later(left: Row, right: Row):
    left.id == right.id and left.id > 1

query result:
    from rows
    let found = {value}
    let again = found
    where found or id == 0
    select:
        id
        again
        missing = not found
""",
            policy,
        )
        document = json.loads(data)
        assert document["status"] == "VERIFIED", document
        assert [column["nullable"] for column in document["columns"]] == [False] * 3
        assert emission_public.decode_public(data) == document
        _verify_execution_replay(tmp_path / spelling, target, "query", policy)
        statements.append(document["sql"])
    assert statements[0] == statements[1]
    assert statements[0].count("EXISTS (") == 1


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
def test_select_distinct_orders_by_a_let_that_is_one_any(tmp_path, target, policy):
    """DISTINCT named the `let` by the test that its relationship call becomes,
    and ORDER BY by the call, so the plan's own check refused the plan."""
    statements = []
    for spelling, value in (
        ("written", "any(other.id > 1 for other in rows)"),
        ("called", "any(Late(other) for other in rows)"),
    ):
        _, data = emit(
            tmp_path / spelling,
            target,
            "relationship Late(row: Row): row.id > 1\n\n"
            f"query result:\n    from rows\n    let found = {value}\n"
            "    select distinct found\n    order by found\n",
            policy,
        )
        document = json.loads(data)
        assert document["status"] == "VERIFIED", document
        assert emission_public.decode_public(data) == document
        _verify_execution_replay(tmp_path / spelling, target, "query", policy)
        statements.append(document["sql"])
    assert statements[0] == statements[1]
    select = f"SELECT {MYSQL_HINT} DISTINCT" if target == "mysql" else "SELECT DISTINCT"
    assert select in statements[0] and "ORDER BY" in statements[0]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "body",
    [
        "    where Late(rows)\n    select:\n        id\n"
        "        place = row_number() window(order by id + 1)\n",
        "    select id\n    qualify row_number() window(order by id + 1) == 1\n",
    ],
)
def test_a_computed_window_key_stands_beside_a_relationship(tmp_path, target, body):
    """The key becomes a private `let` that stands behind the clause that reads
    it; the binding of relationship calls expected the authored order."""
    _, data = emit(
        tmp_path,
        target,
        "relationship Late(row: Row): row.id > 1\n\n"
        f"query result:\n    from rows\n{body}",
    )
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document
    assert "ROW_NUMBER() OVER (ORDER BY" in document["sql"]
    assert emission_public.decode_public(data) == document
    _verify_execution_replay(tmp_path, target, "query", "preserve_literals")


@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
def test_postgres_text_range_keeps_its_lower_collation_in_parentheses(tmp_path, policy):
    """PostgreSQL reads the lower bound of a BETWEEN as a b_expr, so a COLLATE there
    is a syntax error unless it stands in parentheses."""
    item = probe.parameterized_fixture(
        "postgres",
        "query result(low: Text):\n    from rows\n    select:\n"
        '        literal = "a" <= text <= "b"\n'
        "        header = low <= text <= low\n"
        "        column = text <= text <= low\n"
        '        call = lower("A") <= text <= low\n',
        policy,
    )
    _, data = probe.compile_case(tmp_path, item["source"], item["contract"], policy)
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    lower = [part.split(" AND ")[0] for part in doc["sql"].split(" BETWEEN ")[1:]]
    assert [text.startswith("(CAST(") for text in lower] == [True, True, False, False]
    assert all(text.endswith('COLLATE "C")') for text in lower if "CAST(" in text)
    assert emission_public.decode_public(data) == doc
    _verify_execution_replay(tmp_path, "postgres", "query", policy)


@pytest.mark.parametrize("expression", ["None <= id <= None", "False <= id <= True"])
def test_project_between_requires_a_matching_typed_bound(tmp_path, expression):
    _, data = emit(
        tmp_path,
        "postgres",
        f"table result:\n    from rows\n    select ok = {expression}\n",
    )
    document = json.loads(data)
    assert [d["code"] for d in document["diagnostics"]] == ["PIE-S2105"]
    assert "sql" not in document


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_matches_uses_each_engines_native_regular_expression(tmp_path, target, policy):
    body = """query result:
    from rows
    where matches(text, "é|中")
    select:
        id
        found = matches(text, "^a")
"""
    _, data = emit(tmp_path, target, body, policy)
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    sql = doc["sql"]
    if target == "postgres":
        assert sql.count(" ~ ") == 2
    else:
        assert sql.count("REGEXP_LIKE(") == sql.count(", 'c')") == 2
    assert doc["columns"][1]["logical_type"]["name"] == "Bool"
    assert doc["columns"][1]["nullable"] == "unknown"
    assert emission_public.decode_public(data) == doc
    _verify_execution_replay(tmp_path, target, "query", policy)


def opaque_columns(target, body, binary, document):
    case = probe.parameterized_fixture(
        target, body, "preserve_literals", protocol=False
    )
    source = (
        "shape Row:\n    id: Int\n    bin1: Bytes | None\n    bin2: Bytes | None\n"
        "    doc: Json | None\nsource rows:"
        + case["source"].split("source rows:", 1)[1]
    )
    contract = json.loads(case["contract"])
    fields = contract["sources"][0]["fields"]
    del fields[1:]
    for name, domain, kind in (
        ("bin1", "bytes", binary),
        ("bin2", "bytes", binary),
        ("doc", "json", document),
    ):
        storage = {"kind": kind}
        if kind == "my_varbinary":
            storage["length"] = 16
        fields.append(
            dict(
                column=name,
                name=name,
                ordinal=len(fields),
                representation=dict(
                    storage=storage, domain={"kind": domain}, nullable=True
                ),
            )
        )
    return source, contract


@pytest.mark.parametrize(
    ("target", "binary", "document"),
    [
        ("postgres", "pg_bytea", "pg_json"),
        ("postgres", "pg_bytea", "pg_jsonb"),
        ("mysql", "my_blob", "my_json"),
        ("mysql", "my_varbinary", "my_json"),
    ],
)
def test_binary_and_json_keep_distinct_domains_through_replay(
    tmp_path, target, binary, document
):
    source, contract = opaque_columns(
        target,
        "table result:\n    from rows\n"
        "    select bin1, doc, a = doc is None, b = bin1 is not None, "
        "eq = bin1 == bin2, ne = bin1 != bin2\n",
        binary,
        document,
    )
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    fields = doc["columns"]
    assert [field["logical_type"]["name"] for field in fields] == [
        "Bytes",
        "Json",
        "Bool",
        "Bool",
        "Bool",
        "Bool",
    ]
    assert [field["representation"]["storage"]["kind"] for field in fields[:2]] == [
        binary,
        document,
    ]
    assert [field["representation"]["domain"] for field in fields[:2]] == [
        {"kind": "bytes"},
        {"kind": "json"},
    ]
    _verify_execution_replay(tmp_path, target, "table")


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "expression",
    ["doc == doc", "bin1 < bin2", 'bin1 == "x"', "count_distinct(doc)"],
)
def test_no_json_comparison_or_implicit_binary_conversion(tmp_path, target, expression):
    source, contract = opaque_columns(
        target,
        f"table result:\n    from rows\n    select x = {expression}\n",
        "pg_bytea" if target == "postgres" else "my_blob",
        "pg_jsonb" if target == "postgres" else "my_json",
    )
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    result = json.loads(data)
    assert result["status"] == "BLOCKED" and "sql" not in result
    assert result.get("diagnostics") or result.get("blockers")


@pytest.mark.parametrize(
    ("field", "part", "invalid"),
    [
        (1, "domain", {"kind": "json"}),
        (3, "storage", {"kind": "my_blob"}),
        (1, "storage", {"kind": "pg_bytea"}),
        (1, "storage", {"kind": "my_varbinary", "length": 65536}),
        (1, "storage", {"kind": "my_varbinary", "length": True}),
    ],
)
def test_opaque_fields_require_matching_target_and_representation(
    tmp_path, field, part, invalid
):
    source, contract = opaque_columns(
        "mysql",
        "table result:\n    from rows\n    select bin1, doc\n",
        "my_blob",
        "my_json",
    )
    contract["sources"][0]["fields"][field]["representation"][part] = invalid
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    result = json.loads(data)
    assert result["status"] in {"BLOCKED", "INPUT_REJECTED"}
    assert "sql" not in result


@pytest.mark.parametrize("target", TARGETS)
def test_matches_binds_text_and_pattern_as_values(tmp_path, target):
    body = """query result(value: Text, pattern: Text):
    from rows
    select id, found = matches(value, pattern)
"""
    item = probe.parameterized_fixture(target, body)
    _, data = probe.compile_case(tmp_path, item["source"], item["contract"])
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    assert [use["server_index"] for use in doc["parameter_uses"]] == [1, 2]
    if target == "postgres":
        assert "$1" in doc["sql"] and "$2" in doc["sql"] and " ~ " in doc["sql"]
    else:
        assert doc["sql"].count("?") == 2 and "REGEXP_LIKE(" in doc["sql"]
    assert emission_public.decode_public(data) == doc
    _verify_execution_replay(tmp_path, target, "query")


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("body", "code"),
    [
        (
            """query result:
    from rows
    select:
        id
        prev = lag(id, 1, -9223372036854775808) window(order by id)
""",
            "PIE-S2104",
        ),
        (
            """query result:
    from rows
    select id

query other:
    values(id: Int):
        +(-9223372036854775808)
""",
            "PIE-S2363",
        ),
    ],
)
def test_signed_minimum_keeps_project_errors(tmp_path, target, body, code):
    _, data = emit(tmp_path, target, body)
    document = json.loads(data)
    assert document["status"] == "BLOCKED"
    assert "sql" not in document
    assert [d["code"] for d in document["diagnostics"]] == [code]
    assert not document["blockers"]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("definition", "expression", "valid"),
    [
        ("identity(x: Int) -> Int: return x", "identity(-9223372036854775808)", True),
        ("identity(x: Int) -> Int: return x", "-identity(9223372036854775808)", False),
        ("negate(x: Int) -> Int: return -x", "negate(9223372036854775808)", False),
        ("magnitude() -> Int: return 9223372036854775808", "-magnitude()", False),
    ],
)
def test_signed_minimum_requires_a_direct_minus_before_inlining(
    tmp_path, target, definition, expression, valid
):
    body = f"""def {definition}

query result:
    from rows
    select id, n = {expression}
"""
    _, data = emit(tmp_path, target, body)
    document = json.loads(data)
    if valid:
        assert document["status"] == "VERIFIED"
        assert "CAST(-9223372036854775808 AS " in document["sql"]
    else:
        assert document["status"] == "BLOCKED"
        assert "sql" not in document
        assert [b["code"] for b in document["blockers"]] == ["PIE-B1002"]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("body", "key"),
    [
        (
            'query result:\n    from rows\n    let e = same_value(text, "a")\n'
            "    group by e\n    select e, n = count()\n",
            "GROUP BY",
        ),
        (
            "query result:\n    from rows\n"
            '    select distinct:\n        e = same_value(text, "a")\n',
            "DISTINCT",
        ),
        (
            'table one:\n    from rows\n    select e = same_value(text, "a")\n\n'
            "table two:\n    union all one, one\n\n"
            "query result:\n    from two\n    group by e\n    select e, n = count()\n",
            "GROUP BY",
        ),
    ],
    ids=("group", "distinct", "earlier"),
)
def test_a_same_value_is_a_group_key_and_a_distinct_column(tmp_path, target, body, key):
    document = json.loads(emit(tmp_path, target, body)[1])
    assert document["status"] == "VERIFIED"
    assert {"postgres": "IS NOT DISTINCT FROM", "mysql": "<=>"}[target] in document[
        "sql"
    ]
    assert key in document["sql"]
