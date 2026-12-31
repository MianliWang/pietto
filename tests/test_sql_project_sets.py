"""Set operations of a project: the type of each column and the SQL of its operands."""

from __future__ import annotations

import contextlib
import io
import json
import re
from decimal import Decimal

import _pietto_sql_duckdb as duck
import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
import pytest
from pietto import cli, execution
from pietto.compiler import compile_sql

FIELDS = [
    ("id", "Int", False),
    ("item", "Text", True),
    ("small", "Int", True),
    ("price", "Decimal(9, 2)", True),
    ("rate", "Decimal(12, 4)", False),
    ("wide", "Decimal(38, 2)", True),
    ("fine", "Decimal(38, 20)", True),
    ("half", "Float", True),
]


def representations(target):
    """The columns that the base fixture has no type for."""
    pg = target == "postgres"

    def decimal(precision, scale, nullable):
        digits = {"precision": precision, "scale": scale}
        return {
            "storage": {"kind": "pg_numeric" if pg else "my_decimal", **digits},
            "nullable": nullable,
            "domain": {"kind": "decimal", **digits},
        }

    return {
        "small": {
            "storage": {"kind": "pg_int2" if pg else "my_smallint"},
            "nullable": True,
            "domain": {"kind": "int_range", "min": "-32768", "max": "32767"},
        },
        "rate": decimal(12, 4, False),
        "wide": decimal(38, 2, True),
        "fine": decimal(38, 20, True),
    }


def emitted(directory, target, operation, *operands):
    """`operation` over one table for each of `operands`, the text of its select items."""
    names = [f"part{i}" for i in range(len(operands))]
    tables = "".join(
        f"table {name}:\n    from rows\n    select {items}\n\n"
        for name, items in zip(names, operands, strict=True)
    )
    source, contract = probe.temporal_project(
        directory,
        target,
        f"    {operation} {', '.join(names)}\n\n{tables}",
        fields=FIELDS,
        representations=representations(target),
    )
    return source, contract


def project(directory, target, body):
    """The document of `result`, whose declaration ends with `body`."""
    source, contract = probe.temporal_project(
        directory, target, body, fields=FIELDS, representations=representations(target)
    )
    _, data = probe.compile_case(directory, source, contract)
    emission_public.decode_public(data)
    return json.loads(data)


def document(directory, target, operation, *operands):
    source, contract = emitted(directory, target, operation, *operands)
    _, data = probe.compile_case(directory, source, contract)
    # The fixed decoder reads the statement again by rules of its own.
    emission_public.decode_public(data)
    return json.loads(data)


def reported(directory, operation, *operands):
    """The errors and warnings of `check --project`: code, line and message."""
    source, _ = emitted(directory, "postgres", operation, *operands)
    probe.write_case(directory, source)
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        cli.main(["check", "--project", str(directory), "--format", "json"])
    found = json.loads(out.getvalue())["diagnostics"]
    return [(d["code"], d["severity"], d["message"]) for d in found]


NUMERIC = "pg_catalog.numeric"


@pytest.mark.parametrize(
    ("target", "first", "second"),
    [
        (
            "postgres",
            f'CAST("o0"."c0" AS {NUMERIC}(12, 4)) AS "v"',
            '"o1"."c0" AS "v"',
        ),
        ("mysql", "CAST(`o0`.`c0` AS DECIMAL(12,4)) AS `v`", "`o1`.`c0` AS `v`"),
    ],
)
def test_a_Decimal_of_fewer_places_is_cast_to_the_column(
    tmp_path, target, first, second
):
    answer = document(tmp_path, target, "union all", "v = price", "v = rate")
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    assert first in answer["sql"] and second in answer["sql"]
    assert answer["sql"].count("CAST(") == 1
    storage = answer["columns"][0]["representation"]["storage"]
    assert (storage["precision"], storage["scale"]) == (12, 4)


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_an_Int_beside_a_Decimal_is_a_Decimal(tmp_path, target):
    answer = document(tmp_path, target, "union all", "v = id", "v = price")
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    # 19 digits of an Int before the point, and the two places of the Decimal.
    assert ("(21, 2))" if target == "postgres" else "(21,2))") in answer["sql"]
    assert answer["sql"].count("CAST(") == (2 if target == "postgres" else 1)


DECLARED = {
    "values": ("select v", ""),
    "a sum of values": ("select v = sum(v)", ""),
    "values in an expression": ("select v = v * 1", ""),
    "a parameter": ("select v = p", "p: Decimal(10, 1)"),
    "a parameter in an expression": ("select v = v + p", "p: Decimal(10, 1)"),
}


@pytest.mark.parametrize("target", ["postgres", "mysql", "duckdb"])
@pytest.mark.parametrize("declared", DECLARED)
@pytest.mark.parametrize(
    ("other", "scale"), [("Decimal(id, 9, 1)", 1), ("Decimal(id, 9, 4)", 4), ("id", 1)]
)
def test_a_declared_Decimal_has_the_digits_that_it_declares(
    tmp_path, target, declared, other, scale
):
    """A VALUES column and a parameter, which no field of a shape gives their digits."""
    select, parameters = DECLARED[declared]
    source = "orders" if target == "duckdb" else "rows"
    body = f"""    let listed:
        values(v: Decimal(10, 1) | None):
            1.5
            None
    let first:
        from listed
        {select}
    let second:
        from {source}
        select v = {other}
    let both:
        union all first, second
    from both
    select v
"""
    entry = f"query result({parameters}):" if parameters else "query result:"
    if target == "duckdb":
        root = duck.write(tmp_path / "p", f"{entry}\n{body}", duck.contract())
        data = compile_sql(
            root,
            module="main.pietto",
            kind="query",
            name="result",
            dialect="duckdb",
            emission_contract="contract.json",
        ).document
    else:
        protocol = "postgres_extended" if target == "postgres" else "mysql_prepared"
        bound = {"key": "parameter_protocol", "scope": "statement", "value": protocol}
        source, contract = probe.temporal_project(
            tmp_path,
            target,
            body,
            fields=FIELDS,
            representations=representations(target),
            entry=entry,
            environment=(bound,) if parameters else (),
        )
        # The fixed decoder does not read a VALUES column of Decimals.
        _, data = probe.compile_case(tmp_path, source, contract)
    answer = json.loads(data)
    assert answer["status"] == "VERIFIED", answer
    storage = answer["columns"][0]["representation"]["storage"]
    assert storage["scale"] == scale


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("item", ["v", "v = p", "v = v * p"])
def test_a_select_distinct_takes_a_declared_Decimal(tmp_path, target, item):
    protocol = "postgres_extended" if target == "postgres" else "mysql_prepared"
    bound = {"key": "parameter_protocol", "scope": "statement", "value": protocol}
    source, contract = probe.temporal_project(
        tmp_path,
        target,
        "    let listed:\n        values(v: Decimal(10, 1) | None):\n"
        f"            1.5\n            None\n    from listed\n    select distinct {item}\n",
        fields=FIELDS,
        representations=representations(target),
        entry="query result(p: Decimal(10, 1)):" if "p" in item else "query result:",
        environment=(bound,) if "p" in item else (),
    )
    # The fixed decoder does not read a VALUES column of Decimals.
    _, data = probe.compile_case(tmp_path, source, contract)
    answer = json.loads(data)
    assert answer["status"] == "VERIFIED", answer
    assert " DISTINCT " in answer["sql"]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_value_that_may_not_fit_the_column_fails_and_is_never_clamped(
    tmp_path, target
):
    answer = document(tmp_path, target, "union all", "v = wide", "v = fine")
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    if target == "postgres":
        # PostgreSQL's CAST fails with 22003.
        assert f"AS {NUMERIC}(38, 20))" in answer["sql"]
    else:
        # MySQL's CAST gives the largest value of the type, and JSON_VALUE error 1690.
        assert (
            "JSON_VALUE(CAST(`o0`.`c0` AS JSON), _utf8mb4'$' RETURNING DECIMAL(38,20) "
            "ERROR ON ERROR)"
        ) in answer["sql"]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("operation", ["union all", "union distinct", "except all"])
@pytest.mark.parametrize(("item", "stored"), [("wide", True), ("price", False)])
def test_no_condition_reaches_an_operand_whose_conversion_can_fail(
    tmp_path, target, operation, item, stored
):
    """A server would convert the values of rows that the operand's `where` removes."""
    answer = project(
        tmp_path,
        target,
        "    from both\n    where v > 0\n    select v\n\n"
        f"table one:\n    from rows\n    where id > 1\n    select v = {item}\n\n"
        "table two:\n    from rows\n    select v = fine\n\n"
        f"table both:\n    {operation} one, two\n",
    )
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    if target == "postgres":
        assert answer["sql"].count(" AS MATERIALIZED (") == stored
    else:
        held = operation == "except all"  # which keeps its table from a second reader
        limit = " LIMIT 18446744073709551615"
        assert answer["sql"].count(limit) == (stored or held)


@pytest.mark.parametrize("operation", ["intersect all", "except distinct"])
def test_mysql_casts_inside_the_IF_of_a_set_that_compares(tmp_path, operation):
    answer = document(tmp_path, "mysql", operation, "v = price", "v = rate")
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    assert "IF(TRUE, CAST(`o0`.`c0` AS DECIMAL(12,4)), NULL)" in answer["sql"]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("operands", [("small", "id"), ("id", "small")])
def test_an_Int_column_has_the_widest_storage(tmp_path, target, operands):
    answer = document(tmp_path, target, "union all", *(f"v = {o}" for o in operands))
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    kind = answer["columns"][0]["representation"]["storage"]["kind"]
    assert kind == ("pg_int4" if target == "postgres" else "my_int")
    assert "CAST(" not in answer["sql"]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_Decimals_of_one_scale_need_a_cast_for_their_type_alone(tmp_path, target):
    """PostgreSQL drops an operand whose `where` it proves false, as `price > p` with a None
    `p`, and then describes the column by the operand that is left: the route refused it."""
    answer = document(
        tmp_path, target, "union all", "v = price", "v = wide", "v = None"
    )
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    typed = [f'CAST("o0"."c0" AS {NUMERIC}(38, 2)) AS "v"', f"NULL AS {NUMERIC}(38, 2)"]
    if target == "postgres":
        assert all(item in answer["sql"] for item in typed), answer["sql"]
    assert answer["sql"].count("CAST(") == (2 if target == "postgres" else 0)


SUMS = (
    "    from both\n    group by item\n    select item, total = sum(v), n = count()\n"
)
READERS = {
    "sums": SUMS,
    "distinct": "    from both\n    select distinct v\n",
    "a set of a set": "    except distinct both, two\n",
}


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("operation", ["union all", "union distinct", "except all"])
@pytest.mark.parametrize("third", ["id", "None"])
@pytest.mark.parametrize("reader", READERS)
def test_a_reader_of_a_widened_set_replays(tmp_path, target, operation, third, reader):
    source, contract = probe.temporal_project(
        tmp_path,
        target,
        f"{READERS[reader]}\n"
        "table one:\n    from rows\n    select item, v = price\n\n"
        "table two:\n    from rows\n    select item, v = rate\n\n"
        f"table three:\n    from rows\n    select item, v = {third}\n\n"
        f"table both:\n    {operation} one, two, three\n",
        fields=FIELDS,
        representations=representations(target),
    )
    probe.write_case(tmp_path, source)
    text = contract if type(contract) is str else contract.decode()
    (tmp_path / "contract.json").write_text(text, encoding="utf-8")
    query = execution.compile_query(
        str(tmp_path),
        module="main.pietto",
        kind="table",
        name="result",
        dialect=target,
        emission_contract="contract.json",
        literal_policy="preserve",
    )
    bundle = execution.export_bundle(query)
    loaded = execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    assert execution.export_bundle(loaded).payload == bundle.payload


@pytest.mark.parametrize(
    ("operands", "message"),
    [
        (
            ("v = id", "v = half"),
            "Set operand 2, field 1 needs a type that goes with the others: "
            "`v` is Int in operand 1, and `v` is Float in operand 2; "
            "convert the value of `v` in operand 1, `v = Float(...)`",
        ),
        (
            ("v = None", "v = item", "v = id"),
            "Set operand 3, field 1 needs a type that goes with the others: "
            "`v` is Text in operand 2, and `v` is Int in operand 3; "
            "convert the value of `v` in operand 3, `v = Text(...)`",
        ),
        (
            ("v = None", "v = None"),
            "Field 1 of the set operation is None in every operand, which gives it no "
            "type; select a typed value in one of them, such as `x if test else None`",
        ),
        (
            ("v = price", "v = coalesce(None, None)"),
            "Set operand 2, field 1: `v` is None in every row; write `v = None`, which "
            "takes its type from the other operands",
        ),
    ],
)
def test_a_column_that_no_conditional_would_type_is_refused(
    tmp_path, operands, message
):
    found = reported(tmp_path, "union all", *operands)
    assert [item for item in found if item[1] == "error"] == [
        ("PIE-S2343", "error", message)
    ]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("operation", ["intersect all", "except distinct"])
def test_a_None_operand_of_a_set_that_compares(tmp_path, target, operation):
    answer = document(tmp_path, target, operation, "v = None", "v = price", "v = rate")
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    storage = answer["columns"][0]["representation"]["storage"]
    assert (storage["precision"], storage["scale"]) == (12, 4)
    if target == "mysql":
        assert "IF(TRUE, NULL" not in answer["sql"]


@pytest.mark.parametrize(
    "body",
    [
        "    from rows\n    select id, v = None\n",
        "    from none\n    select id\n\ntable none:\n    from rows\n    select id, v = None\n",
    ],
)
def test_a_None_output_that_no_set_reads_has_no_sql(tmp_path, body):
    source, contract = probe.temporal_project(
        tmp_path,
        "postgres",
        body,
        fields=FIELDS,
        representations=representations("postgres"),
    )
    _, data = probe.compile_case(tmp_path, source, contract)
    (blocker,) = json.loads(data)["blockers"]
    assert (blocker["code"], blocker["subject"]["detail"]) == (
        "PIE-B1003",
        "expression_evidence_missing",
    )


@pytest.mark.parametrize("local", [True, False])
def test_a_relation_let_with_a_None_output_is_no_item_of_its_own(tmp_path, local):
    """`emit-sql --all --output` writes only where every item has SQL."""
    part = "    from rows\n    group by item\n    select item, v = None, n = count()\n"
    if local:
        lines = "".join(f"    {line}\n" for line in part.splitlines())
        body = f"    let part:\n{lines}"
    else:
        body = ""
    whole = (
        "    let whole:\n        from rows\n        select item, v = id, n = small\n"
    )
    body += f"{whole}    union all whole, part\n"
    source, contract = probe.temporal_project(
        tmp_path,
        "postgres",
        body if local else f"{body}\ntable part:\n{part}",
        fields=FIELDS,
        representations=representations("postgres"),
    )
    probe.write_case(tmp_path, source)
    text = contract if isinstance(contract, str) else contract.decode()
    (tmp_path / "contract.json").write_text(text, encoding="utf-8", newline="\n")
    out = io.StringIO()
    arguments = ["--all", "--dialect", "postgres", "--emission-contract"]
    with contextlib.redirect_stdout(out), contextlib.chdir(tmp_path):
        code = cli.main(
            ["emit-sql", "--project", ".", *arguments, "contract.json"]
            + ["--output", "out", "--format", "json"]
        )
    items = json.loads(out.getvalue())["items"]
    if local:
        assert (code, [item["document"]["status"] for item in items]) == (
            0,
            ["VERIFIED"],
        )
        assert (tmp_path / "out" / "manifest.json").is_file()
        return
    answers = {item["owner"]["name"]: item["document"] for item in items}
    assert {name: answer["status"] for name, answer in answers.items()} == {
        "part": "BLOCKED",
        "result": "VERIFIED",
    }
    assert code == 1 and not (tmp_path / "out").exists()
    (blocker,) = answers["part"]["blockers"]
    assert "write that relation as a `let` of the query" in blocker["suggestion"]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize(
    "operands", [("v = item", "v = None"), ("v = None", "v = item")]
)
def test_a_None_column_takes_the_type_of_the_other_operands(tmp_path, target, operands):
    answer = document(tmp_path, target, "union all", *operands)
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    column = answer["columns"][0]["representation"]
    assert column["nullable"] is True
    assert column["storage"]["kind"] == (
        "pg_text" if target == "postgres" else "my_varchar"
    )
    none = 'CAST(NULL AS pg_catalog.text) COLLATE "C" AS "v"'
    assert (none if target == "postgres" else "NULL AS `v` FROM") in answer["sql"]


def test_a_postgres_union_all_takes_the_collation_from_the_non_null_operand(tmp_path):
    column = probe.text_column("pg_text")
    column["domain"]["collation"] = "pg_c_utf8"
    _, data = probe.temporal_case(
        tmp_path,
        "postgres",
        "    union all missing, present\n\n"
        "table missing:\n    from rows\n    select v = None\n\n"
        "table present:\n    from rows\n    select v = item\n",
        fields=[("item", "Text", False)],
        representations={"item": column},
    )
    answer = json.loads(data)
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    assert answer["columns"][0]["representation"]["domain"]["collation"] == "pg_c_utf8"
    assert 'CAST(NULL AS pg_catalog.text) AS "v"' in answer["sql"]


@pytest.mark.parametrize(
    ("operands", "written"),
    [
        (("v = amount", "v = Decimal(amount, 10, 2)"), "AS DECIMAL(21,2)) AS"),
        (("v = price", "v = None"), "NULL AS"),
        (("v = None", "v = note"), "NULL AS"),
    ],
)
def test_duckdb_writes_the_type_of_the_column_too(tmp_path, operands, written):
    tables = "".join(
        f"table part{i}:\n    from orders\n    select {items}\n\n"
        for i, items in enumerate(operands)
    )
    root = duck.write(
        tmp_path / "p",
        f"{tables}table result:\n    union all part0, part1\n",
        duck.contract(),
    )
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="table",
        name="result",
        dialect="duckdb",
        emission_contract="contract.json",
    )
    answer = json.loads(emission.document)
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    assert written in answer["sql"]


JOINED = (
    "    from rows\n    let more = rows\n    inner join more on more.id == rows.id\n"
)
NONE_OPERANDS = {
    "rows of a JOIN": JOINED + "    select item = rows.item, v = None, n = rows.id\n",
    "groups of a JOIN": "    from rows\n    left join few on few.id == rows.id\n"
    "    group by rows.item\n    select item = rows.item, v = None, n = count()\n",
    "groups": "    from rows\n    group by item\n    select item, v = None, n = count()\n",
    "groups, HAVING": "    from rows\n    group by item\n"
    "    select item, v = None, n = count()\n    having n > 1\n",
    "all rows as one": "    from rows\n    select item = None, v = None, n = count()\n",
    "a window": "    from rows\n"
    "    select item, v = None, n = row_number() window(order by id)\n    qualify n < 3\n",
    "a window over a JOIN": JOINED + "    select item = rows.item, v = None, "
    "n = row_number() window(order by rows.id)\n    qualify n < 3\n",
    "a limit": "    from rows\n    select item, v = None, n = id\n    order by n\n    limit 2\n",
}


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("operand", NONE_OPERANDS)
def test_a_None_stands_in_every_kind_of_select(tmp_path, target, operand):
    body = (
        "    union all typed, none\n\n"
        "table typed:\n    from rows\n    select item, v = price, n = id\n\n"
        "query few:\n    from rows\n    group by id\n    select id, n = count()\n\n"
        f"query none:\n{NONE_OPERANDS[operand]}"
    )
    answer = project(tmp_path, target, body)
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    null = f"CAST(NULL AS {NUMERIC}(9, 2))" if target == "postgres" else "NULL"
    assert (
        f"{null} AS {'`v`' if target == 'mysql' else chr(34) + 'v' + chr(34)}"
        in (answer["sql"])
    )
    # `check` says that the relation has no SQL of its own.
    assert {d["code"] for d in answer["diagnostics"]} == {"PIE-S2385"}


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("read", ["", "    where exists none\n"])
def test_a_let_with_a_None_output_warns_where_a_set_does_not_type_it(
    tmp_path, target, read
):
    body = (
        "    let none:\n        from rows\n        select id, v = None\n"
        "    let typed:\n        from rows\n        select id, v = item\n"
        "    let both:\n        union all none, typed\n"
        f"    from both\n{read}    select id, v\n"
    )
    answer = project(tmp_path, target, body)
    warned = {d["code"] for d in answer["diagnostics"]}
    assert (answer["status"], warned) == (
        ("BLOCKED", {"PIE-S2385"}) if read else ("VERIFIED", set())
    )


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("value", ["days(id)", "id > 1", "half", "1", '"x"', "1.5"])
def test_a_None_beside_a_value_of_every_type(tmp_path, target, value):
    source, contract = emitted(
        tmp_path, target, "except all", "v = None", f"v = {value}"
    )
    _, data = probe.compile_case(tmp_path, source, contract)
    answer = json.loads(data)
    assert answer["status"] == "VERIFIED", answer.get("blockers")


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_one_None_relation_has_the_type_of_each_set_that_reads_it(tmp_path, target):
    body = (
        "    from texts\n    inner join numbers on numbers.v == texts.id\n"
        "    select a = texts.v, b = numbers.v\n\n"
        "table none:\n    from rows\n    select id, v = None\n\n"
        "table typed:\n    from rows\n    select id, v = item\n\n"
        "table counted:\n    from rows\n    select id, v = small\n\n"
        "table texts:\n    union all none, typed\n\n"
        "table numbers:\n    union all counted, none\n"
    )
    answer = project(tmp_path, target, body)
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    if target == "postgres":
        assert "CAST(NULL AS pg_catalog.text)" in answer["sql"]
        assert "CAST(NULL AS pg_catalog.int2)" in answer["sql"]


@pytest.mark.parametrize("operation", ["union all", "intersect distinct", "except all"])
@pytest.mark.parametrize("operands", [("short", "code"), ("code", "short")])
def test_a_mysql_text_column_has_the_longest_storage(tmp_path, operation, operands):
    columns = {
        "short": probe.text_column("my_varchar", length=8),
        "code": probe.text_column("my_varchar", length=12, most=12),
    }
    first, second = operands
    _, data = probe.temporal_case(
        tmp_path,
        "mysql",
        f"    {operation} one, two\n\n"
        f"table one:\n    from rows\n    select v = {first}\n\n"
        f"table two:\n    from rows\n    select v = {second}\n",
        fields=[(name, "Text", False) for name in columns],
        representations=columns,
    )
    answer = json.loads(data)
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    column = answer["columns"][0]["representation"]
    assert column["storage"] == {"kind": "my_varchar", "length": 12}
    assert column["domain"]["max_characters"] == 12


def text_walk(tmp_path, target, columns, output, mode="distinct"):
    _, data = probe.temporal_case(
        tmp_path,
        target,
        "    let walk:\n"
        f"        recursive union {mode}:\n"
        "            anchor rows.seed\n"
        "            step rows.src, rows.dst\n"
        "    from walk\n"
        f"    select {output}\n",
        fields=[(name, "Text", False) for name in columns],
        representations=columns,
    )
    return json.loads(data)


@pytest.mark.parametrize("other", ["src", "dst"])
def test_postgres_case_conversion_only_uses_collations_that_supply_vertices(
    tmp_path, other
):
    columns = {name: probe.text_column("pg_text") for name in ("seed", "src", "dst")}
    for name, column in columns.items():
        if name != other:
            column["domain"]["collation"] = "en_US.utf8"
    answer = text_walk(tmp_path, "postgres", columns, "v = lower(vertex)")
    if other == "src":
        assert answer["status"] == "VERIFIED", answer.get("blockers")
        assert 'COLLATE pg_catalog."en_US.utf8"' in answer["sql"]
    else:
        (problem,) = answer["blockers"]
        assert problem["code"] == "PIE-B1005"
        assert problem["subject"]["detail"] == "text_case_collation_conflict"


def test_a_postgres_walk_lets_an_index_of_the_table_find_its_edges(tmp_path):
    """No storage stands between a step and the table, and no COLLATE beside its key. The collation
    `default` of the vertex gives way to that of the key."""
    columns = {name: probe.text_column("pg_text") for name in ("seed", "src", "dst")}
    columns["src"]["domain"]["collation"] = "en_US.utf8"
    for mode in ("distinct", "distinct as distances"):
        answer = text_walk(tmp_path, "postgres", columns, "vertex", mode)
        assert answer["status"] == "VERIFIED", answer.get("blockers")
        sql = answer["sql"]
        assert "MATERIALIZED" not in sql
        steps = re.findall(r' INNER JOIN ("\w+") ON \1\."c0" = "\w+"\."c1"', sql)
        assert len(steps) == (2 if mode.endswith("distances") else 1)
        # The seeds and the edges of each recursion.
        vertex = 'AS pg_catalog.text) COLLATE "default" AS "c0"'
        assert sql.count(vertex) == 2 * len(steps)
        assert answer["columns"][0]["representation"]["domain"]["collation"] == "C"


def mysql_walk(tmp_path, kind, collation, index, mode="distinct", reader=""):
    """The SQL of a walk over `src` and `dst` of the storage `kind`, whose shape declares `index`,
    or of the `reader` of a table `reach` that holds the walk."""
    if text := kind in ("my_varchar", "my_char"):
        column = probe.text_column(kind, length=8)
        column["domain"]["collation"] = collation
    else:
        domain = {"kind": "int_range", "min": "0", "max": "99"}
        column = {"storage": {"kind": kind}, "nullable": False, "domain": domain}
    files, contract = probe.temporal_project(
        tmp_path,
        "mysql",
        f"    let walk:\n        recursive union {mode}:\n"
        "            anchor rows.dst\n            step rows.src, rows.dst\n"
        "    from walk\n    select vertex\n",
        fields=[(name, "Text" if text else "Int", False) for name in ("src", "dst")],
        representations=dict.fromkeys(("src", "dst"), column),
    )
    shaped = files["main.pietto"].replace("source rows", f"    {index}\nsource rows")
    if reader:
        shaped = shaped.replace("table result:", "table reach:")
        shaped += f"\ntable result:\n{reader}"
    _, data = probe.compile_case(
        tmp_path, files | {"main.pietto": shaped}, contract, "preserve_literals"
    )
    answer = json.loads(data)
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    return answer["sql"]


@pytest.mark.parametrize(
    ("kind", "collation", "index", "served"),
    [
        ("my_int", "", "", False),
        ("my_int", "", "by_src = index(src)", True),
        ("my_uint", "", "by_src = index(src)", True),
        ("my_ubigint", "", "by_src = index(src)", True),
        ("my_year", "", "by_src = index(src)", True),
        ("my_int", "", "edge_key = unique(src)", True),
        ("my_int", "", "by_dst = index(dst, src)", False),
        # A longer key does not say in which order the index has its fields.
        ("my_int", "", "edge_key = unique(src, dst)", False),
        ("my_varchar", "utf8mb4_0900_bin", "by_src = index(src)", True),
        # An index under another collation does not serve the exact comparison, and one of a CHAR
        # has no trailing spaces.
        ("my_varchar", "utf8mb4_0900_ai_ci", "by_src = index(src)", False),
        ("my_char", "utf8mb4_0900_bin", "by_src = index(src)", False),
    ],
)
def test_a_mysql_walk_stores_its_edges_unless_their_table_has_an_index(
    tmp_path, kind, collation, index, served
):
    sql = mysql_walk(tmp_path, kind, collation, index)
    (edges,) = re.findall(r"`p1` AS \((.*?)\), `p2` AS ", sql)
    assert edges.endswith("LIMIT 18446744073709551615") is not served
    other = collation not in ("", "utf8mb4_0900_bin")
    assert ("`src` COLLATE utf8mb4_0900_bin" in edges) is other


def test_a_mysql_project_stores_each_step_that_another_one_reads(tmp_path):
    """MySQL would merge the steps into one join and begin it at edges that no seed reaches."""
    sql = mysql_walk(tmp_path, "my_int", "", "", "all limit 3")
    parts = re.findall(r"`p\d+` AS \((.*?)\)(?=, `p\d+` AS |\ SELECT /)", sql)
    every_row = " LIMIT 18446744073709551615"
    numbers = [f"CAST({n} AS SIGNED)" for n in range(4)]
    depths = {
        n: part.endswith(every_row)
        for part in parts
        for n, number in enumerate(numbers)
        if number in part
    }
    # The seeds are no step, and only the UNION ALL reads the last one.
    assert depths == {0: False, 1: True, 2: True, 3: False}
    assert every_row not in mysql_walk(tmp_path, "my_int", "", "", "all limit 1")


_BESIDE = "    inner join reach on reach.vertex == rows.src"
_GROUPS = "    group by vertex\n    select vertex, n = count()"


@pytest.mark.parametrize(
    ("reader", "stores"),
    [
        (f"    from rows\n{_BESIDE}\n    select vertex\n", True),
        (f"    from rows\n{_BESIDE} and vertex == 5\n    select vertex\n", False),
        ("    from reach\n    where vertex == 5\n    select vertex\n", False),
        (f"    from reach\n{_GROUPS}\n    having vertex == 5\n", False),
        ("    from rows\n    select near = any(r.vertex == 5 for r in reach)\n", False),
    ],
)
def test_a_mysql_project_stores_no_step_of_a_walk_whose_rows_it_tests(
    tmp_path, reader, stores
):
    """MySQL can begin at the few rows that a test keeps, and go back from them to the seeds. The
    equality of a JOIN is no such test."""
    sql = mysql_walk(tmp_path, "my_int", "", "", "all limit 3", reader)
    assert (" LIMIT 18446744073709551615" in sql) is stores


def test_a_postgres_missing_path_segment_preserves_the_destination_collation(tmp_path):
    columns = {name: probe.text_column("pg_text") for name in ("seed", "src", "dst")}
    columns["dst"]["domain"]["collation"] = "pg_c_utf8"
    answer = text_walk(
        tmp_path,
        "postgres",
        columns,
        "first_step = lower(path_1), second_step = upper(path_2)",
        "all limit 2 as paths",
    )
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    for column in answer["columns"]:
        assert column["representation"]["domain"]["collation"] == "pg_c_utf8"
    # The first two operands have only NULL in path_2. An explicit C
    # would conflict with the destination column's collation in the UNION.
    assert "CAST(NULL AS pg_catalog.text)" in answer["sql"]
    assert 'CAST(NULL AS pg_catalog.text) COLLATE "C"' not in answer["sql"]


@pytest.mark.parametrize(
    ("anchor", "destination"),
    [(0, 0), (8, 64), (64, 8), (8, 16383), (16383, 8), (16384, 8), (8, 16384)],
)
def test_a_mysql_walk_sizes_the_vertex_independently_of_the_edge_key(
    tmp_path, anchor, destination
):
    columns = {
        name: probe.text_column("my_text", length=65535, most=width)
        if width > 255
        else probe.text_column(
            "my_char" if name == "dst" else "my_varchar",
            length=max(1, width),
            most=width,
        )
        for name, width in (("seed", anchor), ("src", 65535), ("dst", destination))
    }
    columns["src"]["domain"]["collation"] = "utf8mb4_0900_ai_ci"
    columns["dst"]["domain"]["collation"] = "utf8mb4_0900_ai_ci"
    answer = text_walk(tmp_path, "mysql", columns, "vertex")
    width = max(anchor, destination)
    if width > 16383:
        (problem,) = answer["blockers"]
        assert problem["code"] == "PIE-B1002"
        assert problem["subject"]["detail"] == "set_column_storage_mismatch"
        assert "16383" in problem["suggestion"]
        assert "max_characters" in problem["suggestion"]
        return
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    domain = answer["columns"][0]["representation"]["domain"]
    assert domain["max_characters"] == width
    assert domain["collation"] == "utf8mb4_0900_bin"
    assert f"AS CHAR({max(1, width)}) CHARACTER SET utf8mb4)" in answer["sql"]
    assert "COLLATE utf8mb4_0900_bin = " in answer["sql"]


def test_a_None_of_an_earlier_query_and_a_Decimal_without_digits_have_no_type(tmp_path):
    source, _ = probe.temporal_project(
        tmp_path,
        "postgres",
        "    union all typed, passed\n\n"
        "table typed:\n    from rows\n    select v = item, w = free + 1\n\n"
        "table passed:\n    from none\n    select v, w = price\n\n"
        "table none:\n    from rows\n    select v = None, price\n",
        fields=[*FIELDS, ("free", "Decimal", False)],
        representations=(own := representations("postgres")) | {"free": own["rate"]},
    )
    probe.write_case(tmp_path, source)
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        assert cli.main(["check", "--project", str(tmp_path), "--format", "json"]) == 1
    found = json.loads(out.getvalue())["diagnostics"]
    assert [d["message"] for d in found if d["severity"] == "error"] == [
        "Set operand 2, field 1: the type of `v` is not known, as where it comes from a "
        "None of an earlier query; give it a typed value there, such as "
        "`x if test else None`",
        "Set operand 1, field 2: `w` is a computed Decimal of unknown digits; write its "
        "value as `Decimal(..., 18, 2)`, with the digits that it needs",
    ]


@pytest.mark.parametrize("select", ["rows.id", "row_number() window(order by rows.id)"])
def test_an_order_by_names_no_None_output(tmp_path, select):
    source, _ = probe.temporal_project(
        tmp_path,
        "postgres",
        f"{JOINED}    select n = {select}, v = None\n    order by v\n",
        fields=FIELDS,
        representations=representations("postgres"),
    )
    probe.write_case(tmp_path, source)
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        assert cli.main(["check", "--project", str(tmp_path), "--format", "json"]) == 1
    found = json.loads(out.getvalue())["diagnostics"]
    assert [d["code"] for d in found if d["severity"] == "error"] == ["PIE-S2380"]


@pytest.mark.parametrize("item", ["id", "half"])
def test_mysql_stores_no_column_of_nothing_but_None(tmp_path, item):
    """A NULL in every operand of a UNION ALL is a binary text there: 0 came back as "0"."""
    answer = document(
        tmp_path,
        "mysql",
        "except all",
        f"v = id, w = {item}",
        f"v = None, w = {item}",
        f"v = None, w = {item}",
    )
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    assert "EXCEPT DISTINCT (SELECT NULL AS `c0`, `u" in answer["sql"] or (
        "UNION ALL (SELECT NULL AS `c0`, `u" in answer["sql"]
    )


@pytest.mark.parametrize("key", ["id", "day"])
@pytest.mark.parametrize("join", ["inner", "left"])
@pytest.mark.parametrize("operation", ["union all", "union distinct"])
@pytest.mark.parametrize("filtered", [(), (0,), (1,), (2,), (0, 1, 2)])
def test_only_filtered_set_operands_guard_an_unsigned_bigint(
    tmp_path, key, join, operation, filtered
):
    """A checked read needs the WHERE of its own operand, if it has one."""
    parts = []
    for i in range(3):
        condition = f"    where id > {i}\n" if i in filtered else ""
        parts.append(
            f"table part{i}:\n    from rows\n{condition}    select v = owner, k = {key}\n\n"
        )
    entry = "".join(parts) + (
        f"table both:\n    {operation} part0, part1, part2\n\nquery result:"
    )
    query = (
        "    let o = both\n    from both\n"
        f"    {join} join o on o.v == both.v\n    select both.v\n"
    )
    _, data = probe.temporal_case(
        tmp_path,
        "mysql",
        query,
        entry=entry,
        fields=[("id", "Int", False), ("owner", "Int", True), ("day", "Date", True)],
        representations={
            "owner": {
                "storage": {"kind": "my_ubigint"},
                "domain": {"kind": "int_range", "min": "0", "max": str(2**63 - 1)},
                "nullable": True,
            }
        },
    )
    answer = json.loads(data)
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    sql = answer["sql"]
    for i in range(3):
        read = f"-(-`o{i}`.`c0`)"
        if i in filtered:
            check = f"`o{i}`.`kept`"
            assert (
                f"CASE WHEN {check} THEN {read}" in sql or f"IF({check}, {read}," in sql
            )
        else:
            assert f"SELECT {read} AS `c0`" in sql


def stored(target, postgres, mysql, domain, **digits):
    storage = {"kind": postgres if target == "postgres" else mysql, **digits}
    return {"storage": storage, "nullable": True, "domain": {"kind": domain}}


TYPED = [
    ("id", "Int", False),
    ("day", "Date", True),
    ("other_day", "Date", True),
    ("at", "Timestamp", True),
    ("exact", "Timestamp", True),
    ("seen", "Instant", True),
    ("sent", "Instant", True),
    ("uid", "UUID", True),
    ("owner", "UUID", True),
    ("ok", "Bool", True),
    ("data", "Bytes", True),
    ("short", "Bytes", True),
    ("doc", "Json", True),
    ("plain", "Json", True),
]


def typed(directory, target, body):
    """The document of `result` over a table with a column of every other type."""
    pg = target == "postgres"
    given = {
        "at": stored(
            target, "pg_timestamp", "my_datetime", "timestamp", fractional_seconds=0
        ),
        "seen": stored(
            target, "pg_timestamptz", "my_timestamp", "instant", fractional_seconds=0
        ),
        "sent": stored(
            target, "pg_timestamptz", "my_datetime", "instant", fractional_seconds=6
        ),
        "data": stored(target, "pg_bytea", "my_blob", "bytes"),
        "short": stored(
            target,
            "pg_bytea",
            "my_varbinary",
            "bytes",
            **({} if pg else {"length": 16}),
        ),
        "doc": stored(target, "pg_jsonb", "my_json", "json"),
        "plain": stored(target, "pg_json", "my_json", "json"),
    }
    zone = {"key": "session_time_zone", "scope": "statement", "value": "+00:00"}
    source, contract = probe.temporal_project(
        directory,
        target,
        body,
        fields=TYPED,
        representations=given,
        environment=() if pg else (zone,),
    )
    _, data = probe.compile_case(directory, source, contract)
    return json.loads(data)


def parts(*values):
    return "".join(
        f"\n\ntable part{i}:\n    from rows\n    select id, v = {value}"
        for i, value in enumerate(values)
    )


COMPARING = (
    "union distinct",
    "intersect all",
    "intersect distinct",
    "except all",
    "except distinct",
)
COLUMNS = {
    ("day", "other_day"): ("pg_date", "my_date"),
    ("None", "day"): ("pg_date", "my_date"),
    ("day", "date_of(exact)"): ("pg_date", "my_date"),
    ("at", "exact"): ("pg_timestamp", "my_datetime"),
    ("seen", "sent"): ("pg_timestamptz", "my_datetime"),
    ("uid", "owner"): ("pg_uuid", "my_uuid_bytes"),
    ("uid", "None", "coalesce(owner, uid)"): ("pg_uuid", "my_uuid_bytes"),
    ("id > 1", "ok"): ("pg_bool", "my_signed_bool"),
}


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("operation", ["union all", *COMPARING])
@pytest.mark.parametrize("values", COLUMNS)
def test_every_set_takes_the_types_whose_values_compare(
    tmp_path, target, operation, values
):
    names = ", ".join(f"part{i}" for i in range(len(values)))
    answer = typed(tmp_path, target, f"    {operation} {names}{parts(*values)}\n")
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    storage = answer["columns"][1]["representation"]["storage"]
    assert storage["kind"] == COLUMNS[values][target == "mysql"]
    # A time of fewer places gives each value with six, in both databases.
    assert storage.get("fractional_seconds", 6) == 6
    if target == "mysql" and "at" in values:
        assert answer["sql"].count("AS DATETIME(6))") == 1


READING = {
    "a JOIN": "    from both\n    inner join rows on rows.{key} == both.v\n    select both.v\n",
    "a group": "    from both\n    group by v\n    select v, n = count()\n",
    "an order": "    from both\n    select v\n    order by v desc nulls last\n    limit 3\n",
    "a set": "    except all both, part0\n",
    "an in": "    from rows\n    where {key} in only\n    select id\n\n"
    "table only:\n    from both\n    select v\n",
}


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("reader", READING)
@pytest.mark.parametrize("key", ["day", "exact", "sent", "uid"])
def test_a_set_of_such_a_type_is_read_as_any_relation(tmp_path, target, reader, key):
    both = f"\n\ntable both:\n    intersect all part0, part1{parts(key, key)}\n"
    answer = typed(tmp_path, target, READING[reader].format(key=key) + both)
    assert answer["status"] == "VERIFIED", answer.get("blockers")


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize(
    ("operation", "more", "moves"),
    [
        ("union all", "", True),
        ("union distinct", "", True),
        # With a Float the SQL is the groups of a UNION ALL.
        ("except distinct", ", f = Float(id)", True),
        ("intersect all", ", f = Float(id)", True),
        ("except distinct", "", False),
    ],
)
@pytest.mark.parametrize(
    ("key", "condition", "by_row"),
    [
        ("day", "v is None", True),
        ("exact", "id > 1 and not (v is not None)", True),
        ("sent", "v is None", True),
        # MySQL pushes no such date for these.
        ("uid", "v is None", False),
        ("day", "v is not None", False),
        ("day", "v is None or id > 1", False),
    ],
)
def test_mysql_tests_a_day_of_a_set_for_none_by_each_row(
    tmp_path, target, operation, more, moves, key, condition, by_row
):
    """Where each column is NOT NULL MySQL pushes `v = '0000-00-00'` into the operands, which it then
    refuses to read. A plain table keeps the test."""
    values = parts(f"{key}{more}", f"{key}{more}")
    both = f"\n\ntable both:\n    {operation} part0, part1{values}\n"
    for relation, pushed in (("both", moves and by_row), ("part0", False)):
        body = f"    from {relation}\n    where {condition}\n    select id\n"
        answer = typed(tmp_path / relation, target, body + both)
        assert answer["status"] == "VERIFIED", answer.get("blockers")
        assert ("<=> NULL)" in answer["sql"]) == (target == "mysql" and pushed)


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize(
    ("values", "storage"),
    [
        (("short", "data"), {"kind": "my_blob"}),
        (("short", "None"), {"kind": "my_varbinary", "length": 16}),
        (("plain", "None", "plain"), {"kind": "my_json"}),
    ],
)
def test_a_union_all_takes_bytes_and_json(tmp_path, target, values, storage):
    names = ", ".join(f"part{i}" for i in range(len(values)))
    answer = typed(tmp_path, target, f"    union all {names}{parts(*values)}\n")
    assert answer["status"] == "VERIFIED", answer.get("blockers")
    if target == "mysql":
        assert answer["columns"][1]["representation"]["storage"] == storage


@pytest.mark.parametrize("operation", COMPARING)
@pytest.mark.parametrize(("value", "name"), [("doc", "Json"), ("data", "Bytes")])
def test_a_set_that_compares_refuses_bytes_and_json(tmp_path, operation, value, name):
    body = f"    {operation} part0, part1{parts(value, value)}\n"
    answer = typed(tmp_path, "postgres", body)
    found = [d["message"] for d in answer["diagnostics"] if d["code"] == "PIE-S2344"]
    assert found == [
        f"Set operand {operand}, field 2: `v` is {name}, a type that only `union all` "
        "takes: the other set operations compare rows"
        for operand in (1, 2)
    ]


def test_a_postgres_union_all_joins_no_json_and_jsonb(tmp_path):
    body = f"    union all part0, part1{parts('doc', 'plain')}\n"
    answer = typed(tmp_path, "postgres", body)
    (found,) = [b for b in answer["blockers"] if b["code"] == "PIE-B1002"]
    assert found["subject"]["detail"] == "set_column_storage_mismatch"
    assert "from a view that converts it" in found["suggestion"]


def test_two_enums_of_one_name_are_told_apart_by_their_modules(tmp_path):
    module = (
        "enum Status:\n    open\n    done\n\n"
        "shape Order:\n    status: Status\n\n"
        'source {0}: Order = postgres.table("app.{0}")\n\n'
        "export source {0}\n"
    )
    modules = {f"{name}.pietto": module.format(name) for name in ("orders", "returns")}
    source, _ = probe.temporal_project(
        tmp_path,
        "postgres",
        "    union all one, two\n\n"
        "table one:\n    from orders\n    select status\n\n"
        "table two:\n    from returns\n    select status\n",
        modules=modules,
    )
    imports = "".join(
        f'from "{name}.pietto" import source {name}\n' for name in ("orders", "returns")
    )
    source["main.pietto"] = imports + "\n" + source["main.pietto"]
    probe.write_case(tmp_path, source)
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        cli.main(["check", "--project", str(tmp_path), "--format", "json"])
    errors = [
        d["message"]
        for d in json.loads(out.getvalue())["diagnostics"]
        if d["severity"] == "error"
    ]
    assert errors == [
        "Set operand 2, field 1 needs a type that goes with the others: `status` is "
        "Status of orders.pietto in operand 1, and `status` is Status of returns.pietto "
        "in operand 2"
    ]


SALES = """shape Sale:
    region: Text
    amount: Decimal(9, 2)

source sales: Sale = duckdb.arrow("sales")

table by_region:
    from sales
    group by region
    select region, revenue = sum(amount), kind = None

table grand:
    from sales
    select region = None, revenue = sum(amount), kind = "total"

table result:
    union all by_region, grand
"""


def test_the_subtotals_of_two_groups_in_duckdb(tmp_path):
    duckdb = pytest.importorskip("duckdb")
    text = {"kind": "text", "max_characters": 8, "encoding": "UTF8"}
    amount = {"precision": 9, "scale": 2}
    representations = {
        "region": {
            "storage": {"kind": "arrow_string"},
            "nullable": False,
            "domain": {**text, "collation": "C", "padding": "NO PAD"},
        },
        "amount": {
            "storage": {"kind": "arrow_decimal128", **amount},
            "nullable": False,
            "domain": {"kind": "decimal", **amount},
        },
    }
    source = duck.source_entry()
    source["selector"]["name"] = source["relation"]["name"] = "sales"
    source["fields"] = [
        {"ordinal": i, "name": name, "column": name, "representation": representation}
        for i, (name, representation) in enumerate(representations.items())
    ]
    root = duck.write(tmp_path / "p", SALES, duck.contract(source), header="")
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="table",
        name="result",
        dialect="duckdb",
        emission_contract="contract.json",
    )
    answer = json.loads(emission.document)
    assert answer["status"] == "VERIFIED", answer
    with contextlib.closing(duckdb.connect()) as database:
        database.execute(
            "CREATE TEMP TABLE pietto_arrow_0 (c0 VARCHAR, c1 DECIMAL(9, 2))"
        )
        database.execute(
            "INSERT INTO pietto_arrow_0 VALUES ('EAST', 1.50), ('EAST', 2), ('WEST', 4)"
        )
        rows = database.execute(answer["sql"]).fetchall()
    assert sorted(rows, key=repr) == [
        ("EAST", Decimal("3.50"), None),
        ("WEST", Decimal("4.00"), None),
        (None, Decimal("7.50"), "total"),
    ]
