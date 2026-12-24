"""Current guides check their Pietto examples as each page shows them.

A ```pietto block is one complete file, checked as `pietto check --check-mode
strict` checks it. With nothing after `pietto` on its opening fence line it
reports no diagnostic; otherwise the words after `pietto` are the codes it
reports, in report order (an example that shows a diagnostic, or a form that a
single file refuses, such as a project-only one). See docs/style.md,
Documentation examples. Every block of README.md, examples/README.md, docs/*.md and the
release-note fragments docs/release-notes.d/*.md is also already formatted:
`pietto fmt --check` accepts it. The capability guide compares the same
modules in both modes and runs a MySQL query with two join predicates. The commands of
docs/worked-example.md also run as the page shows them, over the files it
names, and its two modules compile to the SQL of the same declarations in one
module.
"""

from __future__ import annotations

import json
from pathlib import Path
import re
import shlex
import shutil

import pytest

import _pietto_project_package_compilation as packages
import _pietto_semantic_public as single_file
from _pietto_repo_examples import PROJECTS, SOURCES, guide_commands

from pietto.cli import main
from scripts import release_notes

REPO_ROOT = Path(__file__).resolve().parents[1]
CAPABILITIES = REPO_ROOT / "docs/capabilities.md"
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
    main(["check", str(path), "--check-mode", "strict", "--format", "json"])
    diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
    assert [d["code"] for d in diagnostics] == codes, [
        d["message"] for d in diagnostics
    ]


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
        (diagnostic,) = report["diagnostics"]
        result = diagnostic["code"]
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
        "balances": [("seq", "Int"), ("delta_cents", "Int"), ("balance_cents", "Int")],
        "wait_summary": [("measured", "Int"), ("median_minutes", "Float")],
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
    contract["environment"].append(
        {
            "key": "parameter_protocol",
            "scope": "statement",
            "value": protocol[dialect],
        }
    )
    _project(
        root,
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n',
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
    source = "\n".join(block for _, _, block in release_notes.examples(section))
    source = source.replace("postgres.table", f"{dialect}.table")
    source = source.replace("mysql.table", f"{dialect}.table")
    assert _emit_queries(tmp_path / "samples", dialect, source)[-2:] == [
        "scaled",
        "leading",
    ]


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
