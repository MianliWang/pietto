"""Rules R1 and R3 of rewrite rule set v1 (docs/language.md, Rewrite rules).

With ``rewrite_rules="v1"`` a PostgreSQL 18.6 emission writes each top-level
WHERE ``x not in r`` whose premises hold as R1's guarded NOT EXISTS reads of
``r``'s block, and each ``select distinct`` whose input a key makes distinct
in every database state as R3's plain SELECT, and keeps every other site and
every other statement as ``off`` writes it, byte for byte. The bag/NULL
oracle's lemmas are tests/test_repo_relational_algebra.py's; the PostgreSQL
18.6 on/off differential is tests/_pietto_harness_rewrite_differential.py's.
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest

import _pietto_project_package as package_tree
import _pietto_sql_duckdb as duckdb
import _pietto_sql_emission as probe
import _pietto_sql_sqlite as sqlite
from pietto.compiler import compile_sql

pytestmark = pytest.mark.ci_workload("general-runtime")

HEADER = """shape Row:
    id: Int
    v: Int | None
source t: Row = postgres.table("t")
source u: Row = postgres.table("u")
table r:
    from u
    select:
        v
table limited:
    from u
    select:
        v
    order by:
        v
    limit 1
table reads_limited:
    from limited
    select:
        v
"""
# One per R1 form, and one per authored `[not] in` read.
GUARD = " IS NOT NULL OR NOT EXISTS (SELECT 1 FROM "
AUTHORED = " IN (SELECT "


def statement(key: str, value: Any) -> dict[str, Any]:
    return {"key": key, "scope": "statement", "value": value}


def contract(*environment: dict[str, Any]) -> str:
    def field(name: str, ordinal: int, nullable: bool) -> dict[str, Any]:
        domain = {"kind": "int_range", "max": "5", "min": "-5"}
        storage = {"kind": "pg_int4"}
        representation = {"domain": domain, "nullable": nullable, "storage": storage}
        return {
            "column": name,
            "name": name,
            "ordinal": ordinal,
            "representation": representation,
        }

    def source(name: str) -> dict[str, Any]:
        return {
            "fields": [field("id", 0, False), field("v", 1, True)],
            "premises": [
                {"key": "row_domain_matches", "scope": "source", "value": True},
                {"key": "read_only_object", "scope": "source", "value": True},
            ],
            "relation": {"name": name, "namespace": "public"},
            "scan": "relation_rows",
            "selector": {"kind": "source", "module": "main.pietto", "name": name},
        }

    return json.dumps(
        {
            "environment": [
                statement("client_encoding", "UTF8"),
                statement("operator_environment", "builtin_only"),
                statement("identifier_case", "quoted_exact"),
                *environment,
            ],
            "format": "pietto.emission-contract.v1",
            "sources": [source("t"), source("u")],
            "target": {"family": "postgres", "release": "18.6"},
        }
    )


def query(where: str, lets: str = "", select: str = "        id\n") -> str:
    return f"query q:\n{lets}    from t\n    where {where}\n    select:\n{select}"


def write(
    root: Path, body: str, document: str | None = None, header: str = HEADER
) -> Path:
    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(probe.CONFIG, encoding="utf-8")
    (root / "main.pietto").write_text(header + body, encoding="utf-8")
    (root / "contract.json").write_text(document or contract(), encoding="utf-8")
    return root


def emit(root: Path, rules: str, policy: str = "preserve", dialect: str = "postgres"):
    return compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="q",
        dialect=dialect,
        emission_contract="contract.json",
        literal_policy=policy,
        rewrite_rules=rules,
    )


def sql(emission) -> str:
    assert emission.status == "VERIFIED", emission.document
    return json.loads(emission.document)["sql"]


def details(emission) -> list[str]:
    assert emission.status == "BLOCKED", emission.document
    return [b["subject"]["detail"] for b in json.loads(emission.document)["blockers"]]


@pytest.mark.parametrize(
    ("where", "rewritten"),
    [
        ("v not in r", 1),
        ("id > 0 and v not in r", 1),
        ("5 not in r", 1),
        ("v not in r and id > 0 and 5 not in r", 2),
    ],
)
def test_r1_writes_each_proven_site_as_guarded_reads(
    tmp_path: Path, where: str, rewritten: int
) -> None:
    root = write(tmp_path / "p", query(where))
    off, v1 = sql(emit(root, "off")), sql(emit(root, "v1"))
    assert (off.count(GUARD), off.count(AUTHORED)) == (0, rewritten)
    assert (v1.count(GUARD), v1.count(AUTHORED)) == (rewritten, 0)
    assert v1.count("NOT EXISTS (SELECT 1 FROM ") == 3 * rewritten


@pytest.mark.parametrize(
    ("where", "lets", "select"),
    [
        ("id > 0 or v not in r", "", None),
        ("not (v in r)", "", None),
        ("v in r", "", None),
        ("v + 1 not in r", "", None),
        # The LIMIT tie (docs/language.md, R1's counterexamples), read directly or
        # through another relation.
        ("v not in limited", "", None),
        ("v not in reads_limited", "", None),
        (
            "v not in same",
            "    let same:\n        capture t\n        from u\n"
            "        where u.id == t.id\n        select:\n            v\n",
            None,
        ),
        ("id > 0", "", "        id\n        out = v not in r\n"),
    ],
)
def test_every_other_site_keeps_the_default_bytes(
    tmp_path: Path, where: str, lets: str, select: str | None
) -> None:
    body = query(where, lets, select or "        id\n")
    root = write(tmp_path / "p", body)
    off = emit(root, "off")
    assert off.status == "VERIFIED" and AUTHORED in sql(off)
    assert emit(root, "v1") == off


def test_bind_safe_rewrites_field_reads_and_keeps_placeholders(tmp_path: Path) -> None:
    protocol = statement("parameter_protocol", "postgres_extended")
    root = write(tmp_path / "p", query("v not in r and 5 not in r"), contract(protocol))
    off = sql(emit(root, "off", "bind-safe"))
    v1 = sql(emit(root, "v1", "bind-safe"))
    assert (off.count(GUARD), off.count(AUTHORED)) == (0, 2)
    # `5` is a placeholder there: only the field read's site is proven.
    assert (v1.count(GUARD), v1.count(AUTHORED)) == (1, 1)


def test_a_statement_the_default_blocks_keeps_its_document(tmp_path: Path) -> None:
    body = query("id > 0 and v not in r")
    tight = statement("resource_limits", {"sql_bytes": 64})
    root = write(tmp_path / "tight", body, contract(tight))
    blocked = emit(root, "off")
    assert details(blocked) == ["sql_byte_limit"]
    assert emit(root, "v1") == blocked
    # Bind-safe without a parameter protocol premise.
    root = write(tmp_path / "bind", body)
    blocked = emit(root, "off", "bind-safe")
    assert details(blocked) == ["parameter_protocol_declaration_missing"]
    assert emit(root, "v1", "bind-safe") == blocked


def test_a_rewrite_over_the_sql_byte_limit_keeps_the_default(tmp_path: Path) -> None:
    body = query("v not in r")
    root = write(tmp_path / "open", body)
    off, v1 = sql(emit(root, "off")), sql(emit(root, "v1"))
    between = (len(off.encode()) + len(v1.encode())) // 2
    limit = statement("resource_limits", {"sql_bytes": between})
    root = write(tmp_path / "limited", body, contract(limit))
    default = emit(root, "off")
    assert sql(default) == off
    assert emit(root, "v1") == default


def test_a_package_root_project_rewrites_alike(tmp_path: Path) -> None:
    body = query("id > 0 and v not in r")
    plain = emit(write(tmp_path / "plain", body), "v1")
    root = write(tmp_path / "package", body)
    source = (root / "main.pietto").read_bytes()
    package_tree._write_package_tree(
        root,
        package_tree._TreePackage(".", "shop", assets=(("main.pietto", source),)),
    )
    assert "schema_version = 4" in (root / "pietto.toml").read_text(encoding="utf-8")
    assert emit(root, "v1") == plain and sql(plain).count(GUARD) == 1


def test_r1_is_refused_on_every_other_target(tmp_path: Path) -> None:
    body = "table ids:\n    from orders\n    select:\n        amount\n" + (
        "query q:\n    from orders\n    where amount not in ids\n"
        "    select:\n        id\n"
    )
    roots = {
        "duckdb": duckdb.write(tmp_path / "duckdb", body, duckdb.contract()),
        "sqlite": sqlite.write(tmp_path / "sqlite", body, sqlite.contract()),
    }
    item = probe.fixture("mysql", "M_named_chain", "query_bag")
    root = roots["mysql"] = tmp_path / "mysql"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG, encoding="utf-8")
    (root / "main.pietto").write_text(
        item["source"]
        + "table keys:\n    from first\n    select:\n        Key\n"
        + "query q:\n    from second\n    where id2 not in keys\n"
        + "    select:\n        record_id = id2\n",
        encoding="utf-8",
    )
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    for dialect, root in roots.items():
        refused = emit(root, "v1", dialect=dialect)
        assert "rewrite_rules_not_admitted_on_target" in details(refused), dialect
        assert b"NOT EXISTS" not in refused.document


# R3's inputs: `t` declares `unique(id)`, which its rows may violate; `u` has no key.
R3_HEADER = """shape Keyed:
    id: Int
    v: Int | None
    keyed_id = unique(id)
shape Row:
    id: Int
    v: Int | None
source t: Keyed = postgres.table("t")
source u: Row = postgres.table("u")
table r:
    from u
    select:
        v
table grouped:
    from u
    group by:
        v
    select:
        v
        n = count()
table distinct_v:
    from u
    select distinct:
        v
table first:
    from u
    select:
        id
        v
    order by:
        id
    limit 1
table nothing:
    from u
    select:
        id
    limit 0
table total:
    from u
    select:
        n = count()
table by_both:
    from t
    group by:
        id
        v
    select:
        id
        v
        n = count()
table ids:
    from t
    select distinct:
        id
"""
FINAL_DISTINCT = "SELECT DISTINCT "


def distinct_query(source: str, *fields: str, rest: str = "") -> str:
    selected = "".join(f"        {field}\n" for field in fields)
    return f"query q:\n    from {source}\n{rest}    select distinct:\n{selected}"


def plain(sql: str) -> str:
    """``sql`` with its last ``SELECT DISTINCT`` written as R3 writes it."""
    head, _, tail = sql.rpartition(FINAL_DISTINCT)
    return head + "SELECT " + tail


@pytest.mark.parametrize(
    "body",
    [
        distinct_query("grouped", "v", "n"),
        distinct_query("grouped", "v"),
        distinct_query("u", "v", "n = count()", rest="    group by:\n        v\n"),
        # A WHERE keeps the key; it reads no literal, so bind-safe needs no protocol.
        distinct_query("grouped", "v", "n", rest="    where n > v\n"),
        distinct_query("distinct_v", "v"),
        distinct_query("first", "v"),
        distinct_query("nothing", "id"),
        # F2: the DISTINCT of `ids` makes its declared key hold in every state.
        distinct_query("ids", "id"),
    ],
    ids=[
        "group",
        "group-key",
        "same-block",
        "where",
        "distinct",
        "limit-1",
        "limit-0",
        "lifted",
    ],
)
def test_r3_writes_a_proven_distinct_as_a_plain_select(
    tmp_path: Path, body: str
) -> None:
    root = write(tmp_path / "p", body, header=R3_HEADER)
    for policy in ("preserve", "bind-safe"):
        off, v1 = emit(root, "off", policy), emit(root, "v1", policy)
        assert sql(v1) == plain(sql(off))
        moved = {
            key
            for key, value in json.loads(off.document).items()
            if json.loads(v1.document)[key] != value
        }
        assert moved == {"sql", "ranges"}


@pytest.mark.parametrize(
    "body",
    [
        # No key reaches the DISTINCT: a GLOBAL aggregate gets none yet.
        distinct_query("total", "n"),
        distinct_query("u", "n = count()"),
        # F3: a violated declared key; F1: the declared key hides the GROUP BY's.
        distinct_query("by_both", "id"),
        distinct_query("by_both", "id", "v"),
        distinct_query("t", "id"),
        # The selection drops the GROUP BY key; the DISTINCT's own key never serves.
        distinct_query("grouped", "n"),
        distinct_query("u", "id", "v"),
    ],
    ids=[
        "global",
        "global-same-block",
        "violated",
        "hidden",
        "declared",
        "dropped",
        "own",
    ],
)
def test_every_unproven_distinct_keeps_the_default_bytes(
    tmp_path: Path, body: str
) -> None:
    root = write(tmp_path / "p", body, header=R3_HEADER)
    off = emit(root, "off")
    assert FINAL_DISTINCT in sql(off)
    assert emit(root, "v1") == off


def test_r1_and_r3_rewrite_one_statement(tmp_path: Path) -> None:
    body = distinct_query("grouped", "v", "n", rest="    where v not in r\n")
    root = write(tmp_path / "p", body, header=R3_HEADER)
    off, v1 = sql(emit(root, "off")), sql(emit(root, "v1"))
    assert (off.count(GUARD), off.count(AUTHORED), off.count(FINAL_DISTINCT)) == (
        0,
        1,
        1,
    )
    assert (v1.count(GUARD), v1.count(AUTHORED), v1.count(FINAL_DISTINCT)) == (1, 0, 0)


def test_an_r3_site_the_default_blocks_keeps_its_document(tmp_path: Path) -> None:
    tight = statement("resource_limits", {"sql_bytes": 64})
    root = write(
        tmp_path / "tight",
        distinct_query("grouped", "v", "n"),
        contract(tight),
        R3_HEADER,
    )
    blocked = emit(root, "off")
    assert details(blocked) == ["sql_byte_limit"]
    assert emit(root, "v1") == blocked
