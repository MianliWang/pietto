"""Private result roles and aggregate facts stay out of the public surface.

The roles, facts and their validation have no public surface; their assertions
live in `rust/crates/pietto-project/tests/result_roles.rs`.
"""

from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path

import pietto
import pietto.cli as cli
from collections.abc import MutableMapping
from dataclasses import FrozenInstanceError
from dataclasses import fields
from dataclasses import is_dataclass
from pietto._project.check import check_project_parse_only
from pietto._project.model import ProjectAggregateResultFact
from pietto._project.model import ProjectConfigPath
from pietto._project.model import ProjectParseCheckResult
from pietto._project.model import ProjectResolvedType
from pietto._project.model import ProjectResolvedTypeKind
from pietto._project.model import ProjectRoot
from pietto._project.model import ProjectRowField
from pietto._project.model import ProjectRowFieldNullability
from pietto._project.model import ProjectRowResultRole
from pietto._project.model import ProjectRowSchema
from pietto._project.model import ProjectSemanticCatalog
from pietto._project.model import ProjectSemanticModel
from pietto.ast_nodes import QueryDef
from pietto.ast_nodes import TableDef
from pietto.errors import SourceLocation
from pietto.semantic.window_semantics import DistributionWindowPolicy
from pietto.semantic.window_semantics import DistributionWindowSemanticFact
from pietto.semantic.window_semantics import RankingAdvancePolicy
from pietto.semantic.window_semantics import RankingWindowSemanticFact
from pietto.semantic.window_semantics import WindowExpressionAnalysis
from pietto.semantic.window_semantics import WindowOrderBindingFact
from pietto.semantic.window_semantics import WindowOrderFieldBinding
from types import MappingProxyType
from typing import Any
from typing import cast
import pytest

EXPECTED_PROJECT_JSON_V2_KEYS = (
    "schema_version",
    "command",
    "mode",
    "ok",
    "project",
    "inputs",
    "diagnostics",
    "cli_errors",
    "result",
)


def test_new_private_facts_are_not_exported_or_serialized(tmp_path: Path) -> None:
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 1\n\n[sources]\ninclude = ["models.pietto"]\n',
        encoding="utf-8",
    )
    (tmp_path / "models.pietto").write_text(
        "shape User:\n"
        "    id: Int\n"
        "    email: Text\n"
        "    score: Int\n"
        "    bonus: Int | None\n"
        'source users: User = postgres.table("users")\n'
        "query projected:\n"
        "    from users\n"
        "    let adjusted = score + bonus\n"
        "    select:\n"
        "        id\n"
        "        renamed = id\n"
        "        computed = score + bonus\n"
        "        adjusted\n"
        "query aggregate:\n"
        "    from users\n"
        "    group by:\n"
        "        email\n"
        "    select:\n"
        "        email\n"
        "        total = count()\n",
        encoding="utf-8",
    )
    stdout = io.StringIO()
    with contextlib.redirect_stdout(stdout):
        cli.main(["check", "--project", str(tmp_path), "--format", "json"])
    document = json.loads(stdout.getvalue())
    serialized = json.dumps(document)

    assert document["ok"] is True
    assert tuple(document) == EXPECTED_PROJECT_JSON_V2_KEYS
    for name in (
        "ProjectRowResultRole",
        "ProjectAggregateResultFact",
        "relation_aggregate_result_facts",
        "ordinary_row_value",
        "group_key",
        "aggregate_result",
        "WindowResultIdentity",
        "WindowDependencyOccurrence",
        "WindowDependencyEdge",
        "WindowResultProjectFact",
        "RankingAdvancePolicy",
        "RankingWindowSemanticFact",
        "DistributionWindowPolicy",
        "DistributionWindowSemanticFact",
        "WindowOrderFieldBinding",
        "WindowOrderBindingFact",
        "WindowExpressionAnalysis",
        "NavigationDirection",
        "NavigationOffsetFact",
        "NavigationDefaultFact",
        "NavigationWindowSemanticFact",
        "window_result",
        "analyze_window_expression",
        "build_window_result_project_fact",
    ):
        assert not hasattr(pietto, name)
        assert name not in serialized


REPO_ROOT = Path(__file__).resolve().parents[1]


def test_result_role_and_fact_carriers_are_exact_frozen_and_slots() -> None:
    assert tuple((role.name, role.value) for role in ProjectRowResultRole) == (
        ("ORDINARY_ROW_VALUE", "ordinary_row_value"),
        ("GROUP_KEY", "group_key"),
        ("AGGREGATE_RESULT", "aggregate_result"),
        ("WINDOW_RESULT", "window_result"),
    )
    assert tuple(field.name for field in fields(ProjectRowField)) == (
        "name",
        "resolved_type",
        "nullability",
        "field_def",
        "provenance",
        "result_role",
    )
    assert tuple(field.name for field in fields(ProjectAggregateResultFact)) == (
        "function",
        "output_name",
        "grouped",
        "argument_count",
        "location",
    )
    assert is_dataclass(ProjectAggregateResultFact)
    assert hasattr(ProjectAggregateResultFact, "__slots__")
    assert tuple((item.name, item.value) for item in RankingAdvancePolicy) == (
        ("PER_ROW", "per_row"),
        ("GAPPED_PEER_RANK", "preceding_row_count_plus_one"),
        (
            "DENSE_PEER_RANK",
            "preceding_distinct_peer_group_count_plus_one",
        ),
    )
    assert tuple(field.name for field in fields(RankingWindowSemanticFact)) == (
        "semantic_fact",
        "advance_policy",
    )
    assert is_dataclass(RankingWindowSemanticFact)
    assert hasattr(RankingWindowSemanticFact, "__slots__")
    assert tuple((item.name, item.value) for item in DistributionWindowPolicy) == (
        ("PERCENT_RANK", "percent_rank"),
        ("CUMULATIVE_DISTRIBUTION", "cumulative_distribution"),
        ("BALANCED_BUCKETS", "balanced_buckets"),
    )
    assert tuple(field.name for field in fields(DistributionWindowSemanticFact)) == (
        "semantic_fact",
        "distribution_policy",
        "ranking_fact",
        "bucket_count",
    )
    assert is_dataclass(DistributionWindowSemanticFact)
    assert hasattr(DistributionWindowSemanticFact, "__slots__")
    assert tuple(field.name for field in fields(WindowOrderFieldBinding)) == (
        "order_item",
        "value_type",
        "effective_direction",
    )
    assert tuple(field.name for field in fields(WindowOrderBindingFact)) == (
        "semantic_fact",
        "bindings",
    )
    assert tuple(field.name for field in fields(WindowExpressionAnalysis)) == (
        "semantic_fact",
        "ranking_fact",
        "distribution_fact",
        "partition_binding_fact",
        "order_binding_fact",
        "validated_specification",
        "navigation_fact",
        "frame_value_fact",
        "resolved_named_use",
    )

    row_field = _row_field("id")
    fact = _fact(function="Future_AGG", output_name="total")

    assert row_field.result_role is ProjectRowResultRole.ORDINARY_ROW_VALUE
    assert fact.function == "Future_AGG"
    assert not hasattr(fact, "__dict__")
    with pytest.raises(FrozenInstanceError):
        setattr(fact, "function", "count")
    window_source = (REPO_ROOT / "src/pietto/_project/window_semantics.py").read_text(
        encoding="utf-8"
    )
    assert "def build_window_result_project_fact(" in window_source
    assert "WindowResultProjectFact(" in window_source


def test_nested_fact_maps_are_defensive_readonly_and_source_ordered(
    tmp_path: Path,
) -> None:
    parse_result = check_project_parse_only(_aggregate_project(tmp_path))
    assert parse_result.ok
    aggregate = _derived_definition(parse_result, "aggregate")
    grouped = _derived_definition(parse_result, "grouped")
    aggregate_schema = ProjectRowSchema(
        fields={
            "total": _row_field(
                "total",
                result_role=ProjectRowResultRole.AGGREGATE_RESULT,
            ),
            "maximum": _row_field(
                "maximum",
                result_role=ProjectRowResultRole.AGGREGATE_RESULT,
            ),
        }
    )
    grouped_schema = ProjectRowSchema(
        fields={
            "email": _row_field(
                "email",
                result_role=ProjectRowResultRole.GROUP_KEY,
            ),
            "total": _row_field(
                "total",
                result_role=ProjectRowResultRole.AGGREGATE_RESULT,
            ),
        }
    )
    aggregate_facts = {
        "total": _fact(function="count", output_name="total"),
        "maximum": _fact(function="max", output_name="maximum", argument_count=1),
    }
    grouped_facts = {
        "total": _fact(function="count", output_name="total", grouped=True),
    }
    caller_facts = {
        aggregate: aggregate_facts,
        grouped: grouped_facts,
    }
    model = _model(
        parse_result,
        relation_row_schemas={
            aggregate: aggregate_schema,
            grouped: grouped_schema,
        },
        relation_aggregate_result_facts=caller_facts,
    )

    aggregate_facts["late"] = _fact(function="sum", output_name="late")
    caller_facts.clear()

    assert isinstance(model.relation_aggregate_result_facts, MappingProxyType)
    assert tuple(model.relation_aggregate_result_facts) == (aggregate, grouped)
    assert tuple(model.relation_aggregate_result_facts[aggregate]) == (
        "total",
        "maximum",
    )
    assert tuple(model.relation_aggregate_result_facts[grouped]) == ("total",)
    assert isinstance(
        model.relation_aggregate_result_facts[aggregate], MappingProxyType
    )
    with pytest.raises(TypeError):
        cast(
            MutableMapping[str, ProjectAggregateResultFact],
            model.relation_aggregate_result_facts[aggregate],
        )["other"] = _fact(function="count", output_name="other")
    with pytest.raises(TypeError):
        cast(
            MutableMapping[
                TableDef | QueryDef,
                MutableMapping[str, ProjectAggregateResultFact],
            ],
            model.relation_aggregate_result_facts,
        )[aggregate] = {}


def _model(
    parse_result: ProjectParseCheckResult,
    *,
    relation_row_schemas: dict[TableDef | QueryDef, ProjectRowSchema],
    relation_aggregate_result_facts: object,
) -> ProjectSemanticModel:
    return ProjectSemanticModel(
        root=ProjectRoot(path="."),
        config_path=ProjectConfigPath(path="pietto.toml"),
        inputs=parse_result.parsed_inputs,
        catalog=ProjectSemanticCatalog(),
        relation_row_schemas=relation_row_schemas,
        relation_aggregate_result_facts=cast(Any, relation_aggregate_result_facts),
    )


def _row_field(
    name: str,
    *,
    result_role: ProjectRowResultRole = ProjectRowResultRole.ORDINARY_ROW_VALUE,
) -> ProjectRowField:
    return ProjectRowField(
        name=name,
        resolved_type=_resolved_int(),
        nullability=ProjectRowFieldNullability.NON_NULL,
        result_role=result_role,
    )


def _resolved_int() -> ProjectResolvedType:
    return ProjectResolvedType(name="Int", kind=ProjectResolvedTypeKind.BUILTIN)


def _fact(
    *,
    function: str,
    output_name: str,
    grouped: bool = False,
    argument_count: int = 0,
) -> ProjectAggregateResultFact:
    return ProjectAggregateResultFact(
        function=function,
        output_name=output_name,
        grouped=grouped,
        argument_count=argument_count,
        location=_location(),
    )


def _location() -> SourceLocation:
    return SourceLocation(path="models.pietto", line=1, column=1)


def _aggregate_project(path: Path) -> Path:
    return _project(
        path,
        "query aggregate:\n"
        "    from users\n"
        "    select:\n"
        "        total = count()\n"
        "        maximum = max(score)\n"
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        email\n"
        "    select:\n"
        "        email\n"
        "        total = count()\n",
    )


def _project(path: Path, relations: str) -> Path:
    path.mkdir(parents=True, exist_ok=True)
    (path / "pietto.toml").write_text(
        'schema_version = 1\n\n[sources]\ninclude = ["models.pietto"]\n',
        encoding="utf-8",
    )
    (path / "models.pietto").write_text(
        "shape User:\n"
        "    id: Int\n"
        "    email: Text\n"
        "    score: Int\n"
        "    bonus: Int | None\n"
        'source users: User = postgres.table("users")\n'
        f"{relations}",
        encoding="utf-8",
    )
    return path


def _derived_definition(
    parse_result: ProjectParseCheckResult,
    name: str,
) -> TableDef | QueryDef:
    for parsed_input in parse_result.parsed_inputs:
        for definition in parsed_input.script.definitions:
            if isinstance(definition, (TableDef, QueryDef)) and definition.name == name:
                return definition
    raise AssertionError(f"Derived relation not found: {name}")
