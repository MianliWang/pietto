"""Closed project-SQL witnesses for the adopted scalar expression surface."""

import json
import re
import sqlite3
from contextlib import closing
from pathlib import Path

import _pietto_sql_check_project as check_project
import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
import _pietto_sql_emission_state as emission_state
import pytest
from _pietto_sql_emission_document import MYSQL_HINT
from pietto.compiler import compile_sql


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


@pytest.mark.parametrize(
    ("keys", "extra", "protected"),
    [
        ("zone, 100 / id", "", True),
        ("100 / id", "", False),
        ("zone, 100 / id", ", n = count() window(partition by 100 / id)", False),
    ],
)
def test_mysql_only_filters_whole_partitions_before_dividing(
    tmp_path, keys, extra, protected
):
    body = f"""query named:
    from rows
    select id, area = id, zone = id

query ranked:
    from named
    select id, area, rate = 100 / id, size = count() window(partition by {keys}){extra}

query result:
    from ranked
    where area > 0 and rate > 1
    select id, size{", n" if extra else ""}
"""
    _, data = emit(tmp_path, "mysql", body)
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document
    before, after = document["sql"].split("COUNT(*) OVER", 1)
    assert (" WHERE " in before) == protected
    assert " WHERE " in after
    assert (
        _verify_execution_replay(tmp_path, "mysql", "query", "preserve_literals").slots
        == ()
    )


@pytest.mark.parametrize(
    ("key", "test", "before"),
    [
        ("id", "300 / id > 4", " = 0 THEN TRUE ELSE "),
        ("id", "300 / (id + 1) > 4", " > 9223372036854775806 OR "),
        (
            "id",
            "id * 2 < 100",
            " NOT BETWEEN -4611686018427387904 AND 4611686018427387903 ",
        ),
        ("id", "not (id > 50 or rate < 0)", "NOT ("),
        ("id", "(rate if id < 50 else 0) > 1", " < CAST(50 AS SIGNED)"),
        ("id", "(rate if id < 50 else 2) > 1", None),
        ("id == 1", "fine and rate > 1", " IN ("),
        ("id == 2", "fine and rate > 1", None),
    ],
)
def test_mysql_reader_can_leave_out_only_complete_partitions(
    tmp_path, key, test, before
):
    body = f"""query ranked:
    from rows
    select:
        id
        rate = 100 / id
        fine = id in (1)
        size = count() window(partition by {key}, 100 / id)

query result:
    from ranked
    where {test}
    select id, size
"""
    for policy in ("preserve_literals", "bind_safe_literals"):
        _, data = emit(tmp_path, "mysql", body, policy)
        document = json.loads(data)
        assert document["status"] == "VERIFIED", document
        first, last = document["sql"].split("COUNT(*) OVER", 1)
        if before is None or policy == "bind_safe_literals":
            assert " WHERE " not in first
        else:
            assert before in first.split(" WHERE ", 1)[1]
        assert " WHERE " in last
        replayed = _verify_execution_replay(tmp_path, "mysql", "query", policy)
        assert len(replayed.slots) == document["sql"].count("?")


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize("test", ("id is not None", "id == n", "n > 1"))
@pytest.mark.parametrize("read", ["", "size", "place"])
def test_mysql_tests_groups_below_a_window_that_nothing_reads(
    tmp_path, policy, test, read
):
    """The SQL leaves such a window out, so a test of any key or count can stand before a product
    that can fail. Below a window that it writes, only one of a partition can."""
    body = f"""query ranked:
    from rows
    group by id
    select:
        id
        n = count()
        twice = count() * 2
        size = count() window(partition by id)
        place = rank() window(order by count())

query result:
    from ranked
    where {test}
    select id, twice{read and f", {read}"}
"""
    _, data = emit(tmp_path, "mysql", body, policy)
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document
    fixed = policy == "preserve_literals" or "1" not in test
    copied = {"": fixed, "size": test == "id is not None", "place": False}[read]
    assert document["sql"].count(" OVER ") == bool(read)
    assert document["sql"].count(" WHERE ") == 1 + copied
    replayed = _verify_execution_replay(tmp_path, "mysql", "query", policy)
    assert len(replayed.slots) == document["sql"].count("?")


@pytest.mark.parametrize(
    "target,extra",
    (
        ("mysql", "place = rank() window(order by id)"),
        ("postgres", "place = rank() window(order by id)"),
        ("postgres", "others = collect mine"),
    ),
)
def test_a_filter_of_a_stored_statement_passes_what_nothing_reads(
    tmp_path, target, extra
):
    """The server stores a relation for its size, so the filter also stands before a quotient below
    it. The SQL has no window and no list that nothing reads, and neither is in the way."""
    lets = "".join(f"    let v{n + 1} = v{n} + v{n}\n" for n in range(12))
    mine = (
        "    let mine:\n        capture grown\n        from rows\n"
        "        where rows.id == grown.id\n        select other = rows.id\n"
        "        order by rows.id\n        limit 1\n"
    )
    body = (
        f"query grown:\n    from rows\n    let v0 = 100 / id\n{lets}"
        "    select id, v0, v = v12\n"
        f"query marked:\n{mine if 'mine' in extra else ''}    from grown\n"
        f"    select:\n        id\n        v0\n        v\n        {extra}\n"
        "query result:\n    from marked\n    where id != 0 and v != 7\n    select id, v0\n"
    )
    _, data = emit(tmp_path, target, body)
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    # PostgreSQL estimates a repeated test twice, so its SQL has the copy alone.
    *_, first, last = document["sql"].split(" WHERE ")
    assert "<> CAST(0 " in first and ("<> CAST(0 " in last) == (target == "mysql")
    assert " OVER " not in document["sql"] and "LATERAL" not in document["sql"]
    _verify_execution_replay(tmp_path, target, "query")


def test_mysql_tests_a_key_before_a_value_of_its_group_and_again_before_a_later_one(
    tmp_path,
):
    """The product of a group's count can fail, and so can the quotient over it, in a statement for
    which MySQL stores a relation. The filter has a copy before each."""
    lets = "".join(f"    let v{n + 1} = v{n} + v{n}\n" for n in range(12))
    body = (
        "query counted:\n    from rows\n    group by id\n    select id, n = count() * 2\n"
        f"query grown:\n    from counted\n    let v0 = 100 / n\n{lets}"
        "    select id, v = v12\n"
        "query result:\n    from grown\n    where id != 3 and v != 7\n    select id, v\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert document["sql"].count("<> CAST(3 ") == 3
    assert " LIMIT 18446744073709551615" in document["sql"]
    _verify_execution_replay(tmp_path, "mysql", "query")


@pytest.mark.parametrize("local", [True, False])
def test_mysql_only_the_inner_partition_test_moves_out_of_any(tmp_path, local):
    bound = "r.id < 50" if local else "rows.id < 50"
    body = f"""query ranked:
    from rows
    select id, rate = 100 / id, size = count() window(partition by id, 100 / id)

query result:
    from rows
    where any(r.id == rows.id and {bound} and r.size > 0 for r in ranked)
    select id
"""
    _, data = emit(tmp_path, "mysql", body)
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document
    first, last = document["sql"].split("COUNT(*) OVER", 1)
    assert (" WHERE " in first) == local
    assert "EXISTS" in last
    _verify_execution_replay(tmp_path, "mysql", "query")


@pytest.mark.parametrize(
    ("value", "width", "wide"),
    [
        ("id * 2", 64, True),
        ("2 * id", 64, True),
        ("id * 3", 64, False),
        ("id * 2", 32, False),
        ("id * 4294967296", 32, True),
    ],
)
def test_mysql_keeps_the_minimum_int_product(tmp_path, value, width, wide):
    """Only opposite signed powers of two can multiply to the least Int."""
    item = probe.parameterized_fixture(
        "mysql", f"query result:\n    from rows\n    select v = {value}\n"
    )
    contract = json.loads(item["contract"])
    key = contract["sources"][0]["fields"][0]["representation"]
    key["storage"]["kind"] = "my_bigint" if width == 64 else "my_int"
    key["domain"].update(min=str(-(1 << (width - 1))), max=str((1 << (width - 1)) - 1))
    _, data = probe.compile_case(tmp_path, item["source"], probe.encoded(contract))
    doc = emission_public.decode_public(data)
    assert doc["status"] == "VERIFIED"
    assert (" AS DECIMAL(65, 0)) * " in doc["sql"]) == wide
    assert (" DIV 1)" in doc["sql"]) == wide
    _verify_execution_replay(tmp_path, "mysql", "query")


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
def test_the_abs_of_none_is_a_decimal(tmp_path, target):
    """A database gives the abs of a bare NULL in binary64, and then the value beside it."""
    body = """query result:
    from rows
    select id, a = coalesce(abs(None), money), b = money if id > 0 else abs(None)
"""
    _, data = emit(tmp_path, target, body)
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document
    absent = {
        "postgres": "abs(CAST(NULL AS pg_catalog.numeric))",
        "mysql": "ABS(CAST(NULL AS DECIMAL))",
    }[target]
    assert document["sql"].count(absent) == 2
    _verify_execution_replay(tmp_path, target, "query")


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("value", "carrier"),
    [
        ("1", "SIGNED)"),
        ("money", "DECIMAL)"),
        ("Float(1)", "DOUBLE)"),
        ("True", "SIGNED)"),
        ('"a"', "CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"),
    ],
)
def test_a_nullif_of_none_has_the_type_of_its_second_value(
    tmp_path, target, value, carrier
):
    """MySQL types a NULLIF as its first value: it computes with a bare NULL in binary64, and gives
    it no collation."""
    body = f"""query result:
    from rows
    select id, a = nullif(None, {value})
"""
    _, data = emit(tmp_path, target, body)
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document
    first = "NULL" if target == "postgres" else f"CAST(NULL AS {carrier}"
    assert f"NULLIF({first}, " in document["sql"]
    # The replay proves no range from a None.
    if carrier != "SIGNED)":
        _verify_execution_replay(tmp_path, target, "query")


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("value", "product"),
    [
        ("round(avg(money) + max(id), 2)", "CAST({} AS DECIMAL(19, 0)) * "),
        ("round(max(id) - avg(money), 1)", "CAST({} AS DECIMAL(19, 0)) * "),
        (
            'round(avg(money), -12, "floor")',
            "(CAST(JSON_VALUE({}, _utf8mb4'$[1]' RETURNING SIGNED ERROR ON ERROR)"
            " AS DECIMAL(19, 0)) * 1000000000000)",
        ),
        (
            'round(max(id) - avg(money), -9, "ceiling")',
            "CAST({} AS DECIMAL(19, 0)) * JSON_VALUE(",
        ),
        ('round(avg(money), -2, "floor")', " ERROR ON ERROR) * 100)"),
    ],
)
def test_what_multiplies_the_count_of_an_average_is_a_decimal(
    tmp_path, target, value, product
):
    """Their product as two integers left 64 bits. PostgreSQL carries the count as a numeric."""
    _, data = emit(
        tmp_path, target, f"query result:\n    from rows\n    select v = {value}\n"
    )
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document
    parts = product.split("{}")
    if target == "mysql":
        assert re.search(r"`t1`\.`c\d`".join(map(re.escape, parts)), document["sql"])
    _verify_execution_replay(tmp_path, target, "query")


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
        assert {b["suggestion"] for b in doc["blockers"]} == {
            "This target has no rule for this aggregate function: use one that the language page "
            "lists for it, or emit the query for another target."
        }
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
        """string_agg("t1"."c7", CAST(',' AS pg_catalog.text) """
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
    # An Int beside a Decimal gives its digits to the type, so none is bound.
    assert result["fixed_values"] == result["parameter_uses"] == []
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
    # Each output reads a column that may be None.
    assert [field["nullable"] for field in fields] == [True] * 8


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
    returning = f"_utf8mb4'$' RETURNING DECIMAL({product},{scale}) ERROR ON ERROR)"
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
def test_a_mysql_decimal_meets_an_int_parameter_and_a_literal(
    tmp_path, policy, digits, precisions
):
    """An Int parameter has 19 digits; a literal has the ones it writes, and beside a
    Decimal each policy writes it. Neither stands twice where the result may pass its type."""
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
    assert result["sql"].count("CAST(? AS SIGNED)") == 2
    assert result["sql"].count("12") == 1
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
    assert sql.count("CAST(3.5e0 AS DOUBLE)") == 5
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
    source = source.replace("round(ratio)", "round(Float(1.5))")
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
    "id * ratio",
    "ratio - (id + 1)",
    "ratio / id",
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
    blocks = re.findall(r"^```pietto PIE.*?^```", section, re.S | re.M)
    examples = [re.search(r"^query \w+(.*)```", block, re.S | re.M) for block in blocks]
    assert len(examples) == 2
    for number, example in enumerate(examples):
        assert example is not None
        rest = example[1]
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
    two = "table two:\n    from rows\n    select id, ratio, s = Float(2.0)\n\n"
    head = f"{OTHER}{two}query result:\n"
    body = JOIN_ON.format("left").format("other", written.format(operator))
    refused = _refusal(tmp_path, "written", head + body, BIND)
    assert refused is not None
    assert refused[0] == PARAMETER_OPERAND
    assert (
        "A literal can also be a column of a table, as `s = Float(2.0)`" in refused[1]
    )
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
        ("Float(2.0) if id in ids else 1.0", SELECTED),
        ("Float(2.0) if any(e.id > rows.id for e in other) else 1.0", SELECTED),
        ("scalar top.h", CAPTURED),
        ("Float(2.0) if exists top else 1.0", CAPTURED),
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
def test_a_mysql_float_guard_repeats_the_read_of_a_stored_scalar(
    tmp_path, operator, relation
):
    """The guard reads its operand three or four times, and MySQL keeps such a relation in
    one temporary table: a read of its name selects all its rows. MySQL merges the SELECT list
    of a grouped relation, which reads the groups once in the text for all of its reads."""
    read = "scalar tops.h" if "ratio" in relation else "Float(scalar tops.h)"
    body = (
        f"table tops:\n    from rows\n{relation}\nquery result:\n    from rows\n"
        f"    select id, r = ratio {operator} {read}\n"
    )
    document = emission_public.decode_public(emit(tmp_path, "mysql", body)[1])
    assert document["status"] == "VERIFIED", document["blockers"]
    named = document["sql"].count("(SELECT * FROM ")
    assert named == 1 if "group by" in relation else named >= 3


@pytest.mark.parametrize("operator", ("*", "/"))
def test_a_mysql_float_guard_that_reads_an_intersect_names_the_output(
    tmp_path, operator
):
    """MySQL merges `r` into each copy of the guard's operand, and each of them would read
    MySQL's own INTERSECT."""
    head = (
        "table seen:\n    from rows\n    select id\n"
        "table common:\n    intersect distinct seen, seen\n"
        "table most:\n    from rows\n    group by id\n    select id, h = max(ratio)\n"
        "table r:\n    from most\n    where id == 1 and id in common\n    select h\n"
    )
    query = f"query result:\n    from {{}}\n    select id, v = ratio {operator} {{}}\n"
    refused = _refusal(tmp_path, "written", head + query.format("rows", "scalar r.h"))
    assert refused is not None
    assert refused[0] == "relation_read_limit_exceeded"
    assert "`select id, price, rate = scalar r.h`" in refused[1]
    way = "table w:\n    from rows\n    select id, ratio, rate = scalar r.h\n"
    assert _refusal(tmp_path, "way", head + way + query.format("w", "rate")) is None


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
            None,
            None,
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
    relation with `capture` lines each branch holds the operation. A `scalar` of a relation
    that MySQL computes once for all its reads needs neither."""
    head = f"{OTHER}query result(z: Float):\n{relation}"
    body = f"    from rows\n    select id, r = {written.format(operator)}\n"
    refused = _refusal(tmp_path, "written", head + body, BIND)
    if detail is None:
        assert refused is None
        return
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
    assert "A relation `let` can hold it in place of the table" in refused[1]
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
            assert unknown["message"] == (
                "Unknown QUALIFY reference: part; select the windows in a `let` block, and "
                "write this test in the `where` of the query that reads it"
            )
        else:
            assert named["status"] == "VERIFIED"
        for name, body, source in (
            ("qualify", qualify.format("", "$.part", one), "t"),
            ("order", order, "rows"),
            ("capture", capture, "t"),
        ):
            assert document(name, target, body, source)["status"] == "VERIFIED", name


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("value", "output", "place"),
    [
        ("n", "", "a `let` block"),
        ("any(m.id > rows.id for m in rows)", "", "an earlier query"),
        ("any(m.id > rows.id for m in rows)", "shown = late, ", "an earlier query"),
        # A `let` block stands in no query with an `any(...)`, and no table reads `n`.
        ("any(m.id == n for m in rows)", "", "an earlier query"),
    ],
    ids=["parameter", "any", "output", "both"],
)
def test_the_way_past_a_let_that_qualify_does_not_read_is_emitted(
    tmp_path, target, value, output, place
):
    """The message of each such `let` names a program that Pietto accepts."""
    header = "(n: Int)" if value == "n" or "== n" in value else ""
    policy = "bind_safe_literals" if header else "preserve_literals"
    name = "shown" if output else "late"
    test = f"r < {name}" if value == "n" else f"{name} and r < 9"
    windows = "from rows\n{0}select id, {1}r = row_number() window(order by id)\n"

    def document(directory, body):
        (tmp_path / directory).mkdir()
        return json.loads(emit(tmp_path / directory, target, body, policy)[1])

    query = windows.format(f"    let late = {value}\n    ", output)
    refused = document(
        "refused", f"query result{header}:\n    {query}    qualify {test}\n"
    )
    assert [found["message"] for found in refused["diagnostics"]] == [
        f"Unknown QUALIFY reference: {name}; select the windows in {place}, and write "
        "this test in the `where` of the query that reads it"
    ]
    block = "`let`" in place
    pad = " " * 8 if block else " " * 4
    first = f"{pad}{windows.format(pad, '')}"
    head = f"query result{header}:\n"
    head = f"{head}    let e:\n{first}" if block else f"table e:\n{first}{head}"
    value = value.replace("rows.id", "e.id")
    test = test.replace("shown", "late")
    way = f"{head}    from e\n    let late = {value}\n    where {test}\n    select id, r\n"
    assert document("way", way)["status"] == "VERIFIED"


@pytest.mark.parametrize("place", ["where", "window", "named"])
def test_the_way_past_a_let_where_the_windows_need_a_parameter(tmp_path, place):
    """No earlier query has the parameter, so it holds the value of the `let` alone."""

    def document(directory, body):
        (tmp_path / directory).mkdir()
        directory = tmp_path / directory
        return json.loads(emit(directory, "postgres", body, "bind_safe_literals")[1])

    where = "    where id > n\n" if place == "where" else ""
    order = "" if place == "where" else "max(id, n), "
    window = f"window(order by {order}id)"
    named = f"    let over = {window}\n" if place == "named" else ""
    over = "window over" if named else window
    rest = f"{named}{where}    select id, r = row_number() {over}\n    qualify late and r < 9\n"
    for name, value, way in [
        (
            "own",
            "any(m.id > rows.id for m in rows)",
            "; select the value of this `let` in an earlier query, and read its column",
        ),
        ("both", "any(m.id == n for m in rows)", ""),
    ]:
        query = f"query result(n: Int):\n    from rows\n    let late = {value}\n{rest}"
        (refused,) = document(name, query)["diagnostics"]
        assert refused["message"] == f"Unknown QUALIFY reference: late{way}"
    table = "table e:\n    from rows\n    select id, late = any(m.id > rows.id for m in rows)\n"
    way = document("way", f"{table}query result(n: Int):\n    from e\n{rest}")
    assert way["status"] == "VERIFIED"


# Relations that a query reads by `scalar`, `exists` or `in`, each read as a Float and
# the check's refusal of it in a row `let`.
_RELATION_READS = "table big:\n    from rows\n    select most = max(ratio)\n"
_RELATION_READS += "table some:\n    from rows\n    where ratio > 1.0\n    select id\n"
_READS = {
    "scalar": ("scalar big.most", "PIE-S2348"),
    "exists": ("Float(1.0) if exists some else 2.0", "PIE-S2349"),
    "in": ("Float(1.0) if id in some else 2.0", "PIE-S2350"),
    "not in": ("Float(1.0) if id not in some else 2.0", "PIE-S2350"),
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
def test_a_key_that_names_a_computed_output_emits(tmp_path, target, joined, read):
    """A `let` takes no relation read, so there the output's name is the only key."""
    value, code = _READS[read] if read else ("lower(rows.text)", None)
    value = value.replace("if id", "if rows.id")
    join = "    let o = rows\n    left join o on o.id == rows.id\n" if joined else ""
    query = f"query result:\n    from rows\n{join}{{}}"

    def document(name, body):
        directory = tmp_path / name
        directory.mkdir()
        return json.loads(emit(directory, target, _RELATION_READS + body)[1])

    select = f"    select k = rows.id, out = {value}\n    order by out, k\n"
    assert document("output", query.format(select))["status"] == "VERIFIED"
    named = f"    let v = {value}\n    select k = rows.id, out = v\n    order by v\n"
    named = document("let", query.format(named))
    if code is None:
        assert named["status"] == "VERIFIED"
    else:
        assert named["diagnostics"][0]["code"] == code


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


@pytest.mark.parametrize("tests", [1, 2, 3, 4])
def test_mysql_stores_a_relation_for_the_size_of_the_guards_above_it(tmp_path, tests):
    """The guards alone make the statement too large for one SELECT, and none is left once MySQL
    stores the JOIN. The verifier asks no other reason for that LIMIT."""
    values = "".join(
        f" and 100 / (coalesce(o.c, 0) * {factor}) > 0"
        for factor in range(2, 2 + tests)
    )
    body = (
        "query f:\n    from rows\n    where id != 3\n    select n = id, c = 100 / id, e = 7 / id\n"
        "query g:\n    union all f, f\n"
        "query result:\n    from rows\n    let o = g\n    left join o on o.c > 0\n"
        f"    where o.e > 1{values}\n    select rows.id, e = o.e\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = json.loads(data)
    assert document["status"] == "VERIFIED"
    assert (" LIMIT 18446744073709551615" in document["sql"]) is (tests > 2)


@pytest.mark.parametrize(
    ("kinds", "rows"),
    [(("my_varchar", "my_char"), False), (("my_char", "my_varchar"), True)],
)
def test_mysql_looks_an_extreme_up_beside_a_char_of_another_table(
    tmp_path, kinds, rows
):
    """The contract also binds `rhs`, which the statement does not read."""
    body = (
        "query result:\n    from lhs\n    where key == 7\n    select high = max(id)\n"
    )
    item = probe.labelled_join_witness("mysql", body)
    contract = json.loads(item["contract"])
    for source, kind in zip(contract["sources"], kinds, strict=True):
        source["fields"][2]["representation"]["storage"] = {"kind": kind, "length": 64}
    _, data = probe.compile_case(tmp_path, item["source"], json.dumps(contract))
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert ("MAX(COALESCE(" in document["sql"]) == rows


@pytest.mark.parametrize("steps", [1, 2, 3, 4])
def test_mysql_stores_a_relation_for_an_equality_that_is_then_shorter(tmp_path, steps):
    """MySQL needs three tests for two computed Floats, and one once it stores their relation. So
    without its LIMIT the statement is far smaller than the one that needed it."""
    body = "query t0:\n    from rows\n    select id, v = Float(id), w = nullif(Float(id), Float(7))\n"
    for n in range(1, steps + 1):
        body += f"query t{n}:\n    from t{n - 1}\n    select id, v = min(v, w), w = max(w, v)\n"
    body += (
        f"query result:\n    from rows\n    let t = t{steps}\n"
        "    inner join t on t.id == rows.id and t.v == t.w\n"
        "    select rows.id, x = t.v\n    order by rows.id\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert (" LIMIT 18446744073709551615" in document["sql"]) is (steps > 1)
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
        # `id` has the value of the key `c`, by which MySQL knows it.
        (f"{WINDOW}rank() window(partition by c order by id)\n", 0, 1),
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
    # The SQL leaves out a window that no reader shows.
    shown = "id, n" if stored.startswith(WINDOW) else "id"
    for where, tested, guarded in (
        ("flag", "v", value),
        ("flag", "c / id", of_columns),
        ("id != 0", "v", 0),
        ("id != 0", "c / id", 0),
    ):
        body = (
            f"query g:\n    from rows\n    where {where}\n    select {values}\n"
            f"{stored}query result:\n    from h\n    where {tested} > 5\n"
            f"    select {shown}\n"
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


ZERO, MORE = "(n = 0)", "(n > 0)"
LEFT_OUT = f"CASE WHEN {ZERO} THEN NULL ELSE v END"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("lets", "output", "value"),
    [
        ("", "0 if n == 0 else v", LEFT_OUT),
        ("", "v if n != 0 else None", "CASE WHEN (n <> 0) THEN v END"),
        ("    let w = v + v\n", "0 if n == 0 else w", LEFT_OUT),
        ("    let zero = n == 0\n", "0 if zero else v", LEFT_OUT),
        (
            "",
            "0 if n == 0 else (v if n > 0 else 7)",
            f"CASE WHEN {ZERO} THEN NULL ELSE CASE WHEN {MORE} THEN v END END",
        ),
        (
            "",
            "(0 if n == 0 else v) + (v if n > 0 else 7)",
            f"CASE WHEN CASE WHEN {ZERO} THEN NULL ELSE TRUE END OR "
            f"CASE WHEN {MORE} THEN TRUE END THEN v END",
        ),
        ("", "(0 if n == 0 else v) + v", "v"),
    ],
)
def test_a_let_that_only_branches_read_stands_under_their_tests(
    tmp_path, target, lets, output, value
):
    """No server is bound to compute a let after the conditional that reads it. A test that is None
    takes the second branch, so the let has a value there."""
    body = (
        f"query result:\n    from rows\n    let n = id % 5\n    let v = id / n\n{lets}"
        f"    select id, r = {output}\n"
    )
    _, data = emit(tmp_path, target, body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED", document
    sql = document["sql"].replace("CAST(0 AS pg_catalog.int8)", "0")
    sql = sql.replace("CAST(0 AS SIGNED)", "0").replace('"', "`")
    stage = sql.split("`p1` AS (SELECT ", 1)[1].split(" FROM `p0`", 1)[0]
    found = re.sub(
        r"`t1`\.`c\d+`(?= (?:=|<>|>) 0\) THEN (?:NULL|TRUE|\(|CASE))", "n", stage
    )
    before, _, after = value.partition("v")
    assert before in found and f"{after} AS " in found, sql
    assert ("NULL ELSE" in found) == ("NULL ELSE" in value), sql
    _verify_execution_replay(tmp_path, target, "query")


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("place", ["test", "let", "filter"])
def test_branch_guard_keeps_the_rows_of_an_any_apart(tmp_path, target, place):
    seen = "any(other.id == rows.id and other.id == 0 for other in rows)"
    later, test = {
        "test": ("", seen),
        "let": (f"    let zero = {seen}\n", "zero"),
        "filter": ("    where any(other.id == rows.id for other in rows)\n", "id == 0"),
    }[place]
    body = (
        "query result:\n    from rows\n    let v = 5 / id\n    let w = v + v\n"
        f"{later}    select id, r = 0 if {test} else w\n"
    )
    _, data = emit(tmp_path, target, body)
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    first = doc["sql"].split(") AS ", 1)[0]
    assert " THEN NULL ELSE " in first, doc["sql"]
    assert ("EXISTS (" in first) == (place != "filter")
    _verify_execution_replay(tmp_path, target, "query")


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("test", ["flag", "id == {}"])
def test_branch_guard_does_not_double_with_the_inner_arms(tmp_path, target, test):
    body = "query result:\n    from rows\n    let v0 = 5 / id\n"
    for i in range(12):
        body += f"    let v{i + 1} = v{i} + 1 if {test.format(i)} else v{i} + 2\n"
    body += "    select r = 0 if id == 0 else v12\n"
    _, data = emit(tmp_path, target, body)
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    first = doc["sql"].split(" FROM ", 1)[0]
    assert " THEN NULL ELSE " in first
    assert " OR " not in first
    _verify_execution_replay(tmp_path, target, "query")


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("limit", ["artifact_bytes", "sql_bytes"])
def test_branch_guard_can_be_left_out_to_fit_the_statement(tmp_path, target, limit):
    body = "query result:\n    from rows\n    let v = 5 / id\n    select r = 0 if id == 0 else v\n"
    item = probe.parameterized_fixture(
        target, body, "preserve_literals", protocol=False
    )
    _, full = probe.compile_case(tmp_path / "full", item["source"], item["contract"])
    sql = json.loads(full)["sql"]
    assert " THEN NULL ELSE " in sql.split(" FROM ", 1)[0]
    contract = json.loads(item["contract"])
    size = len(full) if limit == "artifact_bytes" else len(sql.encode())
    contract["environment"].append(
        {"scope": "statement", "key": "resource_limits", "value": {limit: size - 1}}
    )
    _, limited = probe.compile_case(
        tmp_path / "limited", item["source"], json.dumps(contract)
    )
    doc = json.loads(limited)
    assert doc["status"] == "VERIFIED", doc
    assert " THEN NULL ELSE " not in doc["sql"].split(" FROM ", 1)[0]
    assert doc["sql"].partition(" FROM ")[2] == sql.partition(" FROM ")[2]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("relation", [False, True])
def test_branch_guard_keeps_the_outer_test_when_the_inner_reads_the_let(
    tmp_path, target, relation
):
    """The inner test uses the doubled quotient. The outer test alone decides
    whether any step of that chain is needed, including the quotient itself."""
    if relation:
        body = "query p0:\n    from rows\n    select id, v0 = 5 / id\n"
        for i in range(1, 10):
            body += (
                f"query p{i}:\n    from p{i - 1}\n"
                f"    select id, v{i} = v{i - 1} + v{i - 1}\n"
            )
        body += "query result:\n    from p9\n"
    else:
        body = "query result:\n    from rows\n    let v0 = 5 / id\n"
        for i in range(1, 10):
            body += f"    let v{i} = v{i - 1} + v{i - 1}\n"
    body += "    let rate = 100 / v9\n    select r = 0 if id == 0 else (0 if v9 == 0 else rate)\n"
    _, data = emit(tmp_path, target, body)
    # The long chain can use a planning fence. Replay checks those CTEs too.
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    first = doc["sql"].split(" FROM ", 1)[0]
    assert " THEN NULL ELSE " in first, first
    _verify_execution_replay(tmp_path, target, "query")


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("header", "zero", "policy"),
    [
        ("(zero: Int)", "zero", "preserve_literals"),
        ("", "0", "bind_safe_literals"),
    ],
)
def test_branch_guard_keeps_parameter_slots(tmp_path, target, header, zero, policy):
    query = (
        f"query result{header}:\n    from rows\n    let rate = 5 / id\n"
        f"    select r = 1 if id == {zero} else rate\n"
    )
    item = probe.parameterized_fixture(target, query, policy)
    _, data = probe.compile_case(tmp_path, item["source"], item["contract"], policy)
    doc = emission_public.decode_public(data)
    assert doc["status"] == "VERIFIED"
    _verify_execution_replay(tmp_path, target, "query", policy)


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
    assert "(`m1`.`c1` IS NULL OR `m1`.`kept`) AS `kept` FROM" in sql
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
        (
            'date_trunc("week", d)',
            "> d",
            " WHEN 'week' THEN DATE_ADD(DATE '0001-01-01', INTERVAL"
            " TIMESTAMPDIFF(WEEK, DATE '0001-01-01', `t1`.`c1`) WEEK) END",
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
    # The reader takes no `add_months`, no week and no guarded `lpad`.
    read = emission_public.decode_public if value.startswith("m") else json.loads
    document = read(data)
    assert document["status"] == "VERIFIED"
    sql = document["sql"]
    assert sql.count(other) == 2 and re.search(re.escape(other) + " AS `bare[34]`", sql)
    # The test of a guard reads `v`, not its bare column, which has another value.
    assert "`t0`.`kept` IS TRUE AND (`t0`.`c8` " in sql
    zeros = (
        "THEN (CAST(100 AS SIGNED) * 0 + `t3`.`c7` * 0) ELSE (CAST(100 AS SIGNED) * 0"
    )
    assert f"CASE WHEN (`t3`.`bare4` IS NOT NULL) {zeros}" in sql
    _verify_execution_replay(tmp_path, "mysql", "table")
    if read is not json.loads:
        for changed in (other.replace(" * 0", zero) for zero in ("    ", " * 1")):
            text = sql.replace(other, changed, 1)
            with pytest.raises(ValueError, match="a row that is not kept"):
                emission_public.decode_public(probe.encoded({**document, "sql": text}))


@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
@pytest.mark.parametrize(
    "value",
    [
        "add_months(kept.d, months)",
        'date_trunc("month", add_months(kept.d, months))',
        "add_months(add_months(kept.d, months), kept.n)",
    ],
)
def test_mysql_shifts_a_day_by_a_parameter_behind_an_outer_join(
    tmp_path, value, policy
):
    """What stands for the value of a row that the filter removes holds no parameter."""
    fields = (("id", "Int", False), ("d", "Date", False), ("n", "Int", False))
    _, data = probe.temporal_case(
        tmp_path,
        "mysql",
        "    from kept\n    left join rows on rows.id == kept.id\n"
        f"    where {value} >= rows.d or rows.id is None\n    select id = kept.id\n",
        policy,
        fields=fields,
        entry="table kept:\n    from rows\n    where n > id\n    select id, d, n\n"
        "query result(months: Int):",
        environment=(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "mysql_prepared",
            },
        ),
    )
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert " * 0 MONTH)" in document["sql"]
    _verify_execution_replay(tmp_path, "mysql", "query", policy)


TESTS_FIRST = (
    "query g:\n    from rows\n    where id != 0 and 100 / id > 5\n    select n = id\n"
)


@pytest.mark.parametrize(
    ("body", "guarded"),
    [
        # A reader compares the column of the first test with one of another table.
        *(
            (
                f"{TESTS_FIRST}query result:\n    from rows\n"
                f"    {join} join g on g.n == rows.id\n    select id = rows.id\n",
                1,
            )
            for join in ("inner", "left", "right", "full")
        ),
        (
            f"{TESTS_FIRST}query result:\n    from rows\n    where id in g\n    select id\n",
            1,
        ),
        # The ON, the predicate or the relation itself does.
        (
            "query result:\n    from rows\n    let o = rows\n    inner join o on "
            "o.id == rows.id and o.id != 0 and 100 / o.id > 5\n    select id = o.id\n",
            1,
        ),
        (
            "query result:\n    from rows\n    let o = rows\n    left join o on "
            "o.id == rows.id and o.id != 0 and 100 / o.id > 5\n    select id = rows.id\n",
            1,
        ),
        (
            "query result:\n    from rows\n    where any(o.id == rows.id and o.id != 0 "
            "and 100 / o.id > 5 for o in rows)\n    select id\n",
            1,
        ),
        (
            "query result:\n    from rows\n    let o = rows\n    cross join o\n"
            "    where o.id == rows.id and o.id != 0 and 100 / o.id > 5\n    select id = o.id\n",
            1,
        ),
        # The value reads such a column: MySQL can compute it before a test of another.
        (
            "query result:\n    from rows\n    let o = rows\n    inner join o on o.id == rows.id\n"
            "    where len(o.text) < 3 and 100 / o.id > 5\n    select id = o.id\n",
            1,
        ),
        # MySQL finds an equality here too, but not where no `not` makes one.
        *(
            (
                "query result:\n    from rows\n    let o = rows\n    cross join o\n"
                f"    where {test} and o.id != 0 and 100 / o.id > 5\n    select id = o.id\n",
                guarded,
            )
            for test, guarded in (
                ("not (o.id != rows.id)", 1),
                ("not (o.id != rows.id or rows.text is None)", 1),
                ("o.id in (rows.id)", 1),
                ("not (o.id not in (rows.id))", 1),
                ("not not (o.id != rows.id)", 0),
                ("o.id not in (rows.id)", 0),
                ("o.id in (rows.id, 7)", 0),
                # Its parser drops a unary plus, but no other operator.
                ("+o.id == rows.id", 1),
                ("not (rows.id != ++o.id)", 1),
                ("o.id in (+rows.id)", 1),
                ("-o.id == rows.id", 0),
            )
        ),
        # MySQL tests the parts of a `not (... or ...)` one after the other too.
        *(
            (
                "query result:\n    from rows\n    let o = rows\n    inner join o on "
                f"o.id == rows.id and not ({parts})\n    select id = o.id\n",
                guarded,
            )
            for parts, guarded in (
                ("o.id == 0 or 100 / o.id <= 5", 1),
                ("not (o.id != 0 and 100 / o.id > 5)", 1),
                ("100 / o.id <= 5 or o.id == 0", 0),
            )
        ),
        # The tested column equals one of its own table, and that one of another table.
        *(
            (
                "query h:\n    from rows\n    select id, text, n = len(text)\n"
                "query g:\n    from h\n    where id == n and id != 0 and 100 / id > 5\n"
                "    select id, text\n"
                f"query result:\n    from rows\n    {join}\n    select id = rows.id\n",
                guarded,
            )
            for join, guarded in (
                ("inner join g on g.text == rows.text", 1),
                ("cross join g", 0),
            )
        ),
        # MySQL has no other table for the test, or it stands behind the value.
        (f"{TESTS_FIRST}query result:\n    from g\n    select n\n", 0),
        (
            f"{TESTS_FIRST.replace('n = id', 'n = id, id')}query result:\n    from rows\n"
            "    let r = rows\n    cross join g\n    left join r on r.id == rows.id\n"
            "    select id = rows.id, n = g.n\n",
            0,
        ),
        (
            f"{TESTS_FIRST.replace('id != 0 and 100 / id > 5', '100 / id > 5 and id != 0')}"
            "query result:\n    from rows\n    inner join g on g.n == rows.id\n"
            "    select id = rows.id\n",
            0,
        ),
    ],
)
def test_mysql_guards_a_value_behind_a_test_that_can_move(tmp_path, body, guarded):
    """MySQL can test `id != 0` on the other column of `g.n == rows.id`, and then reads the
    table of `g` by the quotient alone (b-oldrows/d/eq.py, 8.4.13.1: error 1690)."""
    assert _guards(tmp_path, body) == guarded


def _guards(tmp_path, body):
    """How many values of a verified project's SQL stand under a guard."""
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    roles = [item["role"] for item in document["ranges"]]
    assert roles.count("kept_open") == roles.count("kept_close")
    _verify_execution_replay(tmp_path, "mysql", "query")
    return roles.count("kept_open")


STORED = "query g:\n    from rows\n    select id, text, n = count() window(partition by id)\n"
GROUPED = "query g:\n    from rows\n    group by id\n    select id, n = count()\n"
COMPUTED = "query g:\n    from rows\n    select id, v = id * 2, w = 100 / (id * 2)\n"


@pytest.mark.parametrize(
    ("body", "guarded"),
    [
        # MySQL pushes the second test into the relation, on whose key it is, and not the first.
        (f"{STORED}query result:\n    from g\n    where n < 3 and 100 / id > 5\n", 1),
        (f"{GROUPED}query result:\n    from g\n    where n < 3 and 100 / id > 5\n", 1),
        (
            f"{STORED}query result:\n    from g\n    where not (n >= 3 or 100 / id <= 5)\n",
            1,
        ),
        (
            f"{STORED}query result:\n    from rows\n"
            "    where any(o.id == rows.id and o.n < 3 and 100 / o.id > 5 for o in g)\n",
            1,
        ),
        # The key has another name than the output, or is computed as that is.
        *(
            (
                f"query h:\n    from rows\n    select v = {v}, m = {m}\n"
                "query g:\n    from h\n    select id = v, n = count() window(partition by m)\n"
                "query result:\n    from g\n    where n < 3 and 100 / id > 5\n",
                guarded,
            )
            for v, m, guarded in (
                ("id", "id", 1),
                ("id * 2", "id * 2", 1),
                ("id", "text", 0),
            )
        ),
        (
            f"{STORED}query h:\n    from g\n    select id, n, w = 100 / id\n"
            "query result:\n    from h\n    where n < 3 and w > 5\n",
            1,
        ),
        (
            "query result:\n    from rows\n    select id, n = count() window(partition by id)\n"
            "    qualify n < 3 and 100 / id > 5\n",
            1,
        ),
        # It puts the 1 in place of `v` in the first test, and drops that.
        *(
            (
                f"{COMPUTED}query result:\n    from g\n    where v != 0 and {test}\n",
                guarded,
            )
            for test, guarded in (
                ("100 / v > 5 and v == 1", 1),
                ("w > 5 and v in (1)", 1),
                ("w > 5 and not (v != 1)", 1),
                ("w > 5 and v == id and id == 1", 1),
                ("w > 5 and same_value(v, 1)", 1),
                ("w > 5 and 1 <= v <= 1", 1),
                ("w > 5 and 1 <= v <= 5", 0),
                ("w > 5 and any(o.id == g.id and g.v == 1 for o in rows)", 1),
                ("w > 5 and v in (1, 2)", 0),
                ("v == 1 and w > 5", 0),
                ("w > 5", 0),
            )
        ),
        (
            f"{COMPUTED}query result:\n    from g\n    where id != 0 and 100 / id > 5 and id == v\n",
            1,
        ),
        # Here MySQL makes the tests in their order.
        (f"{STORED}query result:\n    from g\n    where id != 0 and 100 / id > 5\n", 0),
        (
            "query result:\n    from rows\n    where id != 0 and 100 / id > 5 and id == 1\n",
            0,
        ),
    ],
)
def test_mysql_guards_a_value_whose_test_it_makes_without_an_earlier_one(
    tmp_path, body, guarded
):
    """Error 1690 for a row that the earlier test removes (sweepq3-check2/min4.py, r3k/forms3.py)."""
    has_select = "qualify" in body
    assert (
        _guards(tmp_path, body + ("" if has_select else "    select id\n")) == guarded
    )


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
        "    where g.c / g.b > 5\n    select g.id, g.n, m = h.n\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    assert [item["role"] for item in document["ranges"]].count("kept_key") == 1
    assert len(re.findall(r"PARTITION BY [^()]*`kept`", document["sql"])) == 1
    _verify_execution_replay(tmp_path, "mysql", "query")


def test_mysql_tells_of_no_more_sets_of_tables_than_a_join_can_have(tmp_path):
    """Relations that each join the last one to itself doubled them: eleven took minutes. MySQL
    takes seven."""
    body = "query r0:\n    from rows\n    where flag\n    select id, v = 100 / id\n"
    for i in range(7):
        body += (
            f"query r{i + 1}:\n    from r{i}\n    let o = r{i}\n"
            f"    inner join o on o.id == r{i}.id\n    where r{i}.id > {i}\n"
            f"    select r{i}.id, v = o.v\n"
        )
    body += "query result:\n    from r7\n    where v > 5\n    select id\n"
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
        "query result:\n    from h\n    where c / id > 5\n    select id, n\n"
    )
    _, data = emit(tmp_path, "mysql", body)
    document = json.loads(data)
    assert document["status"] == "VERIFIED"
    (table,) = re.findall(
        r" AS \((SELECT [^()]*.* OVER .*?`p1` AS `s1`\) AS `s1`)\)", document["sql"]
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
    ("value", "named", "text"),
    [
        ("id {} scalar top.m", 2, " DESC LIMIT 1)"),
        ("(scalar top.m) {} id", 2, " DESC LIMIT 1)"),
        ("id {} (7 if id in top else 3)", 2, " DESC LIMIT 1)"),
        ("id {} (id if id in seen else 2)", 2, "SELECT DISTINCT"),
        (
            "id {} (id if any(s.id > rows.id for s in seen) else 2)",
            2,
            "SELECT DISTINCT",
        ),
        # A relation of one row is read by its bare name.
        ("(scalar last.m) {} id", 0, "MAX("),
    ],
)
def test_a_mysql_int_division_reads_each_operand_twice(
    tmp_path, operator, value, named, text
):
    """The guard writes an operand twice, and so reads a relation that MySQL stores
    twice: all its rows by its name, so that MySQL computes it once."""
    value = value.format(operator)
    body = f"{TOP}query result:\n    from rows\n    select id, r = {value}\n"
    _, data = emit(tmp_path, "mysql", body)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert document["sql"].count("(SELECT * FROM ") == named
    assert document["sql"].count(text) == 1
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


@pytest.mark.parametrize("operator", ("/", "%"))
def test_a_mysql_int_division_that_reads_an_intersect_names_the_output(
    tmp_path, operator
):
    """MySQL SQL reads its own INTERSECT once: the refusal says that a guard repeats its
    operands and that an output of another relation is read once."""

    def document(name, first, table, operand):
        body = (
            "query seen:\n    from rows\n    select id\n"
            f"query common:\n    intersect distinct seen, seen\n{first}query result:\n"
            f"    from {table}\n    select id, r = id {operator} ({operand})\n"
        )
        (tmp_path / name).mkdir()
        return json.loads(emit(tmp_path / name, "mysql", body)[1])

    read = "id if id in common else 2"
    (blocker,) = document("inline", "", "rows", read)["blockers"]
    assert blocker["subject"]["detail"] == "relation_read_limit_exceeded"
    assert blocker["suggestion"].endswith(
        " An Int / or % writes each operand twice, and one inside another more often, unless"
        " the SQL holds its divisor as a literal such as 7, which bind-safe binds instead:"
        " select what an operand reads from this relation as an output of another relation,"
        " and use that output in the / or %."
    )
    first = f"query first:\n    from rows\n    select id, m = {read}\n"
    assert document("output", first, "first", "m")["status"] == "VERIFIED"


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
    trimmed, filled = f"TRIM({k})", f"COALESCE({_raised(text)}, {k})"
    if policy == "preserve_literals":
        raised, lowered = f"UPPER({_copied(k)})", f"LOWER({_copied(k)})"
        trimmed, filled = f"UPPER({_copied(trimmed)})", f"UPPER({_copied(filled)})"
    else:
        # Another value of the slot can hold a letter whose pair is longer.
        raised, lowered = _raised(k), _replaced("LOWER", k, LONGER_LOWER)
        trimmed = _replaced("UPPER", trimmed, LONGER_UPPER)
        filled = _replaced("UPPER", filled, LONGER_UPPER)
    assert doc["sql"].rsplit(f") SELECT {MYSQL_HINT} ", 1)[1] == (
        f"({_raised(y)} = {y}) AS `same`, "
        f"{raised} AS `raised`, {lowered} AS `lowered`, "
        f"{trimmed} AS `trimmed`, {filled} AS `filled` "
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
    "operation", ["union all", "union distinct", "intersect distinct", "except all"]
)
@pytest.mark.parametrize(
    "other",
    [
        "varchar",
        "char",
        'concat("x", "y")',
        "substr(replace(long, long, long), 1, 5)",
        '"x"',
        "text",
        "replace(long, long, long)",
    ],
)
def test_a_mysql_set_takes_a_long_text_beside_every_other(tmp_path, operation, other):
    """The column is a TEXT, however MySQL stores the other operand."""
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
    assert document["status"] == "VERIFIED", document.get("blockers")
    storage = document["columns"][0]["representation"]["storage"]
    assert storage["kind"] == "my_utf8mb4_text"
    if "union" not in operation:
        # Its hash table for these sets could end them with error 1037.
        assert "hash_set_operations=off" in document["sql"]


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
        '        before = lag(w, 1, "none") window(order by id, w)\n',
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
    assert sql.count("CASE CAST(_binary'") == 10 and "?" not in sql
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
        (
            "max(id) * 2",
            "(CAST(`t1`.`c2` AS DECIMAL(65, 0)) * CAST(2 AS SIGNED) DIV 1)",
        ),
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
LPAD_NOW_REFUSAL_BLOCKERS = {}
# The PostgreSQL refusals of the same bodies (every other one is VERIFIED).
LPAD_NOW_REFUSAL_POSTGRES = {
    "grouped_without_aggregate": [
        ("PIE-B1003", "semantic_check_failed"),
        ("PIE-B1003", "output_evidence_missing"),
        ("PIE-B1003", "group_by_evidence_missing"),
    ],
    "having_ungrouped": [
        ("PIE-B1003", "semantic_check_failed"),
        ("PIE-B1003", "output_evidence_missing"),
        ("PIE-B1003", "group_test_evidence_missing"),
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
    "grouped_without_aggregate": [("PIE-S2320", 11, 5)],
    "having_ungrouped": [("PIE-S2323", 14, 5)],
    "global_aggregate_window": [("PIE-S2312", 12, 13)],
    "grouped_window": [("PIE-S2320", 11, 5)],
}
_RERUN = (
    "Run check --project and resolve the declaration diagnostics or missing "
    "planning prerequisite, then emit again. Keep a still-unsupported "
    "declaration in check/plan rather than fabricating plan evidence."
)
# Each PIE-B1003 blocker's detail, reason and suggestion.
_LPAD_NOW_BLOCKERS = {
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
    " IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED) + CAST(8 AS SIGNED) END) END"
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


def test_mysql_project_lpad_repeats_a_short_text_and_width(tmp_path):
    """MySQL stores a relation with a subquery in an output, and then computes its other
    outputs, a quotient among them, for the rows that a filter above removes."""
    column = '`s0`.`text ``"é`'
    zero = "CAST('0' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
    lower, five = _replaced("LOWER", column, LONGER_LOWER), "CAST(5 AS SIGNED)"
    _, text = _pad_item(tmp_path / "text", 'lpad(lower(text), 5, "0")')
    assert text == (
        f"CASE WHEN CHAR_LENGTH({lower}) >= {five} THEN {lower} "
        f"ELSE LPAD({lower}, {five}, {zero}) END"
    )
    _, both = _pad_item(tmp_path / "both", f'lpad(lower(text), {_WIDE}, "0")')
    _, width = _pad_item(tmp_path / "width", f'lpad(text, {_WIDE}, "0")')
    assert "`pad`" not in both and both == width.replace(column, lower)
    assert both.count(lower) == 4 and both.count("300") == 3


def test_mysql_project_lpad_computes_a_long_text_and_width_once(tmp_path):
    zero = "CAST('0' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
    five = "CAST(5 AS SIGNED)"
    # The parts of the last text that a pad repeats, and of the first that it does not.
    _, eight = _pad_item(
        tmp_path / "eight",
        'lpad(concat(text, text, text, text, text, text, "x"), 5, "0")',
    )
    assert "`pad`" not in eight and eight.count("CONCAT(") == 3
    _, nine = _pad_item(
        tmp_path / "nine",
        'lpad(concat(text, text, text, text, text, text, text, "x"), 5, "0")',
    )
    _, inner = _pad_item(tmp_path / "inner", 'lpad(text, 3, "0")')
    _, nested = _pad_item(tmp_path / "nested", 'lpad(lpad(text, 3, "0"), 5, "0")')
    _, both = _pad_item(
        tmp_path / "both", f'lpad(lpad(text, 3, "0"), {_WIDE} + 0 + 0 + 0, "0")'
    )
    once = (
        f"(SELECT CASE WHEN CHAR_LENGTH(`pad`.`text`) >= {five} THEN `pad`.`text` "
        f"ELSE LPAD(`pad`.`text`, {five}, {zero}) END FROM (SELECT "
    )
    assert nested == f"{once}{inner} AS `text`) AS `pad`)"
    assert nine.startswith(once) and nine.count("CONCAT(") == 1
    assert both.startswith(
        "(SELECT CASE WHEN CHAR_LENGTH(`pad`.`text`) >= `pad`.`width` THEN `pad`.`text` "
        f"ELSE COALESCE(LPAD(`pad`.`text`, `pad`.`width`, {zero}), CASE WHEN `pad`.`text` "
        f"IS NOT NULL AND `pad`.`width`{_PAD_GUARD} FROM (SELECT {inner} AS `text`, "
    )
    assert both.endswith(" AS `width`) AS `pad`)") and both.count("300") == 1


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
            assert sql.count("CAST(8 AS SIGNED)") == guarded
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
@pytest.mark.parametrize("once", [False, True])
def test_lpad_of_computed_operands_stands_in_every_clause(
    tmp_path, once, name, policy, target
):
    before = (
        "table inner:\n    from rows\n    select id, text\n\n"
        if name == "scalar"
        else ""
    )
    body = f"{before}query result:\n{_LPAD_CLAUSES[name]}"
    if once:
        # Another lpad in the text, so that MySQL computes it in a derived table.
        body = re.sub(r"lower\(((?:\w+\.)?text)\)", r'lpad(\1, 2, "-")', body)
    _, data = emit(tmp_path, target, body, policy)
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document
    if target != "mysql" or policy == "preserve_literals":
        assert (" AS `pad`)" in document["sql"]) == (once and target == "mysql")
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
        True,
        True,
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


@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
def test_mysql_range_keeps_the_lower_first_and_binds_each_bound_once(tmp_path, policy):
    item = probe.parameterized_fixture(
        "mysql",
        """query result(floor: Int, numerator: Int):
    from rows
    select:
        by_id = not (floor <= id <= numerator / id)
        low_error = 100 / id <= (id if flag else None) <= Float(id)
        ordinary = 1 <= id <= 100
""",
        policy,
    )
    _, data = probe.compile_case(tmp_path, item["source"], item["contract"], policy)
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    sql = doc["sql"]
    assert sql.count(" BETWEEN ") == 1
    assert sql.count(" DIV ") == 2
    assert sql.count("?") == len(doc["parameter_uses"])
    assert [
        use["owner"]["parameter"]
        for use in doc["parameter_uses"]
        if "parameter" in use["owner"]
    ] == [0, 1]
    _verify_execution_replay(tmp_path, "mysql", "query", policy)


@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
@pytest.mark.parametrize("function", ["starts_with", "ends_with"])
def test_mysql_range_guards_each_writing_of_a_parameterized_argument(
    tmp_path, policy, function
):
    item = probe.parameterized_fixture(
        "mysql",
        f"""query result(num: Int):
    from rows
    select v = {function}("a", ("x" if 1 <= id <= num / id else "a"))
""",
        policy,
    )
    _, data = probe.compile_case(tmp_path, item["source"], item["contract"], policy)
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    assert " BETWEEN " not in doc["sql"]
    assert doc["sql"].count("?") == 2
    assert [use["owner"]["parameter"] for use in doc["parameter_uses"]] == [0, 0]
    _verify_execution_replay(tmp_path, "mysql", "query", policy)


@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
def test_mysql_range_protects_the_minimum_after_grouping(tmp_path, policy):
    _, data = emit(
        tmp_path,
        "mysql",
        "query result:\n    from rows\n    group by id\n"
        "    select id, v = 1 <= min(id) <= 100 / min(id)\n",
        policy,
    )
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    assert " BETWEEN " not in doc["sql"]
    assert doc["sql"].count(" DIV ") == 1
    _verify_execution_replay(tmp_path, "mysql", "query", policy)


@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
def test_mysql_range_with_one_missing_bound_keeps_exact_numbers(tmp_path, policy):
    # For id = 2**53 the lower bound fails, so NOT keeps the row.
    _, data = emit(
        tmp_path,
        "mysql",
        """query result:
    from rows
    where not (9007199254740993 <= id <= None)
    select:
        id
        lo = None <= id <= 9007199254740992
        mixed = id <= Decimal(id, 24, 4) <= None
""",
        policy,
    )
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    assert doc["sql"].count("AND CAST(NULL AS SIGNED)") == 2
    assert "BETWEEN CAST(NULL AS SIGNED) AND" in doc["sql"]
    _verify_execution_replay(tmp_path, "mysql", "query", policy)


def test_mysql_range_keeps_one_read_of_the_middle_parameter(tmp_path):
    _, data = emit(
        tmp_path,
        "mysql",
        "query result(x: Int):\n    from rows\n    select v = id <= x <= None\n",
        "bind_safe_literals",
    )
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    assert doc["sql"].count("?") == len(doc["parameter_uses"]) == 1
    assert "AND CAST(NULL AS SIGNED)" in doc["sql"]
    _verify_execution_replay(tmp_path, "mysql", "query", "bind_safe_literals")


def test_mysql_missing_bound_allows_rebinding_small_literals_above_float_precision(
    tmp_path,
):
    # Replacing a bound or the tested value must preserve the prepared SQL.
    policy = "bind_safe_literals"
    _, data = emit(
        tmp_path,
        "mysql",
        """query result:
    from rows
    select:
        lo = 1 <= id <= None
        hi = None <= id <= 1
        mid = id <= 1 <= None
        rev = None <= 1 <= id
""",
        policy,
    )
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    assert doc["sql"].count("CAST(NULL AS SIGNED)") == 4
    assert emission_public.decode_public(data) == doc
    assert (
        _verify_execution_replay(tmp_path, "mysql", "query", policy).slots
        == ("Int",) * 4
    )


@pytest.mark.parametrize(("storage", "width"), [("my_smallint", 16), ("my_int", 32)])
def test_mysql_missing_bound_decodes_narrow_columns(tmp_path, storage, width):
    item = probe.parameterized_fixture(
        "mysql",
        "query result:\n    from rows\n"
        "    select lo = None <= id <= id, hi = id <= id <= None\n",
    )
    contract = json.loads(item["contract"])
    key = contract["sources"][0]["fields"][0]["representation"]
    key["storage"]["kind"] = storage
    key["domain"].update(min=str(-(1 << (width - 1))), max=str((1 << (width - 1)) - 1))
    _, data = probe.compile_case(tmp_path, item["source"], probe.encoded(contract))
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    assert "BETWEEN NULL AND" in doc["sql"]
    assert "AND NULL)" in doc["sql"]
    assert emission_public.decode_public(data) == doc


@pytest.mark.parametrize("sign", [1, -1])
def test_mysql_missing_bound_keeps_both_float_collision_endpoints(tmp_path, sign):
    edge = sign * 2**53
    _, data = emit(
        tmp_path,
        "mysql",
        f"""query result:
    from rows
    select:
        inside = {edge - sign} <= id <= None
        endpoint = None <= id <= {edge}
        outside = {edge + sign} <= id <= None
""",
    )
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    assert doc["sql"].count("AND NULL)") == 1
    assert doc["sql"].count("CAST(NULL AS SIGNED)") == 2
    assert emission_public.decode_public(data) == doc


def test_mysql_missing_bound_distinguishes_a_slot_from_a_condition(tmp_path):
    policy = "bind_safe_literals"
    item = probe.parameterized_fixture(
        "mysql",
        """query result:
    from rows
    let shifted = id + 1
    select:
        shifted_test = shifted <= 9007199254740993 <= None
        choice = None <= 9007199254740993 <= (id if id > 0 else id)
""",
        policy,
    )
    contract = json.loads(item["contract"])
    key = contract["sources"][0]["fields"][0]["representation"]
    key["storage"]["kind"] = "my_smallint"
    key["domain"].update(min="-32768", max="32767")
    _, data = probe.compile_case(
        tmp_path, item["source"], probe.encoded(contract), policy
    )
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    assert "AND CAST(NULL AS SIGNED)" in doc["sql"]
    assert "BETWEEN NULL AND" in doc["sql"]
    assert emission_public.decode_public(data) == doc


@pytest.mark.parametrize(
    ("value", "signed"),
    [
        ("None + shifted", False),
        ("shifted * None", False),
        ("sign(shifted / 2)", False),
        ("sign(shifted % 2)", False),
        ("sign(shifted * 2)", True),
    ],
)
def test_mysql_missing_bound_with_a_fixed_arithmetic_range(tmp_path, value, signed):
    # The sum with NULL and the range of a quotient or remainder are fixed
    # even if the other operand reads a slot. A product can still vary.
    _, data = emit(
        tmp_path,
        "mysql",
        f"""query result:
    from rows
    let shifted = id + 1
    select v = ({value}) <= id <= None
""",
        "bind_safe_literals",
    )
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    bare, cast = b"AND NULL)", b"AND CAST(NULL AS SIGNED))"
    correct, wrong = (cast, bare) if signed else (bare, cast)
    assert b"?" in data and correct in data
    assert emission_public.decode_public(data) == doc
    with pytest.raises(ValueError):
        emission_public.decode_public(data.replace(correct, wrong))


def test_mysql_missing_bound_filter_can_guard_a_later_quotient(tmp_path):
    _, data = emit(
        tmp_path,
        "mysql",
        """table filtered:
    from rows
    where not (9007199254740996 <= id <= None)
    select id, r = 19 / id

query result:
    from filtered
    where r > 2
    select id
""",
    )
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc
    # The filter protects the quotient and also selects the rows.
    assert (
        doc["sql"].count(
            " BETWEEN CAST(9007199254740996 AS SIGNED) AND CAST(NULL AS SIGNED)"
        )
        == 2
    )
    assert "`kept`" in doc["sql"]


def test_mysql_missing_bound_does_not_change_other_comparisons(tmp_path):
    _, data = emit(
        tmp_path,
        "mysql",
        """query result:
    from rows
    select:
        small = None <= id <= 1
        typed = 9007199254740993 <= id <= abs(None)
        normal = 0 <= id <= 9007199254740993
""",
    )
    sql = json.loads(data)["sql"]
    assert "BETWEEN NULL AND CAST(1 AS SIGNED)" in sql
    assert "AND ABS(CAST(NULL AS DECIMAL))" in sql
    assert "BETWEEN CAST(0 AS SIGNED) AND CAST(9007199254740993 AS SIGNED)" in sql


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
    select = "FROM (SELECT DISTINCT" if target == "mysql" else "SELECT DISTINCT"
    assert select in statements[0] and "ORDER BY" in statements[0]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "body",
    [
        "    where Late(rows)\n    select:\n        id\n"
        "        place = row_number() window(order by id + 1, id)\n",
        "    select id\n    qualify row_number() window(order by id + 1, id) == 1\n",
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


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("key", "message"),
    [
        ("round(id, 1)", "Invalid arguments for function round: write round(value)"),
        ("lower(id)", "Invalid argument type for function lower at position 1:"),
    ],
)
def test_an_order_key_that_is_a_wrong_call_is_named_at_the_call(
    tmp_path, target, key, message
):
    """`check` names it before the SQL is written, as a single file does. Before, the whole clause
    was blocked with `order_by_evidence_missing`."""
    _, data = emit(
        tmp_path,
        target,
        f"query result:\n    from rows\n    select id\n    order by {key}, id\n",
    )
    document = json.loads(data)
    assert (document["status"], document["blockers"]) == ("BLOCKED", [])
    (found,) = document["diagnostics"]
    assert (found["code"], found["severity"]) == ("PIE-S2104", "error")
    assert found["location"]["column"] == 14
    assert found["message"].startswith(message)


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("clause", ["where {} == 3", "let found = {}"])
def test_max_takes_a_value_that_a_relationship_decides(tmp_path, target, clause):
    """`max(a, b)` holds `a` twice, and the source map refused the second one."""
    statements = []
    for spelling, test in (("written", "other.id > 1"), ("called", "Late(other)")):
        value = f"max(abs(id if any({test} for other in rows) else 1), 1)"
        _, data = emit(
            tmp_path / spelling,
            target,
            "relationship Late(row: Row): row.id > 1\n\n"
            f"query result:\n    from rows\n    {clause.format(value)}\n"
            f"    select id{', found' if 'found' in clause else ''}\n",
        )
        document = json.loads(data)
        assert document["status"] == "VERIFIED", document
        _verify_execution_replay(
            tmp_path / spelling, target, "query", "preserve_literals"
        )
        statements.append(document["sql"])
    assert statements[0] == statements[1]


@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
def test_postgres_text_range_keeps_its_lower_collation_in_parentheses(tmp_path, policy):
    """PostgreSQL reads the lower bound of a BETWEEN as a b_expr, so a COLLATE there
    is a syntax error unless it stands in parentheses. A column that sorts by code
    points gives its constants a collation, so they have none."""
    item = probe.parameterized_fixture(
        "postgres",
        "query result(low: Text):\n    from rows\n    select:\n"
        '        literal = "a" <= text <= "b"\n'
        "        header = low <= text <= low\n"
        "        column = text <= text <= low\n"
        '        call = lower("A") <= text <= low\n',
        policy,
    )
    for collation, named in (("en_US.utf8", True), ("C", False)):
        root = tmp_path / collation
        contract = item["contract"].replace('"C"', f'"{collation}"')
        _, data = probe.compile_case(root, item["source"], contract, policy)
        doc = json.loads(data)
        assert doc["status"] == "VERIFIED", doc
        lower = [part.split(" AND ")[0] for part in doc["sql"].split(" BETWEEN ")[1:]]
        kept = [text.startswith("(CAST(") for text in lower]
        assert kept == [named, named, False, False]
        constants = [text for text in lower[:2] if "CAST(" in text]
        assert [text.endswith('COLLATE "C")') for text in constants] == [named] * 2
        assert emission_public.decode_public(data) == doc
        _verify_execution_replay(root, "postgres", "query", policy)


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


_DECIMALS = {
    "postgres": ("18.7", "pg_int8", "pg_numeric", "postgres_extended"),
    "mysql": ("8.4.13", "my_bigint", "my_decimal", "mysql_prepared"),
    "duckdb": ("2.0.1", "arrow_int64", "arrow_decimal128", "duckdb_prepared"),
}


def _decimal_document(tmp_path, target, body, parameters=""):
    """`body` read from rows(id Int, a and b Decimal(12, 2) | None, k Int | None)."""
    release, whole, exact, protocol = _DECIMALS[target]
    digits = dict(precision=12, scale=2)
    bounds = dict(kind="int_range", min=str(-(2**63)), max=str(2**63 - 1))
    fields = []
    for name, kind, nullable in (
        ("id", "Int", False),
        ("a", "Decimal", True),
        ("b", "Decimal", True),
        ("k", "Int", True),
    ):
        held = (
            dict(storage=dict(kind=whole), domain=bounds)
            if kind == "Int"
            else dict(
                storage=dict(kind=exact, **digits),
                domain=dict(kind="decimal", **digits),
            )
        )
        fields.append(
            dict(
                ordinal=len(fields),
                name=name,
                column=name,
                representation=dict(held, nullable=nullable),
            )
        )
    environment = {
        "client_encoding": "utf8mb4" if target == "mysql" else "UTF8",
        "operator_environment": "builtin_only",
        "parameter_protocol": protocol,
    }
    if target != "duckdb":
        environment["identifier_case"] = (
            "quoted_exact" if target == "postgres" else "lower_case_table_names=0"
        )
    contract = {
        "format": "pietto.emission-contract.v1",
        "target": {"family": target, "release": release},
        "sources": [
            {
                "selector": {"module": "main.pietto", "kind": "source", "name": "rows"},
                "relation": {
                    "namespace": "arrow" if target == "duckdb" else "app",
                    "name": "rows",
                },
                "scan": "arrow_registration" if target == "duckdb" else "relation_rows",
                "fields": fields,
                "premises": [
                    {"key": key, "scope": "source", "value": True}
                    for key in ("row_domain_matches", "read_only_object")
                ],
            }
        ],
        "environment": [
            {"key": key, "scope": "statement", "value": value}
            for key, value in environment.items()
        ],
    }
    connector = {
        "postgres": 'postgres.table("app.rows")',
        "mysql": 'mysql.table("app.rows")',
        "duckdb": 'duckdb.arrow("rows")',
    }[target]
    files = {
        "pietto.toml": 'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n',
        "contract.json": json.dumps(contract),
        "main.pietto": "shape Row:\n    id: Int\n    a: Decimal(12, 2) | None\n"
        "    b: Decimal(12, 2) | None\n    k: Int | None\n    key = unique(id)\n"
        f"source rows: Row = {connector}\n"
        f"query result{parameters}:\n    from rows\n{body}",
    }
    for name, text in files.items():
        (tmp_path / name).write_text(text, encoding="utf-8")
    emission = compile_sql(
        tmp_path,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
    )
    assert emission.document is not None
    return json.loads(emission.document)


@pytest.mark.parametrize(
    ("target", "body", "digits"),
    [
        (target, body, digits)
        for body, digits in [
            ("    select r = a / b\n", (24, 12)),
            ("    select r = a / k\n", (22, 12)),
            ("    select r = a % b\n", (12, 2)),
            ("    select r = round(a / b, 2)\n", (14, 2)),
            ("    select r = round(a / b * 100, 1)\n", (16, 1)),
            ('    select r = round(a, 1, "half_even")\n', (12, 1)),
            ("    group by k\n    select k, r = avg(a)\n", (22, 12)),
            ("    group by k\n    select k, r = round(avg(a), 2)\n", (12, 2)),
            ("    group by k\n    select k, r = round(1 - avg(a) * 100, 1)\n", (16, 1)),
            ("    group by k\n    select k, r = avg(a) / avg(b)\n", (34, 12)),
            ("    select r = avg(a) window(partition by k)\n", (22, 12)),
            # A `round` and the quotient that it rounds are one level of MySQL's two.
            ("    select r = a / b / k\n", (24, 12)),
            ("    select r = round(a / b, 2) / b\n", (26, 12)),
            ("    select r = 100 / round(a / b, 2)\n", (17, 12)),
            ("    select r = a / nullif(round(a / b, 2), 0)\n", (24, 12)),
            ('    select r = round(round(a / b, 2), 1, "half_even")\n', (14, 1)),
            (
                "    group by k\n    select k, r = round(sum(a) / count(a), 2) / avg(b)\n",
                (38, 12),
            ),
        ]
        for target in _DECIMALS
    ],
)
def test_a_project_divides_averages_and_rounds_decimals_exactly(
    tmp_path, target, body, digits
):
    document = _decimal_document(tmp_path, target, body)
    assert document["status"] == "VERIFIED", (
        document["blockers"],
        document["diagnostics"],
    )
    column = document["columns"][-1]["representation"]
    assert column["domain"] == dict(
        kind="decimal", precision=digits[0], scale=digits[1]
    )
    sql = document["sql"]
    assert "AVG(" not in sql.upper()
    # The outermost conversion gives the type; what stands before it is exact.
    assert (
        f"numeric({digits[0]}, {digits[1]})" in sql
        or f"DECIMAL({digits[0]},{digits[1]})" in sql
    )


@pytest.mark.parametrize(
    ("value", "way"),
    [
        ("a / b / a / b", "    let r = a / b / a\n    select v = r / b\n"),
        (
            "round(a / b / a, 2) / b",
            "    let r = round(a / b / a, 2)\n    select v = r / b\n",
        ),
    ],
)
def test_mysql_takes_two_levels_of_quotients_and_a_let_for_a_third(
    tmp_path, value, way
):
    """Each level writes its operands again, so a third would multiply the SQL."""
    for target, status in (("postgres", "VERIFIED"), ("mysql", "BLOCKED")):
        root = tmp_path / target
        root.mkdir()
        document = _decimal_document(root, target, f"    select v = {value}\n")
        assert document["status"] == status
    (blocker,) = document["blockers"]
    found = (blocker["code"], blocker["subject"]["detail"])
    assert found == ("PIE-B1003", "decimal_operand_not_admitted")
    assert "let r = a / b / c" in blocker["suggestion"]
    assert _decimal_document(tmp_path, "mysql", way)["status"] == "VERIFIED"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("mode", ["half_even", "away_from_zero", "floor", "ceiling"])
def test_a_rounding_that_writes_its_value_again_takes_a_parameter_by_a_name(
    tmp_path, target, mode
):
    """The SQL of these modes reads its value several times, and a server binds a parameter for
    one place each: the value is named in a `let` first."""
    parameters = "(rate: Decimal(12, 2))"
    for number, value in enumerate(("rate", "a + rate", "rate / 3", "round(rate, 1)")):
        for name, body, status in (
            ("bare", f'    select v = round({value}, 1, "{mode}")\n', "BLOCKED"),
            (
                "named",
                f'    let r = {value}\n    select v = round(r, 1, "{mode}")\n',
                "VERIFIED",
            ),
        ):
            root = tmp_path / f"{name}{number}"
            root.mkdir()
            document = _decimal_document(root, target, body, parameters)
            assert document["status"] == status, (value, document)
            for blocker in document.get("blockers", ()):
                found = (blocker["code"], blocker["subject"]["detail"])
                assert found == ("PIE-B1003", "decimal_operand_not_admitted")
                assert "in a `let`" in blocker["suggestion"]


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


NUMBERS = {"id": "Int", "qty": "Int", "price": "Decimal", "f": "Float"}
NUMBER_SHAPE = (
    "shape R:\n    id: Int\n    qty: Int\n    price: Decimal(6, 2)\n    f: Float\n\n"
)


def _numbers(
    root: Path,
    target: str,
    body: str,
    declared: str = "",
    constants: dict[str, str] | None = None,
    policy: str = "preserve",
    refused: str | None = None,
) -> dict:
    connector = check_project.CONNECTORS[target].format("t")
    module = (
        f"{declared}{NUMBER_SHAPE}source t: R = {connector}\n\n"
        f"query q:\n    from t\n{body}"
    )
    source = check_project.source(target, "main.pietto", "t", NUMBERS)
    contract = check_project.contract(target, source)
    if policy == "bind-safe":
        protocol = {"postgres": "postgres_extended", "mysql": "mysql_prepared"}[target]
        contract["environment"].append(
            {"key": "parameter_protocol", "scope": "statement", "value": protocol}
        )
    check_project.write(root, {"main.pietto": module}, contract)
    result = compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="q",
        dialect=target,
        emission_contract="contract.json",
        constants=constants,
        literal_policy=policy,
    )
    assert result.document, result
    document = json.loads(result.document)
    details = [blocker["subject"]["detail"] for blocker in document.get("blockers", ())]
    assert details == ([refused] if refused else []), document
    return document


@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
def test_mysql_ordered_float_range_checks_both_comparisons(tmp_path, policy):
    document = _numbers(
        tmp_path,
        "mysql",
        "    where f <= f <= (f + f)\n    select high = max(id)\n",
        policy=policy,
    )
    encoded = json.dumps(document, ensure_ascii=False)
    assert emission_public.decode_public(encoded.encode()) == document
    assert ") AND (" in document["sql"]
    with pytest.raises(ValueError):
        emission_public.decode_public(encoded.replace(") AND (", ") OR  (").encode())


_TYPED_NUMBERS: tuple[tuple[str, dict | None], ...] = (
    ("0.5", {"precision": 1, "scale": 1}),
    ("price * 0.0001", {"precision": 10, "scale": 6}),
    ("price + 1.5", {"precision": 7, "scale": 2}),
    ("qty * 0.5", {"precision": 20, "scale": 1}),
    ("Decimal(qty)", {"precision": 19, "scale": 0}),
    ("Decimal(price, 12, 4)", {"precision": 12, "scale": 4}),
    (f'Decimal("{"1" * 30}")', {"precision": 30, "scale": 0}),
    (f"price + Decimal({'1' * 30})", {"precision": 33, "scale": 2}),
    ("f + 1", None),
    ("Float(price) * f", None),
)


@pytest.mark.parametrize(
    ("target", "expression", "parameters"),
    [
        (target, expression, parameters)
        for target in ("postgres", "mysql", "duckdb")
        for expression, parameters in _TYPED_NUMBERS
        # No constant alone on DuckDB, whatever its number is.
        if (target, expression) != ("duckdb", "0.5")
    ],
)
def test_a_literal_has_one_type_on_every_target(
    target: str, expression: str, parameters: dict | None, tmp_path: Path
) -> None:
    document = _numbers(tmp_path, target, f"    select id, x = {expression}\n")
    logical = document["columns"][1]["logical_type"]

    assert (logical["name"], logical["parameters"]) == (
        "Float" if parameters is None else "Decimal",
        parameters,
    )


@pytest.mark.parametrize(
    ("predicate", "postgres", "mysql", "duckdb"),
    [
        (
            "price > f",
            'CAST("s0"."price" AS pg_catalog.float8) > "s0"."f"',
            "CAST(`s0`.`price` AS DOUBLE) > `s0`.`f`",
            'CAST("c2" AS DOUBLE) > "c3"',
        ),
        (
            "f > 1",
            '"s0"."f" > CAST(\'1.0\' AS pg_catalog.float8)',
            "`s0`.`f` > CAST(1.0e0 AS DOUBLE)",
            "\"c3\" > CAST('1.0' AS DOUBLE)",
        ),
    ],
)
def test_a_decimal_beside_a_float_compares_as_binary64(
    predicate: str, postgres: str, mysql: str, duckdb: str, tmp_path: Path
) -> None:
    for target, expected in zip(
        ("postgres", "mysql", "duckdb"), (postgres, mysql, duckdb)
    ):
        document = _numbers(
            tmp_path / target, target, f"    where {predicate}\n    select id\n"
        )
        assert expected in document["sql"]


def test_same_value_of_a_decimal_and_a_float_is_a_comparison_on_duckdb(
    tmp_path: Path,
) -> None:
    body = "    select id, x = same_value(price, f)\n"
    document = _numbers(tmp_path, "duckdb", body)
    assert 'CAST("c2" AS DOUBLE) IS NOT DISTINCT FROM "c3"' in document["sql"]


def _digits(fixed: dict) -> tuple[str, str, tuple[int, int] | None]:
    digits = fixed.get("parameters")
    pair = digits and (digits["precision"], digits["scale"])
    return fixed["tag"], fixed["value"], pair


@pytest.mark.parametrize("target", TARGETS)
def test_an_exact_number_is_a_decimal_slot(tmp_path: Path, target: str) -> None:
    # As part of a value it has the type of its digits, so that no bound value changes a
    # type; a comparison reads any number that both targets hold. An Int literal beside a
    # Float stays in the text.
    body = (
        "query result:\n    from rows\n"
        "    where money * 0.0001 > 1.50 and ratio > 1 and id > 3\n"
        "    select id, half = 0.5, more = -0.25 + money, listed = money in (1, 0.5), "
        "near = 0.1 <= money <= 0.9, picked = 2.5 if flag else money\n"
    )
    policy = "bind_safe_literals"
    _, data = emit(tmp_path, target, body, policy)
    document = json.loads(data)

    assert document["status"] == "VERIFIED", document["blockers"]
    wide = (65, 30)
    assert [_digits(item) for item in document["fixed_values"]] == [
        ("Decimal", "0.0001", (4, 4)),
        ("Decimal", "1.50", wide),
        ("Int", "3", None),
        ("Decimal", "0.5", (1, 1)),
        ("Decimal", "0.25", (2, 2)),
        ("Int", "1", None),
        ("Decimal", "0.5", wide),
        ("Decimal", "0.1", wide),
        ("Decimal", "0.9", wide),
        ("Decimal", "2.5", (2, 1)),
    ]
    sql = re.sub(r"\$[0-9]+", "?", document["sql"])
    typed, compared, real = {
        "postgres": (
            "CAST(? AS pg_catalog.numeric({},{}))",
            "CAST(? AS pg_catalog.numeric)",
            "CAST('1.0' AS pg_catalog.float8)",
        ),
        "mysql": (
            "CAST(? AS DECIMAL({},{}))",
            "CAST(? AS DECIMAL(65,30))",
            "CAST(1.0e0 AS DOUBLE)",
        ),
    }[target]
    for digits in ((4, 4), (1, 1), (2, 2), (2, 1)):
        assert sql.count(typed.format(*digits)) == 1
    assert sql.count(compared) == 4
    assert f"> {real}" in sql
    assert document["columns"][1]["logical_type"]["parameters"] == {
        "precision": 1,
        "scale": 1,
    }
    assert _verify_execution_replay(tmp_path, target, "query", policy).slots == tuple(
        item["tag"] for item in document["fixed_values"]
    )


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("expression", "slots"),
    [
        # An Int beside a Decimal gives its digits to the type of the result.
        ("1 - money", ()),
        ("money * 2 + 0.5", ("0.5",)),
        ("money if flag else 100", ()),
        ("money if id > 7 else 0", ("7",)),
        # MySQL writes an operand of these twice, and a bound value is one read.
        ("money / 1.5", ()),
        ("(money + 0.5) / 3", ()),
        ("money % 0.25", ()),
        ("Decimal(id * 2, 5, 1)", ()),
        ("money * 1.2345678901234567890123456789012345", ()),
        ("ratio + 0.5", ("0x1.0000000000000p-1",)),
        ("id + 2", ("2",)),
    ],
)
def test_a_number_that_a_type_counts_or_sql_repeats_is_no_slot(
    tmp_path: Path, target: str, expression: str, slots: tuple[str, ...]
) -> None:
    body = f"query result:\n    from rows\n    select id, x = {expression}\n"
    policy = "bind_safe_literals"
    document = json.loads(emit(tmp_path, target, body, policy)[1])
    if document["status"] != "VERIFIED":
        # Binding the literals refuses no query that emits with its literals in the text.
        inline = json.loads(emit(tmp_path, target, body)[1])
        assert inline["status"] != "VERIFIED"
        return
    assert tuple(item["value"] for item in document["fixed_values"]) == slots
    _verify_execution_replay(tmp_path, target, "query", policy)


_CAP = (
    "def cap(v: Decimal | None, m: Int) -> Decimal | None: return m if v > m else v\n\n"
)
_CLAMP = "def clamp(v: Int) -> Int: return max(v, {}) + 1\n\n"
_ROWS = "query result:\n    from rows\n"
_NUMBER = "n: Int = {}\n\n" + _ROWS
_ADD = "def add(v: Int) -> Int: return v + {}\n\n"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("body", "first", "second", "slots"),
    [
        # A call that compares its argument and returns it reads one literal twice.
        (_ROWS + "    select id, x = max(money, {})\n", "40", "57", 0),
        (_ROWS + "    select id, x = min(money, {})\n", "1.5", "9.5", 0),
        (_ROWS + "    select id, x = max(id, {})\n", "3", "8", 0),
        (_CAP + _ROWS + "    select id, x = cap(money, {})\n", "40", "57", 0),
        (_CLAMP + _ROWS + "    select id, x = clamp(id)\n", "40", "57", 1),
        # So does a chain its middle.
        (
            _ROWS + "    where 0.5 < money * {} < 9.5\n    select id\n",
            "0.25",
            "0.75",
            2,
        ),
        (_ROWS + "    where money < {} < ratio\n    select id\n", "5", "7", 0),
        # An operator reads the number of a `let`, also through another `let`.
        (
            _ROWS + "    let k = {}\n    where money > k\n    select id, k\n",
            "1.5",
            "9.5",
            0,
        ),
        (_ROWS + "    let k = {}\n    where id > k\n    select id, k\n", "40", "57", 0),
        (
            _ROWS + "    let k = {}\n    where ratio > k\n    select id, k\n",
            "0.5",
            "0.7",
            0,
        ),
        (_ROWS + "    let k = {}\n    select id, k, x = money * k\n", "1.5", "9.5", 0),
        (
            _ROWS
            + "    let k = {}\n    let j = k * 3\n    where id > j\n    select id, k, j\n",
            "2",
            "4",
            0,
        ),
        (
            _ROWS
            + "    let k = {}\n    let j = k\n    where money > j\n    select id, k\n",
            "1.5",
            "9.5",
            0,
        ),
        # So does it that of a constant that the `let` reads.
        (
            "n: Int = {}\n\n"
            + _ROWS
            + "    let k = n + 1\n    where money > k\n    select id, k\n",
            "40",
            "57",
            0,
        ),
        # A number that Pietto computes is no literal of the query, and SQL can hold one copy of
        # the literals that it comes from.
        (_ROWS + "    where money < max(id, {} + 0)\n    select id\n", "2", "7", 0),
        (_ROWS + "    where id > {} + 1\n    select id\n", "2", "7", 0),
        (_ROWS + "    select id, x = money * (1 - {})\n", "0.05", "0.15", 0),
        (
            _ROWS + "    let k = {}\n    select id, k, x = ratio + Float(k)\n",
            "0.5",
            "0.7",
            0,
        ),
        (_ROWS + "    select id, x = {} + 1\n", "2", "7", 2),
        # A `let` that only outputs read is one value, and so is one that computes with a column.
        (_ROWS + "    let k = {}\n    select id, k, x = k\n", "1.5", "9.5", 1),
        (
            "n: Int = {}\n\n" + _ROWS + "    let k = n\n    select id, k\n",
            "40",
            "57",
            1,
        ),
        (
            _ROWS + "    let k = money * {}\n    where k > 2\n    select id, k\n",
            "0.5",
            "0.7",
            2,
        ),
        (
            _ROWS + "    let k = {}\n    where text == k\n    select id, k\n",
            '"ab"',
            '"cd"',
            1,
        ),
        # Each read of a constant, and of a literal in the body of a `def`, is a slot of its own.
        (_NUMBER + "    where id > n\n    select id, x = id - n\n", "40", "57", 2),
        (
            _ADD + _ROWS + "    where add(id) > 9\n    select id, x = add(id)\n",
            "3",
            "8",
            3,
        ),
        # Where one read has the number in the text, each has.
        (_NUMBER + "    where id > n\n    select id, x = max(id, n)\n", "40", "57", 0),
        (_NUMBER + "    where 0 < n < id\n    select id, x = id - n\n", "40", "57", 1),
        (
            _NUMBER + "    where id > n and id < n + 10\n    select id\n",
            "40",
            "57",
            0,
        ),
        (
            _NUMBER
            + "    let k = n * 2\n    where id > k\n    select id, x = id - n\n",
            "40",
            "57",
            0,
        ),
        (
            _NUMBER + "    where id > n\n    group by flag\n"
            "    select flag, x = sum(id * n)\n",
            "3",
            "8",
            0,
        ),
        (
            _NUMBER + "    where id > n\n    select id\n    order by id\n    limit n\n",
            "3",
            "8",
            0,
        ),
        (
            _NUMBER + "    where id > n\n    select id, x = Decimal(money, 9, n)\n",
            "2",
            "3",
            0,
        ),
        (
            "t: Text = {}\n\n" + _ROWS + "    where text > t\n"
            "    select id, x = concat(text, t)\n",
            '"ab"',
            '"cd"',
            0,
        ),
        (
            "f: Float = {}\n\n" + _ROWS + "    where ratio > f\n"
            "    select id, x = max(ratio, f)\n",
            "0.5",
            "0.7",
            0,
        ),
        (
            "n: Int = {}\n\n"
            "table few:\n    from rows\n    where id < n + 10\n    select id\n\n"
            "query result:\n    from few\n    where id > n\n    select id\n",
            "40",
            "57",
            0,
        ),
        (
            _ADD + _ROWS + "    select id, x = add(id), y = max(add(id), 9)\n",
            "3",
            "8",
            0,
        ),
        (
            "n: Int = {}\n\ndef add(v: Int) -> Int: return v + n\n\n"
            + _ROWS
            + "    where id > n\n    select id, x = max(add(id), id)\n",
            "3",
            "8",
            0,
        ),
        # A Decimal quotient, remainder or conversion can write its numbers twice: so none of them
        # has a slot, and no other read of the constant or of the `def` literal.
        *(
            (_NUMBER + f"    where id > n\n    select id, x = {value}\n", "3", "8", 0)
            for value in (
                "money / n",
                "money / (id + n)",
                "money % (id + n)",
                "Decimal(id + n, 30, 2)",
            )
        ),
        (
            _NUMBER + "    where id > n\n    group by flag\n"
            "    select flag, x = sum(money) / (count() + n)\n",
            "3",
            "8",
            0,
        ),
        # The number that a Text constant writes is a read of it.
        *(
            ("t: Text = {}\n\n" + _ROWS + read, first, second, 0)
            for first, second in (('"1.50"', '"2.50"'), ('"-1.50"', '"-2.50"'))
            for read in (
                "    where text > t\n    select id, x = Decimal(t)\n",
                "    where text > t and money > Decimal(t, 9, 2)\n    select id\n",
            )
        ),
        # So is a digit in the type of a parameter, which is no literal of an expression.
        (
            "n: Int = {}\n\nquery result(p: Decimal(9, n)):\n    from rows\n"
            "    where id > n\n    select id, x = p\n",
            "2",
            "3",
            0,
        ),
    ],
)
def test_a_literal_that_the_query_reads_twice_is_no_slot(
    tmp_path: Path, target: str, body: str, first: str, second: str, slots: int
) -> None:
    """A slot is every read of its literal, or each read of a constant and of a `def` a slot: the
    same query with another literal has the same SQL and only other fixed values, or, where the
    literal is no slot, the same fixed values."""
    policy = "bind_safe_literals"
    bodies = [body.replace("{}", literal) for literal in (first, second)]
    documents = [
        emission_public.decode_public(emit(tmp_path, target, text, policy)[1])
        for text in bodies
    ]
    assert [document["status"] for document in documents] == ["VERIFIED"] * 2
    one, two = (
        [_digits(v) for v in document["fixed_values"]] for document in documents
    )

    assert len(one) == len(two) == slots
    assert (one != two) == (documents[0]["sql"] == documents[1]["sql"])
    assert len({(a, b) for a, b in zip(one, two) if a != b}) <= 1
    emit(tmp_path, target, bodies[0], policy)
    _verify_execution_replay(tmp_path, target, "query", policy)


_FEW_VALUES = "    values(v: Decimal(9, n), k: Int):\n        1.50, 5\n\n"
_FEW = _ROWS.replace("rows", "few") + "    where k > n\n    select v\n"
_SERIES = (
    "query result:\n    from generate_series({}) as k\n    where k > n\n    select k\n"
)


@pytest.mark.parametrize(
    ("target", "body", "first", "second"),
    [
        *(
            (
                target,
                "def net(v: Decimal | None) -> Decimal | None: return v * {}\n\n"
                + _ROWS
                + "    where net(money) > money\n"
                "    select id, x = net(money), y = net(money) / 3\n",
                "0.95",
                "0.85",
            )
            for target in TARGETS
        ),
        *(
            (
                target,
                "n: Int = {}\n\ntable few:\n" + _FEW_VALUES + _FEW,
                "2",
                "3",
            )
            for target in TARGETS
        ),
        *(
            ("postgres", "n: Int = {}\n\n" + _SERIES.format(call), "2", "3")
            for call in ("1, n, 1", "-n, 9, 1", "1, 9, n")
        ),
    ],
)
def test_a_constant_that_the_text_holds_has_no_slot_elsewhere(
    tmp_path: Path, target: str, body: str, first: str, second: str
) -> None:
    """Also in the type of a VALUES column and in a table function, which are no expressions."""
    policy = "bind_safe_literals"
    documents = [
        json.loads(emit(tmp_path, target, body.replace("{}", literal), policy)[1])
        for literal in (first, second)
    ]

    assert [document["status"] for document in documents] == ["VERIFIED"] * 2
    assert [document["fixed_values"] for document in documents] == [[], []]
    assert documents[0]["sql"] != documents[1]["sql"]
    _verify_execution_replay(tmp_path, target, "query", policy)


@pytest.mark.parametrize("target", TARGETS)
def test_a_number_beside_a_total_or_a_window_is_a_slot(
    tmp_path: Path, target: str
) -> None:
    """Each has the digits of its own column, which a total and an average have too."""
    body = """table totals:
    from rows
    group by flag
    select flag, total = sum(money), top = max(money), mean = avg(money)

table earlier:
    from rows
    select:
        id
        flag
        last = lag(money, 1) window(order by id)
        running = sum(money) window(order by id)

query result:
    from earlier
    inner join totals on totals.flag == earlier.flag
    select id = earlier.id, a = totals.total * 0.05, b = totals.top * 0.15, c = totals.mean * 0.25, d = earlier.last * 0.35, e = earlier.running * 0.45
"""
    policy = "bind_safe_literals"
    document = json.loads(emit(tmp_path, target, body, policy)[1])
    assert document["status"] == "VERIFIED", document["blockers"]
    values = [item["value"] for item in document["fixed_values"]]
    assert values == ["0.05", "0.15", "0.25", "0.35", "0.45"]
    _verify_execution_replay(tmp_path, target, "query", policy)


@pytest.mark.parametrize("target", TARGETS)
def test_a_compared_number_past_the_widest_slot_stays_in_the_text(
    tmp_path: Path, target: str
) -> None:
    long = "123456789012345678901234567890123456.5"
    small = "0." + "1" * 31
    body = (
        f"query result:\n    from rows\n    where money < {long} and money != {small}\n"
        "    select id\n"
    )
    document = json.loads(emit(tmp_path, target, body, "bind_safe_literals")[1])
    if target == "mysql":
        # MySQL has at most 30 decimal places, also for a literal.
        assert document["status"] == "BLOCKED"
        return
    assert document["status"] == "VERIFIED", document["blockers"]
    assert document["fixed_values"] == []
    assert long in document["sql"] and small in document["sql"]


@pytest.mark.parametrize(
    ("test", "compared"),
    [
        ("rows.money == o.ratio", "{money} + 0e0 = {ratio} + 0e0"),
        ("o.ratio != rows.money", "{ratio} + 0e0 <> {money} + 0e0"),
        ("same_value(rows.money, o.ratio)", "{money} + 0e0 <=> {ratio} + 0e0"),
        ("o.ratio <= rows.money <= o.ratio", "{money} BETWEEN {ratio} AND {ratio}"),
        (
            "Float(0) <= rows.money <= Float(0)",
            "{money} + 0e0 BETWEEN {zero} + 0e0 AND {zero} + 0e0",
        ),
    ],
)
def test_a_decimal_beside_a_float_takes_the_canonical_zero(
    tmp_path: Path, test: str, compared: str
) -> None:
    """MySQL compares it as a Float, and so as a sum with zero wherever it does one."""
    body = (
        f"query result:\n    from rows\n    where any({test} for o in rows)\n"
        "    select id\n"
    )
    document = json.loads(emit(tmp_path, "mysql", body)[1])
    expected = compared.format(
        money="CAST(`s0`.`amount value` AS DOUBLE)",
        ratio="`e0`.`ratio value`",
        zero="CAST(CAST(0 AS SIGNED) AS DOUBLE)",
    )

    assert document["status"] == "VERIFIED"
    assert f"WHERE ({expected})" in document["sql"]
    _verify_execution_replay(tmp_path, "mysql", "query")


_INT_BESIDE_FLOAT = (
    "{} * f",
    "f + {}",
    "{} - f",
    "f / {}",
    "{} / f",
    "{} == f",
    "f != {}",
    "{} < f",
    "f >= {}",
    "f <= {} <= f",
    "id <= f <= {}",
    "same_value({}, f)",
)


@pytest.mark.parametrize("target", check_project.TARGETS)
@pytest.mark.parametrize("form", _INT_BESIDE_FLOAT)
def test_an_int_beside_a_float_is_its_float(
    target: str, form: str, tmp_path: Path
) -> None:
    """SQL writes the CAST; only in arithmetic, which converts the Int itself, is there none
    on SQLite."""
    sql = {
        name: _numbers(tmp_path / name, target, f"    select id, v = {value}\n")["sql"]
        for name, value in (
            ("mixed", form.format("qty")),
            ("written", form.format("Float(qty)")),
        )
    }
    bare = "`s0`.`qty`"
    if target == "sqlite" and any(operator in form for operator in "*+-/"):
        assert "CAST(" not in sql["mixed"]
        sql["written"] = sql["written"].replace(f"(CAST({bare} AS REAL))", bare)
    assert sql["mixed"] == sql["written"]


@pytest.mark.parametrize(
    "form", ["id <= f <= {}", "f < 0 and f >= {}", "f > 0 or f <= {}"]
)
def test_duckdb_guards_the_operand_of_a_float_cast(tmp_path: Path, form: str) -> None:
    def select(name: str, bound: str) -> str:
        body = f"    select id, v = {form.format(bound)}\n"
        return _numbers(tmp_path / name, "duckdb", body)["sql"]

    assert select("explicit", "Float(price)") == select("mixed", "price")
    assert "CASE WHEN " in select("division", "Float(100 / qty)")


_COMPARED = (
    "qty > f",
    "f == qty",
    "f <= qty <= 5",
    "None <= qty <= f",
    "same_value(qty, f)",
    "qty * f > id",
)


@pytest.mark.parametrize("target", check_project.TARGETS)
@pytest.mark.parametrize(
    "body",
    [
        "    where {}\n    select id\n",
        "    where not ({}) or id == 1\n    select v = 1 if {} else 0\n",
        "    let k = {}\n    group by k\n    select k, n = count(), s = sum(qty * f)\n",
        "    group by id\n    select id, n = sum(1.5 if {} else None)\n"
        "    having sum(f) > count()\n",
        "    let o = t\n    left join o on {o}\n    select a = t.id, b = o.id\n",
        "    where any({o} for o in t)\n    select id\n",
        "    select id, r = row_number() window(order by qty * f, id)\n"
        "    qualify r == 1\n",
    ],
    ids=["where", "select", "group", "having", "join", "any", "window"],
)
def test_an_int_is_compared_with_a_float_wherever_a_test_stands(
    target: str, body: str, tmp_path: Path
) -> None:
    for number, test in enumerate(_COMPARED):
        other = test.replace("qty", "t.qty").replace("id", "t.id").replace("f", "o.f")
        joined = other.replace("o.f(", "f(")
        text = body.replace("{o}", joined).replace("{}", test)
        _numbers(tmp_path / str(number), target, text)


_CHAIN_REFUSED = {
    "postgres": "between_types_not_admitted",
    "mysql": "between_types_not_admitted",
    "duckdb": "filter_predicate_not_admitted",
    "sqlite": "expression_not_admitted",
}
_PAIRS = {
    "id <= qty <= f": ("{qty} >= {id}", "{float_qty} <= {f}"),
    "f <= qty <= id": ("{float_qty} >= {f}", "{qty} <= {id}"),
    "Decimal(price, 20, 2) <= qty <= f": ("{qty} >= {wide}", "{float_qty} <= {f}"),
    "qty <= Decimal(price, 20, 2) <= f": ("{wide} >= {qty}", "{float_wide} <= {f}"),
    "9007199254740993 <= qty <= f": ("{qty} >= {big}", "{float_qty} <= {f}"),
    "0.5000000000000000001 <= qty <= f": ("{qty} >= {fine}", "{float_qty} <= {f}"),
    "id <= 9007199254740993 <= f": ("{big} >= {id}", "{float_big} <= {f}"),
    # The parser writes a chain that falls as its two comparisons.
    "f >= qty >= Decimal(price, 20, 2)": ("{f} >= {float_qty}", "{qty} >= {wide}"),
}
_PAIR_TERMS = {
    "postgres": ("CAST({} AS pg_catalog.float8)", "CAST({} AS pg_catalog.int8)"),
    "mysql": ("CAST({} AS DOUBLE)", "CAST({} AS SIGNED)"),
    "duckdb": ("CAST({} AS DOUBLE)", "CAST({} AS BIGINT)"),
    "sqlite": ("(CAST({} AS REAL))", "{}"),
}


@pytest.mark.parametrize("target", check_project.TARGETS)
@pytest.mark.parametrize("chain", _PAIRS)
def test_a_chain_beside_a_float_compares_each_pair_by_itself(
    target: str, chain: str, tmp_path: Path
) -> None:
    """One BETWEEN would compare two exact numbers as Floats, in which 2**53 and 2**53 + 1 are
    one."""
    decimal = "price" in chain or "0.5" in chain
    units = target == "sqlite" and decimal
    refused = _CHAIN_REFUSED[target] if units and "<=" in chain else None
    body = f"    where {chain}\n    select id\n"
    document = _numbers(tmp_path, target, body, refused=refused)
    if refused:
        return
    assert " BETWEEN " not in document["sql"]
    if units or target == "duckdb" and "0.5" in chain:
        # Written in units, or in two parts of the digits.
        return
    form = {"postgres": '"s0"."{}"', "duckdb": '"c{}"'}.get(target, "`s0`.`{}`")
    terms = {
        name: form.format(at if target == "duckdb" else name)
        for at, name in enumerate(("id", "qty", "price", "f"))
    }
    real, whole = _PAIR_TERMS[target]
    exact = "pg_catalog.numeric({}, 2)" if target == "postgres" else "DECIMAL({},2)"
    terms["wide"] = f"CAST({terms['price']} AS {exact.format(20)})"
    terms["fine"] = "CAST(0.5000000000000000001 AS {}(19,19))".format(
        "pg_catalog.numeric" if target == "postgres" else "DECIMAL"
    )
    terms["big"] = whole.format("9007199254740993")
    for name in ("qty", "wide", "big"):
        terms[f"float_{name}"] = real.format(terms[name])
    for pair in _PAIRS[chain]:
        assert pair.format(**terms) in document["sql"], document["sql"]


@pytest.mark.parametrize("target", check_project.TARGETS)
@pytest.mark.parametrize(
    "chain",
    [
        "1 <= qty <= f",
        "price <= price <= f",
        "0.5 <= price <= f",
        "id <= 5 <= f",
        "price <= 12345678901234567 <= f",
        "f <= qty <= price",
    ],
)
def test_a_chain_of_few_digits_beside_a_float_is_one_between(
    target: str, chain: str, tmp_path: Path
) -> None:
    """Floats keep numbers of 15 digits apart, and one of 15 from every whole number."""
    body = f"    where {chain}\n    select id\n"
    assert " BETWEEN " in _numbers(tmp_path, target, body)["sql"]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    ("chain", "kept", "bound"),
    [
        ("1.0 <= (0.5 if f > 1.5 else id) <= f", ("0.5", "1.5"), ("1.0",)),
        ("id <= (5 if qty > 3 else qty) <= f", ("5", "3"), ()),
        ("id <= 5 <= f", ("5",), ()),
        # One BETWEEN reads each of these once.
        ("1.0 <= (0.5 if f > 1.5 else price) <= f", (), ("0.5", "1.5", "1.0")),
        ("id <= (5 if f > 1.5 else qty) <= 7", (), ("5", "1.5", "7")),
    ],
)
def test_a_literal_in_the_value_of_two_tests_stays_in_the_text(
    target: str,
    chain: str,
    kept: tuple[str, ...],
    bound: tuple[str, ...],
    tmp_path: Path,
) -> None:
    """Under `bind-safe` a slot stands once, so such a chain was refused."""
    body = f"    where {chain}\n    select id\n"
    document = _numbers(tmp_path, target, body, policy="bind-safe")
    assert len(document["parameter_uses"]) == len(bound), document["sql"]
    for literal in kept:
        assert literal in document["sql"], document["sql"]


@pytest.mark.parametrize("target", check_project.TARGETS)
def test_a_chain_inside_the_value_of_a_chain_beside_a_float_is_refused(
    target: str, tmp_path: Path
) -> None:
    """The SQL holds the value of such a chain twice, and would double at each level."""
    value = "(qty if id <= qty <= f else id)"
    for name, test, refused in (
        ("chain", f"id <= {value} <= f", _CHAIN_REFUSED[target]),
        ("way", f"id <= {value} and {value} <= f", None),
    ):
        body = f"    where {test}\n    select id\n"
        _numbers(tmp_path / name, target, body, refused=refused)


@pytest.mark.parametrize("target", TARGETS)
def test_a_bound_value_stands_in_one_test_of_a_chain(
    target: str, tmp_path: Path
) -> None:
    for name, test, bound in (
        # Its value stands in both.
        ("chain", "id <= 9007199254740993 <= f", 0),
        ("bound", "9007199254740993 <= qty <= f", 1),
        ("fine", "0.5000000000000000001 <= qty <= f", 1),
    ):
        body = f"    where {test}\n    select id\n"
        document = _numbers(tmp_path / name, target, body, policy="bind-safe")
        assert len(document["fixed_values"]) == bound


@pytest.mark.parametrize("target", ["duckdb", "sqlite"])
@pytest.mark.parametrize(
    ("chain", "found"),
    [
        ("id <= qty <= f", [4, 2**53]),
        ("f >= qty >= id", [4, 2**53]),
        ("9007199254740993 <= qty <= f", [2**53]),
        ("price + 9007199254740993 <= qty <= f", [2**53]),
        ("id <= 9007199254740992 <= f", [3, 4, 2**53]),
        ("f >= 0.5 >= 0.5000000000000000001", []),
        ("0.5000000000000000001 <= 0.5 <= f", []),
        ("id <= qty + 0 <= f", [4, 2**53]),
    ],
)
def test_a_chain_beside_a_float_keeps_the_rows_of_two_comparisons(
    target: str, chain: str, found: list[int], tmp_path: Path
) -> None:
    lower, value, upper = re.split(" [<>]= ", chain)
    operator = ">=" if ">=" in chain else "<="
    written = f"{lower} {operator} {value} and {value} {operator} {upper}"
    refused = None
    if target == "sqlite" and ("+" in chain or chain.startswith("0.5")):
        refused = _CHAIN_REFUSED[target]
    rows = [(2**53, 2**53 + 1), (2**53 + 1, 2**53), (3, 2), (4, 2**53)]
    for name, test, detail in (("chain", chain, refused), ("written", written, None)):
        body = f"    where {test}\n    select id\n"
        document = _numbers(tmp_path / name, target, body, refused=detail)
        if detail:
            continue
        sql = document["sql"]
        if target == "sqlite":
            connection = sqlite3.connect(":memory:")
            connection.execute("CREATE TABLE t (id INT, qty INT, price INT, f REAL)")
        else:
            connection = pytest.importorskip("duckdb").connect(":memory:")
            connection.execute(
                "CREATE TEMP TABLE pietto_arrow_0"
                " (c0 BIGINT, c1 BIGINT, c2 DECIMAL(6, 2), c3 DOUBLE)"
            )
        with closing(connection):
            table = "t" if target == "sqlite" else "pietto_arrow_0"
            for row in rows:
                values = (*row, 0, 2.0**53)
                connection.execute(f"INSERT INTO {table} VALUES (?, ?, ?, ?)", values)
            assert sorted(id for (id,) in connection.execute(sql).fetchall()) == found


@pytest.mark.parametrize("test", ["rows.id == o.ratio", "same_value(o.ratio, rows.id)"])
def test_a_postgres_full_join_matches_an_int_with_a_float(
    test: str, tmp_path: Path
) -> None:
    """It is a float8 there, whose `=` PostgreSQL can hash and merge; MySQL's form of a FULL
    JOIN keeps fields of one type."""
    body = (
        "query result:\n    from rows\n    let o = rows\n"
        f"    full join o on {test}\n    select a = rows.id, b = o.id\n"
    )
    refusal = _refusal(tmp_path, "full", body)
    assert refusal and refusal[0] == "full_join_not_admitted"


def test_a_let_constant_keeps_its_type_in_a_project(tmp_path: Path) -> None:
    for target in ("postgres", "duckdb"):
        document = _numbers(
            tmp_path / target,
            target,
            "    let k = 0.05\n"
            "    select id, a = f * (1 - k), b = price * k, c = k, d = max(f, k)\n",
        )
        assert [
            (column["logical_type"]["name"], column["logical_type"]["parameters"])
            for column in document["columns"][1:]
        ] == [
            ("Float", None),
            ("Decimal", {"precision": 8, "scale": 4}),
            ("Decimal", {"precision": 2, "scale": 2}),
            ("Float", None),
        ]
        real = "pg_catalog.float8" if target == "postgres" else "DOUBLE"
        assert f"CAST('0.95' AS {real})" in document["sql"]
        assert f"CAST('0.05' AS {real})" in document["sql"]


def test_mysql_checks_that_a_value_fits_its_decimal(tmp_path: Path) -> None:
    # MySQL's own CAST writes the largest number of the type and a warning.
    narrow = _numbers(
        tmp_path / "n", "mysql", "    select id, x = Decimal(price, 5, 3)\n"
    )
    wide = _numbers(
        tmp_path / "w", "mysql", "    select id, x = Decimal(price, 7, 3)\n"
    )

    returning = "RETURNING DECIMAL(5,3) ERROR ON ERROR"
    assert (
        f" JSON_VALUE(CAST(`s0`.`price` AS JSON), _utf8mb4'$' {returning}) AS `x`"
        in (narrow["sql"])
    )
    assert " CAST(`s0`.`price` AS DECIMAL(7,3)) AS `x`" in wide["sql"]


def test_mysql_reads_an_int_beside_a_fraction_as_a_decimal(tmp_path: Path) -> None:
    # An index on the Int column would look the fraction up as the nearest Int, and drop
    # the test: `qty == 0.5` found the rows of 1.
    read = "CAST(`s0`.`qty` AS DECIMAL(20,1))"
    half = "CAST(0.5 AS DECIMAL(1,1))"
    for number, (predicate, expected) in enumerate(
        {
            "qty == 0.5": f"{read} = {half}",
            "qty != 0.5": f"{read} <> {half}",
            "qty in (0.5)": f"{read} IN ({half})",
            "same_value(qty, 0.5)": f"{read} <=> {half}",
            "0.5 <= qty <= 2": f"{read} BETWEEN {half}",
            "qty in (1, 0.5)": "`s0`.`qty` IN (CAST(1 AS SIGNED), ",
            "qty < 0.5": f"`s0`.`qty` < {half}",
            "qty == 3": "`s0`.`qty` = CAST(3 AS SIGNED)",
        }.items()
    ):
        body = f"    where {predicate}\n    select id\n"
        document = _numbers(tmp_path / str(number), "mysql", body)
        assert expected in document["sql"], (predicate, document["sql"])
        encoded = json.dumps(document, ensure_ascii=False)
        assert emission_public.decode_public(encoded.encode()) == document
        if read in expected:
            for before, after in ((read, "`s0`.`qty`"), ("(20,1)", "(19,1)")):
                with pytest.raises(ValueError):
                    emission_public.decode_public(
                        encoded.replace(before, after).encode()
                    )


@pytest.mark.parametrize("target", ("postgres", "mysql", "duckdb"))
def test_a_constant_sets_a_number_and_never_a_type(tmp_path: Path, target: str) -> None:
    declared = "k: Int = 3\nrate: Decimal(5, 4) = 0.05\n\n"
    body = (
        "    let m = k + 1\n"
        "    where id > k\n"
        "    select id, a = price * k, b = price * rate, c = coalesce(nullif(price, 1), k), "
        "d = price * m, e = price * (k * 1.5), f = price * -(k - 1)\n"
    )
    written = _numbers(tmp_path / "written", target, body, declared)
    another = _numbers(
        tmp_path / "set", target, body, declared, {"k": "12345", "rate": "0.1234"}
    )
    literals = _numbers(
        tmp_path / "literals",
        target,
        body.replace("rate", "Decimal(0.05, 5, 4)").replace("k", "3"),
    )

    # An Int constant counts as any Int, and a literal 3 as a number of one digit.
    assert [c["logical_type"]["parameters"] for c in written["columns"][1:]] == [
        {"precision": 25, "scale": 2},
        {"precision": 11, "scale": 6},
        {"precision": 21, "scale": 2},
        {"precision": 25, "scale": 2},
        {"precision": 27, "scale": 3},
        {"precision": 25, "scale": 2},
    ]
    assert another["columns"] == written["columns"]
    assert [c["logical_type"]["parameters"] for c in literals["columns"][1:]] == [
        {"precision": 7, "scale": 2},
        {"precision": 11, "scale": 6},
        {"precision": 6, "scale": 2},
        # A `let` is read by its name, so its sum counts as any Int.
        {"precision": 25, "scale": 2},
        {"precision": 8, "scale": 3},
        {"precision": 7, "scale": 2},
    ]
    if target == "duckdb":
        return
    # A constant beside a Decimal stays in the text, so its read in the filter does too, and so do
    # the numbers of a `let` that an operator reads. The slot is the number of the query.
    bound = _numbers(tmp_path / "bound", target, body, declared, policy="bind-safe")
    assert bound["columns"] == written["columns"]
    assert [item["value"] for item in bound["fixed_values"]] == ["1.5"]


@pytest.mark.parametrize("target", TARGETS)
def test_the_replay_gives_a_constant_the_digits_of_its_type(
    tmp_path: Path, target: str, monkeypatch: pytest.MonkeyPatch
) -> None:
    body = "    select id, a = price * k\n"
    encoded = json.dumps(
        document := _numbers(tmp_path, target, body, "k: Int = 3\n\n"),
        ensure_ascii=False,
    ).encode()
    # The document names no constant: without the program the replay reads a literal 3.
    with pytest.raises(ValueError):
        emission_public.decode_public(encoded)
    monkeypatch.setattr(emission_state._State, "declared_ints", frozenset({3}))
    assert emission_public.decode_public(encoded) == document


def test_the_fraction_of_a_quantile_over_ints_is_a_float(tmp_path: Path) -> None:
    document = _numbers(
        tmp_path,
        "postgres",
        "    group by id\n    select id, x = quantile(qty, 0.5)\n",
    )

    assert "PERCENTILE_CONT(CAST('0.5' AS pg_catalog.float8))" in document["sql"]


@pytest.mark.parametrize("target", TARGETS)
def test_the_replay_derives_each_number_literal_and_conversion(
    tmp_path: Path, target: str
) -> None:
    document = _numbers(
        tmp_path,
        target,
        "    where price > f and f > 1\n"
        "    select id, a = price * 0.05, b = Float(price), c = Decimal(price, 5, 3)\n",
    )
    encoded = json.dumps(document, ensure_ascii=False)
    assert emission_public.decode_public(encoded.encode()) == document
    changes = {
        "postgres": [
            ("CAST(0.05 AS pg_catalog.numeric(2,2))", "0.05"),
            ("0.05 AS pg_catalog.numeric(2,2)", "0.05 AS pg_catalog.numeric(3,2)"),
            ("CAST('1.0' AS pg_catalog.float8)", "CAST('1.5' AS pg_catalog.float8)"),
            ("AS pg_catalog.numeric(5, 3)", "AS pg_catalog.numeric(6, 3)"),
        ],
        "mysql": [
            ("CAST(0.05 AS DECIMAL(2,2))", "0.05"),
            ("0.05 AS DECIMAL(2,2)", "0.05 AS DECIMAL(3,2)"),
            ("CAST(1.0e0 AS DOUBLE)", "CAST(1.5e0 AS DOUBLE)"),
            ("DECIMAL(5,3) ERROR", "DECIMAL(6,3) ERROR"),
        ],
    }[target] + [
        ('"value": "0.05"', '"value": "0.06"'),
        ('"value": "0x1.0000000000000p+0"', '"value": "0x1.8000000000000p+0"'),
        ('{"overflow": "target_checked_decimal_overflow"}', "{}"),
    ]
    for before, after in changes:
        assert before in encoded, before
        with pytest.raises(ValueError):
            emission_public.decode_public(encoded.replace(before, after).encode())
