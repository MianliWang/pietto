from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

import _pietto_cli_public as cli
from _pietto_sql_emission_document import MYSQL_HINT

DIALECTS = [("postgres.table", "postgres", '"'), ("mysql.table", "mysql", "`")]


@pytest.mark.parametrize(
    ("definitions", "field_type", "expected"),
    [
        (
            "type EmailText = Text\n",
            "EmailText",
            ("EmailText", "type_alias", "Text", "builtin"),
        ),
        (
            "type Email = Text\ntype WorkEmail = Email\n",
            "WorkEmail",
            ("WorkEmail", "type_alias", "Text", "builtin"),
        ),
        (
            "enum Status:\n    active\ntype StatusAlias = Status\n",
            "StatusAlias",
            ("StatusAlias", "type_alias", "Status", "enum"),
        ),
    ],
    ids=["direct", "chain", "enum"],
)
def test_alias_keeps_its_identity_and_expands_to_its_target(
    tmp_path: Path, definitions: str, field_type: str, expected: tuple[str, ...]
) -> None:
    source = (
        f"{definitions}shape User:\n    value: {field_type}\n"
        'source users: User = postgres.table("users")\n'
    )
    run = cli.run(
        "explain", cli.source(tmp_path, source).name, "--format", "json", cwd=tmp_path
    )

    assert run.code == 0 and run.json["diagnostics"] == []
    (users,) = run.json["metadata"]["sources"]
    (field,) = users["schema"]["fields"]
    value_type = field["type"]
    assert (
        value_type["name"],
        value_type["kind"],
        value_type["canonical_name"],
        value_type["canonical_kind"],
    ) == expected


@pytest.mark.parametrize(
    ("source", "expected"),
    [
        ("type A = A\n", [("PIE-S2003", "Type alias cycle involving A", 1)]),
        (
            "type A = B\ntype B = A\n",
            [("PIE-S2003", "Type alias cycle involving A", 1)],
        ),
        (
            "type A = B\ntype B = A\ntype C = C\n",
            [
                ("PIE-S2003", "Type alias cycle involving A", 1),
                ("PIE-S2003", "Type alias cycle involving C", 3),
            ],
        ),
    ],
    ids=["direct", "indirect", "source-order"],
)
def test_alias_cycles_report_pie_s2003_once_per_cycle_in_source_order(
    tmp_path: Path, source: str, expected: list[tuple[str, str, int]]
) -> None:
    assert [
        (d["code"], d["message"], d["location"]["line"])
        for d in _diagnostics(tmp_path, source)
    ] == expected


def test_unknown_alias_target_reports_only_pie_s2002(tmp_path: Path) -> None:
    source = "type A = Missing\ntype B = A\n"

    assert [d["code"] for d in _diagnostics(tmp_path, source)] == ["PIE-S2002"]


def test_constraint_returning_bool_alias_is_accepted(tmp_path: Path) -> None:
    source = (
        "type Predicate = Bool\nconstraint valid() -> Predicate:\n    return True\n"
    )

    assert _diagnostics(tmp_path, source) == []


def test_constraint_returning_text_alias_reports_pie_s2401(tmp_path: Path) -> None:
    source = "type Label = Text\nconstraint label() -> Label:\n    return True\n"

    assert [d["code"] for d in _diagnostics(tmp_path, source)] == ["PIE-S2401"]


def test_deep_alias_chain_returns_semantic_recursion_diagnostic(tmp_path: Path) -> None:
    aliases = [f"type Alias{index} = Alias{index + 1}\n" for index in range(1399)]
    aliases.append("type Alias1399 = Int\n")

    (diagnostic,) = _diagnostics(tmp_path, "".join(aliases))

    assert diagnostic["code"] == "PIE-S2006"
    assert diagnostic["severity"] == "error"
    assert "recursion limit" in diagnostic["message"]

    # A project follows the chain in a loop: it has no such limit.
    root = cli.project(tmp_path, {"main.pietto": "".join(aliases)})
    checked = cli.run("check", "--project", root, "--format", "json")
    assert (checked.code, checked.codes) == (0, [])


_ALIAS_TYPES = "type Age = Int\ntype Money = Decimal(12, 2)\ntype Cash = Money\n"
_ALIAS_RELATIONS = (
    "query filtered:\n"
    "    from orders\n"
    "    where age + 1 > 18 and amount * fee > 0\n"
    "    select:\n"
    "        id\n"
    "        older = age + 1\n"
    "        doubled = age * 2\n"
    "        gap = age - bonus\n"
    "        rest = age % 7\n"
    "        negated = -age\n"
    "        total = amount + fee\n"
    "        less = fee - 1\n"
    "    order by:\n"
    "        age * 2 desc\n"
    "        id\n"
    "table totals:\n"
    "    from orders\n"
    "    select:\n"
    "        total = sum(amount)\n"
    "        mean = avg(fee)\n"
    "        top = max(amount)\n"
    "        low = min(age)\n"
    "        ages = sum(age + 1)\n"
    "query ranked:\n"
    "    from orders\n"
    "    let older = age + 5\n"
    "    group by:\n"
    "        region\n"
    "    select:\n"
    "        region\n"
    "        r = rank() window(order by ages desc)\n"
    "        total = sum(amount)\n"
    "        ages = sum(age + 1)\n"
    "        older_ages = sum(older)\n"
    "        distinct_ages = count_distinct(age)\n"
    "    having:\n"
    "        total > 0\n"
)


def _alias_program(connector: str, *, aliased: bool) -> str:
    def typed(alias: str, base: str) -> str:
        return alias if aliased else base

    return (
        (_ALIAS_TYPES if aliased else "\n" * _ALIAS_TYPES.count("\n"))
        + "shape Order:\n"
        + "    id: Int\n"
        + "    region: Text\n"
        + f"    age: {typed('Age', 'Int')}\n"
        + f"    bonus: {typed('Age', 'Int')}\n"
        + f"    amount: {typed('Money', 'Decimal(12, 2)')}\n"
        + f"    fee: {typed('Cash', 'Decimal(12, 2)')}\n"
        + f'source orders: Order = {connector}("orders")\n'
        + _ALIAS_RELATIONS
    )


@pytest.mark.parametrize(
    ("connector", "dialect", "quote"), DIALECTS, ids=("postgres", "mysql")
)
def test_alias_operands_and_aggregate_arguments_emit_the_base_typed_sql(
    tmp_path: Path, connector: str, dialect: str, quote: str
) -> None:
    # Arithmetic and aggregates read an alias, alias chains included, as the
    # type it expands to: the program emits the bytes of its base-typed twin,
    # and computed outputs take the base type, not the alias.
    sql = _sql(tmp_path, _alias_program(connector, aliased=True), dialect)
    q = quote

    def int_sum(expression: str) -> str:
        if connector == "postgres.table":
            return (
                f"CAST(SUM(CAST({expression} AS pg_catalog.int8)) AS pg_catalog.int8)"
            )
        return f"SUM({expression})"

    ages = int_sum(f"({q}age{q} + 1)")
    older_ages = int_sum(f"({q}age{q} + 5)")
    rank = f"RANK() OVER (ORDER BY {ages} DESC)"
    if connector != "postgres.table":
        # MySQL returns a rank as BIGINT UNSIGNED, so it is cast to SIGNED.
        rank = f"CAST({rank} AS SIGNED)"
        assert sql == [
            f"SELECT {MYSQL_HINT}\n"
            f"    {q}id{q} AS {q}id{q},\n"
            f"    {q}age{q} + 1 AS {q}older{q},\n"
            f"    {q}age{q} * 2 AS {q}doubled{q},\n"
            f"    {q}age{q} - {q}bonus{q} AS {q}gap{q},\n"
            f"    {q}age{q} % 7 AS {q}rest{q},\n"
            f"    -{q}age{q} AS {q}negated{q},\n"
            f"    CAST({q}amount{q} + {q}fee{q} AS DECIMAL(13, 2)) AS {q}total{q},\n"
            f"    CAST({q}fee{q} - 1 AS DECIMAL(13, 2)) AS {q}less{q}\n"
            f"FROM {q}orders{q}\n"
            f"WHERE (({q}age{q} + 1) > 18) AND (({q}amount{q} * {q}fee{q}) > 0)\n"
            "ORDER BY\n"
            f"    {q}age{q} * 2 DESC,\n"
            f"    {q}id{q} ASC",
            f"SELECT {MYSQL_HINT}\n"
            f"    CAST(COALESCE(SUM({q}amount{q}), 0) AS DECIMAL(31, 2)) AS {q}total{q},\n"
            f"    CAST(ROUND((SUM({q}fee{q}) + 0.0000000000000) / COUNT({q}fee{q}), 12)"
            f" AS DECIMAL(22, 12)) AS {q}mean{q},\n"
            f"    MAX({q}amount{q}) AS {q}top{q},\n"
            f"    MIN({q}age{q}) AS {q}low{q},\n"
            f"    COALESCE({ages}, 0) AS {q}ages{q}\n"
            f"FROM {q}orders{q}",
            f"SELECT {MYSQL_HINT}\n"
            f"    ANY_VALUE({q}region{q}) AS {q}region{q},\n"
            f"    {rank} AS {q}r{q},\n"
            f"    CAST(SUM({q}amount{q}) AS DECIMAL(31, 2)) AS {q}total{q},\n"
            f"    {ages} AS {q}ages{q},\n"
            f"    {older_ages} AS {q}older_ages{q},\n"
            f"    COUNT(DISTINCT {q}age{q}) AS {q}distinct_ages{q}\n"
            f"FROM {q}orders{q}\n"
            "GROUP BY\n"
            f"    {q}region{q} COLLATE utf8mb4_0900_bin\n"
            "HAVING\n"
            f"    SUM({q}amount{q}) > 0",
        ]
    assert sql == _sql(tmp_path, _alias_program(connector, aliased=False), dialect)

    types = _output_types(tmp_path, _alias_program(connector, aliased=True))
    assert {
        key: types[key]
        for key in (
            ("filtered", "id"),
            ("filtered", "older"),
            ("filtered", "negated"),
            ("filtered", "total"),
            ("totals", "top"),
            ("totals", "low"),
            ("ranked", "total"),
            ("ranked", "ages"),
        )
    } == {
        ("filtered", "id"): ("builtin", "Int"),
        ("filtered", "older"): ("builtin", "Int"),
        ("filtered", "negated"): ("builtin", "Int"),
        ("filtered", "total"): ("builtin", "Decimal"),
        ("totals", "top"): ("builtin", "Decimal"),
        ("totals", "low"): ("builtin", "Int"),
        ("ranked", "total"): ("builtin", "Decimal"),
        ("ranked", "ages"): ("builtin", "Int"),
    }


_TEXT_BOOL_ALIAS_TYPES = (
    "type Email = Text\n"
    "type Handle = Email\n"
    "type Flag = Bool\n"
    "type Money = Decimal(12, 2)\n"
)


def _text_bool_alias_program(connector: str, relations: str, *, aliased: bool) -> str:
    # The base-typed twin keeps the alias lines blank, so both programs
    # report at the same line and column.
    def typed(alias: str, base: str) -> str:
        return alias if aliased else base

    return (
        (
            _TEXT_BOOL_ALIAS_TYPES
            if aliased
            else "\n" * _TEXT_BOOL_ALIAS_TYPES.count("\n")
        )
        + "shape Person:\n"
        + "    id: Int\n"
        + "    region: Text\n"
        + f"    email: {typed('Email', 'Text')}\n"
        + f"    handle: {typed('Handle', 'Text')}\n"
        + f"    flag: {typed('Flag', 'Bool')}\n"
        + f"    amount: {typed('Money', 'Decimal(12, 2)')}\n"
        + "    flagged = check(flag)\n"
        + "    flagged_ix = index(id) when flag\n"
        + "    id_key = unique(id)\n"
        + f'source people: Person = {connector}("people")\n'
        + relations
    )


_TEXT_BOOL_ALIAS_RELATIONS = (
    "query filtered:\n"
    "    from people\n"
    '    where flag and email like "a%" and handle not like "%!_x"\n'
    "    select:\n"
    "        id\n"
    "        lowered = lower(email)\n"
    "        trimmed = trim(handle)\n"
    "        length = len(lower(trim(email)))\n"
    '        hit = "x" not like handle\n'
    "query counted:\n"
    "    from people\n"
    "    group by:\n"
    "        region\n"
    "        flag\n"
    "    select:\n"
    "        region\n"
    "        flag\n"
    "        n = count(lower(email))\n"
    "        d = count_distinct(trim(handle))\n"
    "    having:\n"
    "        flag and n > 0\n"
    "table windowed:\n"
    "    from people\n"
    "    select:\n"
    "        id\n"
    "        previous = lag(email, 1, handle) window(order by id)\n"
    "        first = first_value(amount) window(partition by region order by id)\n"
)


@pytest.mark.parametrize(
    ("connector", "dialect", "quote"), DIALECTS, ids=("postgres", "mysql")
)
def test_alias_like_function_arguments_and_conditions_emit_base_typed_sql(
    tmp_path: Path, connector: str, dialect: str, quote: str
) -> None:
    # LIKE operands, scalar and window value function arguments, and where,
    # having, shape check and index conditions read an alias, alias chains
    # included, as the type it expands to: the program emits the bytes of its
    # base-typed twin, and computed outputs take the base type.
    def program(aliased: bool) -> str:
        return _text_bool_alias_program(
            connector, _TEXT_BOOL_ALIAS_RELATIONS, aliased=aliased
        )

    sql = _sql(tmp_path, program(True), dialect)
    q = quote
    lower, trim, length, exclude = (
        ("lower", "trim", "length", " EXCLUDE NO OTHERS")
        if q == '"'
        else ("LOWER", "TRIM", "CHAR_LENGTH", "")
    )
    measured = f"{length}({lower}({trim}({q}email{q})))"
    if q == '"':
        measured = f"CAST({measured} AS bigint)"
        assert sql == [
            "SELECT\n"
            f"    {q}id{q} AS {q}id{q},\n"
            f"    {lower}({q}email{q}) AS {q}lowered{q},\n"
            f"    {trim}({q}handle{q}) AS {q}trimmed{q},\n"
            f"    {measured} AS {q}length{q},\n"
            f"    'x' NOT LIKE {q}handle{q} ESCAPE '!' AS {q}hit{q}\n"
            f"FROM {q}people{q}\n"
            f"WHERE ({q}flag{q} AND ({q}email{q} LIKE 'a%' ESCAPE '!')) AND "
            f"({q}handle{q} NOT LIKE '%!_x' ESCAPE '!')",
            "SELECT\n"
            f"    {q}region{q} AS {q}region{q},\n"
            f"    {q}flag{q} AS {q}flag{q},\n"
            f"    COUNT({lower}({q}email{q})) AS {q}n{q},\n"
            f"    COUNT(DISTINCT {trim}({q}handle{q})) AS {q}d{q}\n"
            f"FROM {q}people{q}\n"
            "GROUP BY\n"
            f"    {q}region{q},\n"
            f"    {q}flag{q}\n"
            "HAVING\n"
            f"    {q}flag{q} AND (COUNT({lower}({q}email{q})) > 0)",
            "SELECT\n"
            f"    {q}id{q} AS {q}id{q},\n"
            f"    LAG({q}email{q}, 1, {q}handle{q}) OVER (ORDER BY {q}id{q} ASC) "
            f"AS {q}previous{q},\n"
            f"    FIRST_VALUE({q}amount{q}) OVER (PARTITION BY {q}region{q} ORDER BY "
            f"{q}id{q} ASC RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW{exclude}) "
            f"AS {q}first{q}\n"
            f"FROM {q}people{q}",
        ]
    assert sql == _sql(tmp_path, program(False), dialect)

    types = _output_types(tmp_path, program(True))
    assert {
        name: types[relation, name]
        for relation, name in types
        if relation == "filtered"
    } == {
        "id": ("builtin", "Int"),
        "lowered": ("builtin", "Text"),
        "trimmed": ("builtin", "Text"),
        "length": ("builtin", "Int"),
        "hit": ("builtin", "Bool"),
    }
    assert {
        name: types[relation, name]
        for relation, name in types
        if relation == "windowed"
    } == {
        "id": ("builtin", "Int"),
        "previous": ("builtin", "Text"),
        "first": ("builtin", "Decimal"),
    }


def test_alias_arguments_and_conditions_are_checked_as_their_base_type(
    tmp_path: Path,
) -> None:
    # An alias argument or condition is accepted or refused exactly where its
    # base type is; a refusal that names the argument type names the alias.
    def facts(
        relations: str, *, aliased: bool
    ) -> tuple[tuple[str, str, int, int], ...]:
        return _facts(
            tmp_path,
            _text_bool_alias_program("postgres.table", relations, aliased=aliased),
        )

    relations = (
        "query q:\n"
        "    from people\n"
        "    where amount\n"
        "    select:\n"
        "        id\n"
        '        m = matches(email, "^a")\n'
        '        s = len(email) + 1 if contains(handle, "@") else 0\n'
        "        a = lower(amount)\n"
        '        b = amount like "a%"\n'
        "        c = len(email) + email\n"
    )
    plus = (
        "Invalid operands for operator +: expected numeric operands; "
        "use `concat(...)` with `Text(n)` to join Text values"
    )
    refused = (
        (
            "PIE-S2202",
            "Expected Bool expression in where clause; a condition is a test: write `amount != 0`",
            18,
            11,
        ),
        (
            "PIE-S2104",
            "Invalid argument type for function lower at position 1: "
            "expected Text, got Money",
            23,
            13,
        ),
        (
            "PIE-S2105",
            "Invalid operands for operator like: expected Text operands",
            24,
            13,
        ),
        ("PIE-S2105", plus, 25, 13),
    )
    assert facts(relations, aliased=True) == refused
    assert facts(relations, aliased=False) == tuple(
        (code, message.replace("got Money", "got Decimal"), line, column)
        for code, message, line, column in refused
    )


def test_count_of_an_enum_alias_is_refused_as_count_of_the_enum(
    tmp_path: Path,
) -> None:
    # count and count_distinct read an alias of an enum, alias chains, let
    # values and derived fields included, as that enum: PIE-S2314 at check,
    # never a program that passes check and then fails to emit.
    def facts(*, aliased: bool) -> tuple[tuple[str, str, int, int], ...]:
        # The enum twin keeps the alias lines blank, so both programs report
        # at the same line and column.
        aliases = "type Phase = Status\ntype Stage = Phase\n" if aliased else "\n\n"
        state, stage = ("Phase", "Stage") if aliased else ("Status", "Status")
        return _facts(
            tmp_path,
            (
                f"enum Status:\n    active\n    closed\n{aliases}"
                "shape Order:\n"
                "    id: Int\n"
                "    region: Text\n"
                f"    state: {state}\n"
                f"    stage: {stage} | None\n"
                'source orders: Order = postgres.table("orders")\n'
                "table counted:\n"
                "    from orders\n"
                "    select:\n"
                "        n = count(state)\n"
                "query grouped:\n"
                "    from orders\n"
                "    group by:\n"
                "        region\n"
                "    select:\n"
                "        region\n"
                "        n = count(stage)\n"
                "        d = count_distinct(state)\n"
                "table via_let:\n"
                "    from orders\n"
                "    let v = stage\n"
                "    select:\n"
                "        n = count(v)\n"
                "table copied:\n"
                "    from orders\n"
                "    select:\n"
                "        id\n"
                "        state\n"
                "query recounted:\n"
                "    from copied\n"
                "    select:\n"
                "        n = count(state)\n"
            ),
        )

    count = "Aggregate function count expects concrete non-Any field argument, got "
    count_distinct = (
        "Aggregate function count_distinct expects Bool, Int, Float, Decimal, "
        "Text, Date, Timestamp, Duration, Instant, or UUID field argument, got "
    )
    assert facts(aliased=True) == (
        ("PIE-S2314", count + "Phase (Status)", 15, 13),
        ("PIE-S2314", count + "Stage (Phase)", 22, 13),
        ("PIE-S2314", count_distinct + "Phase (Status)", 23, 13),
        ("PIE-S2314", count + "Stage (Phase)", 28, 13),
        ("PIE-S2314", count + "Phase (Status)", 37, 13),
    )
    assert facts(aliased=False) == (
        ("PIE-S2314", count + "Status", 15, 13),
        ("PIE-S2314", count + "Status", 22, 13),
        ("PIE-S2314", count_distinct + "Status", 23, 13),
        ("PIE-S2314", count + "Status", 28, 13),
        ("PIE-S2314", count + "Status", 37, 13),
    )


def _diagnostics(tmp_path: Path, source: str) -> list[dict[str, Any]]:
    return cli.check(tmp_path, source).json["diagnostics"]


def _facts(tmp_path: Path, source: str) -> tuple[tuple[str, str, int, int], ...]:
    return tuple(
        (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
        for d in _diagnostics(tmp_path, source)
    )


def _sql(tmp_path: Path, source: str, dialect: str) -> list[str]:
    run = cli.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert run.code == 0 and run.json["diagnostics"] == []
    return [artifact["sql"] for artifact in run.json["artifacts"]]


def _output_types(
    tmp_path: Path, source: str
) -> dict[tuple[str, str], tuple[str, str]]:
    run = cli.run(
        "explain", cli.source(tmp_path, source).name, "--format", "json", cwd=tmp_path
    )
    assert run.code == 0 and run.json["diagnostics"] == []
    return {
        (relation["name"], field["name"]): (
            field["type"]["canonical_kind"],
            field["type"]["canonical_name"],
        )
        for relation in run.json["metadata"]["relations"]
        for field in relation["output_schema"]["fields"]
    }
