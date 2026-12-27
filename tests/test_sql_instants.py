"""`Instant` in SQL: the storages that a contract may declare, the SQL of each form in a file
and a project, and the premise that a MySQL TIMESTAMP needs."""

from __future__ import annotations

import re
from pathlib import Path
from typing import Any

import pytest

import _pietto_cli_public as cli
import _pietto_sql_instants as instants

TARGETS = ("postgres", "mysql", "duckdb", "sqlite")
STORED = [
    (target, at)
    for target, storages in instants.STORAGES.items()
    for at in range(len(storages))
]
ZONE = instants.ZONE
# What a result gives: the storage that each read is converted to.
CARRIERS: dict[str, dict[str, Any]] = {
    target: storages[0] for target, storages in instants.STORAGES.items()
}


def _zone(target: str, at: int) -> tuple[dict[str, Any], ...]:
    return (ZONE,) if (target, at) == ("mysql", 1) else ()


def _details(document: dict[str, Any]) -> list[tuple[str, str]]:
    return [(b["code"], b["subject"]["detail"]) for b in document["blockers"]]


@pytest.mark.parametrize(("target", "at"), STORED)
def test_each_storage_gives_an_instant(tmp_path: Path, target: str, at: int) -> None:
    query = "    from rows\n    select id, at, bt\n"
    document = instants.project(
        tmp_path / "project",
        target,
        query,
        instant=at,
        environment=_zone(target, at),
    )
    assert document["status"] == "VERIFIED", _details(document)
    for column in document["columns"][1:]:
        assert column["logical_type"]["name"] == "Instant"
        representation = column["representation"]
        assert representation["storage"] == CARRIERS[target]
        assert representation["domain"] == {"kind": "instant"}


def test_a_mysql_timestamp_column_is_read_as_a_datetime(tmp_path: Path) -> None:
    query = "    from rows\n    select id, at\n"
    document = instants.project(
        tmp_path / "project", "mysql", query, instant=1, environment=(ZONE,)
    )
    assert document["status"] == "VERIFIED", _details(document)
    assert "CAST(`" in document["sql"]
    assert "`.`at` AS DATETIME(6)) AS `at`" in document["sql"]


@pytest.mark.parametrize(
    ("environment", "blocker"),
    [
        ((), ("PIE-B1004", "session_time_zone_premise_missing")),
        (
            (ZONE | {"value": "SYSTEM"},),
            ("PIE-B1005", "session_time_zone_premise_mismatch"),
        ),
    ],
)
def test_a_mysql_timestamp_needs_the_zone_of_its_session(
    tmp_path: Path, environment: tuple[dict[str, Any], ...], blocker: tuple[str, str]
) -> None:
    query = "    from rows\n    select id, at\n"
    document = instants.project(
        tmp_path / "project", "mysql", query, instant=1, environment=environment
    )
    assert document["status"] == "BLOCKED"
    assert set(_details(document)) == {blocker}
    hint = document["blockers"][0]["suggestion"]
    assert '{"key":"session_time_zone","scope":"statement","value":"+00:00"}' in hint


@pytest.mark.parametrize("target", TARGETS)
def test_the_storage_of_a_timestamp_holds_no_instant_by_its_domain_alone(
    tmp_path: Path, target: str
) -> None:
    # A MySQL DATETIME is one or the other by the domain that its contract states.
    query = "    from rows\n    select id, ts, at\n"
    storage = {
        "postgres": {"kind": "pg_timestamp", "fractional_seconds": 6},
        "mysql": {"kind": "my_datetime", "fractional_seconds": 6},
        "duckdb": {"kind": "arrow_timestamp_us"},
        "sqlite": {"kind": "sqlite_timestamp_text_us"},
    }[target]
    wrong = {"storage": storage, "nullable": False, "domain": {"kind": "timestamp"}}
    kept = instants.representation
    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(
            instants,
            "representation",
            lambda t, kind, nullable, at=0: (
                wrong | {"nullable": nullable}
                if kind == "Instant"
                else kept(t, kind, nullable, at)
            ),
        )
        document = instants.project(tmp_path / "project", target, query)
    assert document["status"] == "BLOCKED"
    assert ("PIE-B1002", "contract_storage_mismatch") in _details(document)


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize("form", instants.FORMS)
@pytest.mark.parametrize("target", TARGETS)
def test_a_project_verifies_each_form(
    tmp_path: Path, target: str, form: str, policy: str
) -> None:
    if target in ("duckdb", "sqlite") and policy == "bind_safe_literals":
        pytest.skip("the target has one literal policy")
    query = f"    from rows\n    select:\n        id\n        v = {form}\n"
    document = instants.project(tmp_path / "project", target, query, policy=policy)
    assert document["status"] == "VERIFIED", _details(document)


@pytest.mark.parametrize(
    "query",
    (
        '    where at >= instant("2024-01-01 00:00:00", "UTC")\n    select id\n',
        "    group by at\n    select at, c = count(), s = sum(n)\n",
        "    group by n\n    select n, a = min(at), b = max(bt), c = count(bt)\n",
        "    group by n\n    select n, d = max(at) - min(at)\n",
        "    select id, at\n    order by at desc, id\n",
        "    select distinct:\n        at\n",
        "    select:\n        id\n        p = lag(at) window(partition by n order by at, id)\n"
        "        f = first_value(bt) window(partition by n order by id)\n",
        "    where at in marks\n    select id\n",
    ),
)
@pytest.mark.parametrize(("target", "at"), STORED)
def test_an_instant_stands_in_each_clause(
    tmp_path: Path, target: str, at: int, query: str
) -> None:
    document = instants.project(
        tmp_path / "project",
        target,
        f"    from rows\n{query}",
        instant=at,
        environment=_zone(target, at),
        entry="table marks:\n    from rows\n    where bt is not None\n    select bt\n\nquery result:",
    )
    assert document["status"] == "VERIFIED", _details(document)


SET_INPUTS = "".join(
    f"table {name}:\n    from rows\n    select id, seen = {item}\n\n"
    for name, item in (("a", "at"), ("b", "None"), ("c", "bt + hours(1)"))
)


@pytest.mark.parametrize("quantifier", ("all", "distinct"))
@pytest.mark.parametrize("target", ("postgres", "mysql", "duckdb"))
def test_a_union_types_the_none_beside_an_instant(
    tmp_path: Path, target: str, quantifier: str
) -> None:
    document = instants.project(
        tmp_path / "project",
        target,
        f"    union {quantifier} a, b, c\n",
        entry=f"{SET_INPUTS}query result:",
    )
    assert document["status"] == "VERIFIED", _details(document)
    typed = "CAST(NULL AS pg_catalog.timestamptz)" in document["sql"]
    assert typed == (target == "postgres")


@pytest.mark.parametrize("form", ("union distinct", "except all", "intersect distinct"))
@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_file_compares_the_rows_of_a_set_of_instants(
    tmp_path: Path, target: str, form: str
) -> None:
    source = instants.file_text(target, "at").partition("query result:")[0]
    text = f"{source}{SET_INPUTS}query result:\n    {form} a, c\n"
    emitted = cli.emit_sql(tmp_path, text, target, "--format", "json")
    assert (emitted.code, emitted.json["diagnostics"]) == (0, [])


@pytest.mark.parametrize("mode", ("project", "file"))
@pytest.mark.parametrize(
    "test",
    (
        'rows.bt == o.bt and same_value(local(o.bt, "UTC"), local(rows.bt, "UTC"))',
        'same_value(rows.bt, o.bt) and local(rows.bt, "UTC") == local(o.bt, "UTC")',
        'rows.bt == o.bt and same_value(local(o.bt, "Europe/Paris"), rows.ts)',
    ),
)
def test_mysql_keeps_an_equality_beside_a_null_safe_one_of_the_same_columns_as_times(
    tmp_path: Path, mode: str, test: str
) -> None:
    """MySQL drops `a = b` beside `a <=> b` and keeps two NULLs, where an index or a hash serves
    the JOIN. `local` writes no SQL, so an Instant and its Timestamp are one column there."""
    query = f"    from rows\n    let o = rows\n    inner join o on {test}\n    select rows.id\n"
    if mode == "project":
        document = instants.project(tmp_path / "project", "mysql", query)
        assert document["status"] == "VERIFIED", _details(document)
        sql = document["sql"]
    else:
        source = instants.file_text("mysql", "at").partition("query result:")[0]
        text = f"{source}query result:\n{query}"
        run = cli.emit_sql(tmp_path, text, "mysql", "--format", "json")
        assert run.code == 0, run.json
        sql = run.json["artifacts"][-1]["sql"]
    # In another zone the time is computed: no column that MySQL could look up.
    column = "Paris" not in test
    assert sql.count(" <=> ") == 1 + column
    assert sql.count(" <=> COALESCE(") == column


@pytest.mark.parametrize(
    ("groups", "at", "ts"),
    (
        ("at, ts", "at", "ts"),
        ("ts, at", 'instant(ts, "UTC")', "ts"),
        ("ts, at", 'instant(ts, "Asia/Kolkata")', "ts"),
        ("id", "max(at)", "max(ts)"),
    ),
)
@pytest.mark.parametrize(
    ("test", "written"),
    (
        (
            'local(i, "UTC") - t > hours(-6)',
            "(0 - TIMESTAMPDIFF(MICROSECOND, `i`, `t`))",
        ),
        (
            'i - instant(t, "UTC") > hours(-6)',
            "(0 - TIMESTAMPDIFF(MICROSECOND, `i`, `t`))",
        ),
        # The sum that fails as `timestamp_out_of_range`, and not as `instant_out_of_range`.
        ('local(i, "UTC") + hours(1) > t', "(8939359512055275808 + "),
    ),
)
def test_mysql_copies_a_test_of_a_converted_time_with_its_form(
    tmp_path: Path, groups: str, at: str, ts: str, test: str, written: str
) -> None:
    """A table of groups that can fail takes a copy of its reader's test. MySQL has the columns of
    `local(i, "UTC")` and `t` alone there, and `-` between two of them would subtract numbers."""
    before = (
        f"table before:\n    from rows\n    group by {groups}\n    select:\n"
        f"        i = {at}\n        t = {ts}\n        q = max(n) / min(m)\n"
    )
    query = f"    from before\n    where {test}\n    select i, q\n"
    source = instants.file_text("mysql", "at").partition("query result:")[0]
    run = cli.emit_sql(
        tmp_path, f"{source}{before}query result:\n{query}", "mysql", "--format", "json"
    )
    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    table = sql.partition("\n)\n")[0]
    asked = sql.rpartition("\nWHERE ")[2]
    assert written in asked
    # The copy is the test over what the table computes its columns from.
    for name in ("i", "t"):
        (value,) = re.findall(rf"^    (.+) AS `{name}`,$", table, re.MULTILINE)
        asked = asked.replace(f"`{name}`", value)
    # The reader asks a value that can fail of the rows of the copy alone.
    asked = re.sub(
        r"\(CASE WHEN `__pietto_kept` THEN (.+) ELSE NULL END\)", r"\1", asked
    )
    # MySQL has a key of the groups as the MIN of it where a value that can fail reads it.
    key = re.compile(r"MIN\((`(?:at|ts)`)\)")
    assert key.sub(r"\1", asked) in key.sub(r"\1", table)


def test_mysql_guards_a_key_of_the_groups_with_its_type(tmp_path: Path) -> None:
    """`x` and the key are one column. The condition of the JOIN stands before both, and the
    difference beside them stays one of times."""
    tables = (
        "table few:\n    from rows\n    where n < 5\n    select:\n        id\n"
        "        y = ts + hours(n)\n"
        "table before:\n    from rows\n    let f = few\n"
        "    inner join f on f.id == rows.id and f.id > 3\n    group by f.y\n    select:\n"
        '        x = instant(f.y, "UTC")\n        z = max(rows.ts) - f.y\n        c = count()\n'
    )
    query = (
        "    from rows\n    let b = before\n    inner join b on b.x == rows.at\n"
        "    select rows.id, b.z\n"
    )
    source = instants.file_text("mysql", "at").partition("query result:")[0]
    run = cli.emit_sql(
        tmp_path, f"{source}{tables}query result:\n{query}", "mysql", "--format", "json"
    )
    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    guard = "CASE WHEN (`f`.`id` > 3) THEN `f`.`y` ELSE NULL END"
    assert f"    {guard} AS `x`," in sql
    assert f"TIMESTAMPDIFF(MICROSECOND, MAX(`rows`.`ts`), MIN({guard}))) AS `z`" in sql


@pytest.mark.parametrize(
    "test", ('local(i, "UTC") >= "2024-01-01 00:00:00"', 'local(i, "UTC") == t')
)
def test_mysql_moves_a_test_of_a_converted_time_below_an_asof_join_as_it_is(
    tmp_path: Path, test: str
) -> None:
    source = instants.file_text("mysql", "at").partition("query result:")[0]
    key = "    row_key = unique(id)\n"
    source = source.replace(key, f"{key}    mark = unique(n, at)\n")
    join = (
        "    let mark = rows\n    asof left join mark on rows.n == mark.n"
        " and rows.at >= mark.at\n"
    )
    conditions = []
    for joined in ("", join):
        text = (
            f"{source}table found:\n    from rows\n{joined}    select:\n        id = rows.id\n"
            "        i = rows.at\n        t = rows.ts\n"
            f"query result:\n    from found\n    where {test}\n    select id\n"
        )
        run = cli.emit_sql(tmp_path, text, "mysql", "--format", "json")
        assert run.code == 0, run.json
        sql = run.json["artifacts"][-1]["sql"]
        conditions.append(re.findall(r"^WHERE (.+)$", sql, re.MULTILINE)[0])
    alone, below = conditions
    assert below.replace("`rows`.`at`", "`i`").replace("`rows`.`ts`", "`t`") == alone


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_file_selects_distinct_instants(tmp_path: Path, target: str) -> None:
    source = instants.file_text(target, "at").partition("query result:")[0]
    text = f"{source}query result:\n    from rows\n    select distinct at, n\n"
    emitted = cli.emit_sql(tmp_path, text, target, "--format", "json")
    assert (emitted.code, emitted.json["diagnostics"]) == (0, [])
    assert "DISTINCT\n" in emitted.json["artifacts"][-1]["sql"]


FILES = [
    (
        "postgres",
        "bt - at",
        'CAST(EXTRACT(EPOCH FROM "bt" - "at") * 1000000 AS bigint)',
    ),
    ("postgres", 'local(at, "UTC")', "(\"at\" AT TIME ZONE 'UTC')"),
    ("postgres", 'instant(ts, "UTC")', "(\"ts\" AT TIME ZONE 'UTC')"),
    ("mysql", "bt - at", "(0 - TIMESTAMPDIFF(MICROSECOND, `bt`, `at`))"),
    ("mysql", 'local(at, "UTC")', "`at`"),
    ("mysql", 'instant(ts, "UTC")', "`ts`"),
]


@pytest.mark.parametrize(("target", "form", "sql"), FILES)
def test_a_file_spells_the_form(
    tmp_path: Path, target: str, form: str, sql: str
) -> None:
    quote = '"' if target == "postgres" else "`"
    text = " ".join(instants.file_sql(tmp_path, target, form).split())
    assert f"{sql} AS {quote}v{quote}" in text


# The places of a MySQL column of either type, a test of it, and whether the SQL reads the
# column itself (tests/test_sql_timestamp_places.py has the forms of a DATETIME).
BARE = [
    ("my_datetime", 0, 'at >= {"2024-01-01 00:00:00"}', True),
    ("my_datetime", 3, 'at < {"2024-01-01 00:00:00.0005"}', True),
    ("my_datetime", 0, 'at < {"2024-01-01 00:00:00"} + hours(1)', True),
    ("my_datetime", 0, 'at == {"2024-01-01 00:00:00.5"}', True),
    ("my_datetime", 0, 'at != {"2024-01-01 00:00:00.5"}', False),
    # A TIMESTAMP stands beside a time that the query writes and it holds.
    ("my_timestamp", 6, 'at >= {"2024-01-01 00:00:00.000001"}', True),
    ("my_timestamp", 6, 'at >= {"1970-12-31 23:59:59"}', False),
    ("my_timestamp", 6, 'at < {"2037-12-31 23:59:59"}', True),
    ("my_timestamp", 6, 'at < {"2038-01-01 00:00:00"}', False),
    ("my_timestamp", 0, 'at < {"2030-01-01 00:00:00.1"}', False),
    ("my_timestamp", 0, "at is not None", True),
    ("my_timestamp", 0, "at < bt", False),
    ("my_timestamp", 0, "at == bt", False),
    ("my_timestamp", 0, '{"2024-01-01 00:00:00"} <= at <= bt', False),
]


def _of_places(
    tmp_path: Path, target: str, kind: str, places: int, query: str, **options: Any
) -> dict[str, Any]:
    kept = instants.representation

    def representation(
        dialect: str, name: str, nullable: bool, at: int = 0
    ) -> dict[str, Any]:
        found = kept(dialect, name, nullable, at)
        if name in ("Instant", "Timestamp"):
            stored = kind if name == "Instant" else found["storage"]["kind"]
            storage = {"kind": stored, "fractional_seconds": places}
            found = found | {"storage": storage}
        return found

    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(instants, "representation", representation)
        environment = (ZONE,) if kind == "my_timestamp" else ()
        return instants.project(
            tmp_path / "project", target, query, environment=environment, **options
        )


@pytest.mark.parametrize(("kind", "places", "test", "bare"), BARE)
def test_mysql_reads_a_column_of_fewer_places_or_years_itself_where_no_row_is_lost(
    tmp_path: Path, kind: str, places: int, test: str, bare: bool
) -> None:
    # MySQL rounds the other side to the type of the column, and drops the test: `at` of
    # whole seconds would equal half a second after one of them.
    written = test.replace("{", "instant(").replace("}", ', "UTC")')
    query = f"    from rows\n    where {written}\n    select id\n"
    document = _of_places(tmp_path, "mysql", kind, places, query)
    assert document["status"] == "VERIFIED", _details(document)
    where = document["sql"].partition("WHERE")[2].partition("ORDER BY")[0]
    assert ("`at` AS DATETIME(6))" not in where) == bare, where


@pytest.mark.parametrize(
    ("target", "kind"),
    [
        ("postgres", "pg_timestamptz"),
        ("mysql", "my_datetime"),
        ("mysql", "my_timestamp"),
    ],
)
@pytest.mark.parametrize("places", range(7))
def test_a_column_of_any_precision_gives_microseconds(
    tmp_path: Path, target: str, kind: str, places: int
) -> None:
    query = "    from rows\n    select id, at, ts\n"
    document = _of_places(tmp_path, target, kind, places, query)
    assert document["status"] == "VERIFIED", _details(document)
    stored = [column["representation"]["storage"] for column in document["columns"][1:]]
    assert stored == [
        CARRIERS[target],
        {**instants.representation(target, "Timestamp", False)["storage"]},
    ]
    casts = document["sql"].count(" AS DATETIME(6))")
    narrow = target == "mysql" and places < 6
    assert casts == narrow + (narrow or kind == "my_timestamp")


@pytest.mark.parametrize("places", (-1, 7, "6", None))
def test_no_time_has_other_places(tmp_path: Path, places: Any) -> None:
    query = "    from rows\n    select id, at\n"
    document = _of_places(tmp_path, "postgres", "pg_timestamptz", places, query)
    assert document["status"] == "INPUT_REJECTED"


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize("target", TARGETS)
def test_a_let_may_hold_the_text_of_an_instant(
    tmp_path: Path, target: str, policy: str
) -> None:
    if target in ("duckdb", "sqlite") and policy == "bind_safe_literals":
        pytest.skip("the target has one literal policy")
    query = (
        '    from rows\n    let start = "2024-01-31 00:00:00"\n'
        '    where at >= instant(start, "UTC")\n    select id\n'
    )
    document = instants.project(tmp_path / "project", target, query, policy=policy)
    # Another text could take the place of a bound one, and spell no time.
    refused = policy == "bind_safe_literals"
    assert document["status"] == ("BLOCKED" if refused else "VERIFIED")
    if refused:
        assert _details(document) == [("PIE-B1003", "call_signature_not_admitted")]


@pytest.mark.parametrize("target", TARGETS)
def test_an_asof_join_compares_two_instants(tmp_path: Path, target: str) -> None:
    root = tmp_path / "project"
    query = (
        "    from rows\n    let mark = rows\n    asof left join mark on rows.n == mark.n"
        " and rows.at >= mark.at\n    select rows.id, seen = mark.at\n"
    )
    instants.project(root, target, query)
    main = root / "main.pietto"
    key = "    row_key = unique(id)\n"
    main.write_text(main.read_text().replace(key, f"{key}    mark = unique(n, at)\n"))
    document = instants.emitted(root, target)
    assert document["status"] == "VERIFIED", document


@pytest.mark.parametrize("target", TARGETS)
def test_no_rule_reads_the_time_zone_of_the_session(
    tmp_path: Path, target: str
) -> None:
    """A move, a difference and a conversion name UTC or count microseconds."""
    items = "".join(f"        v{i} = {form}\n" for i, form in enumerate(instants.FORMS))
    query = f"    from rows\n    select:\n        id\n{items}"
    sql = instants.project(tmp_path / "project", target, query)["sql"]
    zones = {part.split("'")[1] for part in sql.split("TIME ZONE ")[1:]}
    assert zones == ({"UTC"} if target == "postgres" else set())
    assert "TIMESTAMPTZ '" not in sql and "CONVERT_TZ" not in sql


def test_the_exports_type_an_instant(tmp_path: Path) -> None:
    root = tmp_path / "project"
    query = "    from rows\n    select id, at, ts\n"
    instants.project(root, "postgres", query)
    contract = root / "contract.json"
    text = contract.read_text()
    contract.write_text(text.replace("phase66 safe int source", "rows"))
    options = ("--project", root, "--emission-contract", "contract.json")
    texts = cli.run("export-cube", *options).out.decode()
    times = cli.run("export-cube", *options, "--time-dimensions").out.decode()
    # The two Instants and the Timestamp of the source, and the two times of the query.
    assert (texts.count("type: 'time'"), times.count("type: 'time'")) == (0, 5)
    out = tmp_path / "dbt"
    made = cli.run("export-dbt", *options, "--prefix", "p", "--output", out)
    assert made.code == 0, made.err
    models = "".join(path.read_text() for path in sorted(out.rglob("*.yml")))
    assert models.count('data_type: "timestamp with time zone"') == 1
