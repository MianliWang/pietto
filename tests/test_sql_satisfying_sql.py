from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

import pietto.cli as cli

SOURCE_PREFIX = (
    "shape Order:\n"
    "    region: Text\n"
    "    amount: Int\n"
    'source orders: Order = postgres.table("orders")\n'
)


def test_source_satisfying_text_emit_sql_succeeds_with_having(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "satisfying.pietto", _valid_satisfying_source())

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out == f"-- revenue\n{_expected_postgres_satisfying_sql()};\n"


def test_source_satisfying_having_uses_underlying_expressions_not_aliases(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "satisfying.pietto", _alias_satisfying_source())

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    having = _having_clause(captured.out)
    assert (
        'CAST(SUM(CAST("amount" AS pg_catalog.int8)) AS pg_catalog.int8) > 1000'
        in having
    )
    assert "\"region\" <> 'test'" in having
    assert '"total_amount"' not in having
    assert '"r"' not in having


def test_source_satisfying_json_emit_sql_preserves_v1_shape(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "satisfying.pietto", _valid_satisfying_source())

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format=json",
            ]
        )
        == 0
    )

    captured = capsys.readouterr()
    assert captured.err == ""
    result = cast(dict[str, object], json.loads(captured.out))
    assert set(result) == {
        "schema_version",
        "command",
        "ok",
        "path",
        "dialect",
        "diagnostics",
        "cli_errors",
        "artifacts",
        "output",
    }
    assert result["schema_version"] == 1
    assert result["command"] == "emit-sql"
    assert result["ok"] is True
    assert result["dialect"] == "postgres"
    assert result["diagnostics"] == []
    assert result["cli_errors"] == []
    assert result["output"] is None
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert artifacts == [
        {
            "kind": "relation",
            "name": "revenue",
            "sql": _expected_postgres_satisfying_sql(),
        }
    ]


def test_source_satisfying_text_output_writes_having_sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "satisfying.pietto", _valid_satisfying_source())
    output = tmp_path / "out.sql"

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--output",
                str(output),
            ]
        )
        == 0
    )

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == ""
    assert output.read_text(encoding="utf-8") == (
        f"-- revenue\n{_expected_postgres_satisfying_sql()};\n"
    )


def test_source_satisfying_json_output_writes_having_sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "satisfying.pietto", _valid_satisfying_source())
    output = tmp_path / "out.sql"

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format=json",
                "--output",
                str(output),
            ]
        )
        == 0
    )

    captured = capsys.readouterr()
    assert captured.err == ""
    result = cast(dict[str, object], json.loads(captured.out))
    assert result["ok"] is True
    assert result["output"] == {"path": str(output), "written": True}
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert artifacts[0]["sql"] == _expected_postgres_satisfying_sql()
    assert output.read_text(encoding="utf-8") == (
        f"-- revenue\n{_expected_postgres_satisfying_sql()};\n"
    )


def _having_clause(sql: str) -> str:
    _prefix, having = sql.split("HAVING\n", maxsplit=1)
    return having.split("\nLIMIT", maxsplit=1)[0]


def _valid_satisfying_source(*, connector: str = "postgres.table") -> str:
    return (
        _source_prefix(connector) + "table revenue:\n"
        "    from orders\n"
        "    group by:\n"
        "        region\n"
        "    select:\n"
        "        region\n"
        "        total_amount = sum(amount)\n"
        "    having:\n"
        "        total_amount > 1000\n"
    )


def _alias_satisfying_source() -> str:
    return (
        SOURCE_PREFIX + "table revenue:\n"
        "    from orders\n"
        "    group by:\n"
        "        region\n"
        "    select:\n"
        "        r = region\n"
        "        total_amount = sum(amount)\n"
        "    having:\n"
        '        total_amount > 1000 and r != "test"\n'
    )


def _source_prefix(connector: str) -> str:
    return (
        "shape Order:\n"
        "    region: Text\n"
        "    amount: Int\n"
        f'source orders: Order = {connector}("orders")\n'
    )


def _expected_postgres_satisfying_sql() -> str:
    return (
        "SELECT\n"
        '    "region" AS "region",\n'
        '    CAST(SUM(CAST("amount" AS pg_catalog.int8)) AS pg_catalog.int8) AS "total_amount"\n'
        'FROM "orders"\n'
        "GROUP BY\n"
        '    "region"\n'
        "HAVING\n"
        '    CAST(SUM(CAST("amount" AS pg_catalog.int8)) AS pg_catalog.int8) > 1000'
    )


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path
