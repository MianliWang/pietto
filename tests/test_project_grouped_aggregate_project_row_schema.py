from __future__ import annotations

from collections.abc import MutableMapping
from dataclasses import FrozenInstanceError, fields, is_dataclass, replace
import inspect
import json
from pathlib import Path
from types import MappingProxyType
from typing import Any, cast

import pytest

import pietto
import pietto._project as project_package
from pietto._project.aggregate_grouped_schema import (
    ProjectGroupKeyFact,
    ProjectGroupedSchemaFacts,
    ProjectGroupedSelectedResult,
    build_project_aggregate_schema_facts,
    build_project_grouped_schema_facts,
)
from pietto._project.check import check_project_parse_only
from pietto._project.json_v2 import project_check_result_to_json_dict
from pietto._project.model import (
    ProjectAggregateResultFact,
    ProjectParseCheckResult,
    ProjectParsedInput,
    ProjectRelationRowSchemaReason,
    ProjectRelationRowSchemaStatus,
    ProjectResolvedType,
    ProjectResolvedTypeKind,
    ProjectRowField,
    ProjectRowFieldNullability,
    ProjectRowFieldProvenance,
    ProjectRowFieldProvenanceKind,
    ProjectRowResultRole,
    ProjectRowSchema,
    ProjectSemanticResult,
    ProjectSymbol,
    build_empty_project_semantic_result,
)
from pietto.ast_nodes import (
    CallExpr,
    DottedNameExpr,
    Expression,
    NameExpr,
    QueryDef,
    SelectItem,
    SourceDef,
    TableDef,
)
from pietto.semantic.modern_inputs import normalize_query_names
from pietto.errors import SourceLocation

REPO_ROOT = Path(__file__).resolve().parents[1]
HELPER_PATH = REPO_ROOT / "src/pietto/_project/aggregate_grouped_schema.py"
MODEL_PATH = REPO_ROOT / "src/pietto/_project/model.py"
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


def test_grouped_carriers_are_exact_frozen_slots_defensive_and_fail_closed(
    tmp_path: Path,
) -> None:
    _, _, definition, input_schema, upstream_symbol = _grouped_inputs(
        tmp_path,
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n",
    )
    facts = _build_facts(definition, input_schema, upstream_symbol)
    key_item, aggregate_item = tuple(facts.selected_results)
    key_result = facts.selected_results[key_item]
    aggregate_result = facts.selected_results[aggregate_item]
    aggregate_fact = aggregate_result.aggregate_fact
    assert aggregate_fact is not None
    assert isinstance(key_item.expression, NameExpr)
    assert isinstance(aggregate_item.expression, CallExpr)
    assert isinstance(key_result.field, ProjectRowField)

    assert tuple(field.name for field in fields(ProjectGroupedSelectedResult)) == (
        "field",
        "aggregate_fact",
    )
    assert tuple(field.name for field in fields(ProjectGroupedSchemaFacts)) == (
        "group_keys",
        "selected_results",
        "selected_key_identities",
    )
    assert is_dataclass(ProjectGroupedSelectedResult)
    assert is_dataclass(ProjectGroupedSchemaFacts)
    assert hasattr(ProjectGroupedSelectedResult, "__slots__")
    assert hasattr(ProjectGroupedSchemaFacts, "__slots__")
    assert not hasattr(key_result, "__dict__")
    assert not hasattr(facts, "__dict__")
    assert not isinstance(facts, ProjectRowSchema)

    with pytest.raises(FrozenInstanceError):
        setattr(key_result, "aggregate_fact", aggregate_fact)
    with pytest.raises(FrozenInstanceError):
        setattr(facts, "selected_results", {})

    caller_results = dict(facts.selected_results)
    copied = ProjectGroupedSchemaFacts(
        group_keys=facts.group_keys,
        selected_results=caller_results,
    )
    caller_results.clear()
    assert isinstance(copied.selected_results, MappingProxyType)
    assert tuple(copied.selected_results) == (key_item, aggregate_item)
    with pytest.raises(TypeError):
        cast(
            MutableMapping[SelectItem, ProjectGroupedSelectedResult],
            copied.selected_results,
        )[key_item] = key_result

    key_provenance = key_result.field.provenance
    aggregate_provenance = aggregate_result.field.provenance
    assert key_provenance is not None
    assert aggregate_provenance is not None

    malformed_selected_results = (
        (cast(Any, object()), None),
        (
            replace(
                key_result.field,
                result_role=ProjectRowResultRole.ORDINARY_ROW_VALUE,
            ),
            None,
        ),
        (key_result.field, aggregate_fact),
        (replace(key_result.field, provenance=None), None),
        (
            replace(
                key_result.field,
                provenance=replace(
                    key_provenance,
                    kind=ProjectRowFieldProvenanceKind.AGGREGATE,
                ),
            ),
            None,
        ),
        (
            replace(
                key_result.field,
                resolved_type=ProjectResolvedType(
                    name="<unknown>",
                    kind=ProjectResolvedTypeKind.UNKNOWN,
                ),
            ),
            None,
        ),
        (aggregate_result.field, None),
        (
            replace(
                aggregate_result.field,
                field_def=input_schema.fields["status"].field_def,
            ),
            aggregate_fact,
        ),
        (replace(aggregate_result.field, provenance=None), aggregate_fact),
        (
            replace(
                aggregate_result.field,
                provenance=replace(
                    aggregate_provenance,
                    kind=ProjectRowFieldProvenanceKind.DIRECT_PROJECTION,
                ),
            ),
            aggregate_fact,
        ),
        (replace(aggregate_result.field, name="other"), aggregate_fact),
        (
            replace(
                aggregate_result.field,
                resolved_type=ProjectResolvedType(
                    name="<unknown>",
                    kind=ProjectResolvedTypeKind.UNKNOWN,
                ),
            ),
            aggregate_fact,
        ),
        (
            replace(
                aggregate_result.field,
                nullability=ProjectRowFieldNullability.UNKNOWN,
            ),
            aggregate_fact,
        ),
        (aggregate_result.field, replace(aggregate_fact, grouped=False)),
        (aggregate_result.field, cast(Any, object())),
    )
    for malformed_field, malformed_fact in malformed_selected_results:
        with pytest.raises(ValueError):
            ProjectGroupedSelectedResult(
                field=malformed_field,
                aggregate_fact=malformed_fact,
            )

    with pytest.raises(ValueError, match="non-empty tuple"):
        ProjectGroupedSchemaFacts(
            group_keys=(),
            selected_results=facts.selected_results,
        )
    with pytest.raises(ValueError, match="non-empty tuple"):
        ProjectGroupedSchemaFacts(
            group_keys=cast(Any, list(facts.group_keys)),
            selected_results=facts.selected_results,
        )
    with pytest.raises(ValueError, match="unique"):
        ProjectGroupedSchemaFacts(
            group_keys=(facts.group_keys[0], facts.group_keys[0]),
            selected_results=facts.selected_results,
        )
    with pytest.raises(ValueError, match="group-key facts"):
        ProjectGroupedSchemaFacts(
            group_keys=(cast(Any, object()),),
            selected_results=facts.selected_results,
        )
    with pytest.raises(ValueError, match="mapping"):
        ProjectGroupedSchemaFacts(
            group_keys=facts.group_keys,
            selected_results=cast(Any, []),
        )
    with pytest.raises(ValueError, match="non-empty selected"):
        ProjectGroupedSchemaFacts(
            group_keys=facts.group_keys,
            selected_results={},
        )
    with pytest.raises(ValueError, match="select-item"):
        ProjectGroupedSchemaFacts(
            group_keys=facts.group_keys,
            selected_results=cast(Any, {"status": key_result}),
        )
    with pytest.raises(ValueError, match="grouped selected-result"):
        ProjectGroupedSchemaFacts(
            group_keys=facts.group_keys,
            selected_results=cast(Any, {key_item: object()}),
        )
    with pytest.raises(ValueError, match="aggregate result"):
        ProjectGroupedSchemaFacts(
            group_keys=facts.group_keys,
            selected_results={key_item: key_result},
        )
    with pytest.raises(ValueError, match="output identity"):
        ProjectGroupedSchemaFacts(
            group_keys=facts.group_keys,
            selected_results={
                replace(key_item, alias="other"): key_result,
                aggregate_item: aggregate_result,
            },
        )
    with pytest.raises(ValueError, match="input field mismatch"):
        ProjectGroupedSchemaFacts(
            group_keys=facts.group_keys,
            selected_results={
                key_item: replace(
                    key_result,
                    field=replace(
                        key_result.field,
                        resolved_type=ProjectResolvedType(
                            name="Int",
                            kind=ProjectResolvedTypeKind.BUILTIN,
                        ),
                    ),
                ),
                aggregate_item: aggregate_result,
            },
        )
    with pytest.raises(ValueError, match="resolved group-key identity"):
        ProjectGroupedSchemaFacts(
            group_keys=facts.group_keys,
            selected_results={
                replace(
                    key_item,
                    expression=DottedNameExpr(
                        span=key_item.expression.span, parts=("users", "region")
                    ),
                ): key_result,
                aggregate_item: aggregate_result,
            },
        )
    # A bare name that no key has stands for a `let` name of a key's field
    # only by the identity of the key that the builder recorded for it ...
    renamed = replace(key_item, expression=replace(key_item.expression, name="region"))
    for identities, message in (
        ({}, "resolved group-key identity"),
        ({renamed: "region"}, "selected name and its key"),
        ({renamed: "status"}, "output identity"),
    ):
        with pytest.raises(ValueError, match=message):
            ProjectGroupedSchemaFacts(
                group_keys=facts.group_keys,
                selected_results={
                    renamed: key_result,
                    aggregate_item: aggregate_result,
                },
                selected_key_identities=identities,
            )
    # ... and still carries the field of that key.
    region = input_schema.fields["region"]
    with pytest.raises(ValueError, match="input field mismatch"):
        ProjectGroupedSchemaFacts(
            group_keys=facts.group_keys,
            selected_results={
                renamed: replace(
                    key_result,
                    field=replace(
                        key_result.field,
                        name="region",
                        resolved_type=region.resolved_type,
                        nullability=region.nullability,
                        field_def=region.field_def,
                    ),
                ),
                aggregate_item: aggregate_result,
            },
            selected_key_identities={renamed: "status"},
        )
    with pytest.raises(ValueError, match="direct aggregate call"):
        ProjectGroupedSchemaFacts(
            group_keys=facts.group_keys,
            selected_results={
                key_item: key_result,
                replace(
                    aggregate_item,
                    expression=key_item.expression,
                ): aggregate_result,
            },
        )

    incoherent_aggregate_results = (
        replace(
            aggregate_result,
            aggregate_fact=replace(aggregate_fact, function="sum"),
        ),
        replace(
            aggregate_result,
            aggregate_fact=replace(aggregate_fact, argument_count=1),
        ),
        replace(
            aggregate_result,
            aggregate_fact=replace(
                aggregate_fact,
                location=replace(
                    aggregate_fact.location,
                    column=aggregate_fact.location.column + 1,
                ),
            ),
        ),
    )
    for incoherent in incoherent_aggregate_results:
        with pytest.raises(ValueError):
            ProjectGroupedSchemaFacts(
                group_keys=facts.group_keys,
                selected_results={key_item: key_result, aggregate_item: incoherent},
            )


@pytest.mark.parametrize("relation_kind", ("table", "query"))
def test_table_and_query_share_one_key_one_aggregate_candidate_shape(
    tmp_path: Path,
    relation_kind: str,
) -> None:
    _, _, definition, input_schema, upstream_symbol = _grouped_inputs(
        tmp_path,
        f"{relation_kind} grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        label = users.status\n"
        "        total = count()\n",
    )
    facts = _build_facts(definition, input_schema, upstream_symbol)
    key_item, aggregate_item = tuple(facts.selected_results)
    key_result = facts.selected_results[key_item]
    aggregate_result = facts.selected_results[aggregate_item]
    aggregate_fact = aggregate_result.aggregate_fact

    assert tuple(facts.selected_results) == definition.select_items
    assert tuple(fact.field_identity for fact in facts.group_keys) == ("status",)
    input_key_field = input_schema.fields["status"]
    assert key_result.field.name == "label"
    assert key_result.field.resolved_type == input_key_field.resolved_type
    assert key_result.field.nullability is input_key_field.nullability
    assert key_result.field.field_def is input_key_field.field_def
    assert key_result.field.result_role is ProjectRowResultRole.GROUP_KEY
    assert key_result.aggregate_fact is None
    assert key_result.field.provenance == ProjectRowFieldProvenance(
        kind=ProjectRowFieldProvenanceKind.DIRECT_PROJECTION,
        symbol=upstream_symbol,
        location=_location(key_item.expression, fallback_path="models.pietto"),
    )
    assert aggregate_fact is not None
    assert aggregate_result.field.name == "total"
    assert aggregate_result.field.resolved_type == ProjectResolvedType(
        name="Int",
        kind=ProjectResolvedTypeKind.BUILTIN,
    )
    assert aggregate_result.field.nullability is ProjectRowFieldNullability.NON_NULL
    assert aggregate_result.field.field_def is None
    assert aggregate_result.field.result_role is ProjectRowResultRole.AGGREGATE_RESULT
    assert aggregate_result.field.provenance == ProjectRowFieldProvenance(
        kind=ProjectRowFieldProvenanceKind.AGGREGATE,
        symbol=upstream_symbol,
        location=_location(
            aggregate_item.expression,
            fallback_path="models.pietto",
        ),
    )
    assert isinstance(aggregate_fact, ProjectAggregateResultFact)
    assert aggregate_fact.function == "count"
    assert aggregate_fact.grouped is True
    assert aggregate_fact.argument_count == 0
    assert aggregate_fact.location == _location(
        aggregate_item.expression,
        fallback_path="models.pietto",
    )


def test_group_key_unknown_nullability_is_retained_for_slice7_availability(
    tmp_path: Path,
) -> None:
    _, _, definition, input_schema, upstream_symbol = _grouped_inputs(
        tmp_path,
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n",
    )
    fields_with_unknown_key = dict(input_schema.fields)
    fields_with_unknown_key["status"] = replace(
        fields_with_unknown_key["status"],
        nullability=ProjectRowFieldNullability.UNKNOWN,
    )

    facts = _build_facts(
        definition,
        ProjectRowSchema(fields=fields_with_unknown_key),
        upstream_symbol,
    )
    key_result = next(iter(facts.selected_results.values()))

    assert key_result.field.nullability is ProjectRowFieldNullability.UNKNOWN
    assert key_result.aggregate_fact is None


def test_multiple_keys_and_direct_aggregates_preserve_exact_select_order(
    tmp_path: Path,
) -> None:
    _, _, definition, input_schema, upstream_symbol = _grouped_inputs(
        tmp_path,
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "        users.region\n"
        "    select:\n"
        "        first_key = status\n"
        "        total = count()\n"
        "        counted = count(users.amount)\n"
        "        distinct_status = count_distinct(status)\n"
        "        summed = sum(amount)\n"
        "        averaged = avg(amount)\n"
        "        earliest = min(created_at)\n"
        "        latest = max(users.created_at)\n"
        "        users.region\n",
    )
    facts = _build_facts(definition, input_schema, upstream_symbol)
    items = tuple(facts.selected_results)
    selected = tuple(facts.selected_results.values())

    assert items == definition.select_items
    assert tuple(item.alias for item in items) == (
        "first_key",
        "total",
        "counted",
        "distinct_status",
        "summed",
        "averaged",
        "earliest",
        "latest",
        None,
    )
    assert tuple(fact.field_identity for fact in facts.group_keys) == (
        "status",
        "region",
    )
    assert tuple(result.field.name for result in selected) == (
        "first_key",
        "total",
        "counted",
        "distinct_status",
        "summed",
        "averaged",
        "earliest",
        "latest",
        "region",
    )
    assert tuple(result.field.result_role for result in selected) == (
        ProjectRowResultRole.GROUP_KEY,
        ProjectRowResultRole.AGGREGATE_RESULT,
        ProjectRowResultRole.AGGREGATE_RESULT,
        ProjectRowResultRole.AGGREGATE_RESULT,
        ProjectRowResultRole.AGGREGATE_RESULT,
        ProjectRowResultRole.AGGREGATE_RESULT,
        ProjectRowResultRole.AGGREGATE_RESULT,
        ProjectRowResultRole.AGGREGATE_RESULT,
        ProjectRowResultRole.GROUP_KEY,
    )
    functions = []
    for result in selected:
        if result.aggregate_fact is not None:
            assert isinstance(result.aggregate_fact, ProjectAggregateResultFact)
            functions.append(result.aggregate_fact.function)
    assert tuple(functions) == (
        "count",
        "count",
        "count_distinct",
        "sum",
        "avg",
        "min",
        "max",
    )
    assert tuple(
        result.field.resolved_type.name
        for result in selected
        if result.aggregate_fact is not None
    ) == ("Int", "Int", "Int", "Int", "Float", "Timestamp", "Timestamp")
    assert tuple(
        result.field.nullability
        for result in selected
        if result.aggregate_fact is not None
    ) == (
        ProjectRowFieldNullability.NON_NULL,
        ProjectRowFieldNullability.NON_NULL,
        ProjectRowFieldNullability.NON_NULL,
        ProjectRowFieldNullability.NULLABLE,
        ProjectRowFieldNullability.NULLABLE,
        ProjectRowFieldNullability.NULLABLE,
        ProjectRowFieldNullability.NULLABLE,
    )
    for item, result in facts.selected_results.items():
        if result.aggregate_fact is None:
            assert result.field.field_def is not None
            assert result.field.provenance is not None
            assert (
                result.field.provenance.kind
                is ProjectRowFieldProvenanceKind.DIRECT_PROJECTION
            )
        else:
            assert result.aggregate_fact.grouped is True
            assert result.aggregate_fact.location == _location(
                item.expression,
                fallback_path="models.pietto",
            )
            assert result.field.field_def is None
            assert result.field.provenance is not None
            assert (
                result.field.provenance.kind is ProjectRowFieldProvenanceKind.AGGREGATE
            )
            assert result.field.provenance.symbol is upstream_symbol


def test_unselected_group_keys_are_retained_with_zero_selected_key_outputs(
    tmp_path: Path,
) -> None:
    _, _, definition, input_schema, upstream_symbol = _grouped_inputs(
        tmp_path,
        "table grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "        region\n"
        "    select:\n"
        "        total = count()\n"
        "        summed = sum(amount)\n",
    )
    facts = _build_facts(definition, input_schema, upstream_symbol)

    assert tuple(fact.field_identity for fact in facts.group_keys) == (
        "status",
        "region",
    )
    assert tuple(facts.selected_results) == definition.select_items
    assert tuple(result.field.name for result in facts.selected_results.values()) == (
        "total",
        "summed",
    )
    assert all(
        result.aggregate_fact is not None for result in facts.selected_results.values()
    )


def test_direct_and_chained_group_key_lets_compose_with_direct_aggregates(
    tmp_path: Path,
) -> None:
    _, _, definition, input_schema, upstream_symbol = _grouped_inputs(
        tmp_path,
        "query grouped:\n"
        "    from users\n"
        "    let key = status\n"
        "    let region_key = users.region\n"
        "    let bucket = region_key\n"
        "    group by:\n"
        "        key\n"
        "        bucket\n"
        "    select:\n"
        "        status\n"
        "        renamed = users.region\n"
        "        total = count()\n",
    )
    facts = _build_facts(definition, input_schema, upstream_symbol)

    assert tuple(fact.field_identity for fact in facts.group_keys) == (
        "status",
        "region",
    )
    first, second = facts.group_keys
    assert isinstance(first, ProjectGroupKeyFact)
    assert isinstance(second, ProjectGroupKeyFact)
    assert isinstance(first.effective_expression, NameExpr)
    assert first.effective_expression.name == "status"
    assert isinstance(second.effective_expression, DottedNameExpr)
    assert second.effective_expression.parts == ("users", "region")
    assert tuple(result.field.name for result in facts.selected_results.values()) == (
        "status",
        "renamed",
        "total",
    )

    _, _, selecting_let, let_schema, let_symbol = _grouped_inputs(
        tmp_path / "select-let",
        "query grouped:\n"
        "    from users\n"
        "    let key = status\n"
        "    group by:\n"
        "        key\n"
        "    select:\n"
        "        key\n"
        "        total = count()\n",
    )
    # H3 (4): the `let` name selects the key of the field it renames.
    selected = build_project_grouped_schema_facts(
        definition=selecting_let,
        input_schema=let_schema,
        upstream_symbol=let_symbol,
        fallback_path="models.pietto",
    )
    assert selected is not None
    (key_fact,) = selected.group_keys
    assert key_fact.field_identity == "status"
    key_result = next(iter(selected.selected_results.values()))
    assert key_result.field.name == "key"
    assert key_result.field.field_def is key_fact.key_field.field_def


def test_repeated_occurrences_and_all_duplicate_alias_families_are_preserved(
    tmp_path: Path,
) -> None:
    _, _, definition, input_schema, upstream_symbol = _grouped_inputs(
        tmp_path,
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "        region\n"
        "    select:\n"
        "        duplicate = status\n"
        "        duplicate = users.status\n"
        "        repeated = sum(amount)\n"
        "        repeated = sum(amount)\n"
        "        shared = region\n"
        "        shared = count()\n",
    )
    facts = _build_facts(definition, input_schema, upstream_symbol)
    items = tuple(facts.selected_results)
    results = tuple(facts.selected_results.values())

    assert items == definition.select_items
    assert len(items) == 6
    assert tuple(item.alias for item in items) == (
        "duplicate",
        "duplicate",
        "repeated",
        "repeated",
        "shared",
        "shared",
    )
    assert tuple(result.field.name for result in results) == (
        "duplicate",
        "duplicate",
        "repeated",
        "repeated",
        "shared",
        "shared",
    )
    assert items[0] != items[1]
    assert items[2] != items[3]
    assert items[0].span.line != items[1].span.line
    assert items[2].span.line != items[3].span.line
    assert results[2].aggregate_fact is not None
    assert results[3].aggregate_fact is not None
    assert results[2].aggregate_fact is not results[3].aggregate_fact
    assert results[2].aggregate_fact.location != results[3].aggregate_fact.location
    assert results[4].aggregate_fact is None
    assert results[5].aggregate_fact is not None


@pytest.mark.parametrize(
    "relation_body",
    (
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        missing\n"
        "    select:\n"
        "        total = count()\n",
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        invalid = sum(status)\n",
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        invalid = count(amount, tax)\n",
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        invalid = kurtosis(amount)\n",
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        count()\n",
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        region\n"
        "        total = count()\n",
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "        users.status\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n",
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n",
    ),
)
def test_invalid_key_aggregate_ordinary_expression_and_pure_grouping_return_none(
    tmp_path: Path,
    relation_body: str,
) -> None:
    _, _, definition, input_schema, upstream_symbol = _grouped_inputs(
        tmp_path,
        relation_body,
    )

    assert (
        build_project_grouped_schema_facts(
            definition=definition,
            input_schema=input_schema,
            upstream_symbol=upstream_symbol,
            fallback_path="models.pietto",
        )
        is None
    )


def test_unknown_missing_and_malformed_inputs_fail_closed(tmp_path: Path) -> None:
    _, _, definition, input_schema, upstream_symbol = _grouped_inputs(
        tmp_path,
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = sum(amount)\n",
    )
    missing_key_fields = dict(input_schema.fields)
    missing_key_fields.pop("status")
    missing_aggregate_fields = dict(input_schema.fields)
    missing_aggregate_fields.pop("amount")

    for unavailable_schema in (
        ProjectRowSchema(is_unknown=True),
        ProjectRowSchema(fields={}),
        ProjectRowSchema(fields=missing_key_fields),
        ProjectRowSchema(fields=missing_aggregate_fields),
    ):
        assert (
            build_project_grouped_schema_facts(
                definition=definition,
                input_schema=unavailable_schema,
                upstream_symbol=upstream_symbol,
                fallback_path="models.pietto",
            )
            is None
        )

    assert (
        build_project_grouped_schema_facts(
            definition=replace(definition, select_items=()),
            input_schema=input_schema,
            upstream_symbol=upstream_symbol,
            fallback_path="models.pietto",
        )
        is None
    )
    group_by_clause = definition.group_by_clause
    assert group_by_clause is not None
    assert (
        build_project_grouped_schema_facts(
            definition=replace(
                definition,
                group_by_clause=replace(group_by_clause, items=()),
            ),
            input_schema=input_schema,
            upstream_symbol=upstream_symbol,
            fallback_path="models.pietto",
        )
        is None
    )

    aggregate_item = definition.select_items[1]
    assert (
        build_project_grouped_schema_facts(
            definition=replace(
                definition,
                select_items=(aggregate_item, aggregate_item),
            ),
            input_schema=input_schema,
            upstream_symbol=upstream_symbol,
            fallback_path="models.pietto",
        )
        is None
    )


def test_slice4_wrapper_and_grouped_api_misuse_boundary(tmp_path: Path) -> None:
    _, _, grouped, input_schema, upstream_symbol = _grouped_inputs(
        tmp_path,
        "query grouped:\n"
        "    from users\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n",
    )
    assert (
        build_project_aggregate_schema_facts(
            definition=grouped,
            input_schema=input_schema,
            upstream_symbol=upstream_symbol,
            fallback_path="models.pietto",
        )
        is None
    )

    no_group = replace(
        grouped,
        group_by_clause=None,
        select_items=(grouped.select_items[1],),
    )
    aggregate_facts = build_project_aggregate_schema_facts(
        definition=no_group,
        input_schema=input_schema,
        upstream_symbol=upstream_symbol,
        fallback_path="models.pietto",
    )
    assert aggregate_facts is not None
    selected = next(iter(aggregate_facts.selected_results.values()))
    assert selected.fact.grouped is False

    with pytest.raises(ValueError, match="GROUP BY"):
        build_project_grouped_schema_facts(
            definition=no_group,
            input_schema=input_schema,
            upstream_symbol=upstream_symbol,
            fallback_path="models.pietto",
        )


def test_aggregate_grouped_outputs_are_concrete_private_persisted_and_unserialized(
    tmp_path: Path,
) -> None:
    parse_result, semantic_result = _project_semantic_result(
        _project(
            tmp_path,
            "query aggregate:\n"
            "    from users\n"
            "    select:\n"
            "        total = count()\n"
            "table grouped:\n"
            "    from users\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = count()\n"
            "query pure:\n"
            "    from users\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n",
        )
    )
    assert semantic_result.model is not None
    model = semantic_result.model
    aggregate = _derived_definition(parse_result, "aggregate")
    grouped = _derived_definition(parse_result, "grouped")
    pure = _derived_definition(parse_result, "pure")
    assert tuple(model.relation_aggregate_result_facts) == (aggregate, grouped)
    assert tuple(model.relation_aggregate_result_facts[aggregate]) == ("total",)
    assert tuple(model.relation_aggregate_result_facts[grouped]) == ("total",)

    for definition, expected_fields in (
        (aggregate, ("total",)),
        (grouped, ("status", "total")),
    ):
        state = model.relation_row_schema_states[definition]
        assert state.status is ProjectRelationRowSchemaStatus.CONCRETE
        assert state.reason is ProjectRelationRowSchemaReason.DIRECT_SOURCE_CONCRETE
        schema = state.schema
        assert schema is not None
        assert schema is model.relation_row_schemas[definition]
        assert tuple(schema.fields) == expected_fields

    assert pure not in model.relation_row_schemas
    assert pure not in model.relation_aggregate_result_facts
    pure_state = model.relation_row_schema_states[pure]
    assert pure_state.status is ProjectRelationRowSchemaStatus.DEFERRED
    assert pure_state.reason is (
        ProjectRelationRowSchemaReason.AGGREGATE_OR_GROUPED_DEFERRED
    )
    assert pure_state.schema is None

    document = project_check_result_to_json_dict(
        parse_result,
        semantic_diagnostics=semantic_result.diagnostics,
    )
    serialized = json.dumps(document)
    model_source = MODEL_PATH.read_text(encoding="utf-8")
    module_source = HELPER_PATH.read_text(encoding="utf-8")
    grouped_builder_source = inspect.getsource(build_project_grouped_schema_facts)

    assert tuple(document) == EXPECTED_PROJECT_JSON_V2_KEYS
    assert project_package.__all__ == ()
    assert "aggregate_grouped_schema" not in model_source
    assert "ProjectSemanticModel" not in module_source
    assert "ProjectRowSchema(" not in grouped_builder_source
    assert "semantic.analyze" not in module_source
    assert "analyze(" not in grouped_builder_source
    for name in (
        "ProjectGroupedSelectedResult",
        "ProjectGroupedSchemaFacts",
        "build_project_grouped_schema_facts",
    ):
        assert not hasattr(pietto, name)
        assert not hasattr(project_package, name)
        assert name not in serialized


def _grouped_inputs(
    root: Path,
    relations: str,
    *,
    definition_name: str = "grouped",
) -> tuple[
    ProjectParseCheckResult,
    ProjectSemanticResult,
    TableDef | QueryDef,
    ProjectRowSchema,
    ProjectSymbol,
]:
    parse_result, semantic_result = _project_semantic_result(_project(root, relations))
    assert semantic_result.model is not None
    definition = _derived_definition(parse_result, definition_name)
    source = _source_definition(parse_result, "users")
    input_schema = semantic_result.model.source_row_schemas[source]
    upstream_symbol = semantic_result.model.relation_resolutions[definition.from_clause]
    return (
        parse_result,
        semantic_result,
        definition,
        input_schema,
        upstream_symbol,
    )


def _build_facts(
    definition: TableDef | QueryDef,
    input_schema: ProjectRowSchema,
    upstream_symbol: ProjectSymbol,
) -> ProjectGroupedSchemaFacts:
    facts = build_project_grouped_schema_facts(
        definition=definition,
        input_schema=input_schema,
        upstream_symbol=upstream_symbol,
        fallback_path="models.pietto",
    )
    assert facts is not None
    return facts


def _project_semantic_result(
    root: Path,
) -> tuple[ProjectParseCheckResult, ProjectSemanticResult]:
    parse_result = _normalized_parse_result(check_project_parse_only(root))
    assert parse_result.ok
    return parse_result, build_empty_project_semantic_result(parse_result)


def _normalized_parse_result(
    parse_result: ProjectParseCheckResult,
) -> ProjectParseCheckResult:
    """Bind modern `let name = expression` names as the analyzer does.

    The private LEGACY_FLAT scaffold reads its scalar let bindings from
    `LetClause`, while modern spelling retains each `let name = expression`
    as a query naming declaration until `normalize_query_names` runs before
    semantics. Normalizing here keeps these private facts about the same
    authored bindings under the modern spelling.
    """

    normalized_inputs: list[ProjectParsedInput] = []
    for parsed_input in parse_result.parsed_inputs:
        script, diagnostics = normalize_query_names(parsed_input.script)
        assert diagnostics == ()
        normalized_inputs.append(replace(parsed_input, script=script))
    return replace(parse_result, parsed_inputs=tuple(normalized_inputs))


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
        "    customer_id: UUID\n"
        'source users: User = postgres.table("users")\n'
        f"{relations}",
        encoding="utf-8",
    )
    return root


def _source_definition(
    parse_result: ProjectParseCheckResult,
    name: str,
) -> SourceDef:
    for parsed_input in parse_result.parsed_inputs:
        for definition in parsed_input.script.definitions:
            if isinstance(definition, SourceDef) and definition.name == name:
                return definition
    raise AssertionError(f"Source definition not found: {name}")


def _derived_definition(
    parse_result: ProjectParseCheckResult,
    name: str,
) -> TableDef | QueryDef:
    for parsed_input in parse_result.parsed_inputs:
        for definition in parsed_input.script.definitions:
            if isinstance(definition, (TableDef, QueryDef)) and definition.name == name:
                return definition
    raise AssertionError(f"Derived relation not found: {name}")


def _location(expression: Expression, *, fallback_path: str) -> SourceLocation:
    span = expression.span
    return SourceLocation(
        path=span.path or fallback_path,
        line=span.line,
        column=span.column,
        end_line=span.end_line,
        end_column=span.end_column,
    )


_STRING_AGG_HEAD = """shape Customer:
    id: Int
    name: Text
    customer_key = unique(id)
shape Order:
    id: Int
    customer_id: Int
    status: Text
source customers: Customer = postgres.table("shop.customers")
source orders: Order = postgres.table("shop.orders")
"""
_UNORDERED = "Invalid arguments for aggregate string_agg: expected ORDER BY key"


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "query q:\n    from orders\n    group by customer_id\n"
            '    select customer_id, notes = string_agg(status, ", ")\n',
            [("PIE-S2104", _UNORDERED, 14, 33)],
        ),
        (
            'query q:\n    from orders\n    select notes = string_agg(status, ", ")\n',
            [("PIE-S2104", _UNORDERED, 13, 20)],
        ),
        (
            "query q:\n    from orders\n    let c = customers\n"
            "    inner join c on c.id == orders.customer_id\n    group by c.name\n"
            '    select name = c.name, notes = string_agg(orders.status, ", ")\n',
            [("PIE-S2104", _UNORDERED, 16, 35)],
        ),
        (
            "query q:\n    from orders\n    group by customer_id\n"
            "    select customer_id, n = count(status, order by id)\n",
            [
                (
                    "PIE-S2104",
                    "Internal ORDER BY is only supported by string_agg, first and last",
                    14,
                    29,
                )
            ],
        ),
        (
            "query q:\n    from orders\n    group by customer_id\n"
            '    select customer_id, notes = string_agg(status, ", ", order by id)\n',
            [],
        ),
        (
            "query q:\n    from orders\n    let c = customers\n"
            "    inner join c on c.id == orders.customer_id\n    group by c.name\n"
            "    select name = c.name, q = quantile(orders.id, 1.5)\n",
            [
                (
                    "PIE-S2104",
                    "Invalid arguments for aggregate quantile: q 1.5 is outside "
                    "0.0 to 1.0; write a fraction such as 0.9 for the 90th "
                    "percentile",
                    16,
                    51,
                )
            ],
        ),
    ],
    ids=[
        "grouped",
        "ungrouped",
        "joined",
        "other_aggregate",
        "ordered",
        "joined_quantile_fraction",
    ],
)
def test_project_check_requires_the_string_agg_internal_order_as_a_file_does(
    tmp_path, capsys, body, expected
):
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(_STRING_AGG_HEAD + body)
    found = []
    for argv in (
        ["check", "--project", str(tmp_path), "--format", "json"],
        ["check", str(tmp_path / "main.pietto"), "--format", "json"],
    ):
        code = cli.main(argv)
        found.append(
            (
                code,
                [
                    (
                        d["code"],
                        d["message"],
                        d["location"]["line"],
                        d["location"]["column"],
                    )
                    for d in json.loads(capsys.readouterr().out)["diagnostics"]
                ],
            )
        )
    assert found == [(1 if expected else 0, expected)] * 2


_TWICE = (
    "Invalid arguments for aggregate count_distinct: {name} is written twice; "
    "write `count_distinct({name})`"
)
_TUPLE_FIELDS = (
    "Aggregate function count_distinct of several columns requires a direct "
    "field for each argument; expression arguments are not supported"
)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "query q:\n    from orders\n    let s = status\n    group by customer_id\n"
            "    select customer_id, n = count_distinct(s, id)\n",
            [],
        ),
        (
            "query q:\n    from orders\n    select n = count_distinct(status, id)\n",
            [],
        ),
        (
            "query q:\n    from orders\n    let c = customers\n"
            "    inner join c on c.id == orders.customer_id\n    group by c.name\n"
            "    select name = c.name, n = count_distinct(orders.status, c.id)\n",
            [],
        ),
        (
            "query q:\n    from orders\n    group by customer_id\n"
            "    select customer_id, n = count_distinct(status, status)\n",
            [("PIE-S2104", _TWICE.format(name="status"), 14, 52)],
        ),
        (
            "query q:\n    from orders\n    select n = count_distinct(status, "
            "orders.status)\n",
            [("PIE-S2104", _TWICE.format(name="status"), 13, 39)],
        ),
        (
            "query q:\n    from orders\n    group by customer_id\n"
            "    select customer_id, n = count_distinct(lower(status), id)\n",
            [("PIE-S2315", _TUPLE_FIELDS, 14, 44)],
        ),
        (
            "query q:\n    from orders\n    let c = customers\n"
            "    inner join c on c.id == orders.customer_id\n    group by c.name\n"
            "    select name = c.name, n = count_distinct(orders.id, orders.id)\n",
            [("PIE-S2104", _TWICE.format(name="orders.id"), 16, 57)],
        ),
        (
            "query q:\n    from orders\n    let c = customers\n"
            "    inner join c on c.id == orders.customer_id\n    group by c.name\n"
            "    select name = c.name, n = count_distinct(lower(c.name), c.id)\n",
            [("PIE-S2315", _TUPLE_FIELDS, 16, 46)],
        ),
        (
            "query q:\n    from orders\n    let s = status\n"
            "    select n = count_distinct(s, status)\n",
            [("PIE-S2104", _TWICE.format(name="status"), 14, 34)],
        ),
        (
            "query q:\n    from orders\n    let s = lower(status)\n"
            "    group by customer_id\n"
            "    select customer_id, n = count_distinct(id, s)\n",
            [("PIE-S2315", _TUPLE_FIELDS, 15, 48)],
        ),
    ],
    ids=[
        "grouped_let",
        "ungrouped",
        "joined",
        "repeated",
        "qualified_repeated",
        "expression",
        "joined_repeated",
        "joined_expression",
        "let_repeated",
        "computed_let",
    ],
)
def test_project_check_refuses_a_count_distinct_tuple_as_a_file_does(
    tmp_path, capsys, body, expected
):
    """`count_distinct(a, b, ...)` of two or more different direct fields
    checks alike in a project and a single file, also over JOIN rows and
    through a `let:` name, which reads its value."""
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(_STRING_AGG_HEAD + body)
    found = []
    for argv in (
        ["check", "--project", str(tmp_path), "--format", "json"],
        ["check", str(tmp_path / "main.pietto"), "--format", "json"],
    ):
        code = cli.main(argv)
        found.append(
            (
                code,
                [
                    (
                        d["code"],
                        d["message"],
                        d["location"]["line"],
                        d["location"]["column"],
                    )
                    for d in json.loads(capsys.readouterr().out)["diagnostics"]
                ],
            )
        )
    assert found == [(1 if expected else 0, expected)] * 2


def test_a_legacy_flat_project_refuses_a_count_distinct_tuple(tmp_path, capsys):
    """A schema_version = 1 project has no `count_distinct` of several
    columns: PIE-S2334 at the call, with the schema_version = 2 remedy."""
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(
        _STRING_AGG_HEAD + "query q:\n    from orders\n    group by customer_id\n"
        "    select customer_id, n = count_distinct(status, status)\n"
    )
    assert cli.main(["check", "--project", str(tmp_path), "--format", "json"]) == 1
    assert [
        (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
        for d in json.loads(capsys.readouterr().out)["diagnostics"]
    ] == [
        (
            "PIE-S2334",
            "count_distinct(a, b, ...): a schema_version = 1 project has no "
            "count_distinct of several columns in the current syntax; set "
            "schema_version = 2 to check it.",
            14,
            29,
        )
    ]


_BAD_LIMIT = "Limit must be a static integer from 0 to 9223372036854775807"
_GROUPING_HEAD = """shape Item:
    id: Int
    label: Text
    qty: Int
source items: Item = postgres.table("items")
query q:
    from items
"""
_QUANTILE_FRACTION = (
    "Invalid arguments for aggregate quantile: q must be a Float literal from "
    "0.0 to 1.0, written in the call, such as quantile(x, 0.9)"
)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    group by label\n    select:\n        label\n        qty\n",
            [("PIE-S2318", "Grouped projection is not a GROUP BY key: qty", 11, 9)],
        ),
        (
            "    select:\n        id\n        n = count()\n",
            [
                (
                    "PIE-S2312",
                    "Aggregate projections cannot be mixed with non-aggregate "
                    "projections without GROUP BY",
                    10,
                    13,
                )
            ],
        ),
        (
            "    group by label\n    select:\n        label\n        n = count()\n"
            "    order by qty\n",
            [
                (
                    "PIE-S2321",
                    "Unsupported grouped ORDER BY item; expected a supported select "
                    "output name",
                    12,
                    14,
                )
            ],
        ),
        (
            "    select m = sum(label)\n",
            [
                (
                    "PIE-S2314",
                    "Aggregate function sum expects Int, Float, or Decimal field "
                    "argument, got Text",
                    8,
                    16,
                )
            ],
        ),
        (
            "    select m = max(qty + 1)\n",
            [
                (
                    "PIE-S2315",
                    "Aggregate function max requires a direct field argument; "
                    "expression arguments are not supported yet",
                    8,
                    16,
                )
            ],
        ),
        (
            "    select m = stddev(label)\n",
            [
                (
                    "PIE-S2314",
                    "Aggregate function stddev expects Int or Float field "
                    "argument, got Text",
                    8,
                    16,
                )
            ],
        ),
        # Lane F: `stddev` takes no `let` name, in a project as in a file.
        (
            "    let w = qty\n    select m = stddev(w)\n",
            [
                (
                    "PIE-S2315",
                    "Aggregate function stddev requires a direct field argument; "
                    "expression arguments are not supported yet",
                    9,
                    16,
                )
            ],
        ),
        # Nor do `variance`, `pvariance` and `pstdev`.
        (
            "    let w = qty\n    select m = pvariance(w)\n",
            [
                (
                    "PIE-S2315",
                    "Aggregate function pvariance requires a direct field argument; "
                    "expression arguments are not supported yet",
                    9,
                    16,
                )
            ],
        ),
        # A `quantile` fraction that reads a `let` name is reported at it.
        (
            "    let f = 0.9\n    select m = quantile(qty, f)\n",
            [("PIE-S2104", _QUANTILE_FRACTION, 9, 30)],
        ),
        (
            "    let f = 0.9\n    group by label\n    select:\n        label\n"
            "        m = quantile(qty, f + 0.0)\n",
            [("PIE-S2104", _QUANTILE_FRACTION, 12, 27)],
        ),
        (
            "    select m = max(count())\n",
            [("PIE-S2311", "Nested aggregate count() is not supported", 8, 20)],
        ),
        (
            "    group by qty\n    select:\n        qty\n        h = qty + 1\n",
            [
                (
                    "PIE-S2319",
                    "Grouped scalar projection expressions are not supported yet",
                    11,
                    13,
                )
            ],
        ),
        (
            "    group by label\n    select:\n        label\n        n = count()\n"
            "    having qty > 1\n",
            [
                (
                    "PIE-S2325",
                    "Having reference must use select output name, not input "
                    "field: qty",
                    12,
                    12,
                )
            ],
        ),
        (
            '    select s = string_agg(qty, ",", order by qty)\n',
            [
                (
                    "PIE-S2104",
                    "Invalid arguments for aggregate string_agg: expected two Text "
                    "arguments",
                    8,
                    16,
                )
            ],
        ),
        (
            "    group by label\n    select:\n        label\n",
            [
                (
                    "PIE-S2320",
                    "Grouped output without an aggregate is not supported yet",
                    8,
                    5,
                )
            ],
        ),
        (
            "    group by label\n    select:\n        label\n        n = count()\n"
            "    having count(qty) > 1\n",
            [
                (
                    "PIE-S2308",
                    "Aggregate count() is not allowed in having clause; use it only "
                    "as a direct aliased select projection",
                    12,
                    12,
                )
            ],
        ),
        (
            "    group by label\n    select:\n        label\n        n = count()\n"
            "    having n\n",
            [("PIE-S2202", "Expected Bool expression in having clause", 12, 12)],
        ),
        (
            "    group by label\n    select:\n        label\n        n = count()\n"
            '    having n > "x"\n',
            [
                (
                    "PIE-S2105",
                    "Invalid operands for operator >: expected comparable operands",
                    12,
                    12,
                )
            ],
        ),
        (
            # A selected window result is a grouped ORDER BY key; only the
            # other error is reported.
            "    group by label\n    select:\n        label\n        qty\n"
            "        n = count()\n        w = rank() window(order by n)\n"
            "    order by w\n",
            [("PIE-S2318", "Grouped projection is not a GROUP BY key: qty", 11, 9)],
        ),
        (
            "    group by label\n    select:\n        label\n        t = sum(nosuch)\n",
            [("PIE-S2102", "Unknown field: nosuch", 11, 17)],
        ),
        (
            "    select t = max(items.nosuch)\n",
            [("PIE-S2102", "Unknown field: items.nosuch", 8, 20)],
        ),
        (
            "    group by nosuch\n    select n = count()\n",
            [("PIE-S2102", "Unknown field: nosuch", 8, 14)],
        ),
        (
            "    select t = sum(id, None)\n",
            [
                (
                    "PIE-S2309",
                    "Aggregate function sum expects 1 arguments, got 2",
                    8,
                    16,
                )
            ],
        ),
        (
            # Only the unknown field; its operand errors are not reported.
            "    select t = avg(nosuch - label)\n",
            [("PIE-S2102", "Unknown field: nosuch", 8, 20)],
        ),
        (
            "    select t = sum(qty) + nosuch\n",
            [
                (
                    "PIE-S2310",
                    "Aggregate composition requires scalar calls or arithmetic over "
                    "direct aggregates, group keys and literals; invalid composition around sum(); select the sum() "
                    "under a name in one query, then compute with that name in "
                    "another that reads it with `from`",
                    8,
                    16,
                ),
                ("PIE-S2102", "Unknown field: nosuch", 8, 27),
            ],
        ),
        (
            "    group by label\n    select:\n        label\n        n = count()\n"
            "    limit -1\n",
            [("PIE-S2307", _BAD_LIMIT, 12, 11)],
        ),
        (
            "    select n = count()\n    limit 9223372036854775808\n",
            [("PIE-S2307", _BAD_LIMIT, 9, 11)],
        ),
        (
            "    group by label\n    select:\n        label\n        qty\n"
            "        n = count()\n    limit -1\n",
            [
                ("PIE-S2318", "Grouped projection is not a GROUP BY key: qty", 11, 9),
                ("PIE-S2307", _BAD_LIMIT, 13, 11),
            ],
        ),
        (
            # The relation reports its own error, not a PIE-S2333 beside it.
            "    group by label\n    select:\n        label\n        x = nosuch\n"
            "        n = count()\n",
            [("PIE-S2102", "Unknown field: nosuch", 11, 13)],
        ),
        (
            # A misspelled GROUP BY key that is also selected is reported
            # once, at the key.
            "    group by labl\n    select:\n        labl\n        n = count()\n",
            [("PIE-S2102", "Unknown field: labl", 8, 14)],
        ),
    ],
    ids=[
        "non_key",
        "mixed",
        "grouped_order",
        "argument_type",
        "argument_expression",
        "stddev_argument_type",
        "stddev_let_argument",
        "pvariance_let_argument",
        "quantile_let_fraction",
        "quantile_grouped_let_fraction_expression",
        "nested",
        "grouped_expression",
        "having_input_field",
        "string_agg_types",
        "no_aggregate",
        "having_aggregate",
        "having_not_bool",
        "having_operands",
        "window_order_key",
        "aggregate_unknown_field",
        "aggregate_qualified_unknown_field",
        "unknown_group_key",
        "aggregate_arity",
        "aggregate_unknown_operand",
        "aggregate_composition_unknown",
        "grouped_limit",
        "aggregate_limit_range",
        "grouped_error_and_limit",
        "grouped_select_unknown",
        "selected_unknown_group_key",
    ],
)
def test_project_check_reports_grouping_errors_without_joins_as_a_file_does(
    tmp_path, capsys, body, expected
):
    # A relation without JOIN inputs reports each aggregate and grouping error
    # at its call or item, as a single file does and as one with JOIN inputs
    # does; before, a bare PIE-S2333 at the query.
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(_GROUPING_HEAD + body)
    found = []
    for argv in (
        ["check", "--project", str(tmp_path), "--format", "json"],
        ["check", str(tmp_path / "main.pietto"), "--format", "json"],
    ):
        code = cli.main(argv)
        found.append(
            (
                code,
                [
                    (
                        d["code"],
                        d["message"],
                        d["location"]["line"],
                        d["location"]["column"],
                    )
                    for d in json.loads(capsys.readouterr().out)["diagnostics"]
                ],
            )
        )
    assert found == [(1 if expected else 0, expected)] * 2


def test_project_check_names_an_aggregate_field_argument_by_its_declared_type(
    tmp_path, capsys
):
    # A single file names the alias a field is declared with; the project
    # row holds the type it expands to, and the message keeps the alias.
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(
        "type Whatever = Any\ntype Blob = Bytes\nshape Order:\n"
        "    anything: Whatever\n    raw: Blob\n    plain: Json\n"
        'source orders: Order = postgres.table("orders")\n'
        "table counted:\n    from orders\n    select:\n"
        "        n = count(anything)\n        u = count_distinct(raw)\n"
        "        m = max(plain)\n"
    )
    found = []
    for argv in (
        ["check", "--project", str(tmp_path), "--format", "json"],
        ["check", str(tmp_path / "main.pietto"), "--format", "json"],
    ):
        assert cli.main(argv) == 1
        found.append(
            [
                (d["code"], d["message"].rpartition(", got ")[2])
                for d in json.loads(capsys.readouterr().out)["diagnostics"]
            ]
        )
    assert (
        found
        == [[("PIE-S2314", "Whatever"), ("PIE-S2314", "Blob"), ("PIE-S2314", "Json")]]
        * 2
    )


def _project_and_file_diagnostics(root, capsys, schema_version, body):
    from pietto import cli

    (root / "pietto.toml").write_text(
        f'schema_version = {schema_version}\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (root / "main.pietto").write_text(_GROUPING_HEAD + body)
    found = []
    for argv in (
        ["check", "--project", str(root), "--format", "json"],
        ["check", str(root / "main.pietto"), "--format", "json"],
    ):
        code = cli.main(argv)
        found.append(
            (
                code,
                [
                    (
                        d["code"],
                        d["message"],
                        d["location"]["line"],
                        d["location"]["column"],
                        d["suggestion"],
                    )
                    for d in json.loads(capsys.readouterr().out)["diagnostics"]
                ],
            )
        )
    return found


_CONDITIONAL = (
    "    select:\n        label\n"
    "        n = sum(1 for o in group if o.qty > 1)\n"
    '        s = sum(o.qty for o in group if o.label == "a" or o.id > 2)\n'
)


@pytest.mark.parametrize(
    "body",
    (
        "    group by label\n" + _CONDITIONAL + "    having n > 0\n    order by s\n",
        "    select:\n        n = sum(1 for o in group if o.qty > 1)\n"
        "        s = sum(o.qty for o in group if o.id > 2)\n",
    ),
    ids=("grouped", "no_group_by"),
)
def test_a_schema_version_2_project_checks_the_conditional_count_and_sum(
    tmp_path, capsys, body
):
    """As in a single file, a project admits the conditional count and sum of
    a group, grouped or with no GROUP BY."""
    assert _project_and_file_diagnostics(tmp_path, capsys, 2, body) == [(0, [])] * 2


def test_a_schema_version_1_project_has_no_generator(tmp_path, capsys):
    hint = "set schema_version = 2 to check it"
    message = (
        "sum(... for ...): a schema_version = 1 project has no generator in the "
        f"current syntax; {hint}"
    )
    assert _project_and_file_diagnostics(
        tmp_path, capsys, 1, "    group by label\n" + _CONDITIONAL
    ) == [
        (
            1,
            [
                ("PIE-S2334", message, 11, 13, hint),
                ("PIE-S2334", message, 12, 13, hint),
            ],
        ),
        (0, []),
    ]


@pytest.mark.parametrize(
    ("item", "expected"),
    (
        (
            "s = sum(o.label for o in group if o.qty > 1)",
            (
                "PIE-S2314",
                "Aggregate function sum of a generator adds an Int field of o, "
                "got Text",
                13,
                None,
            ),
        ),
        (
            "s = sum(1 for o in group if o.qty)",
            ("PIE-S2202", "Expected Bool expression in generator test", 37, None),
        ),
        (
            "s = sum(1 for o in group if o.nope)",
            ("PIE-S2102", "Unknown field: nope", 37, None),
        ),
        (
            "s = sum(1 for o in group if o.label > 1)",
            (
                "PIE-S2105",
                "Invalid operands for operator >: expected comparable operands",
                37,
                None,
            ),
        ),
        (
            "s = sum(o.qty for o in group if o.label == None)",
            (
                "PIE-S2105",
                "Invalid operands for operator ==: comparison with null is never "
                "true; write `is None` instead",
                41,
                None,
            ),
        ),
        (
            # The aggregate's own error is the item's only one.
            "s = sum(o.label for o in group if o.label > 1)",
            (
                "PIE-S2314",
                "Aggregate function sum of a generator adds an Int field of o, "
                "got Text",
                13,
                None,
            ),
        ),
        (
            "s = sum(1 for o in items if o.qty > 1)",
            (
                "PIE-S2334",
                "Generator over items in sum: items is the whole relation, not "
                "this group; for this group's rows write `for o in group`",
                28,
                "for this group's rows write `for o in group`",
            ),
        ),
        (
            "s = sum(1 for o in group if qty > 1)",
            (
                "PIE-S2334",
                "Generator reads qty outside its member; write `o.qty`",
                37,
                "write `o.qty`",
            ),
        ),
        (
            # In a group an unknown source is a misspelled `group`, never a
            # row's collected list.
            "s = sum(1 for o in grp if o.qty > 1)",
            (
                "PIE-S2301",
                "Unknown or unavailable generator source: grp; for this "
                "group's rows write `for o in group`",
                28,
                "for this group's rows write `for o in group`",
            ),
        ),
    ),
    ids=(
        "text_body",
        "int_test",
        "unknown_field",
        "test_operator",
        "test_none_comparison",
        "text_body_and_test_operator",
        "whole_relation",
        "bare_read",
        "unknown_source",
    ),
)
def test_a_project_refuses_a_generator_as_a_single_file_does(
    tmp_path, capsys, item, expected
):
    code, message, column, hint = expected
    body = f"    group by label\n    select:\n        label\n        {item}\n"
    assert (
        _project_and_file_diagnostics(tmp_path, capsys, 2, body)
        == [(1, [(code, message, 11, column, hint)])] * 2
    )


@pytest.mark.parametrize(
    ("items", "expected"),
    (
        (
            "        s = sum(1 for o in group if o.label > 1)\n        t = sum(label)\n"
            "        u = sum(o.qty for o in group if not o.label)\n",
            [("PIE-S2105", 11), ("PIE-S2314", 12), ("PIE-S2105", 13)],
        ),
        (
            # An aggregate's unknown field before the test, an aggregate's
            # own error after it.
            "        t = sum(nope)\n        s = sum(1 for o in group if o.label > 1)\n"
            "        u = sum(label)\n",
            [("PIE-S2102", 11), ("PIE-S2105", 12), ("PIE-S2314", 13)],
        ),
    ),
    ids=("tests_around_an_aggregate", "unknown_field_before_a_test"),
)
def test_a_project_reports_generator_test_errors_in_source_order(
    tmp_path, capsys, items, expected
):
    body = "    group by label\n    select:\n        label\n" + items
    project, single = _project_and_file_diagnostics(tmp_path, capsys, 2, body)
    assert project == single
    assert [(code, line) for code, _, line, _, _ in project[1]] == expected


_TEST_OPERATOR = (
    "PIE-S2105",
    "Invalid operands for operator >: expected comparable operands",
)


@pytest.mark.parametrize(
    ("body", "line"),
    (
        (
            "    let q2 = qty * 2\n    group by label\n    select:\n        label\n"
            "        m = sum(q2)\n        n = sum(1 for o in group if o.label > 1)\n",
            13,
        ),
        (
            "    let q2 = qty * 2\n    select:\n        m = sum(q2)\n"
            "        n = sum(1 for o in group if o.label > 1)\n",
            11,
        ),
        (
            "    let big = qty > 1\n    group by big\n    select:\n        k = count()\n"
            "        n = sum(1 for o in group if o.label > 1)\n",
            12,
        ),
    ),
    ids=("let_in_select", "let_without_group_by", "computed_let_key"),
)
def test_a_generator_test_error_is_reported_whatever_the_relation_reads(
    tmp_path, capsys, body, line
):
    """A relation that reads a let still reports its generator test's error at
    the test, not PIE-S2333; a single file reports it too."""
    expected = (*_TEST_OPERATOR, line, 37, None)
    project, single = _project_and_file_diagnostics(tmp_path, capsys, 2, body)
    assert project == (1, [expected])
    assert expected in single[1]
    valid = body.replace("o.label > 1", "o.qty > 1")
    assert _project_and_file_diagnostics(tmp_path, capsys, 2, valid)[0] == (0, [])


_LET_Q2 = "    let q2 = qty * 2\n"
_SUM_Q2 = "    group by label\n    select:\n        label\n        m = sum(q2)\n"
_REFUSED_W = "    group by label\n    select:\n        label\n        w = count()\n"
_FAILING_TEST = "        n = sum(1 for o in group if o.label > 1)\n"


@pytest.mark.parametrize(
    ("body", "codes"),
    (
        (_LET_Q2 + _SUM_Q2 + "        c = count(nope)\n", ["PIE-S2102"]),
        (
            _LET_Q2 + _SUM_Q2 + "        c = sum(nope)\n" + _FAILING_TEST,
            ["PIE-S2102", "PIE-S2105"],
        ),
        (
            _LET_Q2
            + _SUM_Q2
            + "        s = sum(o.nope for o in group if o.label > 1)\n",
            ["PIE-S2102", "PIE-S2105"],
        ),
        (_LET_Q2 + _SUM_Q2 + "        c = sum(label)\n", ["PIE-S2314"]),
        (
            _LET_Q2
            + "    select:\n        m = sum(q2)\n"
            + _FAILING_TEST
            + "    limit -1\n",
            ["PIE-S2105", "PIE-S2307"],
        ),
        (
            _LET_Q2 + "    group by nope\n    select:\n        m = sum(q2)\n",
            ["PIE-S2102"],
        ),
        (_LET_Q2 + _SUM_Q2 + "    order by nope\n", ["PIE-S2321"]),
        (_LET_Q2 + _SUM_Q2 + "    having nope > 1\n", ["PIE-S2324"]),
        # A computed or aliased `let` GROUP BY key is read as its value too.
        (
            "    let big = qty > 1\n    group by big\n    select:\n"
            "        k = count()\n        c = sum(nope)\n" + _FAILING_TEST,
            ["PIE-S2102", "PIE-S2105"],
        ),
        (
            "    let k = label\n    group by k\n    select:\n        m = count()\n"
            "    having nope > 1\n",
            ["PIE-S2324"],
        ),
        # Beside a let/projection name conflict, a read of the refused `let`
        # is not reported again; another `let` keeps its own type.
        ("    let w = qty\n" + _REFUSED_W + "        m = stddev(w)\n", ["PIE-S2329"]),
        (
            "    let w = qty\n    select:\n        w = count()\n"
            "        m = variance(w)\n",
            ["PIE-S2329"],
        ),
        (
            "    let w = qty\n" + _REFUSED_W + "        m = quantile(w, 0.5)\n",
            ["PIE-S2329"],
        ),
        (
            "    let w = qty + 1\n"
            + _REFUSED_W
            + "        m = count_distinct(w, id)\n",
            ["PIE-S2329"],
        ),
        (
            "    let k = qty\n    let w = id\n" + _REFUSED_W + "        m = sum(k)\n",
            ["PIE-S2329"],
        ),
        (
            "    let k = label\n    let w = id\n" + _REFUSED_W + "        m = sum(k)\n",
            ["PIE-S2329", "PIE-S2314"],
        ),
        # A `let` with an error of its own reports that error alone.
        (
            "    let v = nosuch\n    group by label\n    select:\n        label\n"
            "        m = stddev(v)\n",
            ["PIE-S2102"],
        ),
        # The relation's errors come in source order, with or without a `let`.
        (
            "    group by label\n    select:\n        label\n        t = sum(nope)\n"
            "        u = sum(label)\n",
            ["PIE-S2102", "PIE-S2314"],
        ),
        (
            _LET_Q2 + _SUM_Q2 + "        t = sum(nope)\n        u = sum(label)\n",
            ["PIE-S2102", "PIE-S2314"],
        ),
        # A `let` name of a type that `min` and `max` refuse is read as its
        # value, with or without GROUP BY.
        ("    let k = label\n    select:\n        m = max(k)\n", ["PIE-S2314"]),
        (
            "    let b = qty > 1\n    group by label\n    select:\n        label\n"
            "        m = min(b)\n",
            ["PIE-S2314"],
        ),
        (
            "    let k = lower(label)\n    select:\n        m = max(k)\n",
            ["PIE-S2314"],
        ),
        # A refused aggregate in `round` is the error, with no PIE-S2104.
        (
            "    group by label\n    select:\n        label\n"
            "        m = round(avg(label), 2)\n",
            ["PIE-S2314"],
        ),
        (
            "    group by label\n    select:\n        label\n"
            "        m = round(avg(qty), 2) if True else 0\n",
            ["PIE-S2310"],
        ),
        ("    where round(avg(qty), 2) > 1\n    select:\n        id\n", ["PIE-S2308"]),
        # A `let` name in an aggregate's expression argument is read as its
        # value, as in a single file (before: the bare PIE-S2333).
        (
            "    let k = label\n"
            + _REFUSED_W.replace("w = count()", "m = count(k + 1)"),
            ["PIE-S2315"],
        ),
        (
            _LET_Q2
            + _REFUSED_W.replace("w = count()", "m = sum(q2 + 1)")
            + "        c = sum(nope)\n",
            ["PIE-S2102"],
        ),
        (_LET_Q2 + _REFUSED_W.replace("w = count()", "m = min(q2 + 1)"), ["PIE-S2315"]),
        # A grouped `let` that renames the key's field, selected or projected,
        # which a file reads as that key (H3 (4)).
        (
            "    let k = qty\n    group by k\n    select:\n        k\n"
            "        m = count()\n        c = sum(nope)\n",
            ["PIE-S2102"],
        ),
        (
            "    let k = qty\n    group by qty\n    select:\n        x = k\n"
            "        m = count()\n        c = sum(nope)\n",
            ["PIE-S2102"],
        ),
    ),
    ids=(
        "count_unknown_field",
        "sum_unknown_field_beside_a_test",
        "generator_unknown_member",
        "sum_of_text",
        "limit_without_group_by",
        "group_key_unknown_field",
        "grouped_order_key",
        "having_unknown_output",
        "computed_let_key",
        "aliased_let_key",
        "stddev_of_a_refused_let",
        "variance_of_a_refused_let",
        "quantile_of_a_refused_let",
        "count_distinct_of_a_refused_let",
        "sum_beside_a_refused_let",
        "sum_of_text_beside_a_refused_let",
        "stddev_of_a_failing_let",
        "source_order",
        "source_order_beside_a_let",
        "max_of_a_text_let",
        "min_of_a_bool_let",
        "max_of_a_computed_text_let",
        "round_of_a_refused_argument",
        "round_of_a_refused_composition",
        "round_in_where",
        "expression_argument",
        "expression_argument_beside_an_error",
        "min_expression_argument",
        "selected_let_key",
        "projected_let_of_a_field_key",
    ),
)
def test_a_relation_with_aggregates_reports_what_a_file_does(
    tmp_path, capsys, body, codes
):
    """A relation with aggregates, also one that reads a `let` name, reports
    the single file's diagnostics in its order, not the bare PIE-S2333."""
    project, single = _project_and_file_diagnostics(tmp_path, capsys, 2, body)
    assert project == single
    assert [row[0] for row in project[1]] == codes


_BY_LABEL = "    group by label\n    select:\n        label\n"
_NOPE = "        c = sum(nope)\n"


@pytest.mark.parametrize(
    "body",
    (
        # A `let` name in `max`, which a project admits and a file refuses.
        _LET_Q2 + _BY_LABEL + "        m = max(q2)\n" + _NOPE,
        # A query parameter read through a `let` GROUP BY key.
        "    select:\n        id\nquery p(lim: Int):\n    from items\n"
        "    let big = qty > lim\n    group by big\n    select:\n"
        "        m = count()\n" + _NOPE,
        # A grouped `let` name selected or projected that is no key, which a
        # file refuses (PIE-S2329, PIE-S2102).
        "    let k = qty\n    group by label\n    select:\n        k\n"
        "        m = count()\n" + _NOPE,
        "    let k = qty\n    group by label\n    select:\n        x = k\n"
        "        m = count()\n" + _NOPE,
    ),
    ids=(
        "max_beside_an_error",
        "parameter_through_a_let_key",
        "selected_non_key_let",
        "projected_non_key_let",
    ),
)
def test_a_let_read_a_file_checks_otherwise_keeps_the_bare_fallback(
    tmp_path, capsys, body
):
    """A relation that reads a `let` name where a single file does not read
    it as its value reports the bare PIE-S2333 alone."""
    project, _ = _project_and_file_diagnostics(tmp_path, capsys, 2, body)
    assert [row[0] for row in project[1]] == ["PIE-S2333"]


@pytest.mark.parametrize("schema_version", (1, 2))
@pytest.mark.parametrize(
    ("body", "codes"),
    (
        ("    select:\n        m = round(nosuch, 2)\n", ["PIE-S2102"]),
        (
            "    let bad = nosuch + 1\n    select:\n        m = round(bad, 2)\n",
            ["PIE-S2102"],
        ),
        (_BY_LABEL + "        m = round(sum(nosuch), 2)\n", ["PIE-S2102"]),
        # A value of unknown type with no error of its own keeps PIE-S2104.
        ("    select:\n        m = round(None, 2)\n", ["PIE-S2104"]),
        ("    let n = None\n    select:\n        m = round(n, 2)\n", ["PIE-S2104"]),
    ),
    ids=(
        "unknown_name",
        "let_with_an_error",
        "aggregate_of_an_unknown_name",
        "null",
        "let_of_null",
    ),
)
def test_round_of_a_missing_name_reports_its_error_alone(
    tmp_path, capsys, schema_version, body, codes
):
    """`round` adds no bare PIE-S2104 to a name that is no field, directly,
    through a `let` with an error of its own or in an aggregate, as in a
    single file."""
    project, single = _project_and_file_diagnostics(
        tmp_path, capsys, schema_version, body
    )
    assert project == single
    assert [row[0] for row in project[1]] == codes


def test_a_generator_test_error_is_reported_beside_a_parameter(tmp_path, capsys):
    """A query parameter read in HAVING, which a single file has not, leaves the
    test's own error to the project."""
    from pietto import cli

    body = (
        "query q(lim: Int):\n    from items\n    group by label\n    select:\n"
        "        label\n        n = sum(1 for o in group if o.label > 1)\n"
        "    having n > lim\n"
    )
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    for test, expected in (
        ("o.label > 1", (1, [(*_TEST_OPERATOR, 11, 37)])),
        ("o.qty > 1", (0, [])),
    ):
        (tmp_path / "main.pietto").write_text(
            _GROUPING_HEAD.partition("query q:\n")[0]
            + body.replace("o.label > 1", test)
        )
        code = cli.main(["check", "--project", str(tmp_path), "--format", "json"])
        found = [
            (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
            for d in json.loads(capsys.readouterr().out)["diagnostics"]
        ]
        assert (code, found) == expected


def test_a_project_refuses_a_generator_over_join_rows_with_a_hint(tmp_path, capsys):
    hint = "join in one query, then group it in another that reads it with `from`"
    body = (
        "    let other = items\n    inner join other on other.id == items.id\n"
        "    group by items.label\n    select:\n        label = items.label\n"
        "        n = sum(1 for o in group if o.qty > 1)\n"
    )
    assert (
        _project_and_file_diagnostics(tmp_path, capsys, 2, body)
        == [
            (
                1,
                [
                    (
                        "PIE-S2334",
                        "sum(... for o in group ...) over JOIN rows is not available "
                        f"yet; {hint}",
                        13,
                        13,
                        hint,
                    )
                ],
            )
        ]
        * 2
    )


_BEFORE_GROUPS = (
    "a group's rows exist only after `group by`; test a row's own fields directly"
)


@pytest.mark.parametrize(
    ("body", "expected", "hint"),
    (
        (
            "    where any(o.qty > 1 for o in group)\n    select id\n",
            ("PIE-S2301", "Unknown relation: group", 8, 11),
            _BEFORE_GROUPS,
        ),
        (
            "    group by label\n    select label, n = count()\n"
            "    having any(o.qty > 1 for o in group)\n",
            ("PIE-S2334", "ANY is not supported in this context", 10, 12),
            "select `has_paid = any(o.paid for o in group)` and read `has_paid` in "
            "`having` or `order by`",
        ),
        (
            "    group by label\n    select label, n = count()\n"
            "    order by all(o.qty > 1 for o in group)\n",
            (
                "PIE-S2308",
                "Aggregate all() is not allowed in order by; use it only as a direct "
                "aliased select projection; select `all_paid = all(o.paid for o in "
                "group)` and read `all_paid` in `having` or `order by`",
                10,
                14,
            ),
            "select `all_paid = all(o.paid for o in group)` and read `all_paid` in "
            "`having` or `order by`",
        ),
        (
            "    select id\n    qualify any(o.qty > 1 for o in group)\n",
            ("PIE-S2334", "ANY is not supported in this context", 9, 13),
            None,
        ),
    ),
    ids=("where", "having", "order_by_all", "qualify"),
)
def test_a_project_any_over_group_outside_a_select_item_says_where_it_goes(
    tmp_path, capsys, body, expected, hint
):
    """A project keeps its own text and span and, as a single file, says that
    a group exists only after GROUP BY, or that a later clause reads the
    selected test."""
    project, single_file = _project_and_file_diagnostics(tmp_path, capsys, 2, body)
    assert project == (1, [(*expected, hint)])
    assert [item[-1] for item in single_file[1]] == [hint]


_GROUP_TESTS = (
    "    select:\n        label\n"
    "        a = all(o.qty > 1 for o in group)\n"
    '        b = any(o.label == "a" or o.id > 2 for o in group)\n'
)


@pytest.mark.parametrize(
    "body",
    (
        "    group by label\n" + _GROUP_TESTS + "    having a or b\n    order by b\n",
        "    select:\n        a = all(o.qty > 1 for o in group)\n"
        "        b = any(o.id > 2 for o in group)\n",
    ),
    ids=("grouped", "no_group_by"),
)
def test_a_schema_version_2_project_checks_the_test_of_a_group(tmp_path, capsys, body):
    assert _project_and_file_diagnostics(tmp_path, capsys, 2, body) == [(0, [])] * 2


def test_a_schema_version_1_project_has_no_test_of_a_group(tmp_path, capsys):
    hint = "set schema_version = 2 to check it"
    assert _project_and_file_diagnostics(
        tmp_path, capsys, 1, "    group by label\n" + _GROUP_TESTS
    ) == [
        (
            1,
            [
                (
                    "PIE-S2334",
                    f"{name}(... for ...): a schema_version = 1 project has no "
                    f"generator in the current syntax; {hint}",
                    line,
                    13,
                    hint,
                )
                for name, line in (("all", 11), ("any", 12))
            ],
        ),
        (0, []),
    ]


@pytest.mark.parametrize(
    ("item", "expected"),
    (
        (
            "a = all(o.qty for o in group)",
            (
                "PIE-S2202",
                "Expected Bool expression in ALL predicate",
                17,
                "write the body as a test, such as `o.qty > 0`",
            ),
        ),
        (
            "a = any(o.label for o in group)",
            (
                "PIE-S2202",
                "Expected Bool expression in ANY predicate",
                17,
                "write the body as a test, such as a comparison",
            ),
        ),
        (
            "a = all(o.qty > 1 for o in group if o.id > 2)",
            (
                "PIE-S2334",
                "all takes its test in the body; count the exceptions: `n = sum(1 "
                "for o in group if q and not p)`, then `having n == 0`",
                13,
                "count the exceptions: `n = sum(1 for o in group if q and not p)`, "
                "then `having n == 0`",
            ),
        ),
        (
            "a = all(o.qty > 1 for o in items)",
            (
                "PIE-S2334",
                "Generator over items in all: items is the whole relation, not this "
                "group; for this group's rows write `for o in group`; all over a "
                "whole relation is not available",
                36,
                "for this group's rows write `for o in group`; all over a whole "
                "relation is not available",
            ),
        ),
        (
            "a = any(qty > 1 for o in group)",
            (
                "PIE-S2334",
                "Generator reads qty outside its member; write `o.qty`",
                17,
                "write `o.qty`",
            ),
        ),
    ),
    ids=("all_int", "any_text", "all_if", "whole_relation", "bare_read"),
)
def test_a_project_refuses_a_test_of_a_group_as_a_single_file_does(
    tmp_path, capsys, item, expected
):
    code, message, column, hint = expected
    body = f"    group by label\n    select:\n        label\n        {item}\n"
    assert (
        _project_and_file_diagnostics(tmp_path, capsys, 2, body)
        == [(1, [(code, message, 11, column, hint)])] * 2
    )


def test_a_project_refuses_a_test_of_a_group_over_a_let_named_group(tmp_path, capsys):
    hint = "rename the let group to read this group's rows"
    body = (
        "    let group = items\n    group by label\n    select:\n        label\n"
        "        b = any(o.qty > 1 for o in group)\n"
    )
    assert (
        _project_and_file_diagnostics(tmp_path, capsys, 2, body)
        == [
            (
                1,
                [
                    (
                        "PIE-S2334",
                        "Generator over group in any: group is the let group, not "
                        f"this group; {hint}",
                        12,
                        36,
                        hint,
                    )
                ],
            )
        ]
        * 2
    )


@pytest.mark.parametrize(
    "lets",
    (
        "    let k = id + 1\n    group by k\n",
        "    let k = qty * 2\n    group by label\n",
    ),
    ids=("computed_key", "row_let"),
)
def test_a_generator_test_reads_no_let(tmp_path, capsys, lets):
    """An aggregate argument reads a let only as the whole argument, a computed
    GROUP BY key included, and `o.k` is no member field: the hint writes the
    let's expression over member fields, which is admitted."""
    hint = "write the let's expression over fields of o, such as `o.f`"
    body = "    select:\n        n = sum(1 for o in group if k > 2)\n"
    assert (
        _project_and_file_diagnostics(tmp_path, capsys, 2, lets + body)
        == [
            (
                1,
                [
                    (
                        "PIE-S2334",
                        f"Generator reads the let k outside its member; {hint}",
                        11,
                        37,
                        hint,
                    )
                ],
            )
        ]
        * 2
    )
    written = "    select:\n        n = sum(1 for o in group if o.id + 1 > 2)\n"
    assert _project_and_file_diagnostics(
        tmp_path, capsys, 2, "    let k = id + 1\n    group by k\n" + written
    )[0] == (0, [])
