from __future__ import annotations

from pathlib import Path

import pytest

import _pietto_cli_public as cli_public
import pietto
import pietto.sql as public_sql


IDENTITIES = (
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
    "lag",
    "lead",
)
ZERO_ARGUMENT_IDENTITIES = IDENTITIES[:5]
SQL_NAMES = {
    "row_number": "ROW_NUMBER",
    "rank": "RANK",
    "dense_rank": "DENSE_RANK",
    "percent_rank": "PERCENT_RANK",
    "cume_dist": "CUME_DIST",
    "ntile": "NTILE",
    "lag": "LAG",
    "lead": "LEAD",
}

SOURCE_PREFIX = (
    "shape Row:\n"
    "    id: Int\n"
    "    category: Text | None\n"
    "    amount: Int | None\n"
    "    score: Float\n"
)


def _source_connector(dialect: str) -> str:
    connector = "postgres" if dialect == "postgresql" else "mysql"
    return SOURCE_PREFIX + f'source rows: Row = {connector}.table("rows")\n'


def _window_call_source(identity: str) -> str:
    if identity in ZERO_ARGUMENT_IDENTITIES:
        return f"{identity}()"
    if identity == "ntile":
        return "ntile(4)"
    if identity == "lag":
        return "lag(amount, 2, amount)"
    return "lead(amount, 0, amount)"


def _single_window_source(identity: str, *, dialect: str = "postgresql") -> str:
    return (
        _source_connector(dialect) + "query windows:\n"
        "    from rows\n"
        "    select:\n"
        f"        result = {_window_call_source(identity)} window(\n"
        "            partition by\n"
        "                category\n"
        "            order by\n"
        "                id desc)\n"
    )


def _expected_single_window_sql(identity: str, *, dialect: str) -> str:
    quote = '"' if dialect == "postgresql" else "`"
    if identity in ZERO_ARGUMENT_IDENTITIES:
        arguments = ""
    elif identity == "ntile":
        arguments = "4"
    elif identity == "lag":
        arguments = f"{quote}amount{quote}, 2, {quote}amount{quote}"
    else:
        arguments = f"{quote}amount{quote}, 0, {quote}amount{quote}"
    expression = (
        f"{SQL_NAMES[identity]}({arguments}) OVER "
        f"(PARTITION BY {quote}category{quote} ORDER BY {quote}id{quote} DESC)"
    )
    if dialect == "mysql" and identity in {
        "row_number",
        "rank",
        "dense_rank",
        "ntile",
    }:
        # MySQL returns a rank or bucket as BIGINT UNSIGNED; it is cast to SIGNED.
        expression = f"CAST({expression} AS SIGNED)"
    return f"SELECT\n    {expression} AS {quote}result{quote}\nFROM {quote}rows{quote}"


@pytest.mark.parametrize("_case", range(8))
def test_postgres_exact_sql_bytes_for_all_identities(
    tmp_path: Path, _case: int
) -> None:
    identity = IDENTITIES[_case]
    source = _single_window_source(identity, dialect="postgresql")
    run = cli_public.emit_sql(tmp_path, source, "postgres")
    assert (run.code, run.err) == (0, b"")
    sql = _expected_single_window_sql(identity, dialect="postgresql")
    assert run.text == f"-- windows\n{sql};\n"


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_inline_window_keys_match_let_values_and_preserve_nullable_order(
    tmp_path: Path, dialect: str
) -> None:
    header = _source_connector("postgresql" if dialect == "postgres" else "mysql")
    header += (
        "def shifted(n: Int) -> Int | None: return n + 1\n"
        "query result:\n    from rows\n    let delta = amount + 1\n"
    )
    spec = "window(partition by shifted(id) order by delta + 1 desc, id)"
    selected = "    select:\n        id\n        r = row_number() window w\n"
    inline = header + f"    let w = {spec}\n" + selected
    explicit = (
        header + "    let p = shifted(id)\n    let k = delta + 1\n"
        "    let w = window(partition by p order by k desc, id)\n" + selected
    )
    result = cli_public.emit_sql(tmp_path, inline, dialect)
    control = cli_public.emit_sql(tmp_path, explicit, dialect)
    assert control.code == 0, control.err
    assert result == control
    assert "PARTITION BY" in result.text and "DESC" in result.text


def test_public_sql_has_no_mysql_emitter_and_package_has_no_version() -> None:
    assert "emit_mysql_sql" not in public_sql.__all__
    assert not hasattr(public_sql, "emit_mysql_sql")
    assert not hasattr(pietto, "__version__")
