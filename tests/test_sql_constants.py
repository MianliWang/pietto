"""The SQL each target emits for a read of a top-level constant, in a single
file and in a project, and for a `--set` value."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest

import _pietto_cli_public as cli_public
from _pietto_project_constants import table, write_project
from _pietto_semantic_constants import CONSTANTS, QUERY, SHAPE
from pietto.compiler import compile_all_sql, compile_sql

SELECT = {
    "postgres": (
        'SELECT\n    "id" AS "id",\n'
        "    DATE '2024-01-31' AS \"as_of\",\n"
        "    TIMESTAMP '2024-01-31 08:30:00.250000' AS \"stamped\",\n"
        "    E'it''s \\\\ ok' AS \"tag\",\n"
        '    TRUE AS "on",\n'
        '    "amount" + (-1.5) AS "shifted",\n'
        '    CAST("at" AS date) = DATE \'2024-01-31\' AS "same_day",\n'
    ),
    "mysql": (
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    `id` AS `id`,\n"
        "    DATE '2024-01-31' AS `as_of`,\n"
        "    TIMESTAMP '2024-01-31 08:30:00.250000' AS `stamped`,\n"
        "    _utf8mb4 X'69742773205c206f6b' AS `tag`,\n"
        "    TRUE AS `on`,\n"
        "    `amount` + (-1.5) AS `shifted`,\n"
        "    DATE(`at`) = DATE '2024-01-31' AS `same_day`,\n"
    ),
}


def _emit(directory: Path, source: str, dialect: str, *settings: str) -> Any:
    options = [option for setting in settings for option in ("--set", setting)]
    run = cli_public.emit_sql(directory, source, dialect, "--format", "json", *options)
    assert run.err == b""
    return run.json


def _sql(directory: Path, source: str, dialect: str, *settings: str) -> str:
    result = _emit(directory, source, dialect, *settings)
    assert (result["ok"], result["diagnostics"]) == (True, []), result
    (artifact,) = result["artifacts"]
    return artifact["sql"]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_each_read_emits_its_literal_of_the_declared_type(
    dialect: str, tmp_path: Path
) -> None:
    sql = _sql(tmp_path, SHAPE.format(dialect=dialect) + CONSTANTS + QUERY, dialect)

    assert sql.startswith(SELECT[dialect])
    quote = '"' if dialect == "postgres" else "`"
    assert (
        f"WHERE ((({quote}day{quote} <= DATE '2024-01-31') AND "
        f"({quote}at{quote} < TIMESTAMP '2024-01-31 08:30:00.250000')) AND "
        f"({quote}paid{quote} = TRUE)) AND ({quote}amount{quote} > (-1.5))"
    ) in sql
    assert ".`day` > DATE '2024-01-31'" in sql or ".\"day\" > DATE '2024-01-31'" in sql
    assert sql.endswith("LIMIT 3")


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_set_values_emit_the_bytes_of_the_same_source_values(
    dialect: str, tmp_path: Path
) -> None:
    source = SHAPE.format(dialect=dialect) + CONSTANTS + QUERY
    written = (
        source.replace('"2024-01-31"', '"2024-02-29"')
        .replace('"2024-01-31 08:30:00.25"', '"2024-02-29 23:59:59"')
        .replace("it's \\\\ ok", "EU")
        .replace("= True", "= False")
        .replace("= 3\n", "= 1_000\n")
        .replace("= -1.5", "= 2.0")
    )
    settings = (
        "cutoff=2024-02-29",
        "stamp=2024-02-29 23:59:59",
        "label=EU",
        "flag=false",
        "limit_n=1_000",
        "lo=2.0",
    )

    overridden = _sql(tmp_path, source, dialect, *settings)

    assert overridden == _sql(tmp_path, written, dialect)
    assert "DATE '2024-02-29'" in overridden and "LIMIT 1000" in overridden
    # A MySQL Timestamp literal always has six digits, so it is DATETIME(6).
    fraction = ".000000" if dialect == "mysql" else ""
    assert f"TIMESTAMP '2024-02-29 23:59:59{fraction}'" in overridden
    # A negative value reads as the same source value, down to its diagnostics.
    negative = _emit(tmp_path, source, dialect, "limit_n=-7")
    assert (
        negative["diagnostics"]
        == _emit(tmp_path, source.replace("= 3\n", "= -7\n"), dialect)["diagnostics"]
    )
    assert [item["code"] for item in negative["diagnostics"]] == ["PIE-S2307"]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_negative_zero_reads_as_written(dialect: str, tmp_path: Path) -> None:
    query = (
        "query q:\n    from events\n    select:\n        id\n"
        "        flipped = -{v}\n        scaled = amount * {v}\n"
    )
    shape = SHAPE.format(dialect=dialect)
    written = _sql(tmp_path, shape + query.format(v="(-0.0)"), dialect)

    for constant, settings in (("-0.0", ()), ("1.0", ("flip=-0.0",))):
        source = shape + f"flip: Float = {constant}\n\n" + query.format(v="flip")
        sql = _sql(tmp_path, source, dialect, *settings)
        # PostgreSQL would read `--0.0` as a comment and drop the column.
        assert sql == written and "--" not in sql


# One module that reads a constant of every type in every place that a value may stand in.
DECLARED = (
    "count_min: Int = -3\n"
    "big: Int = 20\n"
    "rate: Float = 1.5\n"
    'label: Text = "it\'s"\n'
    "wanted: Bool = True\n"
    'cut: Date = "2024-01-31"\n'
    'moment: Timestamp = "2024-01-31 08:30:00.250000"\n\n'
)
READS = (
    "query plain:\n    from t\n"
    "    where id > {count_min} and f < {rate} and s != {label} and b == {wanted}\n"
    "    select:\n        id\n        n_big = {big} if b else id\n\n"
    "query scaled:\n    from t\n    select:\n        id\n        f_rate = f * {rate}\n\n"
    "query grouped:\n    from t\n    group by:\n        s\n"
    "    select:\n        s\n        hits = count()\n    having hits > {big}\n"
)
# DuckDB project SQL has no SELECT item that is only a literal.
KEPT = (
    "query kept:\n    from t\n    select:\n        id\n        a = {big}\n        c = {label}\n"
    "        d2 = {wanted}\n        e = {rate}\n\n"
)
DATED = "query dated:\n    from t\n    where d >= cut and ts < moment\n    select:\n        id\n\n"
# DuckDB project SQL compares no Date aggregate in `having`, with a parameter neither.
NEWEST = (
    "query newest:\n    from t\n    group by:\n        s\n"
    "    select:\n        s\n        latest = max(d)\n    having latest >= cut\n"
)
LITERALS = {
    "count_min": "-3",
    "big": "20",
    "rate": "1.5",
    "label": '"it\'s"',
    "wanted": "True",
}
TARGETS = ("postgres", "mysql", "duckdb", "sqlite")


def _reads(dialect: str) -> str:
    return READS + (KEPT if dialect != "duckdb" else "")


DATE_TOKENS = {
    "postgres": (
        "CAST('2024-01-31' AS pg_catalog.date)",
        "CAST('2024-01-31 08:30:00.250000' AS pg_catalog.timestamp)",
    ),
    "mysql": (
        "CAST('2024-01-31' AS DATE)",
        "CAST('2024-01-31 08:30:00.250000' AS DATETIME(6))",
    ),
    "duckdb": ("CAST('2024-01-31' AS DATE)", "'2024-01-31 08:30:00.250000'"),
    "sqlite": ("'2024-01-31'", "'2024-01-31 08:30:00.250000'"),
}


def _project_sql(root: Path, dialect: str, **constants: str) -> dict[str, str]:
    """The SQL of every query of the project's main module, by name; the batch
    form gives the same artifacts as one call for each query."""
    options: dict[str, Any] = {
        "dialect": dialect,
        "emission_contract": "contract.json",
        "constants": constants or None,
    }
    batch = compile_all_sql(root, **options)
    assert batch.status == "VERIFIED", batch.document
    found = {}
    for item in json.loads(batch.document)["items"]:
        name = item["owner"]["name"]
        single = compile_sql(
            root, module="main.pietto", kind="query", name=name, **options
        )
        artifact = json.loads(single.document)
        assert artifact == item["document"]
        found[name] = artifact["sql"]
    return found


@pytest.mark.parametrize("dialect", TARGETS)
def test_a_project_constant_emits_the_bytes_of_its_literal(
    dialect: str, tmp_path: Path
) -> None:
    """In a project a read is the literal itself on every target, declared in the module or
    imported, and a value that `--set` gives is the bytes of a source with that value."""
    names = {name: name for name in LITERALS}
    literal = write_project(
        tmp_path / "literal",
        {"main.pietto": table(dialect) + _reads(dialect).format(**LITERALS)},
        dialect,
    )
    own = write_project(
        tmp_path / "own",
        {"main.pietto": table(dialect) + DECLARED + _reads(dialect).format(**names)},
        dialect,
    )
    exports = "export (\n" + "".join(f"    constant {n},\n" for n in names) + ")\n"
    imports = (
        'from "c.pietto" import (\n'
        + "".join(f"    constant {n} as my_{n},\n" for n in names)
        + ")\n"
    )
    imported = write_project(
        tmp_path / "imported",
        {
            "c.pietto": exports + DECLARED,
            "main.pietto": imports
            + table(dialect)
            + _reads(dialect).format(**{name: f"my_{name}" for name in names}),
        },
        dialect,
    )

    expected = _project_sql(literal, dialect)
    assert set(expected) == {"plain", "scaled", "grouped"} | (
        {"kept"} if dialect != "duckdb" else set()
    )
    assert _project_sql(own, dialect) == expected
    assert _project_sql(imported, dialect) == expected

    changed = {**LITERALS, "big": "7", "label": '"b"', "count_min": "4"}
    other = write_project(
        tmp_path / "other",
        {"main.pietto": table(dialect) + _reads(dialect).format(**changed)},
        dialect,
    )
    settings = {"big": "7", "label": "b", "count_min": "4"}
    set_sql = _project_sql(imported, dialect, **settings)
    assert set_sql == _project_sql(other, dialect)
    assert set_sql != expected


@pytest.mark.parametrize("dialect", TARGETS)
def test_a_project_date_constant_is_a_typed_literal(
    dialect: str, tmp_path: Path
) -> None:
    reads = DATED + (NEWEST if dialect != "duckdb" else "")
    root = write_project(
        tmp_path / "p", {"main.pietto": table(dialect) + DECLARED + reads}, dialect
    )
    date, moment = DATE_TOKENS[dialect]

    sql = _project_sql(root, dialect)
    assert date in sql["dated"] and moment in sql["dated"]
    assert dialect == "duckdb" or date in sql["newest"]
    changed = _project_sql(
        root, dialect, cut="2020-02-29", moment="2020-02-29 08:30:00.250000"
    )
    assert changed == {
        name: text.replace("2024-01-31", "2020-02-29") for name, text in sql.items()
    }


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_a_project_date_constant_stands_in_every_test_of_a_date(
    dialect: str, tmp_path: Path
) -> None:
    """A Date constant stands in an `in` list beside a text that spells a date and in
    `same_value`, and beside a Timestamp it is the midnight that begins it."""
    root = write_project(
        tmp_path / "p",
        {
            "main.pietto": table(dialect)
            + DECLARED
            + 'query q:\n    from t\n    where d in (cut, "2024-02-01") and ts >= cut\n'
            "    select:\n        id\n        same = same_value(d, cut)\n"
        },
        dialect,
    )
    date = DATE_TOKENS[dialect][0]
    midnight = f"CAST({date} AS DATETIME(6))" if dialect == "mysql" else date

    sql = _project_sql(root, dialect)["q"]
    assert f" IN ({date}, CAST(" in sql and f" >= {midnight}" in sql
    assert f" {'<=>' if dialect == 'mysql' else 'FROM'} {date})" in sql


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_bind_safe_keeps_a_date_constant_a_literal(
    dialect: str, tmp_path: Path
) -> None:
    """A number or a text constant is a bound value under `bind-safe`, as its literal is. No
    bound value has a date type, so a date constant stays a literal."""
    root = write_project(
        tmp_path / "p",
        {
            "main.pietto": table(dialect)
            + DECLARED
            + "query q:\n    from t\n    where id > big and d >= cut\n    select:\n        id\n"
        },
        dialect,
    )
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="q",
        dialect=dialect,
        emission_contract="contract.json",
        literal_policy="bind-safe",
    )
    assert emission.status == "VERIFIED", emission.document
    artifact = json.loads(emission.document)
    assert [value["value"] for value in artifact["fixed_values"]] == ["20"]
    assert DATE_TOKENS[dialect][0] in artifact["sql"]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_having_reads_a_date_constant_in_a_single_file(
    dialect: str, tmp_path: Path
) -> None:
    """0.2.7 accepted this file at `check` and refused its SQL with PIE-B1000."""
    source = (
        SHAPE.format(dialect=dialect)
        + CONSTANTS
        + "query newest:\n    from events\n    group by:\n        id\n"
        + "    select:\n        id\n        latest = max(day)\n    having latest >= cutoff\n"
    )
    sql = _sql(tmp_path, source, dialect)
    assert "HAVING" in sql and "DATE '2024-01-31'" in sql.split("HAVING")[1]


_READS = {
    "where": "query q:\n    from t\n    where "
    + " or ".join(["s == long"] * 17)
    + "\n    select:\n        id\n",
    # The default value of a window function is no expression of a column.
    "window": "query q:\n    from t\n    where n > 0\n    select:\n"
    + "".join(
        f"        c{i} = lag(s, 1, long) window(order by id)\n" for i in range(17)
    ),
    # DuckDB writes one query of several relations in stages.
    "stages": "table p:\n    from t\n    select:\n        id\n"
    + "".join(f"        c{i} = long\n" for i in range(17))
    + "\nquery q:\n    from p\n    where id > 0\n    select:\n        id\n"
    + "".join(f"        c{i}\n" for i in range(17)),
}


@pytest.mark.parametrize(
    ("dialect", "policy", "reads", "detail"),
    [
        ("postgres", "preserve", "where", "sql_byte_limit_exceeded"),
        ("postgres", "bind-safe", "where", "artifact_byte_limit_exceeded"),
        ("mysql", "preserve", "where", "sql_byte_limit_exceeded"),
        ("duckdb", "preserve", "where", "sql_byte_limit_exceeded"),
        ("postgres", "preserve", "window", "sql_byte_limit_exceeded"),
        ("mysql", "preserve", "window", "sql_byte_limit_exceeded"),
        ("duckdb", "preserve", "window", "sql_byte_limit_exceeded"),
        ("duckdb", "preserve", "stages", "sql_byte_limit_exceeded"),
    ],
)
def test_the_reads_of_a_long_text_are_measured_before_the_statement_is_built(
    tmp_path: Path, dialect: str, policy: str, reads: str, detail: str
) -> None:
    """The refusal by size stands alone, also where the statement has another one: here a
    premise that the contract does not declare."""
    source = f'{table(dialect)}long: Text = "x"\n\n{_READS[reads]}'
    root = write_project(tmp_path / "project", {"main.pietto": source}, dialect)
    contract = json.loads((root / "contract.json").read_text(encoding="utf-8"))
    contract["environment"] = [
        item
        for item in contract["environment"]
        if item["key"] != "operator_environment"
    ]
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")

    def blockers(value: str) -> list[tuple[str, str]]:
        emission = compile_sql(
            root,
            module="main.pietto",
            kind="query",
            name="q",
            dialect=dialect,
            emission_contract="contract.json",
            literal_policy=policy,
            constants={"long": value},
        )
        found = json.loads(emission.document)["blockers"]
        return [(item["code"], item["subject"]["detail"]) for item in found]

    assert blockers("y") == [("PIE-B1004", "operator_environment_premise_missing")]
    assert blockers("y" * (1 << 20)) == [("PIE-B1007", detail)]


_LONG = "".join(f"        c{i} = long\n" for i in range(17))
_WINDOWS = "".join(
    f"        c{i} = lag(s, 1, long) window(order by id)\n" for i in range(17)
)
_UNREAD = {
    "let": (
        "query q:\n    from t\n"
        + "".join(f"    let v{i} = long\n" for i in range(17))
        + "    select:\n        id\n",
        0,
    ),
    "earlier query": (
        f"query p:\n    from t\n    select:\n        id\n{_LONG}"
        "\nquery q:\n    from p\n    select:\n        id\n",
        0,
    ),
    "window default": (
        f"query p:\n    from t\n    select:\n        id\n{_WINDOWS}"
        "\nquery q:\n    from p\n    select:\n        id\n",
        0,
    ),
    "joined": (
        f"query p:\n    from t\n    select:\n        id\n{_LONG}"
        "\nquery q:\n    from t\n    inner join p on p.id == t.id\n"
        "    select:\n        id = t.id\n",
        0,
    ),
    "one is read": (
        f"query p:\n    from t\n    select:\n        id\n{_LONG}"
        "\nquery q:\n    from p\n    select:\n        id\n        c3\n",
        1,
    ),
}


@pytest.mark.parametrize("form", _UNREAD)
def test_duckdb_counts_the_long_texts_that_its_sql_holds(
    tmp_path: Path, form: str
) -> None:
    """17 MiB of outputs that nothing reads refuse no statement; its own size does."""
    query, held = _UNREAD[form]
    source = f'{table("duckdb")}long: Text = "x"\n\n{query}'
    root = write_project(tmp_path / "project", {"main.pietto": source}, "duckdb")
    path = root / "contract.json"
    contract = json.loads(path.read_text(encoding="utf-8"))

    def emit(limit: int) -> dict[str, Any]:
        limited = {
            "key": "resource_limits",
            "scope": "statement",
            "value": {"sql_bytes": limit},
        }
        environment = [*contract["environment"], limited]
        path.write_text(
            json.dumps({**contract, "environment": environment}), encoding="utf-8"
        )
        emission = compile_sql(
            root,
            module="main.pietto",
            kind="query",
            name="q",
            dialect="duckdb",
            emission_contract="contract.json",
            constants={"long": "y" * (1 << 20)},
        )
        return json.loads(emission.document)

    whole = emit(8 << 20)
    assert whole["status"] == "VERIFIED", whole["blockers"]
    sql = whole["sql"]
    assert sql.count("y" * (1 << 20)) == held
    assert emit(len(sql))["sql"] == sql
    (blocker,) = emit(len(sql) - 1)["blockers"]
    assert (blocker["code"], blocker["subject"]["detail"]) == (
        "PIE-B1007",
        "sql_byte_limit_exceeded",
    )
