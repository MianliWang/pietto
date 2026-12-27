"""Rules R1 and R3 of rewrite rule set v1 (docs/language.md, Rewrite rules).

With ``rewrite_rules="v1"`` a PostgreSQL 18.7 emission writes each top-level
WHERE ``x not in r`` whose premises hold as R1's guarded NOT EXISTS reads of
``r``'s block, and each ``select distinct`` whose input a key makes distinct
in every database state as R3's plain SELECT, and keeps every other site and
every other statement as ``off`` writes it, byte for byte. The bag/NULL
oracle's lemmas are tests/test_repo_relational_algebra.py's; the PostgreSQL
18.7 on/off differential is tests/_pietto_harness_rewrite_differential.py's.
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest

from _pietto_harness_rewrite_differential import contract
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


@pytest.mark.parametrize("where", ["v not in fallible", "id > 4 and v not in wrapped"])
def test_r1_never_moves_a_fallible_read_before_the_outer_scan(
    tmp_path: Path, where: str
) -> None:
    # With t empty and u = [(1, 0)], a separate NULL guard would raise 22012.
    body = """table fallible:
    from u
    where id % v == 0
    select:
        v
table wrapped:
    from fallible
    select:
        v
"""
    protocol = statement("parameter_protocol", "postgres_extended")
    root = write(tmp_path / "p", body + query(where), contract(protocol))
    for policy in ("preserve", "bind-safe"):
        off = emit(root, "off", policy)
        assert AUTHORED in sql(off)
        assert emit(root, "v1", policy) == off


@pytest.mark.parametrize(
    "body",
    [
        # t = [(1, 0)], u empty: NOT IN need not evaluate y.
        "table derived:\n    from t\n    select id, y = id % v\n"
        "query q:\n    from derived\n    where y not in r\n    select id\n",
        "query q:\n    from t\n    let y = id % v\n    where y not in r\n    select id\n",
        # t = u = [(1, 0)]: the original membership test can reject the row first.
        query("v not in r and id % v == 0"),
    ],
    ids=["derived", "let", "sibling"],
)
def test_r1_keeps_fallible_outer_expressions(tmp_path: Path, body: str) -> None:
    root = write(tmp_path / "p", body)
    off = emit(root, "off")
    assert AUTHORED in sql(off)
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
    assert details(blocked) == ["sql_byte_limit_exceeded"]
    assert emit(root, "v1") == blocked
    # Bind-safe without a parameter protocol premise.
    root = write(tmp_path / "bind", body)
    blocked = emit(root, "off", "bind-safe")
    assert details(blocked) == ["parameter_protocol_premise_missing"]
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


@pytest.mark.parametrize(
    ("where", "nodes"),
    [
        ("v not in r", 30 + 11),
        ("5 not in r", 31 + 12),
        ("v not in r and v not in r", 33 + 22),
    ],
)
def test_generated_node_limit_counts_each_guarded_read(
    tmp_path: Path, where: str, nodes: int
) -> None:
    # Each guard adds ten read, field and operation nodes and repeats the
    # operand (one field node, or the literal and its cast).
    for bound in (nodes - 1, nodes):
        limit = statement("resource_limits", {"nodes": bound})
        root = write(tmp_path / str(bound), query(where), contract(limit))
        default, rewritten = emit(root, "off"), emit(root, "v1")
        assert GUARD not in sql(default)
        if bound < nodes:
            assert rewritten == default
        else:
            assert sql(rewritten).count(GUARD) == where.count("not in")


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
        assert "rewrite_rules_not_admitted" in details(refused), dialect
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
table other_grouped:
    from t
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
        v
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
# Unlike by_both, this grouping has no declared key masking its structural key.
PAIRS = """table pairs:
    from u
    group by:
        id
        v
    select:
        id
        v
        n = count()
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
        PAIRS + distinct_query("pairs", "k = v", "owner = id", "copy = id"),
        PAIRS
        + distinct_query("pairs", "v", "id", "n")
        + "    order by n, id, v\n    limit 2\n",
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
        "aliased-key",
        "tied-counts",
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
        original, rewritten = json.loads(off.document), json.loads(v1.document)
        assert original.keys() == rewritten.keys()
        moved = {key for key in original if original[key] != rewritten[key]}
        assert moved == {"sql", "ranges"}


@pytest.mark.parametrize(
    "body",
    [
        # A FULL JOIN of (NULL, 2) with (NULL, 1) yields two (NULL, NULL) rows.
        *(
            distinct_query(
                "grouped",
                "a = grouped.v",
                "b = d.v",
                rest=f"    let d = other_grouped\n    {side} join d on grouped.n == d.n\n",
            )
            for side in ("left", "full")
        ),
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
        # Equal counts or two aliases of one field cannot stand for a missing key part.
        PAIRS + distinct_query("pairs", "owner = id", "copy = id"),
        PAIRS + distinct_query("pairs", "v", "n"),
        # u = [(1, -1), (2, 0)]: dropping DISTINCT can skip the error on the second row.
        distinct_query("grouped", "v", "y = 1 % v") + "    order by v\n    limit 1\n",
        "table projected:\n    from grouped\n    select v, y = 1 % v\n"
        + distinct_query("projected", "v", "y")
        + "    order by v\n    limit 1\n",
    ],
    ids=[
        "left-nullable",
        "full-nullable",
        "global",
        "global-same-block",
        "violated",
        "hidden",
        "declared",
        "dropped",
        "own",
        "repeated-key-part",
        "partial-key-with-count",
        "fallible-limit",
        "fallible-limit-through-projection",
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
    assert details(blocked) == ["sql_byte_limit_exceeded"]
    assert emit(root, "v1") == blocked
