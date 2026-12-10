from __future__ import annotations

import json
import os
import re
import shlex
import subprocess
import sys
from pathlib import Path

import pytest

import pietto.cli as cli
from _pietto_semantic_join_asof import KEY, TIME, asof_query
from collections.abc import Callable
from dataclasses import replace
from pietto.errors import Diagnostic, Severity, SourceLocation
from pietto.ir import (
    AggregateCallIR,
    BinaryIR,
    CallIR,
    ComparisonIR,
    ConnectorIR,
    ExpressionIR,
    FieldId,
    FieldRefIR,
    FilterIR,
    JoinEqualityIR,
    JoinHopIR,
    JoinIR,
    JoinKindIR,
    LiteralIR,
    NullabilityIR,
    ProjectionIR,
    RelationIR,
    RelationInputIR,
    RelationInputRoleIR,
    RelationKindIR,
    RelationSourceIR,
    ResultPredicateIR,
    RowSchemaIR,
    ScriptIR,
    SourceIR,
    SourceSpan,
    SymbolId,
    SymbolNamespace,
    TypeKindIR,
    TypeRefIR,
)
from pietto.ir.model import LimitIR, OrderDirectionIR, OrderItemIR
from pietto.sql import SqlResult, emit_postgres_sql
from pietto.sql.joins import MYSQL, POSTGRESQL, render_conjunction_sql, render_join_sql
from pietto.sql import mysql_paired
from pietto.sql.mysql import emit_mysql_sql
from pietto.sql.mysql_render import MySqlRenderError
from pietto.sql.mysql_render import (
    quote_qualified_identifier as quote_mysql_identifier,
)
from pietto.sql.relations import render_relation_sql
from pietto.sql.render import IdentifierTooLongError, quote_qualified_identifier
from _pietto_cli_python_route import python_route

REPO_ROOT = Path(__file__).resolve().parents[1]
GOLDEN_INPUT = "tests/fixtures/postgres/join_mvp.pietto"
GOLDEN_SQL = "tests/fixtures/golden/emit_sql_join_mvp.sql"
# The same input through mysql.table, and its MySQL SQL.
MYSQL_GOLDEN_INPUT = "tests/fixtures/mysql/join_mvp.pietto"
MYSQL_GOLDEN_SQL = "tests/fixtures/golden/emit_mysql_join_mvp.sql"
DIALECTS = ("postgres", "mysql")
FULL_REFUSAL = (
    "PostgreSQL FULL JOIN {} needs an ON made only of equalities between Int "
    "fields of its two sides; Pietto does not rewrite other FULL JOIN conditions yet"
)
PENDING_FULL_REFUSAL = (
    "A SEMI or ANTI JOIN before FULL JOIN {} is not available in PostgreSQL "
    "emission yet"
)


def _for(dialect: str, postgresql: str) -> str:
    """The PostgreSQL SQL or message as MySQL spells it, for `dialect`.

    MySQL quotes with backticks where PostgreSQL uses double quotes; these
    tests use no double quote inside a literal.
    """

    if dialect == "postgres":
        return postgresql
    return postgresql.replace('"', "`").replace("PostgreSQL", "MySQL")


CUSTOMERS_FROM = 'FROM "shop"."customers" AS "customers"'
HAS_ORDERS = (
    'EXISTS (SELECT 1 FROM "shop"."orders" AS "o" '
    'WHERE "customers"."id" = "o"."customer_id")'
)
HAS_NO_BIG_ORDERS = (
    'NOT EXISTS (SELECT 1 FROM "shop"."orders" AS "o" '
    'WHERE ("customers"."id" = "o"."customer_id") AND ("o"."amount" > 100))'
)


def _golden_artifacts(dialect: str) -> dict[str, str]:
    """Each query of the golden input and its artifact of the golden SQL."""

    source_path, sql_path = GOLDENS[dialect]
    source = (REPO_ROOT / source_path).read_text(encoding="utf-8")
    names = [
        line.removeprefix("query ").removesuffix(":")
        for line in source.splitlines()
        if line.startswith("query ")
    ]
    golden = (REPO_ROOT / sql_path).read_text(encoding="utf-8")
    # emit-sql text: a `-- <name>` line, then the SQL ending with `;`.
    statements = golden.removesuffix(";\n").split(";\n\n")
    return {
        name: statement.removeprefix(f"-- {name}\n")
        for name, statement in zip(names, statements, strict=True)
    }


GOLDENS = {
    "postgres": (GOLDEN_INPUT, GOLDEN_SQL),
    "mysql": (MYSQL_GOLDEN_INPUT, MYSQL_GOLDEN_SQL),
}
GOLDEN_ARTIFACTS = {dialect: _golden_artifacts(dialect) for dialect in DIALECTS}
# The golden's queries with a JOIN block; every other query but
# named_customers ends in a tail `where [not] any(...)` existence filter.
GOLDEN_JOINS = frozenset(
    {
        "order_names",
        "customer_regions",
        "orders_or_customers",
        "order_customer_pairs",
        "order_region_pairs",
        "big_order_names",
        "orders_with_named_customers",
        "recent_order_regions",
        "regions_and_ordering_customers",
        "customer_peers",
        "order_stats",
        "orders_of_named_customers",
    }
)


# The golden's last-position existence filters, once a SEMI and an ANTI JOIN:
# a tail `where [not] any(...)` reads its relation under its own value alias.
GOLDEN_TAIL_ANY = {
    "customers_with_orders": HAS_ORDERS.replace('"o"', '"_pietto_value_1"'),
    "customers_without_big_orders": HAS_NO_BIG_ORDERS.replace(
        '"o"', '"_pietto_value_2"'
    ),
}


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize(
    "name",
    [
        name
        for name in GOLDEN_ARTIFACTS["postgres"]
        if name not in GOLDEN_JOINS and name != "named_customers"
    ],
)
def test_each_golden_tail_any_renders_its_reviewed_exists_filter(
    name: str, dialect: str
) -> None:
    lines = GOLDEN_ARTIFACTS[dialect][name].split("\n")
    start = next(index for index, line in enumerate(lines) if line.startswith("FROM "))

    assert lines[start:] == [
        _for(dialect, CUSTOMERS_FROM),
        _for(dialect, f"WHERE {GOLDEN_TAIL_ANY[name]}"),
    ]


@pytest.mark.parametrize("dialect", DIALECTS)
def test_complete_join_sql_matches_golden(
    dialect: str, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    source_path, sql_path = GOLDENS[dialect]
    monkeypatch.chdir(REPO_ROOT)

    assert cli.main(["emit-sql", str(source_path), "--dialect", dialect]) == 0
    emitted = capsys.readouterr()
    assert emitted.err == ""
    assert emitted.out.encode() == (REPO_ROOT / sql_path).read_bytes()


@pytest.mark.parametrize("mode", ["loose", "checked", "strict"])
def test_cli_join_golden_checks_and_emits_in_every_mode(
    mode: str, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.chdir(REPO_ROOT)
    assert cli.main(["check", GOLDEN_INPUT, "--check-mode", mode]) == 0
    checked = capsys.readouterr()
    assert checked.err == ""
    assert (
        cli.main(
            ["emit-sql", GOLDEN_INPUT, "--dialect", "postgres", "--check-mode", mode]
        )
        == 0
    )
    emitted = capsys.readouterr()
    assert emitted.err == ""
    assert emitted.out.encode() == (REPO_ROOT / GOLDEN_SQL).read_bytes()


def test_readme_quick_start_checks_strictly_and_emits_the_sql_it_prints(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The README quick start runs as written and prints the SQL it shows."""
    readme = (REPO_ROOT / "README.md").read_text(encoding="utf-8")
    section = readme.split("## Quick start", 1)[1].split("\n## ", 1)[0]
    blocks = re.findall(r"```(\w+)\n(.*?)```", section, re.S)
    assert [language for language, _ in blocks] == ["pietto", "bash", "sql"]
    source, commands, sql = (body for _, body in blocks)
    assert "`check` prints `OK: shop.pietto`" in section
    (tmp_path / "shop.pietto").write_text(source, encoding="utf-8")
    monkeypatch.chdir(tmp_path)
    check, emit = (shlex.split(line) for line in commands.splitlines())
    assert check[:2] == ["pietto", "check"] and emit[:2] == ["pietto", "emit-sql"]
    assert cli.main([*check[1:], "--check-mode", "strict", "--format", "json"]) == 0
    assert json.loads(capsys.readouterr().out)["diagnostics"] == []
    assert cli.main(check[1:]) == 0
    assert capsys.readouterr() == ("OK: shop.pietto\n", "")
    assert cli.main(emit[1:]) == 0
    assert capsys.readouterr() == (sql, "")


@pytest.mark.parametrize("output_format", ["text", "json"])
@pytest.mark.parametrize(
    ("dialect", "joins", "reason", "warning"),
    [
        (
            dialect,
            "    let p = peers\n    full join p on rows.name == p.name\n",
            _for(dialect, FULL_REFUSAL.format("p")),
            ("13:20", "this FULL JOIN equality is not between canonical Int fields"),
        )
        for dialect in DIALECTS
    ]
    + [
        (
            dialect,
            "    where any(rows.id == s.id for s in peers)\n"
            "    let p = peers\n    full join p on rows.id == p.id\n",
            _for(dialect, PENDING_FULL_REFUSAL.format("p")),
            (
                "14:5",
                "a `where any(...)` or `where not any(...)` filter comes before "
                "this FULL JOIN",
            ),
        )
        for dialect in DIALECTS
    ],
    ids=["text-full", "mysql-text-full", "semi-full", "mysql-semi-full"],
)
def test_cli_refuses_one_join_relation_and_keeps_other_artifacts(
    output_format: str,
    dialect: str,
    joins: str,
    reason: str,
    warning: tuple[str, str] | None,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = (
        "shape Row:\n    id: Int\n    name: Text\n"
        f'source rows: Row = {dialect}.table("shop.rows")\n'
        f'source peers: Row = {dialect}.table("shop.peers")\n'
        "query okay:\n    from rows\n    select:\n        id\n"
        "query refused:\n    from rows\n" + joins + "    select:\n        rows.id\n"
    )
    path = tmp_path / "refusal.pietto"
    path.write_text(source)
    assert (
        cli.main(
            ["emit-sql", str(path), "--dialect", dialect, "--format", output_format]
        )
        == 1
    )
    captured = capsys.readouterr()
    quote = "`" if dialect == "mysql" else '"'
    expected_sql = (
        f"SELECT\n    {quote}id{quote} AS {quote}id{quote}\n"
        f"FROM {quote}shop{quote}.{quote}rows{quote}"
    )
    backend = "MySQL" if dialect == "mysql" else "PostgreSQL"
    message = (
        f"{backend} SQL emission is not implemented for RelationIR: refused. {reason}"
    )
    warning_message = (
        None
        if warning is None
        else (
            f"Single-file SQL emission is unavailable because {warning[1]}; this "
            "warning does not change check's exit status, but emit-sql will "
            "refuse this relation."
        )
    )
    if output_format == "text":
        assert captured.out == f"-- okay\n{expected_sql};\n"
        assert captured.err == (
            (
                f"{path}:{warning[0]} PIE-S2385 warning: {warning_message}\n"
                if warning is not None
                else ""
            )
            + f"{path}:10:1 PIE-B1000 error: {message}\n"
        )
    else:
        assert captured.err == ""
        payload = json.loads(captured.out)
        assert payload["ok"] is False
        assert payload["cli_errors"] == []
        assert payload["artifacts"] == [
            {"kind": "relation", "name": "okay", "sql": expected_sql}
        ]
        diagnostics = payload["diagnostics"]
        assert len(diagnostics) == 1 + (warning is not None)
        if warning is not None:
            reported = diagnostics.pop(0)
            assert (reported["code"], reported["severity"]) == (
                "PIE-S2385",
                "warning",
            )
            assert reported["message"] == warning_message
            assert reported["location"]["path"] == str(path)
            assert (
                f"{reported['location']['line']}:{reported['location']['column']}"
                == warning[0]
            )
        diagnostic = diagnostics[0]
        assert diagnostic["code"] == "PIE-B1000"
        assert diagnostic["severity"] == "error"
        assert diagnostic["message"] == message
        assert diagnostic["location"]["path"] == str(path)
        assert diagnostic["location"]["line"] == 10
        assert diagnostic["location"]["column"] == 1


@pytest.mark.parametrize("command", ["check", "emit-sql"])
def test_join_golden_is_deterministic_across_hash_seeds(command: str) -> None:
    arguments = [
        sys.executable,
        "-P",
        "-c",
        "from pietto.cli import main; raise SystemExit(main())",
        command,
        GOLDEN_INPUT,
    ]
    if command == "emit-sql":
        arguments.extend(["--dialect", "postgres"])
    outputs = []
    for seed in ("0", "1"):
        # The child runs the install (R-L5-10); -I would drop PYTHONHASHSEED too.
        environment = {**os.environ, "PYTHONHASHSEED": seed}
        environment.pop("PYTHONPATH", None)
        completed = subprocess.run(
            arguments, cwd=REPO_ROOT, env=environment, capture_output=True, check=False
        )
        assert completed.returncode == 0, completed.stderr
        outputs.append((completed.stdout, completed.stderr))
    assert outputs[0] == outputs[1]


_ASOF_FULL = "let p2 = prices_id\n    full join p2 on orders.id == p2.id"


# PAIRS.md 5.3 P-S25-2 to 8 of the Phase77 qualification pack, in the order of
# mysql_paired.FORMS: each query's `asof_query` parts and the pack's MySQL SQL,
# its fragment counts (kind, asof JOINs, UNION ALLs, p2 and p3 right-only
# branches, the lateral WHERE).
_S25_LEFT = f"asof left join price on {KEY} and {TIME}"
_S25_INNER = f"asof inner join price on {KEY} and {TIME}"
_S25_BEFORE = f"{_ASOF_FULL}\n    let price = prices"
_S25_AFTER = f"    {_ASOF_FULL}\n"
_S25_P3 = "    let p3 = prices_id\n    full join p3 on orders.id == p3.id\n"
_S25_ORDERS = "`orders`.`product_id` = `price`.`product_id`) AND (`orders`.`ordered_at`"
_S25_PORT_12 = (
    "`__pietto_full`.`__pietto_full_1` = `price`.`product_id`) AND "
    "(`__pietto_full`.`__pietto_full_2`"
)
_S25_PORT_23 = (
    "`__pietto_full`.`__pietto_full_2` = `price`.`product_id`) AND "
    "(`__pietto_full`.`__pietto_full_3`"
)
_S25_FORMS: dict[str, tuple[dict[str, str], tuple[object, ...]]] = {
    "full_before": (
        {"join": _S25_LEFT, "let": _S25_BEFORE},
        ("LEFT", 1, 1, 1, 0, _S25_PORT_12),
    ),
    "full_before_inner": (
        {"join": _S25_INNER, "let": _S25_BEFORE},
        ("INNER", 1, 1, 1, 0, _S25_PORT_12),
    ),
    "full_after": (
        {"join": _S25_LEFT, "after": _S25_AFTER},
        ("LEFT", 2, 1, 1, 0, _S25_ORDERS),
    ),
    "full_after_inner": (
        {"join": _S25_INNER, "after": _S25_AFTER},
        ("INNER", 2, 1, 1, 0, _S25_ORDERS),
    ),
    "between_fulls": (
        {"join": _S25_LEFT, "let": _S25_BEFORE, "after": _S25_P3},
        ("LEFT", 2, 3, 2, 1, _S25_PORT_12),
    ),
    "full_inner_ids": (
        {
            "join": _S25_INNER,
            "let": _S25_BEFORE,
            "select": "select order_id = orders.id, full_id = p2.id, "
            "c = price.amount_cents",
        },
        ("INNER", 1, 1, 1, 0, _S25_PORT_23),
    ),
    "two_fulls_inner": (
        {
            "join": _S25_INNER,
            "let": _S25_BEFORE,
            "after": _S25_P3,
            "select": "select order_id = orders.id, first_full_id = p2.id, "
            "second_full_id = p3.id, c = price.amount_cents",
        },
        ("INNER", 2, 3, 2, 1, _S25_PORT_23),
    ),
}
# Every name of the seven files, the `mysql.table` locator parts included.
_S25_NAMES = (
    "Order Price PriceOn Price3 PriceId PriceTwo PriceNone Rate PriceKeyed id"
    " product_id region ordered_at ordered_on week_start score amount valid_from"
    " valid_to valid_on amount_cents price_key on_key p3_key id_key a_key b_key"
    " rate_key order_price o p orders prices prices_on prices3 prices_id"
    " prices_two prices_none rates prices_keyed shop price_table q price p2 p3"
    " order_id c full_id first_full_id second_full_id"
).split()
_S25_FOLDS = list(dict.fromkeys(name.lower() for name in _S25_NAMES))
# Price and price stay equal ignoring case, as in the forms.
_S25_RENAMES = {
    "short": {
        name: ("N" if name[0].isupper() else "n") + str(_S25_FOLDS.index(name.lower()))
        for name in _S25_NAMES
    },
    "63_bytes": {name: name + "_" * (63 - len(name)) for name in _S25_NAMES},
}


def _s25_form(name: str) -> str:
    return asof_query(connector="mysql", **_S25_FORMS[name][0])


def _s25_emit(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], source: str, *options: str
) -> tuple[int, str]:
    path = tmp_path / "shop.pietto"
    # A carriage return unpairs a file, so Windows must not write one.
    path.write_text(source, encoding="utf-8", newline="\n")
    code = cli.main(["emit-sql", str(path), "--dialect", "mysql", *options])
    return code, capsys.readouterr().out


@pytest.mark.parametrize("rename", ["none", *_S25_RENAMES])
@pytest.mark.parametrize("name", list(_S25_FORMS))
def test_mysql_emits_an_asof_join_beside_a_full_join_in_a_paired_file(
    name: str, rename: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The pack's SQL with only the file's names changed; empty lines and the
    final newline do not count."""

    source, expected = _s25_form(name), _S25_FORMS[name][1]
    names = _S25_RENAMES.get(rename, {})
    if rename == "short":
        source = source.replace("\n\n", "\n\n\n")
    elif rename != "none":
        source = "\n".join(line for line in source.split("\n") if line)
    source = re.sub(
        r"[A-Za-z_]\w*", lambda match: names.get(match[0], match[0]), source
    )
    code, output = _s25_emit(tmp_path, capsys, source, "--format", "json")
    document = json.loads(output)
    assert (code, document["diagnostics"]) == (0, [])
    assert [item["name"] for item in document["artifacts"]] == [
        names.get(label, label) for label in ("price_table", "q")
    ]
    back = {new: old for old, new in names.items()}
    sql = re.sub(
        r"`([^`]*)`",
        lambda match: f"`{back.get(match[1], match[1])}`",
        document["artifacts"][1]["sql"],
    )
    kind, asof, unions, p2, p3, where = expected
    counts = {
        "LATERAL": asof,
        f"{kind} JOIN LATERAL (SELECT * FROM `shop`.`prices` AS `price` WHERE "
        f"({where} >= `price`.`valid_from`) ORDER BY `price`.`valid_from` DESC "
        "LIMIT 1) AS `price` ON TRUE": asof,
        "UNION ALL": unions,
        "RIGHT JOIN `shop`.`prices_id` AS `p2` ON `orders`.`id` = `p2`.`id`\n"
        "WHERE `orders`.`id` IS NULL\n) AS `__pietto_full`": p2,
        "RIGHT JOIN `shop`.`prices_id` AS `p3` ON "
        "`__pietto_full`.`__pietto_full_0` = `p3`.`id`\n"
        "WHERE `__pietto_full`.`__pietto_full_0` IS NULL\n) AS `__pietto_full`": p3,
    }
    assert {fragment: sql.count(fragment) for fragment in counts} == counts


def test_mysql_text_output_emits_a_paired_s25_file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    code, output = _s25_emit(tmp_path, capsys, _s25_form("between_fulls"))
    assert code == 0
    assert output.count("UNION ALL") == 3 and output.count("LEFT JOIN LATERAL") == 2


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.


SPAN = SourceSpan(
    path="join-emission.pietto", line=3, column=5, end_line=3, end_column=9
)


LONG_BINDING = "r" * 64


# The relation each binding reads, and the SQL name of each relation.
RELATIONS = {
    "orders": "orders",
    "o": "orders",
    "o2": "orders",
    "_pietto_any_1": "orders",
    "customers": "customers",
    "customer": "customers",
    "peer": "customers",
    "region": "regions",
    LONG_BINDING: "regions",
    "c": "named_customers",
    "lines": "lines",
    "ship": "shipments",
}


NAMES = {
    "orders": ("shop", "orders"),
    "customers": ("shop", "customers"),
    "regions": ("shop", "regions"),
    "named_customers": ("named_customers",),
    "lines": ("shop", "lines"),
    "shipments": ("shop", "shipments"),
}


INNER, LEFT, RIGHT, FULL, CROSS, SEMI, ANTI = (
    JoinKindIR.INNER,
    JoinKindIR.LEFT,
    JoinKindIR.RIGHT,
    JoinKindIR.FULL,
    JoinKindIR.CROSS,
    JoinKindIR.SEMI,
    JoinKindIR.ANTI,
)


# A relationship equality, source field first; both fields are Int unless the
# pair names their type.
Pair = tuple[str, str] | tuple[str, str, TypeRefIR]


JoinSpec = tuple[JoinKindIR, str, tuple[Pair, ...], ExpressionIR | None]


def _type(
    name: str,
    nullability: NullabilityIR = NullabilityIR.NON_NULL,
    *,
    alias: str | None = None,
) -> TypeRefIR:
    return TypeRefIR(
        symbol=SymbolId(SymbolNamespace.TYPE, alias or name),
        canonical_symbol=SymbolId(SymbolNamespace.TYPE, name),
        declared_name=alias or name,
        canonical_name=name,
        kind=TypeKindIR.BUILTIN if alias is None else TypeKindIR.TYPE_ALIAS,
        canonical_kind=TypeKindIR.BUILTIN,
        nullability=nullability,
    )


INT = _type("Int")


TEXT = _type("Text")


FLOAT = _type("Float")


BOOL = _type("Bool")


def _read(
    bindings: tuple[str, ...], text: str, value_type: TypeRefIR = INT
) -> FieldRefIR:
    """The field `<binding>.<field>` of the input with that binding."""

    binding, name = text.split(".")
    return FieldRefIR(
        span=SPAN,
        value_type=value_type,
        name=name,
        qualifier=(binding,),
        field=FieldId(
            owner=SymbolId(SymbolNamespace.RELATION, RELATIONS[binding]),
            name=name,
            input=bindings.index(binding),
        ),
    )


def _compare(left: ExpressionIR, operator: str, right: ExpressionIR) -> ComparisonIR:
    return ComparisonIR(
        span=SPAN, value_type=BOOL, left=left, operator=operator, right=right
    )


def _binary(
    left: ExpressionIR, operator: str, right: ExpressionIR, value_type: TypeRefIR = BOOL
) -> BinaryIR:
    return BinaryIR(
        span=SPAN, value_type=value_type, left=left, operator=operator, right=right
    )


def _literal(value: int | str, value_type: TypeRefIR = INT) -> LiteralIR:
    return LiteralIR(span=SPAN, value_type=value_type, value=value)


def _join(
    kind: JoinKindIR,
    source: str,
    *pairs: Pair,
    on: ExpressionIR | None = None,
) -> JoinSpec:
    """A JOIN from `source`, with one hop of `pairs` (source = target) if any."""

    return (kind, source, pairs, on)


def _relation(
    bindings: tuple[str, ...], *joins: JoinSpec, name: str = "q"
) -> RelationIR:
    """A relation whose input k has the binding `bindings[k]`."""

    rows = [0]
    built: list[JoinIR] = []
    for ordinal, (kind, source, pairs, on) in enumerate(joins, start=1):
        source_input = bindings.index(source)
        equalities = tuple(
            JoinEqualityIR(
                left=_read(bindings, left, *value_type),
                right=_read(bindings, right, *value_type),
            )
            for left, right, *value_type in pairs
        )
        hop = JoinHopIR("link", source_input, ordinal, equalities, SPAN)
        built.append(
            JoinIR(
                ordinal=ordinal,
                kind=kind,
                source_input=source_input,
                source_inferred=False,
                target_input=ordinal,
                hops=(hop,) if equalities else (),
                condition=on,
                null_extends={
                    LEFT: (ordinal,),
                    RIGHT: tuple(rows),
                    FULL: (*rows, ordinal),
                }.get(kind, ()),
                span=SPAN,
            )
        )
        if kind not in (SEMI, ANTI):
            rows.append(ordinal)
    inputs = tuple(
        RelationInputIR(
            ordinal=ordinal,
            role=RelationInputRoleIR.TARGET if ordinal else RelationInputRoleIR.FROM,
            target=SymbolId(SymbolNamespace.RELATION, RELATIONS[binding]),
            binding=binding,
            visible=ordinal == 0 or joins[ordinal - 1][0] not in (SEMI, ANTI),
            span=SPAN,
        )
        for ordinal, binding in enumerate(bindings)
    )
    return RelationIR(
        symbol=SymbolId(SymbolNamespace.RELATION, name),
        name=name,
        kind=RelationKindIR.QUERY,
        source=RelationSourceIR(target=inputs[0].target, name=bindings[0], span=SPAN),
        filter=None,
        projections=(),
        row_schema=RowSchemaIR(fields=()),
        span=SPAN,
        inputs=inputs,
        joins=tuple(built),
    )


def _sql(relation: RelationIR, dialect: str = "postgres") -> str:
    """The FROM and JOIN lines, then a WHERE of the pending filters, if any."""

    quote = (
        quote_qualified_identifier if dialect == "postgres" else quote_mysql_identifier
    )
    lines, filters = render_join_sql(
        relation,
        [
            f"{quote(NAMES[item.target.name])} AS {quote((item.binding,))}"
            for item in relation.inputs
        ],
        POSTGRESQL if dialect == "postgres" else MYSQL,
    )
    if filters:
        lines = (*lines, f"WHERE {render_conjunction_sql(filters)}")
    return "\n".join(lines)


OC = ("orders", "customer")


OCR = ("orders", "customer", "region")


CO = ("customers", "o")


CP = ("customers", "peer")


COR = ("customers", "o", "region")


CORP = ("customers", "o", "region", "peer")


LS = ("lines", "ship")


REGION = '"shop"."regions" AS "region"'


PEER = '"shop"."customers" AS "peer"'


ORDER_CUSTOMER = ("orders.customer_id", "customer.id")


ORDER_BUYER = ("orders.buyer", "customer.name", TEXT)


CUSTOMER_ORDER = ("customers.id", "o.customer_id")


CUSTOMER_REGION = ("customers.region_id", "region.id")


LINE_SHIP = (("lines.ord_id", "ship.ord_id"), ("lines.line_no", "ship.line_no"))


CUSTOMER_REGION_SQL = '"customers"."region_id" = "region"."id"'


PEER_IS_CUSTOMER_SQL = '"peer"."id" = "customers"."id"'


BIG_ORDER = _compare(_read(CORP, "o.amount"), ">", _literal(100))


PEER_IS_CUSTOMER = _compare(_read(CORP, "peer.id"), "==", _read(CORP, "customers.id"))


def _order_customer(left: TypeRefIR = INT, right: TypeRefIR = INT) -> ComparisonIR:
    return _compare(
        _read(OC, "orders.customer_id", left), "==", _read(OC, "customer.id", right)
    )


def _full_on(left: str, operator: str, right: ExpressionIR | str) -> JoinSpec:
    """A FULL JOIN of `customer` from `orders` on one comparison."""

    return _join(
        FULL,
        "orders",
        on=_compare(
            _read(OC, left),
            operator,
            _read(OC, right) if isinstance(right, str) else right,
        ),
    )


@pytest.mark.parametrize(
    ("relation", "expected"),
    [
        pytest.param(
            _relation(
                CORP,
                _join(SEMI, "customers", CUSTOMER_ORDER),
                _join(LEFT, "customers", CUSTOMER_REGION),
                _join(RIGHT, "customers", on=PEER_IS_CUSTOMER),
            ),
            f"LEFT JOIN {REGION} ON {CUSTOMER_REGION_SQL}\n"
            f"RIGHT JOIN {PEER} ON ({PEER_IS_CUSTOMER_SQL}) AND ({HAS_ORDERS})",
            id="semi-left-right",
        ),
        pytest.param(
            _relation(
                CORP,
                _join(SEMI, "customers", CUSTOMER_ORDER),
                _join(RIGHT, "customers", CUSTOMER_REGION),
                _join(FULL, "customers", on=PEER_IS_CUSTOMER),
            ),
            f"RIGHT JOIN {REGION} ON ({CUSTOMER_REGION_SQL}) AND ({HAS_ORDERS})\n"
            f"FULL JOIN {PEER} ON {PEER_IS_CUSTOMER_SQL}",
            id="semi-right-full",
        ),
        pytest.param(
            _relation(
                CORP,
                _join(ANTI, "customers", CUSTOMER_ORDER, on=BIG_ORDER),
                _join(INNER, "customers", CUSTOMER_REGION),
                _join(RIGHT, "customers", on=PEER_IS_CUSTOMER),
            ),
            f"INNER JOIN {REGION} ON {CUSTOMER_REGION_SQL}\n"
            f"RIGHT JOIN {PEER} ON ({PEER_IS_CUSTOMER_SQL}) AND ({HAS_NO_BIG_ORDERS})",
            id="anti-inner-right",
        ),
        pytest.param(
            _relation(
                ("customers", "o", "o2", "peer"),
                _join(SEMI, "customers", CUSTOMER_ORDER),
                _join(ANTI, "customers", ("customers.id", "o2.customer_id")),
                _join(RIGHT, "customers", on=PEER_IS_CUSTOMER),
            ),
            f"RIGHT JOIN {PEER} ON ({PEER_IS_CUSTOMER_SQL}) AND ({HAS_ORDERS}) AND "
            '(NOT EXISTS (SELECT 1 FROM "shop"."orders" AS "o2" '
            'WHERE "customers"."id" = "o2"."customer_id"))',
            id="semi-anti-right",
        ),
        pytest.param(
            _relation(
                ("customers", "region", "o"),
                _join(RIGHT, "customers", CUSTOMER_REGION),
                _join(SEMI, "customers", CUSTOMER_ORDER),
            ),
            f"RIGHT JOIN {REGION} ON {CUSTOMER_REGION_SQL}\nWHERE {HAS_ORDERS}",
            id="right-semi",
        ),
    ],
)
@pytest.mark.parametrize("dialect", DIALECTS)
def test_pending_filters_enter_the_next_right_join_in_join_order(
    relation: RelationIR, expected: str, dialect: str
) -> None:
    if dialect == "mysql" and any(join.kind is FULL for join in relation.joins):
        # MySQL has no FULL JOIN; its emitter renders one as a derived table.
        with pytest.raises(MySqlRenderError, match="^MySQL has no FULL JOIN$"):
            _sql(relation, dialect)
        return
    assert _sql(relation, dialect) == _for(dialect, f"{CUSTOMERS_FROM}\n{expected}")


@pytest.mark.parametrize(
    ("relation", "binding"),
    [
        pytest.param(
            _relation(
                COR,
                _join(SEMI, "customers", CUSTOMER_ORDER),
                _join(FULL, "customers", CUSTOMER_REGION),
            ),
            "region",
            id="semi-full",
        ),
        pytest.param(
            _relation(
                ("customers", "o", "region", "o2", "peer"),
                _join(SEMI, "customers", CUSTOMER_ORDER),
                _join(RIGHT, "customers", CUSTOMER_REGION),
                _join(SEMI, "customers", ("customers.id", "o2.customer_id")),
                _join(FULL, "customers", ("customers.id", "peer.id")),
            ),
            "peer",
            id="semi-right-semi-full",
        ),
        pytest.param(
            _relation(
                ("customers", "o", "peer"),
                _join(ANTI, "customers", CUSTOMER_ORDER),
                _join(
                    FULL,
                    "customers",
                    on=_compare(
                        _read(("customers", "o", "peer"), "peer.name", TEXT),
                        "==",
                        _read(("customers", "o", "peer"), "customers.name", TEXT),
                    ),
                ),
            ),
            "peer",
            id="anti-then-a-text-full",
        ),
    ],
)
@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_full_join_after_a_pending_filter_is_refused(
    relation: RelationIR, binding: str, dialect: str
) -> None:
    with pytest.raises((ValueError, MySqlRenderError)) as raised:
        _sql(relation, dialect)

    assert str(raised.value) == _for(dialect, PENDING_FULL_REFUSAL.format(binding))


@pytest.mark.parametrize(
    ("relation", "binding"),
    [
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    on=_compare(
                        _read(OC, "orders.buyer", TEXT),
                        "==",
                        _read(OC, "customer.name", TEXT),
                    ),
                ),
            ),
            "customer",
            id="text-key",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    on=_compare(
                        _read(OC, "orders.amount"),
                        "==",
                        _read(OC, "customer.score", FLOAT),
                    ),
                ),
            ),
            "customer",
            id="int-and-float",
        ),
        pytest.param(
            _relation(OC, _full_on("orders.customer_id", "==", _literal(1))),
            "customer",
            id="int-field-and-literal",
        ),
        pytest.param(
            _relation(OC, _full_on("customer.id", "==", "customer.region_id")),
            "customer",
            id="two-target-fields",
        ),
        pytest.param(
            _relation(
                OCR,
                _join(INNER, "orders", ORDER_CUSTOMER),
                _join(
                    FULL,
                    "orders",
                    on=_compare(
                        _read(OCR, "orders.customer_id"),
                        "==",
                        _read(OCR, "customer.id"),
                    ),
                ),
            ),
            "region",
            id="two-earlier-inputs",
        ),
        pytest.param(
            _relation(OC, _full_on("orders.customer_id", "<", "customer.id")),
            "customer",
            id="not-an-equality",
        ),
        pytest.param(
            _relation(OC, _full_on("orders.customer_id", "!=", "customer.id")),
            "customer",
            id="not-equal",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    on=_binary(
                        _order_customer(),
                        "and",
                        _binary(
                            _order_customer(),
                            "and",
                            _compare(
                                _read(OC, "orders.id"), "!=", _read(OC, "customer.id")
                            ),
                        ),
                    ),
                ),
            ),
            "customer",
            id="nested-and-bad-leaf",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    on=_binary(
                        _order_customer(),
                        "or",
                        _compare(
                            _read(OC, "orders.id"), "==", _read(OC, "customer.id")
                        ),
                    ),
                ),
            ),
            "customer",
            id="or",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    on=_compare(
                        _binary(_read(OC, "orders.customer_id"), "+", _literal(0), INT),
                        "==",
                        _read(OC, "customer.id"),
                    ),
                ),
            ),
            "customer",
            id="computed-operand",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    ORDER_CUSTOMER,
                    on=_compare(
                        _read(OC, "customer.name", TEXT),
                        "==",
                        _read(OC, "orders.buyer", TEXT),
                    ),
                ),
            ),
            "customer",
            id="int-hop-and-text-on",
        ),
        pytest.param(
            _relation(OC, _join(FULL, "orders", ORDER_BUYER)),
            "customer",
            id="text-hop",
        ),
        pytest.param(
            _relation(
                OC, _join(FULL, "orders", ("orders.score", "customer.score", FLOAT))
            ),
            "customer",
            id="float-hop",
        ),
        pytest.param(
            _relation(
                LS,
                _join(FULL, "lines", LINE_SHIP[0], ("lines.code", "ship.code", TEXT)),
            ),
            "ship",
            id="composite-hop-with-a-text-pair",
        ),
        pytest.param(
            _relation(
                OC,
                _join(
                    FULL,
                    "orders",
                    ORDER_BUYER,
                    on=_compare(
                        _read(OC, "customer.region_id"),
                        "==",
                        _read(OC, "orders.amount"),
                    ),
                ),
            ),
            "customer",
            id="text-hop-and-int-on",
        ),
    ],
)
@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_full_join_on_anything_else_is_refused(
    relation: RelationIR, binding: str, dialect: str
) -> None:
    with pytest.raises((ValueError, MySqlRenderError)) as raised:
        _sql(relation, dialect)

    assert str(raised.value) == _for(dialect, FULL_REFUSAL.format(binding))


def test_a_join_binding_postgresql_would_truncate_is_refused() -> None:
    bindings = ("orders", LONG_BINDING)
    relation = replace(
        _relation(bindings, _join(CROSS, "orders")),
        projections=(_projection("id", _read(bindings, "orders.id")),),
    )

    with pytest.raises(IdentifierTooLongError) as raised:
        render_relation_sql(
            relation,
            sources={
                item.symbol: item
                for item in (_postgres_source("orders"), _postgres_source("regions"))
            },
            relations={},
        )

    assert str(raised.value) == (
        f'PostgreSQL identifier "{"r" * 24}..." is 64 bytes, over the 63 bytes '
        "PostgreSQL keeps of a name"
    )


def test_every_join_input_resolves_before_a_binding_is_quoted() -> None:
    bindings = ("orders", LONG_BINDING, "customer")
    relation = replace(
        _relation(bindings, _join(CROSS, "orders"), _join(CROSS, "orders")),
        projections=(_projection("id", _read(bindings, "orders.id")),),
    )

    with pytest.raises(ValueError) as raised:
        render_relation_sql(
            relation,
            sources={
                item.symbol: item
                for item in (
                    _postgres_source("orders"),
                    _postgres_source("regions"),
                    _mysql_source("customers"),
                )
            },
            relations={},
        )

    assert str(raised.value) == (
        "PostgreSQL relation emission requires postgres.table(Text)"
    )


@pytest.mark.parametrize(
    ("kind", "null_extends", "message"),
    [
        pytest.param("full", (0, 1), FULL_REFUSAL.format("customer"), id="plain-full"),
        pytest.param("outer", (), "'outer' is not a valid JoinKindIR", id="unknown"),
    ],
)
def test_a_join_kind_is_read_as_its_join_kind_or_refused(
    kind: str, null_extends: tuple[int, ...], message: str
) -> None:
    relation = _relation(
        OC,
        _join(
            INNER,
            "orders",
            on=_compare(
                _read(OC, "orders.buyer", TEXT), "==", _read(OC, "customer.name", TEXT)
            ),
        ),
    )
    join = replace(relation.joins[0], kind=kind, null_extends=null_extends)

    with pytest.raises(ValueError) as raised:
        _sql(replace(relation, joins=(join,)))

    assert str(raised.value) == message


def test_mysql_emits_each_join_relation_and_refuses_a_name_too_long() -> None:
    def order_names(name: str) -> RelationIR:
        return replace(
            _relation(OC, _join(INNER, "orders", ORDER_CUSTOMER), name=name),
            projections=(
                _projection("order_id", _read(OC, "orders.id")),
                _projection("customer_name", _read(OC, "customer.name", TEXT)),
            ),
        )

    script = ScriptIR(
        definitions=(
            _mysql_source("orders"),
            _mysql_source("customers"),
            order_names("order_names"),
            _order_ids(),
            order_names("n" * 65),
        )
    )

    result = emit_mysql_sql(script)

    assert [(artifact.name, artifact.sql) for artifact in result.artifacts] == [
        (
            "order_names",
            "SELECT\n    `orders`.`id` AS `order_id`,\n"
            "    `customer`.`name` AS `customer_name`\n"
            "FROM `shop`.`orders` AS `orders`\n"
            "INNER JOIN `shop`.`customers` AS `customer` "
            "ON `orders`.`customer_id` = `customer`.`id`",
        ),
        ("order_ids", "SELECT\n    `id` AS `id`\nFROM `shop`.`orders`"),
    ]
    assert result.diagnostics == (
        Diagnostic(
            code="PIE-B1000",
            severity=Severity.ERROR,
            message=(
                f"MySQL SQL emission is not implemented for RelationIR: {'n' * 65}. "
                "MySQL relation identifier must not exceed 64 characters"
            ),
            location=SourceLocation(
                path="join-emission.pietto",
                line=3,
                column=5,
                end_line=3,
                end_column=9,
            ),
        ),
    )


def _mysql_source(name: str) -> SourceIR:
    return SourceIR(
        symbol=SymbolId(SymbolNamespace.RELATION, name),
        name=name,
        shape_symbol=None,
        row_schema=RowSchemaIR(fields=()),
        connector=ConnectorIR(
            name="mysql.table", arguments=(f"shop.{name}",), span=SPAN
        ),
        span=SPAN,
    )


def _order_ids() -> RelationIR:
    orders = SymbolId(SymbolNamespace.RELATION, "orders")
    return RelationIR(
        symbol=SymbolId(SymbolNamespace.RELATION, "order_ids"),
        name="order_ids",
        kind=RelationKindIR.QUERY,
        source=RelationSourceIR(target=orders, name="orders", span=SPAN),
        filter=None,
        projections=(
            ProjectionIR(
                name="id",
                expression=FieldRefIR(
                    span=SPAN,
                    value_type=INT,
                    name="id",
                    qualifier=(),
                    field=FieldId(owner=orders, name="id"),
                ),
                type_ref=INT,
                span=SPAN,
            ),
        ),
        row_schema=RowSchemaIR(fields=()),
        span=SPAN,
    )


def _postgres_source(name: str) -> SourceIR:
    source = _mysql_source(name)
    return replace(source, connector=replace(source.connector, name="postgres.table"))


def _projection(name: str, expression: ExpressionIR) -> ProjectionIR:
    return ProjectionIR(
        name=name, expression=expression, type_ref=expression.value_type, span=SPAN
    )


@pytest.mark.parametrize("kind", [INNER, LEFT, RIGHT, SEMI, ANTI, FULL])
def test_join_and_exists_conditions_keep_the_text_null_guard(kind: JoinKindIR) -> None:
    null = LiteralIR(span=SPAN, value_type=BOOL, value=None)
    condition = CallIR(
        span=SPAN,
        value_type=BOOL,
        callee="coalesce",
        callee_symbol=None,
        arguments=(null, null),
    )
    relation = _relation(OC, _join(kind, "orders", on=condition))
    with pytest.raises(ValueError) as raised:
        _sql(relation)
    assert str(raised.value) == (
        FULL_REFUSAL.format("customer")
        if kind is FULL
        else "PostgreSQL types a CASE, COALESCE or NULLIF of only NULL values as text, "
        "which a condition does not take"
    )
    # MySQL takes a NULL of any type where it takes a Boolean.
    if kind is not FULL:
        condition = replace(
            condition, callee_symbol=SymbolId(SymbolNamespace.CALLABLE, "coalesce")
        )
        relation = _relation(OC, _join(kind, "orders", on=condition))
        assert "COALESCE(NULL, NULL)" in _sql(relation, "mysql")


@pytest.mark.parametrize("wrapped", [False, True])
def test_untyped_null_output_is_refused_when_a_join_target_reads_it(
    wrapped: bool,
) -> None:
    null = LiteralIR(span=SPAN, value_type=BOOL, value=None)
    expression: ExpressionIR = null
    if wrapped:
        expression = CallIR(
            span=SPAN,
            value_type=BOOL,
            callee="coalesce",
            callee_symbol=None,
            arguments=(null, null),
        )
    upstream = replace(
        _order_ids(),
        symbol=SymbolId(SymbolNamespace.RELATION, "named_customers"),
        name="named_customers",
        projections=(_projection("value", expression),),
    )
    joined = replace(
        _relation(("orders", "c"), _join(CROSS, "orders")),
        projections=(_projection("id", _read(("orders", "c"), "orders.id")),),
    )
    result = emit_postgres_sql(
        ScriptIR(definitions=(_postgres_source("orders"), upstream, joined))
    )
    # q defines named_customers, the JOIN target it reads, as a CTE.
    assert result.artifacts == ()
    assert result.diagnostics == tuple(
        Diagnostic(
            code="PIE-B1000",
            severity=Severity.ERROR,
            message=f"PostgreSQL SQL emission is not implemented for RelationIR: {name}. "
            "PostgreSQL types a NULL output that another relation reads as text, "
            "which Pietto leaves untyped",
            location=SourceLocation(
                path=SPAN.path, line=3, column=5, end_line=3, end_column=9
            ),
        )
        for name in ("named_customers", "q")
    )


@pytest.mark.parametrize("dialect", DIALECTS)
def test_grouped_self_join_keeps_both_occurrence_keys_and_the_existing_tail(
    dialect: str,
) -> None:
    left, right = _read(CP, "customers.id"), _read(CP, "peer.id")
    count = AggregateCallIR(span=SPAN, value_type=INT, function="count", arguments=())
    relation = replace(
        _relation(CP, _join(CROSS, "customers")),
        projections=(
            _projection("left_id", left),
            _projection("right_id", right),
            _projection("n", count),
        ),
        group_keys=(left, right),
        result_predicate=ResultPredicateIR(
            expression=_compare(count, ">", _literal(1)), span=SPAN
        ),
        order_by=(
            OrderItemIR(expression=right, direction=OrderDirectionIR.DESC, span=SPAN),
        ),
        limit=LimitIR(value=5, span=SPAN),
    )
    result = _emit(dialect, relation, "customers")
    assert result.diagnostics == ()
    assert result.artifacts[0].sql == _for(
        dialect,
        'SELECT\n    "customers"."id" AS "left_id",\n    "peer"."id" AS "right_id",\n'
        '    COUNT(*) AS "n"\nFROM "shop"."customers" AS "customers"\n'
        'CROSS JOIN "shop"."customers" AS "peer"\nGROUP BY\n'
        '    "customers"."id",\n    "peer"."id"\nHAVING\n    COUNT(*) > 1\n'
        'ORDER BY\n    "peer"."id" DESC\nLIMIT 5',
    )


def _emit(dialect: str, relation: RelationIR, *sources: str) -> SqlResult:
    """Emit `relation` for `dialect`, reading each named shop table."""

    if dialect == "postgres":
        return emit_postgres_sql(
            ScriptIR(definitions=(*map(_postgres_source, sources), relation))
        )
    return emit_mysql_sql(
        ScriptIR(definitions=(*map(_mysql_source, sources), relation))
    )


@pytest.mark.parametrize("dialect", DIALECTS)
def test_pending_exists_precedes_authored_where(dialect: str) -> None:
    condition = _compare(_read(CO, "customers.id"), ">", _literal(1))
    relation = replace(
        _relation(CO, _join(SEMI, "customers", CUSTOMER_ORDER)),
        projections=(_projection("id", _read(CO, "customers.id")),),
        filter=FilterIR(expression=condition, span=SPAN),
    )
    result = _emit(dialect, relation, "customers", "orders")
    assert result.diagnostics == ()
    assert result.artifacts[0].sql == _for(
        dialect,
        'SELECT\n    "customers"."id" AS "id"\n' + CUSTOMERS_FROM + "\n"
        f'WHERE ({HAS_ORDERS}) AND ("customers"."id" > 1)',
    )


_S25_MAIN = (
    "MySQL SQL emission is not implemented for RelationIR: q. MySQL has no ASOF "
    "JOIN in a relation with a FULL JOIN yet; emit with --dialect postgres"
)


def _s25_main(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    source: str,
) -> tuple[int, str]:
    """The JSON output with no file paired, which is main's."""

    with monkeypatch.context() as patch:
        patch.setattr(mysql_paired, "FORMS", ())
        return _s25_emit(tmp_path, capsys, source, "--format", "json")


_S25_TABLE = '"shop.prices_id"'


_S25_UNPAIRED: dict[str, Callable[[str], str]] = {
    "one_part_tables": lambda text: text.replace('"shop.', '"'),
    "another_schema": lambda text: text.replace(_S25_TABLE, '"db.prices_id"'),
    "schema_equal_ignoring_case": lambda text: text.replace(
        _S25_TABLE, '"Shop.prices_id"'
    ),
    # The source prices_id and its table share a name in the forms.
    "table_renamed_alone": lambda text: text.replace(_S25_TABLE, '"shop.ids"'),
    "schema_with_a_space": lambda text: text.replace('"shop.', '"sh op.'),
    "non_ascii_schema": lambda text: text.replace('"shop.', '"sh\u00f6p.'),
    # The Kelvin sign folds to an ASCII k without being one.
    "kelvin_sign_schema": lambda text: text.replace('"shop.', '"\u212a.'),
    "schema_of_64_bytes": lambda text: text.replace('"shop.', f'"{"s" * 64}.'),
    "name_of_64_bytes": lambda text: re.sub(r"\bp3\b", "p" * 64, text),
    "pietto_name": lambda text: re.sub(r"\bp3\b", "__PIETTO_p3", text),
    # A column of prices equal to valid_from ignoring case, which the lateral
    # SELECT * reads beside it.
    "columns_equal_ignoring_case": lambda text: re.sub(
        r"\bvalid_to\b", "Valid_from", text
    ),
    "two_spaces": lambda text: text.replace(", c = ", ",  c = "),
    "comment": lambda text: text.replace("\nquery q:", "\n# q\nquery q:"),
    "where": lambda text: text.replace(
        "    select order_id", "    where orders.id > 0\n    select order_id"
    ),
    "limit": lambda text: text + "    limit 5\n",
    "later_query": lambda text: (
        text + "\nquery r:\n    from q\n    select n = q.order_id\n"
    ),
    "blank_line_of_spaces": lambda text: text.replace(
        "\n\nquery q:", "\n    \nquery q:"
    ),
    "trailing_space": lambda text: text.replace("query q:\n", "query q: \n"),
    "trailing_tab": lambda text: text.replace("query q:\n", "query q:\t\n"),
    "crlf": lambda text: text.replace("\n", "\r\n"),
    "bom": lambda text: "\ufeff" + text,
    "locator_part_with_a_space": lambda text: text.replace(
        _S25_TABLE, '"shop. prices_id"'
    ),
    # P-S25-9, the FULL ON that reads the asof row, until the owner keeps it.
    "full_on_asof": lambda _: asof_query(
        connector="mysql",
        join=_S25_LEFT,
        after="    let p2 = prices_id\n    full join p2 on price.product_id == p2.id\n",
        select="select order_id = orders.id, c = price.amount_cents, pid = p2.id",
    ),
}


@pytest.mark.parametrize("change", _S25_UNPAIRED.values(), ids=list(_S25_UNPAIRED))
def test_mysql_keeps_main_output_for_a_file_that_is_not_a_paired_form(
    change: Callable[[str], str],
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Anything but a name changed, or a name that is not one, keeps the whole
    output main gives."""

    source = change(_s25_form("between_fulls"))
    main = _s25_main(tmp_path, monkeypatch, capsys, source)
    assert _S25_MAIN in [item["message"] for item in json.loads(main[1])["diagnostics"]]
    assert _s25_emit(tmp_path, capsys, source, "--format", "json") == main


def test_a_paired_s25_file_whose_emission_differs_keeps_main_output(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    """Another SQL, or a refusal only the paired emission meets, reports main's
    whole output (rule two)."""

    python_route(monkeypatch)
    source = _s25_form("full_before")
    main = _s25_main(tmp_path, monkeypatch, capsys, source)
    assert [item["message"] for item in json.loads(main[1])["diagnostics"]] == [
        _S25_MAIN
    ]
    with monkeypatch.context() as patch:
        patch.setattr(
            mysql_paired,
            "FORMS",
            tuple((form[0], form[0]) for form in mysql_paired.FORMS),
        )
        assert _s25_emit(tmp_path, capsys, source, "--format", "json") == main

    def refused(script_ir: ScriptIR) -> SqlResult:
        result = emit_mysql_sql(script_ir)
        later = Diagnostic(
            "PIE-B1000", Severity.ERROR, "later", SourceLocation("q.pietto", 1, 1)
        )
        return replace(result, diagnostics=(*result.diagnostics, later))

    monkeypatch.setattr(mysql_paired, "emit_mysql_sql", refused)
    assert _s25_emit(tmp_path, capsys, source, "--format", "json") == main


def test_a_nul_cannot_spell_a_replaced_s25_name() -> None:
    """A later `Order` written as the placeholder of the first would give the
    form's text; the parser refuses a NUL too, but pairing does not rely on it."""

    source = _s25_form("full_before")
    at = source.index("Order", source.index("Order") + 1)
    forged = source[:at] + "\x000.0\x00" + source[at + len("Order") :]
    assert mysql_paired.file_text(source) is not None
    assert mysql_paired.file_text(forged) is None
