"""The capability report for one explicit-module query and emission contract."""

import json
from pathlib import Path
import shutil
from typing import Any

import pytest

import _pietto_cli_public as cli
from _pietto_project_package import _TreePackage, _write_package_tree
import _pietto_sql_emission as probe
import _pietto_sql_instants as instants
from _pietto_sql_query_parameters import typed_case

BODY = """    from rows
    let r = rows
    full join r on rows.id == r.id
    select:
        a = rows.id
        b = r.id
"""
POSTGRES_ARGS = [
    "--project=.",
    "--module=main.pietto",
    "--kind=query",
    "--name=result",
    "--dialect=postgres",
    "--emission-contract=contract.json",
]


def _project(root: Path, dialect: str, body: str = BODY) -> None:
    probe.temporal_project(
        root, dialect, body, fields=(("id", "Int", False),), entry="query result:"
    )


def _report(
    root: Path,
    dialect: str,
    status: str,
    checked: bool | None,
    limitation: str | None,
    *,
    project: str = ".",
    module: str = "main.pietto",
    name: str = "result",
) -> dict[str, Any]:
    selection = {
        "module": module,
        "kind": "query",
        "name": name,
        "dialect": dialect,
    }
    args = ["--project", project, "--emission-contract", "contract.json"]
    for key, value in selection.items():
        args.extend((f"--{key}", value))
    result = cli.run("capabilities", *args, cwd=root)
    assert result.code == {"VERIFIED": 0, "BLOCKED": 1, "INPUT_REJECTED": 2}[status]
    assert result.err == b""
    assert result.out.endswith(b"\n") and result.out.count(b"\n") == 1
    assert result == cli.run("capabilities", *args, "--format", "json", cwd=root)

    emission = cli.run("emit-sql", *args, "--format", "json", cwd=root)
    assert (emission.code, emission.json["status"]) == (result.code, status)
    doc = emission.json
    assert result.json == {
        "format": "pietto.capabilities.v1",
        "selection": selection,
        "check": {"ok": checked},
        "sql_emission": {
            "status": status,
            "limitation": limitation,
            "blockers": [
                {
                    "code": b["code"],
                    "detail": b["subject"]["detail"],
                    "location": b["location"],
                    "related_locations": b["related"],
                }
                for b in doc.get("blockers", [])
            ],
        },
        "execution": {"limitation": "unknown"},
        "result_reading": {"limitation": "unknown"},
        "diagnostics": [
            {key: d[key] for key in ("code", "severity", "location")}
            for d in doc["diagnostics"]
        ],
        "cli_errors": [{"kind": e["kind"]} for e in doc.get("cli_errors", [])],
    }
    return result.json


def test_check_and_emission_are_separate_per_target(tmp_path: Path) -> None:
    _project(tmp_path, "postgres")
    _report(tmp_path, "postgres", "VERIFIED", True, None)
    _project(tmp_path, "mysql")
    _report(tmp_path, "mysql", "VERIFIED", True, None)
    _project(tmp_path, "mysql", BODY.replace("==", "<"))
    result = _report(tmp_path, "mysql", "BLOCKED", True, "unsupported")
    assert [b["detail"] for b in result["sql_emission"]["blockers"]] == [
        "full_join_not_admitted"
    ]
    _project(tmp_path, "mysql", BODY.replace("full join", "inner join"))
    _report(tmp_path, "mysql", "VERIFIED", True, None)


@pytest.mark.parametrize("dialect", instants.STORAGES)
def test_the_report_covers_durations_and_instants(tmp_path: Path, dialect: str) -> None:
    body = "    from rows\n    select:\n        idle = at + hours(n) - bt\n        day = {}\n"
    instants.project(tmp_path / "utc", dialect, body.format('local(at, "UTC")'))
    _report(tmp_path / "utc", dialect, "VERIFIED", True, None)
    if dialect == "sqlite":  # it has no time zones of its own
        zoned = body.format('local(at, "America/New_York")')
        instants.project(tmp_path / "zoned", dialect, zoned)
        report = _report(tmp_path / "zoned", dialect, "BLOCKED", True, "unknown")
        assert [b["detail"] for b in report["sql_emission"]["blockers"]] == [
            "time_zone_not_admitted"
        ]


def test_verification_keeps_warnings(tmp_path: Path) -> None:
    body = BODY.replace("full join", "left join").replace(
        "    select:", "    where r.id > 0\n    select:"
    )
    _project(tmp_path, "postgres", body)
    result = _report(tmp_path, "postgres", "VERIFIED", True, None)
    (warning,) = result["diagnostics"]
    assert (warning["code"], warning["severity"]) == ("PIE-S2383", "warning")


@pytest.mark.parametrize(
    ("dialect", "name"), [("duckdb", "wait_summary"), ("sqlite", "event_calendar")]
)
def test_local_targets_report_the_actual_contract_and_limits(
    tmp_path: Path, dialect: str, name: str
) -> None:
    examples = Path(__file__).resolve().parents[1] / "examples" / "projects"
    root = shutil.copytree(examples / dialect, tmp_path / dialect)
    _report(root, dialect, "VERIFIED", True, None, name=name)
    _report(root, dialect, "INPUT_REJECTED", True, "unknown", name="absent")

    path = root / "contract.json"
    contract = json.loads(path.read_text(encoding="utf-8"))
    contract["environment"].append(
        {"key": "resource_limits", "scope": "statement", "value": {"nodes": 1}}
    )
    path.write_text(json.dumps(contract), encoding="utf-8")
    result = _report(root, dialect, "BLOCKED", True, "unknown", name=name)
    (blocker,) = result["sql_emission"]["blockers"]
    assert (blocker["code"], blocker["detail"]) == (
        "PIE-B1007",
        "generated_structure_limit_exceeded",
    )


def test_parameterized_query_reports_only_capabilities(tmp_path: Path) -> None:
    typed_case(
        tmp_path,
        "postgres",
        "query result(cutoff: Int):\n    from rows\n    where id > cutoff\n    select id\n",
    )
    _report(tmp_path / "postgres", "postgres", "VERIFIED", True, None)


@pytest.mark.parametrize(
    ("dialect", "limitation"),
    [("postgres", "unknown"), ("mysql", "unsupported")],
)
def test_only_explicit_non_support_counts(
    tmp_path: Path, dialect: str, limitation: str
) -> None:
    _project(tmp_path, dialect, BODY.replace("==", "<") if dialect == "mysql" else BODY)
    path = tmp_path / "contract.json"
    contract = json.loads(path.read_bytes())
    contract["target"]["release"] = "17.0"
    path.write_text(json.dumps(contract), encoding="utf-8")
    result = _report(tmp_path, dialect, "BLOCKED", True, limitation)
    blockers = result["sql_emission"]["blockers"]
    assert (blockers[0]["code"], blockers[0]["detail"]) == (
        "PIE-B1003",
        "target_release_mismatch",
    )
    if dialect == "mysql":
        assert blockers[1]["detail"] == "full_join_not_admitted"


def test_missing_field_keeps_related_locations(tmp_path: Path) -> None:
    probe.temporal_project(
        tmp_path,
        "postgres",
        BODY,
        fields=(("id", "Int", False), ("c", "Int", True)),
        entry="query result:",
    )
    path = tmp_path / "contract.json"
    contract = json.loads(path.read_bytes())
    contract["sources"][0]["fields"].pop()
    path.write_text(json.dumps(contract), encoding="utf-8")
    result = _report(tmp_path, "postgres", "BLOCKED", True, "unknown")
    assert any(b["related_locations"] for b in result["sql_emission"]["blockers"])


def test_identical_query_in_another_module_needs_its_own_mapping(
    tmp_path: Path,
) -> None:
    _project(tmp_path, "postgres")
    (tmp_path / "other.pietto").write_bytes((tmp_path / "main.pietto").read_bytes())
    _report(tmp_path, "postgres", "VERIFIED", True, None)
    result = _report(
        tmp_path, "postgres", "BLOCKED", True, "unknown", module="other.pietto"
    )
    blockers = result["sql_emission"]["blockers"]
    assert [b["detail"] for b in blockers] == ["source_mapping_missing"]
    assert blockers[0]["location"]["path"] == "other.pietto"


@pytest.mark.parametrize(
    ("expr", "code"), [("rows.absent", "PIE-S2102"), ("(", "PIE-P1008")]
)
def test_rejected_check_reports_diagnostics(
    tmp_path: Path, expr: str, code: str
) -> None:
    _project(tmp_path, "postgres", BODY.replace("a = rows.id", f"a = {expr}"))
    result = _report(tmp_path, "postgres", "BLOCKED", False, "unknown")
    assert [d["code"] for d in result["diagnostics"]] == [code]


def test_input_rejected_distinguishes_when_check_completed(tmp_path: Path) -> None:
    _project(tmp_path, "postgres")
    missing = _report(
        tmp_path, "postgres", "INPUT_REJECTED", True, "unknown", name="missing"
    )
    assert missing["cli_errors"] == [{"kind": "emission_selector"}]
    (tmp_path / "contract.json").unlink()
    unread = _report(tmp_path, "postgres", "INPUT_REJECTED", None, "unknown")
    assert unread["cli_errors"] == [{"kind": "emission_contract_read"}]


def test_surrogate_in_project_root_keeps_the_emission_input_error(
    tmp_path: Path,
) -> None:
    # An in-process argv can hold a lone high surrogate. Let emit-sql supply
    # the platform's reason for rejecting this project root.
    result = _report(
        tmp_path, "postgres", "INPUT_REJECTED", None, "unknown", project="\ud800"
    )
    assert result["cli_errors"]


@pytest.mark.parametrize("schema", [1, 4])
def test_only_schema_two_is_admitted(tmp_path: Path, schema: int) -> None:
    _project(tmp_path, "postgres")
    if schema == 4:
        assets = (("main.pietto", (tmp_path / "main.pietto").read_bytes()),)
        _write_package_tree(tmp_path, _TreePackage(".", "root", assets=assets))
    else:
        (tmp_path / "pietto.toml").write_text(
            cli.PROJECT_CONFIG.replace(" = 2", " = 1"), encoding="utf-8"
        )
    result = cli.run("capabilities", *POSTGRES_ARGS, cwd=tmp_path)
    assert (result.code, result.err) == (2, b"")
    assert result.json["check"] == {"ok": None}
    assert result.json["sql_emission"]["status"] == "INPUT_REJECTED"
    assert result.json["cli_errors"] == [{"kind": "config_schema"}]


def test_usage_errors_have_no_report_or_file(tmp_path: Path) -> None:
    args = POSTGRES_ARGS
    for invalid in (
        *(args[:i] + args[i + 1 :] for i in range(len(args))),
        [*args, "--name", "result"],
        [*args, "--format=text"],
        [*args, "--output", "unexpected"],
        [*args, "--rewrite-rules", "v1"],
        [*args, "--literal-policy", "preserve"],
        ["--proj=.", *args[1:]],
        [args[0], "--module=/main.pietto", *args[2:]],
        [args[0], "--module=../main.pietto", *args[2:]],
        [args[0], "--module=models//main.pietto", *args[2:]],
        [args[0], "--module=C:main.pietto", *args[2:]],
        [*args[:3], "--name=", *args[4:]],
        [*args[:3], "--name=main/result", *args[4:]],
        [*args[:3], "--name=main:result", *args[4:]],
        [*args[:3], "--name=main\\result", *args[4:]],
        [*args[:3], "--name=res\x00ult", *args[4:]],
        [*args[:2], "--kind=table", *args[3:]],
        [*args[:4], "--dialect=unknown", *args[5:]],
    ):
        result = cli.run("capabilities", *invalid, cwd=tmp_path)
        assert (result.code, result.out) == (2, b""), invalid
        assert (
            result.err.startswith(b"usage: pietto ") and b"capabilities" in result.err
        ), invalid
    assert not (tmp_path / "unexpected").exists()
