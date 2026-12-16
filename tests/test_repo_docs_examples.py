"""Every Pietto example of the user documentation checks as the page shows it.

A ```pietto block is one complete file, checked as `pietto check --check-mode
strict` checks it. With nothing after `pietto` on its opening fence line it
reports no diagnostic; otherwise the words after `pietto` are the codes it
reports, in report order (an example that shows a diagnostic, or a form that a
single file refuses, such as a project-only one). See docs/style.md,
Documentation examples. Every block of README.md, examples/README.md, docs/*.md and the
release-note fragments docs/release-notes.d/*.md is also already formatted:
`pietto fmt --check` accepts it. The commands of
docs/worked-example.md also run as the page shows them, over the files it
names, and its two modules compile to the SQL of the same declarations in one
module.
"""

from __future__ import annotations

import json
from pathlib import Path
import re
import shlex

import pytest

from _pietto_repo_examples import PROJECTS, SOURCES, guide_commands

from pietto.cli import main

REPO_ROOT = Path(__file__).resolve().parents[1]
DOCUMENTS = (
    "README.md",
    "examples/README.md",
    "docs/language.md",
    "docs/style.md",
    "docs/worked-example.md",
)
FORMATTED = (
    "README.md",
    "examples/README.md",
    *sorted(f"docs/{path.name}" for path in REPO_ROOT.glob("docs/*.md")),
    *sorted(
        f"docs/release-notes.d/{path.name}"
        for path in REPO_ROOT.glob("docs/release-notes.d/*.md")
    ),
)
BLOCK = re.compile(r"^```pietto([^\n]*)\n(.*?)^```$", re.MULTILINE | re.DOTALL)


def _examples(names: tuple[str, ...]) -> list[object]:
    examples: list[object] = []
    for name in names:
        text = (REPO_ROOT / name).read_text(encoding="utf-8")
        blocks = list(BLOCK.finditer(text))
        assert len(blocks) == text.count("```pietto"), f"{name}: unchecked fence"
        for block in blocks:
            where = f"{name}:{text.count(chr(10), 0, block.start()) + 1}"
            codes = block.group(1).split()
            examples.append(pytest.param(block.group(2), codes, id=where))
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
    emitted = set()
    for _, command, *args in guide_commands():
        assert main([command, *args]) == 0, capsys.readouterr()
        out = capsys.readouterr().out
        if command == "emit-sql" and "--project" in args:
            project = Path(args[args.index("--project") + 1])
            doc = json.loads(out)
            assert doc["status"] == "VERIFIED" and doc["sql"].strip()
            assert doc["target"]["family"] == args[args.index("--dialect") + 1]
            query = args[args.index("--name") + 1]
            assert [
                (column["label"], column["logical_type"]["name"])
                for column in doc["columns"]
            ] == expected[query]
            emitted.add(project)
    assert emitted == set(PROJECTS)


def _example_contract(name: str) -> str:
    return (REPO_ROOT / "docs" / f"{name}.contract.json").read_text(encoding="utf-8")


def _bikes_contract(module: str, family: str) -> str:
    """Adapt the documented two-module contract to a different module or MySQL."""
    contract = json.loads(_example_contract("bikes-modules"))
    for source in contract["sources"]:
        source["selector"]["module"] = module
    if family == "mysql":
        contract["target"] = {"family": "mysql", "release": "8.4.12"}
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


def test_worked_example_commands_run_as_the_page_shows(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    text = (REPO_ROOT / "docs/worked-example.md").read_text(encoding="utf-8")
    rides, bikes, models, report = (block.group(2) for block in BLOCK.finditer(text))
    (toml,) = re.findall(r"^```toml\n(.*?)^```$", text, re.MULTILINE | re.DOTALL)
    commands = re.findall(r"^```bash\n(.*?)^```$", text, re.MULTILINE | re.DOTALL)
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
    *_, models, report = (block.group(2) for block in BLOCK.finditer(text))
    (toml,) = re.findall(r"^```toml\n(.*?)^```$", text, re.MULTILINE | re.DOTALL)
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
