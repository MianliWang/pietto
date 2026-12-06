from __future__ import annotations

import json
from pathlib import Path
from typing import Any, cast

import pytest

import pietto.cli as cli
import pietto._project_explain.runtime_builder as runtime_builder
import pietto._project_explain.text as project_text
import _pietto_project_explain_runtime as slice13
from pietto._project_explain.json_v1 import serialize_project_explain_json_document
from pietto._project_explain.relation_columns import (
    build_project_relation_columns,
    serialize_project_relation_columns,
)
from pietto._project_explain.runtime_builder import (
    ProjectExplainRuntimeBuildResult,
    ProjectExplainRuntimeOutcome,
    _build_project_explain_runtime,
)
from pietto._project_explain.text import render_project_explain_text
from _pietto_cli_python_route import python_route


REPO_ROOT = Path(__file__).resolve().parents[1]


def _schema3_project(tmp_path: Path, name: str = "schema3") -> Path:
    return slice13._write_project(
        tmp_path,
        slice13._schema3_extension_manifest(),
        targets=True,
        name=name,
    )


def _diagnostic_project(tmp_path: Path) -> Path:
    return slice13._write_project(
        tmp_path,
        slice13._manifest(
            2,
            requirements=(slice13.EXTENSION_REQUIREMENT,),
        ),
        targets=True,
        name="diagnostic",
    )


def _counted_builder(
    monkeypatch: pytest.MonkeyPatch,
) -> list[Path]:
    calls: list[Path] = []

    def build(root: str | Path) -> ProjectExplainRuntimeBuildResult:
        calls.append(Path(root))
        return _build_project_explain_runtime(root)

    monkeypatch.setattr(
        "pietto._project_explain.runtime_builder._build_project_explain_runtime",
        build,
    )
    return calls


def test_project_default_and_explicit_text_are_identical_and_call_builder_once(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    python_route(monkeypatch)
    root = _schema3_project(tmp_path)
    expected = render_project_explain_text(
        _build_project_explain_runtime(root).envelope
    )
    calls = _counted_builder(monkeypatch)

    assert cli.main(["explain", "--project", str(root)]) == 0
    default = capsys.readouterr()
    assert default.out == expected and default.err == ""
    assert calls == [root]

    assert cli.main(["explain", "--project", str(root), "--format", "text"]) == 0
    explicit = capsys.readouterr()
    assert explicit == default
    assert calls == [root, root]


def test_project_json_success_is_exact_existing_serializer_bytes(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsysbinary: pytest.CaptureFixture[bytes],
) -> None:
    python_route(monkeypatch)
    root = _schema3_project(tmp_path)
    envelope = _build_project_explain_runtime(root).envelope
    expected = serialize_project_explain_json_document(envelope)
    calls = _counted_builder(monkeypatch)

    assert cli.main(["explain", "--project", str(root), "--format", "json"]) == 0

    captured = capsysbinary.readouterr()
    assert captured.out == expected
    assert captured.err == b""
    assert calls == [root]
    assert captured.out.endswith(b"\n") and not captured.out.endswith(b"\n\n")
    assert captured.out.count(b"\n") == 1
    assert not captured.out.startswith(b"\xef\xbb\xbf")
    document = cast(dict[str, object], json.loads(captured.out))
    assert tuple(document) == ("format", "ok", "diagnostics", "payload")
    assert document["format"] == "pietto.project-explain.v1"
    assert document["ok"] is True and document["payload"] is not None
    assert {"outcome", "exit_code"}.isdisjoint(document)


@pytest.mark.parametrize(
    ("root_kind", "expected_outcome", "expected_exit"),
    (
        ("diagnostic", ProjectExplainRuntimeOutcome.DIAGNOSTIC_ERROR, 1),
        ("resource", ProjectExplainRuntimeOutcome.USAGE_OR_RESOURCE_ERROR, 2),
    ),
)
def test_project_json_failures_preserve_exact_structured_envelope_on_stdout(
    tmp_path: Path,
    capsysbinary: pytest.CaptureFixture[bytes],
    root_kind: str,
    expected_outcome: ProjectExplainRuntimeOutcome,
    expected_exit: int,
) -> None:
    root = (
        _diagnostic_project(tmp_path)
        if root_kind == "diagnostic"
        else tmp_path / "missing"
    )
    result = _build_project_explain_runtime(root)
    assert result.outcome is expected_outcome
    expected = serialize_project_explain_json_document(result.envelope)

    assert (
        cli.main(["explain", "--project", str(root), "--format", "json"])
        == expected_exit
    )

    captured = capsysbinary.readouterr()
    assert captured.out == expected
    assert captured.err == b""
    document = cast(dict[str, object], json.loads(captured.out))
    assert document["ok"] is False
    assert document["payload"] is None
    assert cast(list[object], document["diagnostics"])


@pytest.mark.parametrize(
    ("root_kind", "expected_outcome", "expected_exit"),
    (
        ("diagnostic", ProjectExplainRuntimeOutcome.DIAGNOSTIC_ERROR, 1),
        ("resource", ProjectExplainRuntimeOutcome.USAGE_OR_RESOURCE_ERROR, 2),
    ),
)
def test_project_text_failures_render_only_on_stderr(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    root_kind: str,
    expected_outcome: ProjectExplainRuntimeOutcome,
    expected_exit: int,
) -> None:
    root = (
        _diagnostic_project(tmp_path)
        if root_kind == "diagnostic"
        else tmp_path / "missing"
    )
    result = _build_project_explain_runtime(root)
    assert result.outcome is expected_outcome

    assert cli.main(["explain", "--project", str(root)]) == expected_exit

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == render_project_explain_text(result.envelope)
    assert "status: failure" in captured.err
    assert "Payload\n  unavailable\n" in captured.err


def test_explain_parser_enforces_file_xor_project_and_exact_formats(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = tmp_path / "input.pietto"
    source.write_text("shape Row:\n    id: Int\n", encoding="utf-8")

    def unexpected(_root: str | Path) -> ProjectExplainRuntimeBuildResult:
        raise AssertionError("parser/file mode must not enter project runtime")

    monkeypatch.setattr(
        "pietto._project_explain.runtime_builder._build_project_explain_runtime",
        unexpected,
    )
    assert cli.main(["explain"]) == 2
    missing = capsys.readouterr()
    assert missing.out == ""
    assert "the following arguments are required: path" in missing.err

    assert cli.main(["explain", str(source), "--project", str(tmp_path)]) == 2
    both = capsys.readouterr()
    assert both.out == ""
    assert "path and --project are mutually exclusive" in both.err

    assert cli.main(["explain", "--project", str(tmp_path), "--format", "yaml"]) == 2
    invalid = capsys.readouterr()
    assert invalid.out == ""
    assert "invalid choice" in invalid.err

    assert cli.main(["explain", "--help"]) == 0
    help_output = capsys.readouterr()
    assert "usage: pietto explain" in help_output.out
    assert "--project PROJECT" in help_output.out
    assert "--format {text,json}" in help_output.out
    assert help_output.err == ""

    assert cli.main(["explain", str(source)]) == 0
    file_mode = capsys.readouterr()
    assert file_mode.err == ""
    assert file_mode.out.startswith("Semantic Metadata Artifact v1\n")


@pytest.mark.parametrize(
    "arguments",
    [
        ["--proj", "{root}", "--form", "json"],
        ["--p={root}", "--fo=json"],
    ],
)
def test_project_explain_accepts_argparse_abbreviations_with_json(
    arguments: list[str],
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    python_route(monkeypatch)
    root = _schema3_project(tmp_path)
    calls = _counted_builder(monkeypatch)

    assert cli.main(["explain", *(item.format(root=root) for item in arguments)]) == 0

    assert calls == [root]
    document = json.loads(capsys.readouterr().out)
    assert (document["format"], document["ok"]) == ("pietto.project-explain.v1", True)


def test_explicit_empty_target_project_is_successfully_and_truthfully_rendered(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = slice13._write_project(
        tmp_path,
        slice13._manifest(1),
        targets=False,
        name="empty-target",
    )

    assert cli.main(["explain", "--project", str(root)]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    assert "Targets (0)\n    none" in captured.out
    assert "Package Target Evaluations (0)\n    none" in captured.out
    assert "Matrix Rows (0)\n    none" in captured.out
    assert "project: indeterminate reason=no-evaluated-targets requirements=0" in (
        captured.out
    )
    assert "unknown" not in captured.out.lower()
    assert "blocked" not in captured.out.lower()


def test_text_renderer_is_structured_deterministic_safe_and_private(
    tmp_path: Path,
) -> None:
    envelope = _build_project_explain_runtime(_schema3_project(tmp_path)).envelope
    first = render_project_explain_text(envelope)
    second = render_project_explain_text(envelope)

    assert first == second
    assert first.endswith("\n") and not first.endswith("\n\n")
    headings = (
        "Diagnostics (0)",
        "Packages (1)",
        "Capability Requirements",
        "Compatibility",
        "Extension Catalog Evidence (1)",
        "Portability",
        "Requirement Explanations (1)",
    )
    assert tuple(first.index(heading) for heading in headings) == tuple(
        sorted(first.index(heading) for heading in headings)
    )
    for required in (
        "Project Explain Artifact v1\n",
        "format: pietto.project-explain.v1\n",
        "status: success\n",
        "selection=selected",
        "status=satisfied",
        "project: portable",
        "selector=native_type:extension_native:vector owner=vector",
    ):
        assert required in first
    assert " object at 0x" not in first
    assert "ProjectExplainRuntimeOutcome" not in first
    assert project_text.__all__ == ()


def test_text_values_escape_controls_and_keep_backslashes_unambiguous() -> None:
    value = "a\\b\t\x7f\u009b\u202e\u2028"
    assert project_text._text(value) == (r"a\\b\t\x7f\u009b\u202e\u2028")


def test_cli_dependency_direction_is_narrow_and_does_not_duplicate_runtime() -> None:
    source = (REPO_ROOT / "src/pietto/cli.py").read_text(encoding="utf-8")
    text_source = Path(project_text.__file__).read_text(encoding="utf-8")
    assert source.count("_build_project_explain_runtime(root)") == 1
    assert "serialize_project_explain_json_document(result.envelope)" in source
    assert "render_project_explain_text(result.envelope)" in source
    assert "json.dumps" not in source
    for forbidden in (
        "def _locate_root_package",
        "def _build_package_load_plan",
        "def select_extension_catalog",
        "def check_package_capability_requirements",
        "def _compose_project_explain_payload",
    ):
        assert forbidden not in source
        assert forbidden not in text_source
    assert "repr(" not in text_source
    assert "dataclasses.asdict" not in source


def test_spec_and_installed_cli_smoke_own_the_exact_slice14_surface() -> None:
    spec = (
        REPO_ROOT / "docs/spec/phase58-slice14-project-explain-cli-text-json-v1.md"
    ).read_text(encoding="utf-8")
    for required in (
        "pietto explain --project <root> [--format text|json]",
        "SUCCESS                 -> 0",
        "DIAGNOSTIC_ERROR        -> 1",
        "USAGE_OR_RESOURCE_ERROR -> 2",
        "serialize_project_explain_json_document",
        "render_project_explain_text",
        "Project JSON diagnostic failure | exact envelope | empty | 1",
        "Project text usage/resource failure | empty | exact human failure | 2",
        "Slice 15 remains next and unstarted",
        "PHASE58_SLICE14_SELF_OWNED_OPEN = 0",
    ):
        assert required in spec
    smoke = (REPO_ROOT / "scripts/package_smoke.py").read_text(encoding="utf-8")
    for required in (
        'f"{prefix}/_project_explain/text.py"',
        "import pietto._project_explain.text",
        '"installed CLI project explain text"',
        '"installed CLI project explain JSON v1"',
        '"pietto.project-explain.v1"',
        "no-evaluated-targets",
    ):
        assert required in smoke


_SCHEMA2_CONFIG = 'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
_SCHEMA2_SOURCE = """\
enum Status:
    open
    closed
shape Order:
    id: Int
    customer_id: Int
    note: Text | None
    status: Status
source orders: Order = postgres.table("orders")

query flat:
    from orders
    where id > 100 -- 50
    select:
        id
        note
        status

query grouped:
    let recent:
        from orders
        select:
            id
            note
        order by id
    from orders
    select:
        customer_id
        recent_orders = collect recent
"""


def _schema2_project(tmp_path: Path, source: str = _SCHEMA2_SOURCE) -> Path:
    root = tmp_path / "schema2"
    root.mkdir()
    (root / "pietto.toml").write_text(_SCHEMA2_CONFIG, encoding="utf-8")
    (root / "main.pietto").write_text(source, encoding="utf-8")
    return root


def _diagnostic_lines(document: dict[str, Any]) -> str:
    return "".join(
        f"{item['location']['path']}:{item['location']['line']}:"
        f"{item['location']['column']} {item['code']} {item['severity']}:"
        f" {item['message']}\n"
        for item in document["diagnostics"]
    )


def test_schema2_project_writes_relation_columns_in_json_and_text(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsysbinary: pytest.CaptureFixture[bytes],
) -> None:
    root = _schema2_project(tmp_path)
    expected = serialize_project_relation_columns(build_project_relation_columns(root))
    calls = _counted_builder(monkeypatch)

    assert cli.main(["explain", "--project", str(root), "--format", "json"]) == 0
    json_output = capsysbinary.readouterr()
    assert json_output.out == expected and json_output.err == b""
    document = json.loads(json_output.out)
    assert (document["format"], document["ok"]) == (
        "pietto.project-relation-columns.v1",
        True,
    )
    # Warnings are kept: `--` is two minus signs (PIE-P1009).
    assert [item["code"] for item in document["diagnostics"]] == ["PIE-P1009"]

    assert cli.main(["explain", "--project", str(root)]) == 0
    text_output = capsysbinary.readouterr()
    assert text_output.out == (
        b"main.pietto query flat\n"
        b"  id: Int kind=builtin nullability=non_null\n"
        b"  note: Text kind=builtin nullability=nullable\n"
        b"  status: Status kind=enum module=main.pietto nullability=non_null\n"
        b"main.pietto query grouped\n"
        b"  customer_id: Int kind=builtin nullability=non_null\n"
        b"  recent_orders: collection nullability=non_null\n"
        b"    id: Int kind=builtin nullability=non_null\n"
        b"    note: Text kind=builtin nullability=nullable\n"
    )
    assert text_output.err.decode() == _diagnostic_lines(document)
    # A schema version 2 project never enters the package-root runtime.
    assert calls == []


@pytest.mark.parametrize(
    ("case", "expected_exit"),
    (("parse", 1), ("source_read", 2)),
)
def test_schema2_failures_keep_stdout_empty_in_text_and_null_relations_in_json(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    case: str,
    expected_exit: int,
) -> None:
    root = _schema2_project(tmp_path)
    if case == "parse":
        (root / "main.pietto").write_text(_SCHEMA2_SOURCE + "query broken:\n    from\n")
    else:
        (root / "bad.pietto").write_bytes(b"shape Bad:\n    id: Int\n\xff\n")

    assert (
        cli.main(["explain", "--project", str(root), "--format", "json"])
        == expected_exit
    )
    document = json.loads(capsys.readouterr().out)
    assert (document["ok"], document["relations"]) == (False, None)

    assert cli.main(["explain", "--project", str(root)]) == expected_exit
    text = capsys.readouterr()
    assert text.out == ""
    assert text.err == "".join(
        f"project error: {error['kind']}: {error['message']}"
        + ("" if error["path"] is None else f" (path: {error['path']})")
        + "\n"
        for error in document["cli_errors"]
    ) + _diagnostic_lines(document)
    assert text.err


def test_a_configuration_that_fails_before_dispatch_keeps_the_v1_document(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _schema2_project(tmp_path)
    (root / "pietto.toml").write_text(_SCHEMA2_CONFIG + "unknown = 1\n")

    assert cli.main(["explain", "--project", str(root), "--format", "json"]) == 2

    document = json.loads(capsys.readouterr().out)
    assert document["format"] == "pietto.project-explain.v1"
    assert document["payload"] is None
    assert [item["code"] for item in document["diagnostics"]] == ["config_schema"]


@pytest.mark.parametrize(
    ("rewritten", "message"),
    (
        (
            'schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n',
            "Project configuration changed while explain --project read it.",
        ),
        (
            "schema_version = 4\n",
            "Project configuration schema-v4 package activation requires an exact"
            " [package] root table.",
        ),
    ),
    ids=("schema1", "schema4"),
)
def test_the_schema_2_decision_and_the_parsed_project_come_from_one_read(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    rewritten: str,
    message: str,
) -> None:
    root = _schema2_project(tmp_path, _SCHEMA2_SOURCE.split("\nquery")[0])
    load = runtime_builder.load_project_config

    def load_then_rewrite(project_root: Path) -> Any:
        result = load(project_root)
        (root / "pietto.toml").write_text(rewritten, encoding="utf-8")
        return result

    monkeypatch.setattr(runtime_builder, "load_project_config", load_then_rewrite)
    assert cli.main(["explain", "--project", str(root), "--format", "json"]) == 2

    # The pinned parse reads the configuration again and refuses what it finds.
    assert json.loads(capsys.readouterr().out) == {
        "cli_errors": [
            {"kind": "config_schema", "message": message, "path": "pietto.toml"}
        ],
        "diagnostics": [],
        "format": "pietto.project-relation-columns.v1",
        "ok": False,
        "relations": None,
    }


def test_a_configuration_rewritten_to_schema_2_after_routing_is_refused(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    python_route(monkeypatch)
    root = _schema2_project(tmp_path)
    (root / "pietto.toml").write_text(
        _SCHEMA2_CONFIG.replace("schema_version = 2", "schema_version = 1")
    )
    load = runtime_builder.load_project_config

    def load_then_rewrite(project_root: Path) -> Any:
        result = load(project_root)
        (root / "pietto.toml").write_text(_SCHEMA2_CONFIG, encoding="utf-8")
        return result

    monkeypatch.setattr(runtime_builder, "load_project_config", load_then_rewrite)
    assert cli.main(["explain", "--project", str(root), "--format", "json"]) == 2

    document = json.loads(capsys.readouterr().out)
    assert document["format"] == "pietto.project-explain.v1"
    assert [(item["code"], item["message"]) for item in document["diagnostics"]] == [
        (
            "config_schema",
            "Project configuration changed while explain --project read it.",
        )
    ]
