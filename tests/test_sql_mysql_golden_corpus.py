from __future__ import annotations

from pathlib import Path

import pytest

import _pietto_cli_public as cli_public

REPO_ROOT = Path(__file__).resolve().parents[1]
GOLDEN_ROOT = REPO_ROOT / "tests" / "fixtures" / "golden"
MYSQL_CASES = (
    (
        "tests/fixtures/mysql/compatibility_literals_identifiers.pietto",
        "emit_mysql_compatibility_literals_identifiers.sql",
        ("LiteralCompatibility",),
    ),
    (
        "tests/fixtures/mysql/compatibility_expressions.pietto",
        "emit_mysql_compatibility_expressions.sql",
        ("expression_compatibility",),
    ),
    (
        "tests/fixtures/mysql/compatibility_ordering_metadata.pietto",
        "emit_mysql_compatibility_ordering_metadata.sql",
        ("FirstRelation", "SecondRelation"),
    ),
    (
        "tests/fixtures/mysql/join_mvp.pietto",
        "emit_mysql_join_mvp.sql",
        (
            "order_names",
            "customer_regions",
            "orders_or_customers",
            "order_customer_pairs",
            "order_region_pairs",
            "customers_with_orders",
            "customers_without_big_orders",
            "big_order_names",
            "orders_with_named_customers",
            "recent_order_regions",
            "regions_and_ordering_customers",
            "customer_peers",
            "named_customers",
            "orders_of_named_customers",
            "order_stats",
        ),
    ),
)
POSTGRES_CASES = (
    ("examples/tables/active_users.pietto", "emit_sql_active_users.sql"),
    ("examples/queries/active_user_emails.pietto", "emit_sql_active_user_emails.sql"),
    (
        "tests/fixtures/postgres/compatibility_literals_identifiers.pietto",
        "emit_sql_compatibility_literals_identifiers.sql",
    ),
    (
        "tests/fixtures/postgres/compatibility_expressions.pietto",
        "emit_sql_compatibility_expressions.sql",
    ),
    (
        "tests/fixtures/postgres/compatibility_ordering_metadata.pietto",
        "emit_sql_compatibility_ordering_metadata.sql",
    ),
)


@pytest.mark.parametrize(("source_path", "golden_name", "artifact_names"), MYSQL_CASES)
def test_private_mysql_output_matches_byte_exact_golden(
    source_path: str,
    golden_name: str,
    artifact_names: tuple[str, ...],
) -> None:
    run = cli_public.run("emit-sql", source_path, "--dialect", "mysql", cwd=REPO_ROOT)

    # stderr carries only the warnings of a successful check (PIE-S2106).
    assert (run.code, b" error: " in run.err) == (0, False)
    assert run.out == (GOLDEN_ROOT / golden_name).read_bytes()
    names = run.text.split("-- ")[1:]
    assert tuple(name.split("\n", 1)[0] for name in names) == artifact_names


@pytest.mark.parametrize(("source_path", "golden_name"), POSTGRES_CASES)
def test_postgres_output_still_matches_every_existing_sql_golden(
    source_path: str, golden_name: str
) -> None:
    run = cli_public.run(
        "emit-sql", source_path, "--dialect", "postgres", cwd=REPO_ROOT
    )

    assert (run.code, b" error: " in run.err) == (0, False)
    assert run.out == (GOLDEN_ROOT / golden_name).read_bytes()


def test_postgres_public_backend_and_private_backends_remain_distinct(
    tmp_path: Path,
) -> None:
    source = (
        "shape R:\n    id: Int\n"
        'source r: R = {connector}("r")\n'
        "table t:\n    from r\n    select:\n        id\n"
    )
    # Each enabled dialect reaches its own backend; SQLite quotes as MySQL does.
    for dialect, quote in (("postgres", '"'), ("mysql", "`"), ("sqlite", "`")):
        run = cli_public.emit_sql(
            tmp_path, source.format(connector=f"{dialect}.table"), dialect
        )
        assert (run.code, run.err) == (0, b""), run.out
        assert run.text.endswith(f"\nFROM {quote}r{quote};\n")
    assert cli_public.run("emit-sql", "missing.pietto", "--dialect", "oracle").code == 2


def test_mysql_failures_preserve_artifact_and_diagnostic_order() -> None:
    run = cli_public.run(
        "emit-sql",
        "tests/fixtures/mysql/compatibility_failures.pietto",
        "--dialect",
        "mysql",
        "--format",
        "json",
        cwd=REPO_ROOT,
    )

    assert run.code == 1
    assert [artifact["name"] for artifact in run.json["artifacts"]] == [
        "first_ok",
        "second_bad",
        "second_ok",
    ]
    errors = [item for item in run.json["diagnostics"] if item["severity"] == "error"]
    assert [
        item["message"].split(": ", maxsplit=1)[1].split(".", maxsplit=1)[0]
        for item in errors
    ] == ["first_bad"]
    assert all(item["code"] == "PIE-B1000" for item in errors)
