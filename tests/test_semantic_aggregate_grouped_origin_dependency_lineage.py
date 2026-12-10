from __future__ import annotations

from dataclasses import FrozenInstanceError, fields, is_dataclass, replace
import inspect
from pathlib import Path


import pytest

import pietto._project.aggregate_grouped_dependency_lineage as dependency_lineage_module
from pietto._project.aggregate_grouped_clause_facts import (
    ProjectAggregateGroupedClauseReadiness,
)
from pietto._project.aggregate_grouped_dependency_lineage import (
    ProjectAggregateGroupedDependencyLineageReadiness,
    build_project_aggregate_grouped_dependency_lineage_readiness,
)
from pietto._project.check import check_project_parse_only
from pietto._project.let_scope_facts import ProjectRelationLetScopeFacts
from pietto._project.model import (
    ProjectParseCheckResult,
    ProjectRowSchema,
    ProjectSemanticResult,
    ProjectSymbol,
    build_empty_project_semantic_result,
)
from pietto._project.row_dependency_graph import (
    ProjectRelationRowDependencyGraph,
    ProjectRowDependencyEdgeKind,
    ProjectRowDependencyGraphReason,
    ProjectRowDependencyGraphStatus,
    ProjectRowDependencyNodeKind,
)
from pietto._project.row_lineage import (
    ProjectRelationRowLineage,
    ProjectRowLineageFactKind,
    ProjectRowLineageReason,
    ProjectRowLineageSegmentKind,
    ProjectRowLineageStatus,
)
from pietto.ast_nodes import (
    Expression,
    QueryDef,
    SourceDef,
    TableDef,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
HELPER_PATH = REPO_ROOT / "src/pietto/_project/aggregate_grouped_dependency_lineage.py"

type _CandidateInputs = tuple[
    ProjectParseCheckResult,
    ProjectSemanticResult,
    TableDef | QueryDef,
    ProjectRowSchema,
    ProjectSymbol,
    ProjectRelationRowLineage | None,
]


def test_exact_private_enum_extensions_and_composed_carrier_shape(
    tmp_path: Path,
) -> None:
    assert tuple(
        (member.name, member.value) for member in ProjectRowDependencyNodeKind
    ) == (
        ("OUTPUT_FIELD", "output_field"),
        ("UPSTREAM_FIELD", "upstream_field"),
        ("LET_BINDING", "let_binding"),
        ("RELATION_INPUT", "relation_input"),
    )
    assert tuple(
        (member.name, member.value) for member in ProjectRowDependencyEdgeKind
    ) == (
        ("DIRECT_PROJECTION", "direct_projection"),
        ("RENAMED_PROJECTION", "renamed_projection"),
        ("COMPUTED_EXPRESSION", "computed_expression"),
        ("LET_OUTPUT", "let_output"),
        ("LET_EXPRESSION", "let_expression"),
        ("AGGREGATE_ARGUMENT", "aggregate_argument"),
        ("AGGREGATE_RELATION_INPUT", "aggregate_relation_input"),
        ("WINDOW_RELATION_INPUT", "window_relation_input"),
        ("WINDOW_ARGUMENT", "window_argument"),
        ("WINDOW_DEFAULT", "window_default"),
        ("WINDOW_PARTITION", "window_partition"),
        ("WINDOW_ORDER", "window_order"),
    )
    assert tuple(
        (member.name, member.value) for member in ProjectRowLineageSegmentKind
    ) == (
        ("SOURCE_FIELD", "source_field"),
        ("UPSTREAM_FIELD", "upstream_field"),
        ("OUTPUT_FIELD", "output_field"),
        ("LET_BINDING", "let_binding"),
        ("RELATION_INPUT", "relation_input"),
    )
    assert tuple(
        (member.name, member.value) for member in ProjectRowLineageFactKind
    ) == (
        ("DIRECT_PROJECTION", "direct_projection"),
        ("RENAMED_PROJECTION", "renamed_projection"),
        ("COMPUTED_EXPRESSION", "computed_expression"),
        ("LET_OUTPUT", "let_output"),
        ("LET_EXPRESSION", "let_expression"),
        ("TRANSITIVE_DEPENDENCY", "transitive_dependency"),
        ("AGGREGATE_ARGUMENT", "aggregate_argument"),
        ("AGGREGATE_RELATION_INPUT", "aggregate_relation_input"),
        ("WINDOW_RELATION_INPUT", "window_relation_input"),
        ("WINDOW_ARGUMENT", "window_argument"),
        ("WINDOW_DEFAULT", "window_default"),
        ("WINDOW_PARTITION", "window_partition"),
        ("WINDOW_ORDER", "window_order"),
    )
    assert tuple(member.value for member in ProjectRowDependencyGraphStatus) == (
        "concrete",
        "unknown",
        "deferred",
        "blocked",
    )
    assert tuple(member.value for member in ProjectRowLineageStatus) == (
        "concrete",
        "unknown",
        "deferred",
        "blocked",
    )
    assert tuple(
        field.name
        for field in fields(ProjectAggregateGroupedDependencyLineageReadiness)
    ) == ("definition", "clause_readiness", "dependency_graph", "lineage")
    assert is_dataclass(ProjectAggregateGroupedDependencyLineageReadiness)
    assert hasattr(ProjectAggregateGroupedDependencyLineageReadiness, "__slots__")

    signature = inspect.signature(
        build_project_aggregate_grouped_dependency_lineage_readiness
    )
    assert tuple(signature.parameters) == (
        "definition",
        "input_schema",
        "upstream_symbol",
        "upstream_lineage",
        "fallback_path",
        "let_scope_facts",
    )
    assert all(
        parameter.kind is inspect.Parameter.KEYWORD_ONLY
        for parameter in signature.parameters.values()
    )
    assert signature.parameters["upstream_lineage"].default is inspect.Parameter.empty
    assert signature.parameters["let_scope_facts"].default is None

    _, _, definition, input_schema, symbol, upstream_lineage = _candidate_inputs(
        tmp_path,
        _aggregate_body("total = count()"),
    )
    result = _readiness(definition, input_schema, symbol, upstream_lineage)
    assert not hasattr(result, "__dict__")
    with pytest.raises(FrozenInstanceError):
        setattr(result, "lineage", None)
    with pytest.raises(ValueError, match="definition identity"):
        replace(result, definition=replace(definition, name="other"))
    with pytest.raises(ValueError, match="outcome mismatch"):
        replace(
            result,
            lineage=ProjectRelationRowLineage(
                status=ProjectRowLineageStatus.UNKNOWN,
                reason=ProjectRowLineageReason.UNKNOWN_SCHEMA,
            ),
        )
    with pytest.raises(ValueError, match="retain every immediate"):
        replace(result, lineage=replace(result.lineage, facts=()))
    with pytest.raises(ValueError, match="must be empty"):
        ProjectAggregateGroupedDependencyLineageReadiness(
            definition=definition,
            clause_readiness=result.clause_readiness,
            dependency_graph=ProjectRelationRowDependencyGraph(
                status=ProjectRowDependencyGraphStatus.UNKNOWN,
                reason=ProjectRowDependencyGraphReason.UNKNOWN_SCHEMA,
                nodes=(result.dependency_graph.nodes[0],),
            ),
            lineage=ProjectRelationRowLineage(
                status=ProjectRowLineageStatus.UNKNOWN,
                reason=ProjectRowLineageReason.UNKNOWN_SCHEMA,
            ),
        )


def test_composed_builder_calls_slice8_readiness_exactly_once(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    _, _, definition, input_schema, symbol, upstream_lineage = _candidate_inputs(
        tmp_path,
        _aggregate_body("total = sum(amount)"),
    )
    original = (
        dependency_lineage_module.build_project_aggregate_grouped_clause_readiness
    )
    captured: list[ProjectAggregateGroupedClauseReadiness] = []

    def spy(
        *,
        definition: TableDef | QueryDef,
        input_schema: ProjectRowSchema,
        upstream_symbol: ProjectSymbol,
        fallback_path: str,
        let_scope_facts: ProjectRelationLetScopeFacts | None = None,
    ) -> ProjectAggregateGroupedClauseReadiness:
        readiness = original(
            definition=definition,
            input_schema=input_schema,
            upstream_symbol=upstream_symbol,
            fallback_path=fallback_path,
            let_scope_facts=let_scope_facts,
        )
        captured.append(readiness)
        return readiness

    monkeypatch.setattr(
        dependency_lineage_module,
        "build_project_aggregate_grouped_clause_readiness",
        spy,
    )
    result = _readiness(definition, input_schema, symbol, upstream_lineage)
    assert len(captured) == 1
    assert result.clause_readiness is captured[0]
    source = inspect.getsource(
        dependency_lineage_module.build_project_aggregate_grouped_dependency_lineage_readiness
    )
    assert source.count("build_project_aggregate_grouped_clause_readiness(") == 1
    assert "build_project_aggregate_grouped_schema_finalization" not in (
        HELPER_PATH.read_text(encoding="utf-8")
    )


def test_non_concrete_clause_readiness_mirrors_without_dependency_or_lineage_traversal(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def forbidden_traversal(*_args: object, **_kwargs: object) -> Expression:
        raise AssertionError("non-concrete result traversed")

    monkeypatch.setattr(
        dependency_lineage_module,
        "effective_semantic_aggregate_argument_expression",
        forbidden_traversal,
    )
    cases = (
        (
            "duplicate",
            _aggregate_body("duplicate = sum(amount)\n        duplicate = avg(score)"),
            ProjectRowDependencyGraphStatus.UNKNOWN,
            ProjectRowDependencyGraphReason.DUPLICATE_OUTPUT_NAME,
        ),
        (
            "pure",
            "query candidate:\n"
            "    from users\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n",
            ProjectRowDependencyGraphStatus.DEFERRED,
            ProjectRowDependencyGraphReason.AGGREGATE_OR_GROUPED_DEFERRED,
        ),
    )
    for name, body, status, reason in cases:
        _, _, definition, input_schema, symbol, upstream_lineage = _candidate_inputs(
            tmp_path / name,
            body,
        )
        result = _readiness(definition, input_schema, symbol, upstream_lineage)
        _assert_atomic_empty(result, status=status, reason=reason)
        assert result.clause_readiness.definition is definition

    _, _, grouped, grouped_schema, grouped_symbol, grouped_lineage = _candidate_inputs(
        tmp_path / "blocked",
        _grouped_body(),
    )
    aggregate_item = grouped.select_items[-1]
    conflicting = replace(
        grouped,
        select_items=(aggregate_item, aggregate_item),
    )
    blocked = _readiness(
        conflicting,
        grouped_schema,
        grouped_symbol,
        grouped_lineage,
    )
    _assert_atomic_empty(
        blocked,
        status=ProjectRowDependencyGraphStatus.BLOCKED,
        reason=ProjectRowDependencyGraphReason.CONFLICTING_AGGREGATE_OR_GROUPED_FACTS,
    )


def _readiness(
    definition: TableDef | QueryDef,
    input_schema: ProjectRowSchema,
    upstream_symbol: ProjectSymbol,
    upstream_lineage: ProjectRelationRowLineage | None,
) -> ProjectAggregateGroupedDependencyLineageReadiness:
    return build_project_aggregate_grouped_dependency_lineage_readiness(
        definition=definition,
        input_schema=input_schema,
        upstream_symbol=upstream_symbol,
        upstream_lineage=upstream_lineage,
        fallback_path="models.pietto",
    )


def _candidate_inputs(
    root: Path,
    relations: str,
    *,
    definition_name: str = "candidate",
) -> _CandidateInputs:
    parse_result, semantic_result = _project_semantic_result(_project(root, relations))
    assert semantic_result.model is not None
    definition = _derived_definition(parse_result, definition_name)
    model = semantic_result.model
    upstream_symbol = model.relation_resolutions[definition.from_clause]
    upstream_definition = upstream_symbol.definition
    if isinstance(upstream_definition, SourceDef):
        input_schema = model.source_row_schemas[upstream_definition]
        upstream_lineage = None
    else:
        assert isinstance(upstream_definition, (TableDef, QueryDef))
        input_schema = model.relation_row_schemas[upstream_definition]
        upstream_lineage = model.relation_row_lineages[upstream_definition]
    return (
        parse_result,
        semantic_result,
        definition,
        input_schema,
        upstream_symbol,
        upstream_lineage,
    )


def _project_semantic_result(
    root: Path,
) -> tuple[ProjectParseCheckResult, ProjectSemanticResult]:
    parse_result = check_project_parse_only(root)
    assert parse_result.ok
    semantic_result = build_empty_project_semantic_result(parse_result)
    return parse_result, semantic_result


def _project(root: Path, relations: str) -> Path:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        'schema_version = 1\n\n[sources]\ninclude = ["models.pietto"]\n',
        encoding="utf-8",
    )
    (root / "models.pietto").write_text(
        "shape User:\n"
        "    active: Bool\n"
        "    amount: Int\n"
        "    tax: Int | None\n"
        "    score: Float\n"
        "    weight: Float | None\n"
        "    price: Decimal(12, 2)\n"
        "    status: Text\n"
        "    region: Text | None\n"
        "    created_at: Timestamp\n"
        'source users: User = postgres.table("users")\n'
        f"{relations}",
        encoding="utf-8",
    )
    return root


def _derived_definition(
    parse_result: ProjectParseCheckResult,
    name: str,
) -> TableDef | QueryDef:
    for parsed_input in parse_result.parsed_inputs:
        for definition in parsed_input.script.definitions:
            if isinstance(definition, (TableDef, QueryDef)) and definition.name == name:
                return definition
    raise AssertionError(f"Derived definition not found: {name}")


def _aggregate_body(select_items: str) -> str:
    return f"query candidate:\n    from users\n    select:\n        {select_items}\n"


def _grouped_body() -> str:
    return (
        "query candidate:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n"
    )


def _assert_atomic_empty(
    result: ProjectAggregateGroupedDependencyLineageReadiness,
    *,
    status: ProjectRowDependencyGraphStatus,
    reason: ProjectRowDependencyGraphReason,
) -> None:
    assert result.dependency_graph.status is status
    assert result.dependency_graph.reason is reason
    assert result.lineage.status.value == status.value
    assert result.lineage.reason.value == reason.value
    assert result.dependency_graph.nodes == ()
    assert result.dependency_graph.edges == ()
    assert result.lineage.facts == ()
