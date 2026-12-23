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
import _pietto_cli_public as cli_public
from _pietto_semantic_join_asof import (
    CANONICAL,
    KEY,
    TIME,
    asof_query,
    project_contract,
)
from _pietto_sql_emission_document import MYSQL_HINT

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


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("dialect", DIALECTS)
def test_swapped_asof_tests_keep_the_latest_matching_price(
    tmp_path: Path, kind: str, dialect: str
) -> None:
    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    for key in (KEY, "price.product_id == orders.product_id"):
        for time in (TIME, "price.valid_from <= orders.ordered_at"):
            source = (
                CANONICAL.replace("postgres.table", f"{dialect}.table")
                .replace("asof left", f"asof {kind}")
                .replace(KEY, key)
                .replace(TIME, time)
            )
            single = cli_public.emit_sql(
                root, source, dialect, "--check-mode", "strict"
            )
            assert single.code == 0, single.err
            assert _for(dialect, f"{kind.upper()} JOIN LATERAL") in single.text
            # MySQL loses rows under a LIMIT unless an inner JOIN's ON reads the latest row.
            on = (
                "NULLIF(`price`.`valid_from`, `price`.`valid_from`) IS NULL"
                if (dialect, kind) == ("mysql", "inner")
                else "TRUE"
            )
            latest = 'ORDER BY "price"."valid_from" DESC LIMIT 1) AS "price" ON '
            assert f"{_for(dialect, latest)}{on}" in single.text

            project = cli_public.run(
                "emit-sql",
                "--project",
                root,
                "--module",
                "main.pietto",
                "--kind",
                "query",
                "--name",
                "order_prices",
                "--dialect",
                dialect,
                "--emission-contract",
                "contract.json",
                "--format",
                "json",
            )
            assert project.code == 0, project.out
            sql = project.json["sql"]
            assert f"{kind.upper()} JOIN" in sql
            # MySQL compares a test inside an outer JOIN with 1.
            outer = (dialect, kind) == ("mysql", "left")
            assert ("NOT (EXISTS" if outer else "NOT EXISTS") in sql
            assert _for(dialect, '"m0"."product_id" = "e0"."product_id"') in sql
            assert _for(dialect, '"m0"."ordered_at" >= "e0"."valid_from"') in sql
            assert _for(dialect, '"e0"."valid_from" > "m1"."valid_from"') in sql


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


def test_readme_quick_start_emits_the_guide_sql_and_detects_join_mistakes(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Run the quick start, then try the two mistakes from the examples guide."""
    readme = (REPO_ROOT / "README.md").read_text(encoding="utf-8")
    section = readme.split("## Quick start", 1)[1].split("\n## ", 1)[0]
    blocks = re.findall(r"```(\w+)\n(.*?)```", section, re.S)
    assert [language for language, _ in blocks] == ["pietto", "bash"]
    source, commands = (body for _, body in blocks)
    guide = (REPO_ROOT / "examples/README.md").read_text(encoding="utf-8")
    joins = guide.split("## Which customers should stay?", 1)[1].split("\n## ", 1)[0]
    (sql,) = re.findall(r"```sql\n(.*?)```", joins, re.S)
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

    for edited, code, severity, status in [
        (
            source.replace("    group by", "    where orders.amount > 0\n    group by"),
            "PIE-S2383",
            "warning",
            0,
        ),
        (
            source.replace(
                "    customer_key", "    credit: Int\n    customer_key"
            ).replace("sum(orders.amount)", "sum(customers.credit)"),
            "PIE-S2381",
            "error",
            1,
        ),
    ]:
        Path("shop.pietto").write_text(edited, encoding="utf-8")
        assert cli.main([*check[1:], "--format", "json"]) == status
        diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
        assert [(d["code"], d["severity"]) for d in diagnostics] == [(code, severity)]


def _nullable_join(
    dialect: str, kind: str, on: str, path: Path, capsys: pytest.CaptureFixture[str]
) -> str:
    fields = "Int Float Text Bool Date Timestamp UUID Bytes".split()
    path.write_text(
        "shape Row:\n    id: Int\n"
        + "".join(f"    f{i}: {name} | None\n" for i, name in enumerate(fields))
        + f'source t: Row = {dialect}.table("t")\nsource u: Row = {dialect}.table("u")\n'
        + f"query q:\n    from t\n    let r = u\n    {kind} join r on {on}\n"
        + "    select:\n        a = t.id\n        b = r.id\n",
        encoding="utf-8",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", dialect]) == 0
    return capsys.readouterr().out.removesuffix(";\n")


@pytest.mark.parametrize("kind", ["inner", "left", "right"])
@pytest.mark.parametrize(
    ("field", "constant"),
    [
        ("f0", "0"),
        ("f1", "0"),
        ("f2", "''"),
        ("f3", "FALSE"),
        ("f4", "DATE '1970-01-01'"),
        ("f5", "DATE '1970-01-01'"),
        ("f6", "'00000000-0000-0000-0000-000000000000'"),
        ("f7", "''"),
    ],
)
def test_postgresql_joins_two_null_keys_by_an_equality(
    kind: str,
    field: str,
    constant: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """PostgreSQL can hash and merge on `=` alone, never on IS NOT DISTINCT FROM."""
    on = f"same_value(t.{field}, r.{field})"
    sql = _nullable_join("postgres", kind, on, tmp_path / "q.pietto", capsys)
    assert (
        f' ON (("t"."{field}" IS NULL) = ("r"."{field}" IS NULL)) AND '
        f'(COALESCE("t"."{field}", {constant}) = COALESCE("r"."{field}", {constant}))'
    ) in sql


@pytest.mark.parametrize(
    "on",
    [
        "same_value(t.f0, r.f0) or t.id == r.id",
        "not same_value(t.f0, r.f0)",
        "same_value(t.f0, 1) and t.id == r.id",
        "same_value(t.f0, t.id) and t.id == r.id",
    ],
)
def test_postgresql_keeps_the_native_test_where_it_is_no_join_key(
    on: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    sql = _nullable_join("postgres", "left", on, tmp_path / "q.pietto", capsys)
    assert " IS NOT DISTINCT FROM " in sql
    assert "COALESCE" not in sql


@pytest.mark.parametrize("kind", ["inner", "left", "right", "full"])
@pytest.mark.parametrize(
    "test", ["t.f0 == r.f0", "not r.f0 != t.f0", "(r.f0 == t.f0 or t.id == 1)"]
)
def test_mysql_keeps_an_equality_beside_a_null_safe_test_of_its_columns(
    kind: str, test: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL 8.4 drops `a = b` where an index lookup by `a <=> b` serves a table, and then
    keeps two NULLs: no lookup by a column itself is left to it."""
    path = tmp_path / "q.pietto"
    same = "same_value(t.f0, r.f0)"
    if kind == "full":
        test = "t.f0 == r.f0"
    sql = _nullable_join("mysql", kind, f"{same} and {test}", path, capsys)
    assert (
        "((COALESCE(`t`.`f0`, `t`.`f0`) <=> `r`.`f0`) AND "
        "(`t`.`f0` <=> COALESCE(`r`.`f0`, `r`.`f0`)))"
    ) in sql
    exists = f"any(same_value(z.f0, t.f0) and ({test.replace('r.', 'z.')}) for z in u)"
    if kind != "full":
        sql = _nullable_join("mysql", kind, exists, path, capsys)
        assert "`f0`) <=> `t`.`f0`) AND " in sql
        assert "`f0` <=> `t`.`f0`" not in sql
    # Columns of another type, and columns that are never NULL, are no such equality.
    other = f"{same} and t.f2 == r.f2 and t.id == r.id"
    if kind != "full":
        assert "(`t`.`f0` <=> `r`.`f0`)" in _nullable_join(
            "mysql", kind, other, path, capsys
        )


def test_a_full_join_matches_two_null_keys_on_each_dialect(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "q.pietto"
    same = "same_value(r.f0, t.f0)"
    assert _nullable_join("postgres", "full", same, path, capsys).endswith(
        'FULL JOIN "u" AS "r" ON (("r"."f0" IS NULL) = ("t"."f0" IS NULL)) AND '
        '(COALESCE("r"."f0", 0) = COALESCE("t"."f0", 0))'
    )
    assert _nullable_join("sqlite", "full", same, path, capsys).endswith(
        "FULL JOIN `u` AS `r` ON `r`.`f0` IS NOT DISTINCT FROM `t`.`f0`"
    )
    # Beside a JOIN SQLite compares two Bytes fields so too.
    bytes_test = "same_value(t.f7, r.f7) and t.id == r.id"
    assert _nullable_join("sqlite", "left", bytes_test, path, capsys).endswith(
        "LEFT JOIN `u` AS `r` ON (`t`.`f7` IS NOT DISTINCT FROM `r`.`f7`)"
        " AND (`t`.`id` = `r`.`id`)"
    )
    # A matched row can have only NULL keys: the value beside `t` tells the unmatched ones.
    assert _nullable_join("mysql", "full", same, path, capsys).endswith(
        "FROM `t` AS `t`\nCROSS JOIN (SELECT 1 AS `m`) AS `__pietto_left`\n"
        "RIGHT JOIN `u` AS `r` ON (`r`.`f0` <=> `t`.`f0`)\n"
        "WHERE `__pietto_left`.`m` IS NULL\n) AS `__pietto_full`"
    )
    # Beside an equality its left key does, as in a FULL JOIN on equalities alone.
    both = f"{same} and t.id == r.id"
    assert _nullable_join("mysql", "full", both, path, capsys).endswith(
        "FROM `t` AS `t`\n"
        "RIGHT JOIN `u` AS `r` ON (`r`.`f0` <=> `t`.`f0`) AND (`t`.`id` = `r`.`id`)\n"
        "WHERE `t`.`id` IS NULL\n) AS `__pietto_full`"
    )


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
    select = f"SELECT {MYSQL_HINT}" if dialect == "mysql" else "SELECT"
    expected_sql = (
        f"{select}\n    {quote}id{quote} AS {quote}id{quote}\n"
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
    # Preserve the line endings of each example on all hosts.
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


@pytest.mark.parametrize(
    ("clauses", "read"),
    [
        ("    inner join days on {}\n", ""),
        ("    left join days on {}\n", ""),
        ("    right join days on {}\n", ""),
        ("    asof left join days on {} and days.since <= stamps.at\n", ""),
        ("    inner join days on same(days, stamps)\n", ""),
        ("    where any({} for days in days)\n", "_pietto_value_1"),
        ("    where not any({} for days in days)\n", "_pietto_value_1"),
    ],
    ids=["inner", "left", "right", "asof", "relationship", "any", "not any"],
)
def test_mysql_tests_a_day_beside_a_timestamp_twice_in_each_join(
    clauses: str, read: str, tmp_path: Path
) -> None:
    """The first test reads an index of `day`, which finds the next day for a Timestamp half a
    second before midnight; MySQL cannot drop the second one."""
    run = cli_public.emit_sql(
        tmp_path,
        "shape Day:\n    day: Date\n    since: Timestamp\n    key = unique(day, since)\n"
        "shape Stamp:\n    id: Int\n    at: Timestamp\n"
        "relationship same(d: Day, s: Stamp): d.day == s.at\n"
        'source days: Day = mysql.table("days")\n'
        'source stamps: Stamp = mysql.table("stamps")\n'
        "query result:\n    from stamps\n"
        + clauses.format("days.day == stamps.at")
        + "    select:\n        id = stamps.id\n",
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.out
    day = f"`{read or 'days'}`.`day`"
    twice = f"{day} = `stamps`.`at` AND CAST({day} AS DATETIME(6)) = `stamps`.`at`"
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.count(twice) == sql.count("CAST(") == sql.count(f"{day} = ") == 1, sql


@pytest.mark.parametrize("name", list(_S25_FORMS))
def test_mysql_join_layout_preserves_both_statements(
    name: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = _s25_form(name)
    expected = _s25_emit(tmp_path, capsys, source)
    assert expected[0] == 0
    layout = "# review\r\n  \r\n" + source.replace("select ", "select  ").replace(
        "\n", "  \r\n"
    )
    assert _s25_emit(tmp_path, capsys, layout) == expected


def test_mysql_text_output_emits_a_paired_s25_file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    code, output = _s25_emit(tmp_path, capsys, _s25_form("between_fulls"))
    assert code == 0
    assert output.count("UNION ALL") == 3 and output.count("LEFT JOIN LATERAL") == 2


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize(
    "line",
    [
        "    where coalesce(price.amount_cents, 0) in (0, 7)\n",
        "    let cheap = coalesce(price.amount_cents, 0) in (0, 7)\n    where cheap\n",
        "    let next = orders\n    left join next on next.id == orders.id"
        " and coalesce(price.amount_cents, 0) in (0, 7)\n",
    ],
    ids=["where", "let", "a later on"],
)
def test_a_project_emits_a_scalar_form_beside_an_asof_join(
    tmp_path: Path, dialect: str, line: str
) -> None:
    """The form reads the chosen row: it stands behind the whole test that chooses it."""
    from pietto.compiler import compile_sql

    source = CANONICAL.replace("postgres.table", f"{dialect}.table")
    root = cli_public.project(
        tmp_path,
        {
            "main.pietto": source.replace(
                "    select order_id", line + "    select order_id"
            ),
            "contract.json": project_contract(dialect),
        },
    )
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="order_prices",
        dialect=dialect,
        emission_contract="contract.json",
    )
    document = json.loads(emission.document)
    assert document["status"] == "VERIFIED", document
    chosen, _, after = document["sql"].partition("COALESCE(")
    assert after.count("COALESCE(") == 0 and " IN (" in after
    assert "EXISTS (SELECT 1" in chosen
    assert chosen.count(" LEFT JOIN ") == (2 if "next" in line else 1)
