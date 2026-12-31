"""Current guides check their Pietto examples as each page shows them.

A ```pietto block is one complete file, checked as `pietto check --check-mode
strict` checks it, and as the only module of a project. With nothing after
`pietto` on its opening fence line neither reports a diagnostic; otherwise the
words after `pietto` are the codes that the single file reports, in report order
(an example that shows a diagnostic, or a form that a single file refuses, such
as a project-only one), and those after the word `project` the project's. See docs/style.md,
Documentation examples. Every block of README.md, examples/README.md, docs/*.md and the
release-note fragments docs/release-notes.d/*.md is also already formatted:
`pietto fmt --check` accepts it. The capability guide compares the same
modules in both modes and runs a MySQL query with two join predicates. The commands of
docs/worked-example.md also run as the page shows them, over the files it
names, and its two modules compile to the SQL of the same declarations in one
module.
"""

from __future__ import annotations

from contextlib import closing
import json
from pathlib import Path
import re
import shlex
import shutil
import sqlite3
from typing import Any

import pytest

import _pietto_project_package_compilation as packages
import _pietto_semantic_public as single_file
from _pietto_repo_examples import PROJECTS, SOURCES, guide_commands
from _pietto_sql_measures import cube_report_sql

from pietto.cli import main
from scripts import release_notes

REPO_ROOT = Path(__file__).resolve().parents[1]
CAPABILITIES = REPO_ROOT / "docs/capabilities.md"
PROJECT = 'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n'
GUIDES = (
    "README.md",
    "examples/README.md",
    *sorted(
        path.relative_to(REPO_ROOT).as_posix() for path in REPO_ROOT.glob("docs/*.md")
    ),
)
DOCUMENTS = tuple(
    name
    for name in GUIDES
    if name
    not in {
        "docs/release-notes.md",
        "docs/release-notes-archive.md",
    }
)
FORMATTED = (
    *GUIDES,
    *sorted(
        f"docs/release-notes.d/{path.name}"
        for path in REPO_ROOT.glob("docs/release-notes.d/*.md")
    ),
)


def _examples(names: tuple[str, ...]) -> list[object]:
    examples: list[object] = []
    for name in names:
        text = (REPO_ROOT / name).read_text(encoding="utf-8")
        for line, codes, source in release_notes.examples(text):
            examples.append(pytest.param(source, codes, id=f"{name}:{line}"))
    return examples


@pytest.mark.parametrize(("source", "codes"), _examples(DOCUMENTS))
def test_documented_example_reports_exactly_its_marked_codes(
    source: str,
    codes: list[str],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = tmp_path / "example.pietto"
    path.write_text(source, encoding="utf-8")
    (tmp_path / "pietto.toml").write_text(PROJECT, encoding="utf-8")
    at = codes.index("project") if "project" in codes else len(codes)
    for command, expected in (
        ([str(path), "--check-mode", "strict"], codes[:at]),
        (["--project", str(tmp_path)], codes[at + 1 :]),
    ):
        main(["check", *command, "--format", "json"])
        diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
        assert [d["code"] for d in diagnostics] == expected, (
            command[0],
            [d["message"] for d in diagnostics],
        )


@pytest.mark.parametrize(("source", "codes"), _examples(FORMATTED))
def test_documented_example_is_already_formatted(
    source: str,
    codes: list[str],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    del codes  # the shared parametrization; the codes are checked above
    path = tmp_path / "example.pietto"
    path.write_text(source, encoding="utf-8")
    assert main(["fmt", "--check", str(path)]) == 0, capsys.readouterr()


@pytest.mark.parametrize("path", SOURCES, ids=str)
def test_example_is_formatted(path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    assert main(["fmt", "--check", str(path)]) == 0, capsys.readouterr()


def _mode_result(args: list[str], capsys: pytest.CaptureFixture[str]) -> str:
    code = main([*args, "--format", "json"])
    report = json.loads(capsys.readouterr().out)
    if report.get("blockers"):
        (blocker,) = report["blockers"]
        assert report["status"] == "BLOCKED"
        assert blocker["subject"]["detail"] == "literal_policy_not_admitted"
        result = blocker["code"]
    elif report.get("cli_errors"):
        (error,) = report["cli_errors"]
        result = error["kind"]
    elif report.get("diagnostics"):
        codes = [item["code"] for item in report["diagnostics"]]
        result = " + ".join(codes[:2])
        if len(codes) > 2:
            result += " + …"
    elif "status" in report:
        assert report["fixed_values"] == []
        result = report["status"]
    else:
        assert report["ok"]
        result = "OK"
    return f"{code} {result}"


def test_examples_guide_emits_each_project_on_its_own_target(
    capsys: pytest.CaptureFixture[str],
) -> None:
    expected = {
        "order_totals": [("order_id", "Int"), ("total_cents", "Int")],
        "first_events": [("id", "Int"), ("price", "Int")],
        "m03": [
            ("n_name", "Text"),
            ("orders", "Int"),
            ("order_total", "Decimal"),
            ("line_quantity", "Decimal"),
        ],
        "balances": [("seq", "Int"), ("delta_cents", "Int"), ("balance_cents", "Int")],
        "wait_summary": [("measured", "Int"), ("median_minutes", "Float")],
        "grouped": [
            ("region", "Text"),
            ("rows", "Int"),
            ("peak", "Int"),
            ("total", "Int"),
        ],
        "event_calendar": [
            ("id", "Int"),
            ("event_date", "Date"),
            ("event_hour", "Int"),
        ],
    }
    mode_rows = [
        [cell.strip().replace("`", "") for cell in line.strip().strip("|").split("|")]
        for line in CAPABILITIES.read_text(encoding="utf-8").splitlines()
        if line.startswith("|")
    ]
    emitted = set()
    for _, command, *args in guide_commands():
        assert main([command, *args]) == 0, capsys.readouterr()
        out = capsys.readouterr().out
        if command == "emit-sql" and "--project" in args:
            project = Path(args[args.index("--project") + 1])
            doc = json.loads(out)
            assert doc["status"] == "VERIFIED" and doc["sql"].strip()
            dialect = args[args.index("--dialect") + 1]
            assert doc["target"]["family"] == dialect
            query = args[args.index("--name") + 1]
            assert [
                (column["label"], column["logical_type"]["name"])
                for column in doc["columns"]
            ] == expected[query]
            module = str(project / args[args.index("--module") + 1])
            row = [
                query,
                dialect,
                _mode_result(["check", module], capsys),
                _mode_result([command, module, "--dialect", dialect], capsys),
                f"0 {doc['status']}",
                _mode_result([command, *args, "--literal-policy", "bind-safe"], capsys),
            ]
            assert row in mode_rows, row
            emitted.add(project)
    assert emitted == set(PROJECTS)


def test_capability_guide_distinguishes_checking_from_emission(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    args = next(
        argv for _, *argv in guide_commands(CAPABILITIES) if argv[0] == "capabilities"
    )

    def report(code: int, status: str):
        assert main(args) == code, capsys.readouterr()
        doc = json.loads(capsys.readouterr().out)
        assert doc["check"]["ok"] is True
        assert doc["sql_emission"]["status"] == status
        assert (
            doc["execution"]["limitation"]
            == doc["result_reading"]["limitation"]
            == "unknown"
        )
        return doc

    report(0, "VERIFIED")
    dialect = args.index("--dialect") + 1
    args[dialect] = "postgres"
    assert report(2, "INPUT_REJECTED")["cli_errors"] == [
        {"kind": "emission_contract_schema"}
    ]
    args[dialect] = "mysql"
    project = args.index("--project") + 1
    args[project] = str(shutil.copytree(args[project], tmp_path / "project"))
    module = Path(args[project]) / args[args.index("--module") + 1]
    source = module.read_text(encoding="utf-8")
    module.write_text(source.replace("mysql.table", "postgres.table"), encoding="utf-8")
    blockers = report(1, "BLOCKED")["sql_emission"]["blockers"]
    assert ("PIE-B1001", "source_family_mismatch") in {
        (b["code"], b["detail"]) for b in blockers
    }
    snippet = re.search(
        r"^```text\n(query (\w+):\n.*?)^```$",
        CAPABILITIES.read_text(encoding="utf-8"),
        re.MULTILINE | re.DOTALL,
    )
    assert snippet
    args[args.index("--name") + 1] = snippet[2]
    module.write_text(source + "\n" + snippet[1], encoding="utf-8")
    report(0, "VERIFIED")
    module.write_text(source + "\n" + snippet[1].replace("==", "<"), encoding="utf-8")
    blocked = report(1, "BLOCKED")["sql_emission"]
    (reason,) = blocked["blockers"]
    assert (blocked["limitation"], reason["code"], reason["detail"]) == (
        "unsupported",
        "PIE-B1003",
        "full_join_not_admitted",
    )


def _example_contract(name: str) -> str:
    return (REPO_ROOT / "docs" / f"{name}.contract.json").read_text(encoding="utf-8")


def _bikes_contract(module: str, family: str) -> str:
    """Adapt the documented two-module contract to a different module or MySQL."""
    contract = json.loads(_example_contract("bikes-modules"))
    for source in contract["sources"]:
        source["selector"]["module"] = module
    if family == "mysql":
        contract["target"] = {"family": "mysql", "release": "8.4.13"}
        for source in contract["sources"]:
            for field in source["fields"]:
                rep = field["representation"]
                if rep["storage"]["kind"] == "pg_int8":
                    rep["storage"] = {"kind": "my_bigint"}
                else:
                    assert rep["storage"]["kind"] == "pg_text"
                    rep["storage"] = {"kind": "my_varchar", "length": 32}
                    rep["domain"].update(
                        encoding="utf8mb4", collation="utf8mb4_0900_bin"
                    )
        for premise in contract["environment"]:
            premise["value"] = {
                "client_encoding": "utf8mb4",
                "operator_environment": "builtin_only",
                "identifier_case": "lower_case_table_names=0",
                "parameter_protocol": "mysql_prepared",
            }[premise["key"]]
    return json.dumps(contract)


def _project(root: Path, toml: str, modules: dict[str, str], contract: str) -> Path:
    root.mkdir()
    (root / "pietto.toml").write_text(toml, encoding="utf-8")
    for name, source in modules.items():
        (root / name).write_text(source, encoding="utf-8")
    (root / "contract.json").write_text(contract, encoding="utf-8")
    return root


def test_interop_guide_compiles_the_documented_duckdb_project(tmp_path: Path) -> None:
    from pietto.execution import compile_query

    text = (REPO_ROOT / "docs/interop.md").read_text(encoding="utf-8")
    (source,) = (block for _, _, block in release_notes.examples(text))
    (toml,) = [block for _, _, block in release_notes.examples(text, "toml")]
    (contract,) = [block for _, _, block in release_notes.examples(text, "json")]
    root = _project(tmp_path / "readings", toml, {"main.pietto": source}, contract)
    query = compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="high",
        dialect="duckdb",
        emission_contract="contract.json",
    )
    assert query.parameters == (("floor", "Int", False),)


def _emit_queries(root: Path, dialect: str, source: str) -> list[str]:
    """The queries of a page's module, each of which a project emits for ``dialect``."""
    from pietto.compiler import compile_sql

    shapes = {
        shape: tuple(
            (field, kind, bool(null))
            for field, kind, null in re.findall(
                r"^    (\w+): (\w+)( \| None)?$", body, re.MULTILINE
            )
        )
        for shape, body in re.findall(
            r"^shape (\w+):\n((?:    .*\n)+)", source, re.MULTILINE
        )
    }
    contract = json.loads(
        packages.sources_contract(
            dialect,
            *(
                ("main.pietto", name, shapes[shape])
                for name, shape in re.findall(
                    r"^source (\w+): (\w+) = ", source, re.MULTILINE
                )
            ),
        )
    )
    protocol = {"postgres": "postgres_extended", "mysql": "mysql_prepared"}
    if dialect in protocol:
        contract["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": protocol[dialect],
            }
        )
    _project(
        root,
        PROJECT,
        {"main.pietto": source},
        json.dumps(contract),
    )
    names = re.findall(r"^query (\w+)", source, re.MULTILINE)
    for name in names:
        emission = compile_sql(
            root,
            module="main.pietto",
            kind="query",
            name=name,
            dialect=dialect,
            emission_contract="contract.json",
        )
        assert json.loads(emission.document)["status"] == "VERIFIED", name
    return names


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_the_queries_for_what_a_project_refuses_emit(
    dialect: str, tmp_path: Path
) -> None:
    """The hint of a blocker sends its reader to these sections of the project page."""
    page = (REPO_ROOT / "docs/project-package.md").read_text(encoding="utf-8")
    section = page.split("\n### Queries for what a project refuses\n")[1]
    section = section.split("\n## ")[0]
    titles = re.findall(r"^#### (.*)$", section, re.MULTILINE)
    assert [title.lower().replace(" ", "-").replace("`", "") for title in titles] == [
        "what-no-let-block-holds",
        "a-full-join-as-a-union-all",
        "a-filter-that-reads-a-header-parameter",
        "a-form-beside-a-join",
    ]
    emitted = []
    for number, (_, _, source) in enumerate(release_notes.examples(section)):
        source = source.replace("postgres.table", f"{dialect}.table")
        if "# In a single file" in source:
            # The one way outside the project, a single file.
            emitted += [n for n in single_file.sql(source, dialect) if "_over_" in n]
            continue
        emitted += _emit_queries(tmp_path / str(number), dialect, source)
    assert emitted == [
        "seen_by_level",
        "best_visits",
        "orders_and_customers",
        "orders_over_credit",
        "visited_orders",
        "unvisited_orders",
    ]


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_the_float_quotients_with_a_named_operand_emit(
    dialect: str, tmp_path: Path
) -> None:
    """The language page gives these queries for operands that MySQL's guard refuses."""
    page = (REPO_ROOT / "docs/language.md").read_text(encoding="utf-8")
    section = page.split('<a id="float-division"></a>')[1]
    section = section.split('<a id="int-division"></a>')[0]
    emitted = []
    for number, (_, _, source) in enumerate(release_notes.examples(section)):
        source = re.sub(r"\b(postgres|mysql)\.table", f"{dialect}.table", source)
        emitted += _emit_queries(tmp_path / str(number), dialect, source)
    assert emitted[-2:] == ["scaled", "leading"]


@pytest.mark.parametrize("dialect", ("postgres", "mysql", "duckdb"))
def test_the_query_forms_of_the_interop_guide_emit(
    dialect: str, tmp_path: Path
) -> None:
    """The guide sends the reader of a refusal to these forms on each target."""
    page = (REPO_ROOT / "docs/interop.md").read_text(encoding="utf-8")
    section = page.split("\n### Refusals and fixes\n")[1].split("\n### ")[0]
    fixes = re.findall(r"`(\w+ = [^`]+)`", section)
    assert fixes == [
        "level = coalesce(level, 0.0)",
        "v = coalesce(max(v), 0)",
        "ok = 1 if ok else 0",
    ]
    place = "arrow" if dialect == "duckdb" else "table"
    source = (
        "shape Reading:\n    k: Int\n    level: Float | None\n    v: Int | None\n"
        "    ok: Bool\n    n: Int\n"
        f'source readings: Reading = {dialect}.{place}("readings")\n'
    )
    for number, fix in enumerate((*fixes, "n = Float(n)")):
        group = "    group by k\n" if "max(" in fix else ""
        source += f"query q{number}:\n    from readings\n{group}    select {fix}\n"
    assert len(_emit_queries(tmp_path / "samples", dialect, source)) == 4


def test_worked_example_commands_run_as_the_page_shows(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    text = (REPO_ROOT / "docs/worked-example.md").read_text(encoding="utf-8")
    rides, bikes, models, report = (
        block for _, _, block in release_notes.examples(text)
    )
    (toml,) = [block for _, _, block in release_notes.examples(text, "toml")]
    commands = [block for _, _, block in release_notes.examples(text, "bash")]
    (tmp_path / "rides.pietto").write_text(rides, encoding="utf-8")

    _project(
        tmp_path / "bikes-project",
        toml,
        {"bikes.pietto": bikes},
        _example_contract("bikes-project"),
    )
    _project(
        tmp_path / "bikes-modules",
        toml,
        {"models.pietto": models, "report.pietto": report},
        _example_contract("bikes-modules"),
    )
    monkeypatch.chdir(tmp_path)
    lines = "".join(commands).replace("\\\n", "").splitlines()
    assert lines
    for line in lines:
        program, *argv = shlex.split(line)
        assert program == "pietto"
        assert main(argv) == 0, (line, capsys.readouterr())


@pytest.mark.parametrize("family", ("postgres", "mysql"))
def test_the_two_module_example_has_the_sql_of_one_module(
    tmp_path: Path, family: str
) -> None:
    """Each query of the page's two modules compiles to the SQL of the same
    declarations in one module (the def and the relationship moved, the
    imports and exports dropped), on PostgreSQL and, with `mysql.table`
    sources, on MySQL; the live template and a bundle that export_bundle wrote
    and load_bundle read bind to that SQL."""
    from pietto import execution

    text = (REPO_ROOT / "docs/worked-example.md").read_text(encoding="utf-8")
    *_, models, report = (block for _, _, block in release_notes.examples(text))
    (toml,) = [block for _, _, block in release_notes.examples(text, "toml")]
    models = models.replace("postgres.table", f"{family}.table")
    one = models.partition(")\n\n")[2] + "\n" + report.partition(")\n\n")[2]
    projects = {
        "report.pietto": _project(
            tmp_path / "two",
            toml,
            {"models.pietto": models, "report.pietto": report},
            _bikes_contract("models.pietto", family),
        ),
        "one.pietto": _project(
            tmp_path / "one",
            toml,
            {"one.pietto": one},
            _bikes_contract("one.pietto", family),
        ),
    }
    names = re.findall(r"^query (\w+):", report, re.MULTILINE)
    assert names == ["ride_bands", "rides_per_member", "member_ride_counts"]
    for name in names:
        two, local = (
            execution.compile_query(
                root,
                module=module,
                kind="query",
                name=name,
                dialect=family,
                emission_contract="contract.json",
            )
            for module, root in projects.items()
        )
        assert two.emission is not None and local.emission is not None
        sql = json.loads(two.emission)["sql"]
        assert json.loads(local.emission)["sql"] == sql
        bundle = execution.export_bundle(two)
        loaded = execution.load_bundle(
            bundle.payload,
            expected_pin=bundle.pin,
            accepted_producer=bundle.producer,
            accepted_compatibility=bundle.compatibility,
        )
        # The loaded query is the exported one (binding it is the exec corpus's
        # bundle/load cells).
        assert (loaded.module, loaded.kind, loaded.name, loaded.dialect) == (
            two.module,
            two.kind,
            two.name,
            two.dialect,
        )


@pytest.mark.parametrize("target", ["postgres", "mysql", "duckdb", "sqlite"])
def test_orders_and_lines_keep_their_grain_across_bindings(
    tmp_path: Path, target: str, capsys: pytest.CaptureFixture[str]
) -> None:
    example = REPO_ROOT / "examples/models"
    binding = example if target == "postgres" else example / target
    for name in ("pietto.toml", "types.pietto", "models.pietto", "main.pietto"):
        shutil.copyfile(example / name, tmp_path / name)
    for name in ("binding.pietto", "contract.json"):
        shutil.copyfile(binding / name, tmp_path / name)

    def emit(*selector: str) -> dict[str, Any]:
        args = [
            "emit-sql",
            "--project",
            str(tmp_path),
            *selector,
            "--dialect",
            target,
            "--emission-contract",
            "contract.json",
        ]
        assert main(args) == 0, capsys.readouterr()
        doc = json.loads(capsys.readouterr().out)
        assert doc["status"] == "VERIFIED" and doc["target"]["family"] == target
        return doc

    request = emit("--request", str(example / "request.json"))
    modes = emit("--request", str(example / "request_by_mode.json"))
    total = emit("--request", str(example / "request_total.json"))

    def outputs(document: dict[str, Any]) -> list[tuple[str, bool, list[str]]]:
        return [
            (v["output"], v["additive"], v["overlap_keys"])
            for v in document["measures"]["outputs"]
        ]

    assert outputs(request) == [
        ("orders", True, []),
        ("order_total", True, []),
        ("line_quantity", True, []),
    ]
    assert outputs(modes) == [
        ("order_total", False, ["mode"]),
        ("line_quantity", True, []),
    ]
    assert outputs(total) == [("order_total", True, [])]
    # The table of "Inspect what you can add" in docs/models.md.
    advice = [
        (title, item["output"], item["rollup"], item["reason"])
        for title, document in (
            ("By nation", request),
            ("By shipping method", modes),
            ("Total", total),
        )
        for item in document["measures"]["rollups"]
    ]
    page = (REPO_ROOT / "docs/models.md").read_text(encoding="utf-8")
    for title, *shown in advice:
        assert f"| {title} | " + " | ".join(f"`{word}`" for word in shown) in page
    assert len(advice) == 6
    statements = {}
    for name in ("m03", "by_ship_mode", "air_orders", "shares", "m09"):
        doc = emit("--module", "main.pietto", "--kind", "query", "--name", name)
        if name == "m03":
            assert doc["sql"] == request["sql"]
        statements[name] = doc["sql"]
        if name == "by_ship_mode":
            assert doc["sql"] == modes["sql"]
            assert outputs(doc) == outputs(modes)

    if target != "sqlite":
        return

    # The orders and lines in docs/models.md. SQLite stores amounts in hundredths.
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript(
            """
            CREATE TABLE nation(n_nationkey, n_name);
            CREATE TABLE customer(c_custkey, c_nationkey, c_mktsegment);
            CREATE TABLE orders(o_orderkey, o_custkey, o_totalprice, o_orderdate, o_orderpriority);
            CREATE TABLE lineitem(l_orderkey, l_linenumber, l_quantity,
                                  l_extendedprice, l_discount, l_shipmode);
            INSERT INTO orders VALUES (1, 77, 0, '1995-02-07', '5-LOW');
            """
        )
        # Moving division out of the measure would fail the report at zero.
        assert db.execute(statements["shares"]).fetchall() == [(None, "0.00", None)]
        db.executescript(
            """
            DELETE FROM orders;
            INSERT INTO nation VALUES (1, 'FRANCE');
            INSERT INTO customer VALUES (10, 1, 'AUTO');
            INSERT INTO orders VALUES (1, 10, 10000, '1995-01-05', '1-URGENT'),
                                      (2, 10, 5000, '1995-02-06', '5-LOW'),
                                      (3, 77, 5000, '1995-02-07', '5-LOW');
            INSERT INTO lineitem VALUES (1, 1, 100, 1000, 10, 'AIR'),
                                        (1, 2, 200, 2000, 0, 'RAIL'),
                                        (1, 3, 400, 1000, 0, 'AIR'),
                                        (2, 1, 300, 3000, 5, 'RAIL');
            """
        )
        assert db.execute(statements["m03"]).fetchall() == [
            ("FRANCE", 2, "150.00", "10.00"),
            (None, 1, "50.00", "0.00"),
        ]
        assert db.execute(statements["by_ship_mode"]).fetchall() == [
            ("AIR", "100.00", "5.00"),
            ("RAIL", "150.00", "5.00"),
            (None, "50.00", "0.00"),
        ]
        # A sum of those three groups would count order 1 twice.
        assert db.execute(total["sql"]).fetchall() == [("200.00",)]
        # Order 1 has an AIR line, so the quantity includes its RAIL line too.
        assert db.execute(statements["air_orders"]).fetchall() == [
            ("FRANCE", 1, "7.00")
        ]
        assert db.execute(statements["shares"]).fetchall() == [
            ("FRANCE", "150.00", "0.750000000000"),
            (None, "50.00", "0.250000000000"),
        ]
        assert db.execute(statements["m09"]).fetchall() == [
            ("1995-01-01", "AUTO", "39.0000"),
            ("1995-02-01", "AUTO", "28.5000"),
        ]
        # The Cube report keeps both February orders beside their month.
        command = [
            "export-cube",
            "--project",
            str(tmp_path),
            "--dialect",
            "sqlite",
            "--emission-contract",
            "contract.json",
            "--module",
            "models.pietto",
            "--name",
            "orders",
            "--fixed-member",
            "order_month",
            "--lineage",
        ]
        assert main(command) == 0, capsys.readouterr()
        sql = cube_report_sql(capsys.readouterr().out)
        assert sorted(db.execute(sql).fetchall()) == [
            (1, "1995-01-01"),
            (2, "1995-02-01"),
            (3, "1995-02-01"),
        ]


@pytest.mark.parametrize("target", ["postgres", "mysql", "duckdb", "sqlite"])
def test_shared_payment_report_keeps_its_output_across_bindings(
    tmp_path: Path, target: str, capsys: pytest.CaptureFixture[str]
) -> None:
    example = REPO_ROOT / "docs" / "payments"
    root = tmp_path / target
    root.mkdir()
    for name in ("pietto.toml", "types.pietto", "report.pietto"):
        shutil.copyfile(example / name, root / name)
    for name in ("binding.pietto", "contract.json"):
        shutil.copyfile(example / target / name, root / name)
    assert main(["check", "--project", str(root)]) == 0, capsys.readouterr()
    capsys.readouterr()
    command = [
        "emit-sql",
        "--project",
        str(root),
        "--module",
        "report.pietto",
        "--kind",
        "query",
        "--name",
        "payment_counts",
        "--emission-contract",
        "contract.json",
        "--format",
        "json",
        "--dialect",
    ]
    assert main([*command, target]) == 0, capsys.readouterr()
    result = json.loads(capsys.readouterr().out)
    assert result["status"] == "VERIFIED" and result["target"]["family"] == target
    assert [
        (column["label"], column["logical_type"]["name"], column["nullable"])
        for column in result["columns"]
    ] == [
        ("customer_id", "Int", False),
        ("payments_seen", "Int", False),
        ("priced", "Int", False),
    ]
    other = "postgres" if target != "postgres" else "mysql"
    assert main([*command, other]) != 0
    rejected = json.loads(capsys.readouterr().out)
    assert rejected["status"] == "INPUT_REJECTED"
    assert rejected["cli_errors"][0]["kind"] == "emission_contract_schema"
