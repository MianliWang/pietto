"""PostgreSQL 18.6 on/off differential of rewrite rule set v1.

For a seed, ``generate`` draws one case of the R1 profile: the rows of the
sources ``t`` and ``u`` of the shape ``Row`` (``id: Int``, ``v: Int | None``)
within the emission contract's domain, NULLs and empty sources included; a
table ``r`` that reads ``v`` from ``u``, filtered or not, never limited,
grouped or distinct; and a query ``q`` over ``t`` whose WHERE is an AND chain
of one or two ``x not in r`` tests, ``x`` a field read or an inline literal,
beside comparisons and NULL tests. Each such test is a site that R1 proves
(docs/language.md, Rewrite rules). The campaign compiles ``q`` with the
public ``compile_sql`` under ``rewrite_rules="off"`` and ``"v1"``, runs both
statements on one owned PostgreSQL 18.6 container and compares their rows as
multisets: the metamorphic relation is that ``v1`` keeps exactly the rows that
``off`` keeps. A ``v1`` statement without R1's form, or an ``off`` statement
with it, is a failure of the profile, never a pass.

The campaign of tests/_pietto_harness_generated_forms_differential.py compiles
with ``compile_query`` and runs ``execute()``, neither of which takes a rewrite
rule set, so this campaign has its own compilation and runs each statement
directly. Importing this module opens nothing; only ``campaign`` starts a
container, under ``engine-slot postgres``, and pytest checks the pure parts
and the compilations (tests/test_harness_rewrite_differential.py). A SIGTERM
or SIGHUP stops it as an interrupt does: it still removes its container and
writes a FAILED report with the seeds it observed.
"""

from __future__ import annotations

import argparse
from collections import Counter
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import random
import signal
import time
from typing import Any

SEEDS = range(100)
DOMAIN = range(-3, 4)
# One per R1 form in a statement; the authored `not in` has none.
GUARD = " IS NOT NULL OR NOT EXISTS (SELECT 1 FROM "
SHAPE = """shape Row:
    id: Int
    v: Int | None
source t: Row = postgres.table("t")
source u: Row = postgres.table("u")
"""


@dataclass(frozen=True)
class Case:
    seed: int
    t: tuple[tuple[int, int | None], ...]
    u: tuple[tuple[int, int | None], ...]
    r_where: str | None
    where: str


def _rows(rng: random.Random, most: int) -> tuple[tuple[int, int | None], ...]:
    values = [*DOMAIN, None]
    return tuple(
        (rng.choice(DOMAIN), rng.choice(values)) for _ in range(rng.randrange(most + 1))
    )


def generate(seed: int) -> Case:
    """The case of ``seed``: deterministic and bounded."""
    rng = random.Random(f"r1:{seed}")
    k = rng.choice(DOMAIN)
    r_where = rng.choice((None, None, f"id > {k}", "v is None", f"v != {k}"))
    sites = [
        f"{rng.choice(('v', 'v', str(rng.randrange(4))))} not in r"
        for _ in range(rng.choice((1, 1, 2)))
    ]
    others = [
        rng.choice((f"id > {k}", f"v < {k}", "v is None", f"id != {k}"))
        for _ in range(rng.randrange(3))
    ]
    conjuncts = sites + others
    rng.shuffle(conjuncts)
    return Case(seed, _rows(rng, 6), _rows(rng, 4), r_where, " and ".join(conjuncts))


def corpus_digest(seeds: range) -> str:
    digest = hashlib.sha256()
    for seed in seeds:
        digest.update(repr(generate(seed)).encode())
    return digest.hexdigest()


def contract() -> str:
    def field(name: str, ordinal: int, nullable: bool) -> dict[str, Any]:
        domain = {"kind": "int_range", "max": "5", "min": "-5"}
        representation = {
            "domain": domain,
            "nullable": nullable,
            "storage": {"kind": "pg_int4"},
        }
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

    environment = [
        {"key": "client_encoding", "scope": "statement", "value": "UTF8"},
        {"key": "operator_environment", "scope": "statement", "value": "builtin_only"},
        {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"},
    ]
    return json.dumps(
        {
            "environment": environment,
            "format": "pietto.emission-contract.v1",
            "sources": [source("t"), source("u")],
            "target": {"family": "postgres", "release": "18.6"},
        }
    )


def module_text(case: Case) -> str:
    r_where = f"    where {case.r_where}\n" if case.r_where else ""
    return (
        SHAPE
        + f"table r:\n    from u\n{r_where}    select:\n        v\n"
        + f"query q:\n    from t\n    where {case.where}\n"
        + "    select:\n        id\n        v\n"
    )


def table_sql(case: Case) -> list[str]:
    statements = []
    for name, rows in (("t", case.t), ("u", case.u)):
        statements += [
            f'DROP TABLE IF EXISTS public."{name}"',
            f'CREATE TABLE public."{name}" ("id" int4 NOT NULL, "v" int4)',
        ]
        if rows:
            values = ", ".join(f"({i}, {'NULL' if v is None else v})" for i, v in rows)
            statements.append(
                f'INSERT INTO public."{name}" ("id", "v") VALUES {values}'
            )
    return statements


def compile_case(case: Case, root: Path) -> dict[str, Any]:
    """Both statements of ``case``, ``off`` and ``v1``, from a project at ``root``."""
    from pietto.compiler import compile_sql

    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (root / "main.pietto").write_text(module_text(case), encoding="utf-8")
    (root / "contract.json").write_text(contract(), encoding="utf-8")
    statements: dict[str, Any] = {}
    for rules in ("off", "v1"):
        emission = compile_sql(
            root,
            module="main.pietto",
            kind="query",
            name="q",
            dialect="postgres",
            emission_contract="contract.json",
            rewrite_rules=rules,
        )
        statements[rules] = (
            json.loads(emission.document)["sql"]
            if emission.status == "VERIFIED"
            else {"status": emission.status}
        )
    return statements


def compare(statements: dict[str, Any], rows: dict[str, list] | None) -> list[str]:
    """The problems of one case: a statement that is not VERIFIED, a profile miss,
    or ``v1`` rows that are not ``off``'s rows as a multiset."""
    if not all(type(sql) is str for sql in statements.values()):
        return ["a statement is not VERIFIED"]
    problems = []
    if GUARD not in statements["v1"]:
        problems.append("v1 holds no R1 form")
    if GUARD in statements["off"]:
        problems.append("off holds an R1 form")
    if rows is not None and Counter(map(tuple, rows["off"])) != Counter(
        map(tuple, rows["v1"])
    ):
        problems.append("v1 keeps other rows than off")
    return problems


# ---- the campaign: one PostgreSQL 18.6 container ----


def campaign(directory: Path, seeds: range) -> dict:
    """Run ``seeds`` on PostgreSQL and write ``report.json`` in ``directory``."""
    from _pietto_execution_source_assurance_probe import manager
    from _pietto_harness_generated_forms_differential import _resource

    directory.mkdir(mode=0o700)
    report: dict[str, Any] = {
        "seeds": [seeds.start, seeds.stop],
        "corpus_sha256": corpus_digest(seeds),
        "helper_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "status": "STARTED",
        "cases": [],
    }
    resource = None
    stops = [
        getattr(signal, name) for name in ("SIGTERM", "SIGHUP") if hasattr(signal, name)
    ]
    previous = {stop: signal.getsignal(stop) for stop in stops}

    def interrupt(signum: int, frame: object) -> None:
        raise KeyboardInterrupt(f"campaign stopped by {signal.Signals(signum).name}")

    for stop in stops:
        signal.signal(stop, interrupt)
    try:
        resource = _resource("postgres", directory / "postgres")
        resource.acquire()
        for seed in seeds:
            case = generate(seed)
            started = time.monotonic()
            statements = compile_case(case, directory / "work" / str(seed))
            rows = None
            if all(type(sql) is str for sql in statements.values()):
                for sql in table_sql(case):
                    manager(resource, sql)
                rows = {
                    rules: [list(row) for row in manager(resource, sql)]
                    for rules, sql in statements.items()
                }
            report["cases"].append(
                {
                    "seed": seed,
                    "rows": rows,
                    "problems": compare(statements, rows),
                    "seconds": round(time.monotonic() - started, 3),
                }
            )
        report["disagreements"] = [c["seed"] for c in report["cases"] if c["problems"]]
        report["status"] = "COMPLETE"
    except BaseException as error:
        report["status"] = "FAILED"
        report["failure"] = [type(error).__name__, str(error)[:500]]
        raise
    finally:
        for stop in stops:  # cleanup has its own deadline; it is not stopped
            signal.signal(stop, signal.SIG_IGN)
        try:
            if resource is not None:
                report["cleanup"] = resource.cleanup()["status"]
                if report["cleanup"] != "success":
                    report["status"] = "FAILED"
            report.setdefault(
                "disagreements", [c["seed"] for c in report["cases"] if c["problems"]]
            )
            (directory / "report.json").write_text(
                json.dumps(report, indent=1, sort_keys=True) + "\n", encoding="utf-8"
            )
        finally:
            for stop in stops:
                signal.signal(stop, previous[stop])
    return report


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--first", type=int, default=SEEDS.start)
    parser.add_argument("--stop", type=int, default=SEEDS.stop)
    args = parser.parse_args(argv)
    report = campaign(args.directory, range(args.first, args.stop))
    print(report["status"], len(report["cases"]), report.get("disagreements"))
    return 0 if report["status"] == "COMPLETE" and not report["disagreements"] else 1


if __name__ == "__main__":  # explicit native entry point
    raise SystemExit(main())
