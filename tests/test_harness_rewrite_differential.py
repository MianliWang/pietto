"""The rewrite rule set's on/off differential: its cases, SQL and comparison.

The campaign of tests/_pietto_harness_rewrite_differential.py runs only
explicitly, under ``engine-slot postgres``, against an owned PostgreSQL 18.6
container. These tests open no database and need no Docker: they keep the
registered cases inside the contract's domain, check that each one compiles
under both rule sets with R1's form only under ``v1`` (the profile hits R1),
and that the comparison reports each kind of disagreement.
"""

from __future__ import annotations

import pytest

import _pietto_harness_rewrite_differential as diff

pytestmark = pytest.mark.ci_workload("general-runtime")


def test_registered_cases_keep_the_domain_and_hold_a_proven_site() -> None:
    seen = set()
    for seed in diff.SEEDS:
        case = diff.generate(seed)
        assert case == diff.generate(seed)
        for i, v in case.t + case.u:
            assert i in diff.DOMAIN and (v is None or v in diff.DOMAIN)
        conjuncts = case.where.split(" and ")
        assert " or " not in case.where and "not (" not in case.where
        sites = [c for c in conjuncts if c.endswith(" not in r")]
        assert 1 <= len(sites) <= 2
        seen.update(c.split()[0] == "v" for c in sites)
        seen.add(("empty r", not case.u))
        seen.add(("null in u", any(v is None for _, v in case.u)))
    # Field reads and literals, empty and NULL-holding `u`, all reached.
    assert {True, False, ("empty r", True), ("null in u", True)} <= seen


def test_table_sql_loads_each_row() -> None:
    case = diff.Case(0, ((1, None), (2, -3)), (), None, "v not in r")
    assert diff.table_sql(case) == [
        'DROP TABLE IF EXISTS public."t"',
        'CREATE TABLE public."t" ("id" int4 NOT NULL, "v" int4)',
        'INSERT INTO public."t" ("id", "v") VALUES (1, NULL), (2, -3)',
        'DROP TABLE IF EXISTS public."u"',
        'CREATE TABLE public."u" ("id" int4 NOT NULL, "v" int4)',
    ]


def test_every_registered_case_is_rewritten_under_v1_only(tmp_path) -> None:
    for seed in diff.SEEDS:
        statements = diff.compile_case(diff.generate(seed), tmp_path / str(seed))
        assert diff.compare(statements, None) == [], seed
        sites = diff.generate(seed).where.count(" not in r")
        assert statements["v1"].count(diff.GUARD) == sites, seed


def test_comparison_reports_each_disagreement() -> None:
    off = 'SELECT 1 WHERE (1 NOT IN (SELECT "e0"."c0" FROM "p0" AS "e0"))'
    v1 = f"SELECT 1 WHERE (NOT EXISTS (SELECT 1{diff.GUARD}1))"
    rows = {"off": [[1, None], [1, None], [2, 3]], "v1": [[2, 3], [1, None], [1, None]]}
    assert diff.compare({"off": off, "v1": v1}, rows) == []
    assert diff.compare(
        {"off": off, "v1": v1}, {**rows, "v1": [[1, None], [2, 3]]}
    ) == ["v1 keeps other rows than off"]
    assert diff.compare({"off": off, "v1": off}, None) == ["v1 holds no R1 form"]
    assert diff.compare({"off": v1, "v1": v1}, None) == ["off holds an R1 form"]
    assert diff.compare({"off": off, "v1": {"status": "BLOCKED"}}, None) == [
        "a statement is not VERIFIED"
    ]


def test_campaign_runs_only_under_its_engine_slot(tmp_path, monkeypatch) -> None:
    monkeypatch.delenv("PIETTO_ENGINE_SLOT_POSTGRES_SUFFIX", raising=False)
    with pytest.raises(ValueError, match="engine-slot"):
        diff.campaign(tmp_path / "run", range(1))
    report = (tmp_path / "run" / "report.json").read_text(encoding="utf-8")
    assert '"status": "FAILED"' in report and '"cases": []' in report
