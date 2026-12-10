from __future__ import annotations

from unittest.mock import ANY
from dataclasses import fields, replace
import inspect
from itertools import permutations
import json
from pathlib import Path
from typing import cast

import pytest
from types import SimpleNamespace
from typing import Any

from _pietto_cli_public import run
from _pietto_semantic_check import check
import pietto._project.check as project_check
import pietto._project.module_semantic_fact_preservation as preservation
from pietto._project.let_scope_facts import ProjectLetScopeFactsStatus
from pietto._project.model import (
    ProjectParseCheckResult,
    ProjectRelationRowSchemaReason,
    ProjectRelationRowSchemaStatus,
    ProjectRowFieldNullability,
    ProjectRowResultRole,
    ProjectSemanticResult,
    build_empty_project_semantic_result,
)
from pietto._project.project_completed_semantics import (
    build_project_completed_semantic_result,
)
from pietto._project.window_semantics import (
    WindowDependencyRole,
    deduplicate_window_dependency_edges,
)
from pietto.ast_nodes import (
    DottedNameExpr,
    GroupByItem,
    NameExpr,
    QueryDef,
    SelectItem,
    SourceDef,
    WindowExpr,
)
from pietto.errors import Diagnostic, Severity, SourceLocation
from pietto.parser_api import parse_source
from pietto.semantic.capability_facts import (
    CapabilityDomain,
    CapabilityKey,
)
from pietto.semantic.capability_lookup import (
    Absent,
    Conflict,
    Found,
    Unknown,
    lookup_capability,
)
from pietto.semantic.window_semantics import (
    RankingAdvancePolicy,
    WindowExpressionAnalysis,
    WindowExpressionUnsupported,
)


def _configured_project(
    root: Path,
    sources: dict[str, str],
    *,
    schema_version: int = 2,
) -> Path:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        f'schema_version = {schema_version}\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    for relative, source in sources.items():
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding="utf-8")
    return root


def _semantic_project(
    root: Path,
    sources: dict[str, str],
    *,
    schema_version: int = 2,
) -> tuple[ProjectParseCheckResult, ProjectSemanticResult]:
    parse_result = project_check.check_project_parse_only(
        _configured_project(root, sources, schema_version=schema_version)
    )
    assert parse_result.ok
    return parse_result, build_empty_project_semantic_result(parse_result)


def _assert_duplicate_let_refusal(
    root: Path,
    source: str,
    names: tuple[str, ...],
    duplicate_ordinals: tuple[int, ...],
) -> None:
    authored = parse_source(source, path="main.pietto")
    assert authored.ast is not None and authored.diagnostics == ()
    (authored_query,) = tuple(
        item
        for item in authored.ast.definitions
        if isinstance(item, QueryDef) and item.name == "result"
    )
    declarations = authored_query.naming_declarations
    assert tuple(item.name for item in declarations) == names
    parsed = project_check.check_project_parse_only(
        _configured_project(root, {"main.pietto": source})
    )
    assert not parsed.ok and parsed.errors == ()
    assert parsed.diagnostics == tuple(
        Diagnostic(
            code="PIE-S2604",
            severity=Severity.ERROR,
            message=f"Duplicate query local name: {names[ordinal]}",
            location=SourceLocation(
                path="main.pietto",
                line=declarations[ordinal].span.line,
                column=declarations[ordinal].span.column,
                end_line=declarations[ordinal].span.end_line,
                end_column=declarations[ordinal].span.end_column,
            ),
        )
        for ordinal in duplicate_ordinals
    )
    (parsed_input,) = parsed.parsed_inputs
    (module,) = parsed.modules
    assert module.parsed_input is parsed_input
    (normalized_query,) = tuple(
        item
        for item in parsed_input.script.definitions
        if isinstance(item, QueryDef) and item.name == "result"
    )
    assert normalized_query.naming_declarations == ()
    assert normalized_query.let_clause is not None
    bindings = normalized_query.let_clause.bindings
    assert tuple((item.name, item.expression, item.span) for item in bindings) == tuple(
        (item.name, item.expression, item.span) for item in declarations
    )
    assert len({id(item) for item in bindings}) == len(bindings)
    refused = build_empty_project_semantic_result(parsed)
    assert refused.modules is parsed.modules
    assert refused.model is None
    assert refused.module_catalogs is None
    assert refused.module_relation_resolutions is None
    assert refused.module_semantic_facts is None


def _fact_set(
    semantic: ProjectSemanticResult,
) -> preservation.ProjectModuleSemanticFactSet:
    facts = semantic.module_semantic_facts
    assert facts is not None
    return facts


def _relation(
    semantic: ProjectSemanticResult,
    module_path: str,
    name: str,
) -> preservation.ProjectModuleRelationSemanticFacts:
    matches = tuple(
        fact
        for environment in _fact_set(semantic).environments
        for fact in environment.relation_facts
        if fact.owner.identity.module_path == module_path
        and fact.owner.identity.declared_name == name
    )
    assert len(matches) == 1
    return matches[0]


def _replace_relation_in_final_semantic(
    semantic: ProjectSemanticResult,
    original: preservation.ProjectModuleRelationSemanticFacts,
    replacement: preservation.ProjectModuleRelationSemanticFacts,
) -> ProjectSemanticResult:
    facts = _fact_set(semantic)
    environments = tuple(
        replace(
            environment,
            relation_facts=tuple(
                replacement if fact is original else fact
                for fact in environment.relation_facts
            ),
        )
        if any(fact is original for fact in environment.relation_facts)
        else environment
        for environment in facts.environments
    )
    replaced_facts = replace(facts, environments=environments)
    return replace(semantic, module_semantic_facts=replaced_facts)


def _replace_window_in_final_semantic(
    semantic: ProjectSemanticResult,
    relation: preservation.ProjectModuleRelationSemanticFacts,
    original: preservation.ProjectModuleWindowOutputFact,
    replacement: preservation.ProjectModuleWindowOutputFact,
) -> ProjectSemanticResult:
    replaced_relation = replace(
        relation,
        window_outputs=tuple(
            replacement if output is original else output
            for output in relation.window_outputs
        ),
    )
    return _replace_relation_in_final_semantic(
        semantic,
        relation,
        replaced_relation,
    )


def _prefix() -> str:
    return (
        "shape Row:\n"
        "    id: Int\n"
        "    amount: Int\n"
        "    category: Text | None\n"
        'source rows: Row = postgres.table("rows")\n'
    )


def _query(body: str) -> str:
    return _prefix() + "query result:\n    from rows\n" + body


def _checked(root: Path, sources: dict[str, str]) -> SimpleNamespace:
    """`check --project --format json` of the project `sources`, read by
    attribute: `.diagnostics` (each `.code`, `.message`, `.location`)."""
    result = run(
        "check", "--project", _configured_project(root, sources), "--format", "json"
    )
    assert result.err == b"" and result.code in (0, 1), result
    return json.loads(result.out, object_hook=lambda item: SimpleNamespace(**item))


def _type(value: dict[str, Any]) -> str:
    if value["kind"] == "collection":
        return (
            "["
            + ", ".join(
                f"{item['name']}: {_type(item['type'])} {item['nullability']}"
                for item in value["element"]
            )
            + "]"
        )
    if value["kind"] == "builtin":
        return value["name"]
    return f"{value['kind']} {value.get('module')}:{value['name']}"


def _public(
    root: Path, sources: dict[str, str], *, schema_version: int = 2
) -> tuple[int, list[tuple[Any, ...]], list[tuple[Any, ...]] | None]:
    """The public view of the project `sources`: `check --project` exit and
    diagnostics (path, line, column, code, message), and `explain --project`
    relations (module, kind, name, columns as (name, type, nullability)), or
    None where explain refuses."""
    _configured_project(root, sources, schema_version=schema_version)
    checked = run("check", "--project", root, "--format", "json")
    assert checked.err == b"", checked
    diagnostics = [
        (
            item["location"]["path"],
            item["location"]["line"],
            item["location"]["column"],
            item["code"],
            item["message"],
        )
        for item in checked.json["diagnostics"]
    ]
    relations = run("explain", "--project", root, "--format", "json").json.get(
        "relations"
    )
    if relations is not None:
        relations = [
            (
                relation["module"],
                relation["kind"],
                relation["name"],
                [
                    (column["name"], _type(column["type"]), column["nullability"])
                    for column in relation["columns"]
                ],
            )
            for relation in relations
        ]
    return checked.code, diagnostics, relations


def _unavailable_candidate_body(
    expressions: tuple[str, ...],
    *,
    relation_qualifier: str,
    distinct_names: bool = False,
) -> str:
    names = tuple(
        f"key_{ordinal}" if distinct_names and ordinal else "key"
        for ordinal in range(len(expressions))
    )
    lines = [
        f"    let {name} = {expression}"
        for name, expression in zip(names, expressions, strict=True)
    ]
    lines.extend(
        (
            f"    let qualified_key = {relation_qualifier}.id",
            "    let wrong_qualified_key = other.id",
        )
    )
    lines.extend(
        (
            "    group by:",
            "        id",
            "    select:",
            "        projected = key",
            f"        qualified_projected = {relation_qualifier}.id",
            "        wrong_qualified_projected = other.id",
        )
    )
    if distinct_names:
        lines.extend(
            f"        projected_{ordinal} = {name}"
            for ordinal, name in enumerate(names[1:], start=1)
        )
    lines.extend(f"        total = sum({expression})" for expression in expressions)
    lines.extend(
        (
            "    having:",
            "        total > 0",
            "    order by:",
            "        total",
        )
    )
    return "\n".join(lines) + "\n"


def _assert_unavailable_candidate_matrix(
    tmp_path: Path,
    *,
    source_head: str,
    relation_status: ProjectRelationRowSchemaStatus,
    relation_reason: ProjectRelationRowSchemaReason,
    bucket_status: preservation.ProjectModuleCandidateBucketStatus,
    relation_qualifier: str,
    expect_issues: bool = False,
) -> None:
    expression_orders = (
        (),
        ("id",),
        ("id", "amount"),
        *tuple(permutations(("id", "amount", "id + amount"))),
    )
    for case_ordinal, expressions in enumerate(expression_orders):
        if len(expressions) > 1:
            _assert_duplicate_let_refusal(
                tmp_path / f"rejected-{case_ordinal}",
                source_head
                + _unavailable_candidate_body(
                    expressions,
                    relation_qualifier=relation_qualifier,
                ),
                (*("key" for _ in expressions), "qualified_key", "wrong_qualified_key"),
                tuple(range(1, len(expressions))),
            )
        _, semantic = _semantic_project(
            tmp_path / f"case-{case_ordinal}",
            {
                "main.pietto": source_head
                + _unavailable_candidate_body(
                    expressions,
                    relation_qualifier=relation_qualifier,
                    distinct_names=True,
                )
            },
        )
        relation = _relation(semantic, "main.pietto", "result")
        definition = cast(QueryDef, relation.owner.definition)
        expected_lets = (
            ()
            if definition.let_clause is None
            else tuple(
                binding
                for binding in definition.let_clause.bindings
                if binding.name == "key"
            )
        )
        expected_outputs = tuple(
            item for item in definition.select_items if item.alias == "total"
        )
        projected = next(
            item for item in relation.select_facts if item.output_name == "projected"
        )
        assert relation.state.status is relation_status
        assert relation.state.reason is relation_reason
        assert relation.aggregate_result_facts == ()
        assert all(item.aggregate_result_fact is None for item in relation.select_facts)
        assert len(projected.references) == 1
        assert projected.references[0].let_candidates == expected_lets
        assert projected.references[0].status is bucket_status
        assert tuple(fact.binding.name for fact in relation.let_bindings) == (
            *(
                "key" if ordinal == 0 else f"key_{ordinal}"
                for ordinal in range(len(expressions))
            ),
            "qualified_key",
            "wrong_qualified_key",
        )
        for ordinal, expression in enumerate(expressions):
            binding = relation.let_bindings[ordinal]
            assert binding.binding_ordinal == ordinal
            assert tuple(
                reference.local_name for reference in binding.references
            ) == tuple(expression.split(" + "))
            assert all(
                reference.status is bucket_status for reference in binding.references
            )
            output_name = "projected" if ordinal == 0 else f"projected_{ordinal}"
            selected = next(
                item
                for item in relation.select_facts
                if item.output_name == output_name
            )
            assert len(selected.references) == 1
            assert selected.references[0].let_candidates == (binding.binding,)
            assert selected.references[0].let_candidates[0] is binding.binding
            assert selected.references[0].status is bucket_status
        qualified_references = (
            next(
                fact
                for fact in relation.let_bindings
                if fact.binding.name == "qualified_key"
            ).references[0],
            next(
                fact
                for fact in relation.let_bindings
                if fact.binding.name == "wrong_qualified_key"
            ).references[0],
            next(
                fact
                for fact in relation.select_facts
                if fact.output_name == "qualified_projected"
            ).references[0],
            next(
                fact
                for fact in relation.select_facts
                if fact.output_name == "wrong_qualified_projected"
            ).references[0],
        )
        assert tuple(reference.role for reference in qualified_references) == (
            preservation.ProjectModuleFactOccurrenceRole.LET_VALUE,
            preservation.ProjectModuleFactOccurrenceRole.LET_VALUE,
            preservation.ProjectModuleFactOccurrenceRole.SELECT_VALUE,
            preservation.ProjectModuleFactOccurrenceRole.SELECT_VALUE,
        )
        for reference in qualified_references:
            assert type(reference.expression) is DottedNameExpr
            assert reference.input_field is None
            assert reference.let_candidates == ()
            assert reference.selected_output_candidates == ()
            assert reference.status is bucket_status
        dependencies = {fact.role: fact for fact in relation.clause_dependencies}
        group_key = dependencies[preservation.ProjectModuleFactOccurrenceRole.GROUP_KEY]
        satisfying = dependencies[
            preservation.ProjectModuleFactOccurrenceRole.SATISFYING
        ]
        grouped_order = dependencies[
            preservation.ProjectModuleFactOccurrenceRole.GROUPED_ORDER
        ]
        assert group_key.status is bucket_status
        assert group_key.target_occurrences == ()
        for dependency in (satisfying, grouped_order):
            assert dependency.status is bucket_status
            assert dependency.target_occurrences == expected_outputs
            assert dependency.target_fields == ()
            assert dependency.aggregate_result_facts == ()
        if relation_status is ProjectRelationRowSchemaStatus.UNKNOWN:
            assert relation.state.schema is not None
            assert relation.state.schema.fields == {}
        else:
            assert relation.state.schema is None
        if expect_issues:
            assert _fact_set(semantic).issues


def _window_call(identity: str) -> str:
    if identity in {
        "row_number",
        "rank",
        "dense_rank",
        "percent_rank",
        "cume_dist",
    }:
        return f"{identity}()"
    if identity == "ntile":
        return "ntile(4)"
    if identity == "lag":
        return "lag(amount, 2, amount)"
    if identity in {"first_value", "last_value"}:
        return f"{identity}(amount)"
    if identity == "nth_value":
        return "nth_value(amount, 2)"
    return "lead(amount, 0, amount)"


def _window_lines(identities: tuple[str, ...]) -> str:
    lines = ["    select:", "        id"]
    for position, identity in enumerate(identities):
        lines.append(
            f"        w{position} = {_window_call(identity)} window(partition by category order by id desc)"
        )
    return "\n".join(lines) + "\n"


def test_private_preservation_carriers_fields_enums_and_privacy_are_exact() -> None:
    assert preservation.__all__ == ()
    assert tuple(preservation.ProjectModuleFactOccurrenceRole) == (
        preservation.ProjectModuleFactOccurrenceRole.RELATION_INPUT,
        preservation.ProjectModuleFactOccurrenceRole.LET_VALUE,
        preservation.ProjectModuleFactOccurrenceRole.SELECT_VALUE,
        preservation.ProjectModuleFactOccurrenceRole.GROUP_KEY,
        preservation.ProjectModuleFactOccurrenceRole.SATISFYING,
        preservation.ProjectModuleFactOccurrenceRole.GROUPED_ORDER,
        preservation.ProjectModuleFactOccurrenceRole.WINDOW_PARTITION,
        preservation.ProjectModuleFactOccurrenceRole.WINDOW_ORDER,
        preservation.ProjectModuleFactOccurrenceRole.WINDOW_ARGUMENT,
        preservation.ProjectModuleFactOccurrenceRole.WINDOW_DEFAULT,
    )
    assert tuple(preservation.ProjectModuleCandidateBucketStatus) == (
        preservation.ProjectModuleCandidateBucketStatus.CONCRETE,
        preservation.ProjectModuleCandidateBucketStatus.UNKNOWN,
        preservation.ProjectModuleCandidateBucketStatus.DEFERRED,
        preservation.ProjectModuleCandidateBucketStatus.BLOCKED,
        preservation.ProjectModuleCandidateBucketStatus.ABSENT,
        preservation.ProjectModuleCandidateBucketStatus.AMBIGUOUS,
    )
    expected = {
        preservation.ProjectModuleWindowSignatureFact: (
            "identity",
            "signature",
            "result_formulas",
        ),
        preservation.ProjectModuleExpressionReferenceFact: (
            "owner",
            "role",
            "container_ordinal",
            "dependency_ordinal",
            "expression",
            "local_name",
            "input_field",
            "let_candidates",
            "selected_output_candidates",
            "status",
        ),
        preservation.ProjectModuleLetBindingFact: (
            "owner",
            "binding_ordinal",
            "binding",
            "scope_facts",
            "value_type",
            "references",
        ),
        preservation.ProjectModuleSelectFact: (
            "owner",
            "selected_output_ordinal",
            "item",
            "output_name",
            "expression_schema",
            "field",
            "aggregate_result_fact",
            "references",
        ),
        preservation.ProjectModuleWindowOutputFact: (
            "owner",
            "selected_output_ordinal",
            "item",
            "output_name",
            "signature_fact",
            "analysis",
            "project_fact",
            "retained_project_fact",
            "diagnostics",
            "status",
            "reason",
        ),
    }
    for carrier, names in expected.items():
        assert tuple(item.name for item in fields(carrier)) == names
        assert "__dict__" not in carrier.__slots__
        assert all(
            parameter.kind is inspect.Parameter.KEYWORD_ONLY
            for parameter in inspect.signature(carrier).parameters.values()
        )


def test_capability_family_inventory_counts_order_and_exact_raw_facts_are_preserved() -> (
    None
):
    capabilities = preservation._capability_inventory()
    second_inventory = preservation._capability_inventory()
    assert capabilities.window_signatures is second_inventory.window_signatures
    assert (
        capabilities.window_signatures is preservation._CANONICAL_WINDOW_SIGNATURE_FACTS
    )
    families = (
        capabilities.inventory_facts,
        capabilities.signature_facts,
        capabilities.aggregate_facts,
        capabilities.window_facts,
        capabilities.context_facts,
    )
    assert all(families)
    for facts in families:
        assert len(facts) == len(set(facts))
    for field_name in (
        "inventory_facts",
        "signature_facts",
        "aggregate_facts",
        "window_facts",
        "context_facts",
    ):
        with pytest.raises(ValueError, match="exact canonical tuple"):
            replace(capabilities, **{field_name: ()})
    signatures = capabilities.window_signatures
    invalid_signature_snapshots = (
        (),
        signatures[:-1],
        (*signatures, signatures[0]),
        tuple(reversed(signatures)),
        tuple(replace(signature) for signature in signatures),
    )
    for invalid in invalid_signature_snapshots:
        with pytest.raises(ValueError, match="exact canonical tuple"):
            replace(capabilities, window_signatures=invalid)


def test_capability_lookup_preserves_found_absent_unknown_conflict_and_duplicate_folding() -> (
    None
):
    capabilities = preservation._capability_inventory()
    found_key = capabilities.inventory_facts[0].key
    found = capabilities.lookup(found_key)
    assert isinstance(found, Found)
    assert found.fact is capabilities.inventory_facts[0]
    inputs = preservation.canonical_capability_provider_inputs(found_key)
    assert lookup_capability(
        found_key,
        (*inputs.facts, found.fact),
        domain_complete=inputs.domain_complete,
        unknown_reason=inputs.unknown_reason,
    ) == Found(found.fact)
    absent_key = CapabilityKey(
        CapabilityDomain.LOGICAL_TYPE,
        subject="FutureScalar",
        operation="catalog_membership",
        context="builtin_registry",
    )
    absent = capabilities.lookup(absent_key)
    assert isinstance(absent, Absent)
    unknown_key = CapabilityKey(
        CapabilityDomain.CONVERSION,
        subject="Int",
        operation="to",
    )
    unknown = capabilities.lookup(unknown_key)
    assert isinstance(unknown, Unknown)
    conflicting_key = next(
        fact.key
        for fact in capabilities.aggregate_facts
        if fact.key.subject == "count"
        and "Shape" in fact.key.operands
        and sum(candidate.key == fact.key for candidate in capabilities.aggregate_facts)
        == 2
    )
    conflict = capabilities.lookup(conflicting_key)
    assert isinstance(conflict, Conflict)
    assert len(conflict.evidence) == 2
    for key in (found_key, absent_key, unknown_key, conflicting_key):
        canonical = preservation.canonical_capability_provider_inputs(key)
        assert capabilities.lookup(key) == lookup_capability(
            canonical.key,
            canonical.facts,
            domain_complete=canonical.domain_complete,
            unknown_reason=canonical.unknown_reason,
        )


def test_window_signature_formula_inventory_preserves_all_identities_exactly() -> None:
    signatures = preservation._capability_inventory().window_signatures
    assert tuple(fact.identity.name for fact in signatures) == (
        "row_number",
        "rank",
        "dense_rank",
        "percent_rank",
        "cume_dist",
        "ntile",
        "lag",
        "lead",
        "first_value",
        "last_value",
        "nth_value",
    )
    assert tuple(len(fact.result_formulas) for fact in signatures) == (
        1,
        1,
        1,
        1,
        1,
        1,
        3,
        3,
        1,
        1,
        1,
    )
    assert all(
        formula.signature is fact.signature
        for fact in signatures
        for formula in fact.result_formulas
    )


def test_result_role_inventory_is_exact_separate_and_source_ordered() -> None:
    assert preservation._capability_inventory().result_roles == (
        ProjectRowResultRole.ORDINARY_ROW_VALUE,
        ProjectRowResultRole.GROUP_KEY,
        ProjectRowResultRole.AGGREGATE_RESULT,
        ProjectRowResultRole.WINDOW_RESULT,
    )


def test_schema_v1_has_no_sidecar_and_text_json_ir_sql_bytes_remain_exact(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path,
        {"main.pietto": _query("    select:\n        id\n")},
        schema_version=1,
    )
    result = run("check", "--project", root, "--format", "json")
    assert result.err == b"" and result.code in (0, 1), result
    assert "module_semantic_facts" not in result.out.decode("utf-8")


def test_schema_v2_builds_sidecar_from_exact_slice10_authority_without_slice11_input(
    tmp_path: Path,
) -> None:
    # An unknown window identity fails closed: one PIE-S2103, and the JSON
    # carries no completion or effective outputs.
    unknown_root = _configured_project(
        tmp_path / "unknown-window-identity",
        {
            "main.pietto": _query(
                "    select:\n"
                "        mystery = mystery_window() window(\n"
                "            order by\n"
                "                id)\n"
            )
        },
    )
    result = run("check", "--project", unknown_root, "--format", "json")
    assert result.code == 1 and result.err == b""
    cli_payload = result.json
    assert cli_payload["ok"] is False
    assert [
        (diagnostic["code"], diagnostic["message"])
        for diagnostic in cli_payload["diagnostics"]
    ] == [("PIE-S2103", "Unknown function: mystery_window")]
    assert "completion" not in cli_payload
    assert "effective_outputs" not in cli_payload


def test_builder_rejects_value_equal_or_misaligned_foreign_authority_roots(
    tmp_path: Path,
) -> None:
    parse_result, semantic = _semantic_project(
        tmp_path,
        {"main.pietto": _prefix()},
    )
    catalogs = semantic.module_catalogs
    resolutions = semantic.module_relation_resolutions
    assert catalogs is not None and resolutions is not None
    foreign_modules = tuple(replace(module) for module in parse_result.modules)
    with pytest.raises(ValueError, match="exact catalog module roots"):
        preservation._build_project_module_semantic_fact_set(
            foreign_modules,
            catalogs,
            resolutions,
        )
    incomplete_resolutions = replace(
        resolutions,
        dependency_order=(),
        environments=(),
        issues=(),
        diagnostics=(),
    )
    with pytest.raises(ValueError, match="complete Slice 10 module coverage"):
        preservation._build_project_module_semantic_fact_set(
            parse_result.modules,
            catalogs,
            incomplete_resolutions,
        )
    facts = _fact_set(semantic)
    authoritative_environment = resolutions.environments[0]
    foreign_resolution_environment = replace(authoritative_environment)
    foreign_semantic_environment = replace(
        facts.environments[0],
        resolution_environment=foreign_resolution_environment,
    )
    with pytest.raises(ValueError, match="exact Slice 10 environments"):
        replace(facts, environments=(foreign_semantic_environment,))

    rich_query = (
        "    from rows\n"
        "\n"
        "    let key = id\n"
        "    group by:\n"
        "        key\n"
        "    select:\n"
        "        id\n"
        "        total = sum(amount)\n"
        "        position = rank() window(\n"
        "            order by\n"
        "                total desc)\n"
        "    having:\n"
        "        total > 0\n"
        "    order by:\n"
        "        position\n"
    )
    _, rich_semantic = _semantic_project(
        tmp_path / "owner-closure",
        {
            "main.pietto": (
                _prefix()
                + "query first:\n"
                + rich_query
                + "query second:\n"
                + rich_query
            )
        },
    )
    first = _relation(rich_semantic, "main.pietto", "first")
    second = _relation(rich_semantic, "main.pietto", "second")
    with pytest.raises(ValueError, match="exact existing relation projection"):
        _replace_relation_in_final_semantic(
            rich_semantic,
            first,
            replace(first),
        )
    for attribute in (
        "let_bindings",
        "select_facts",
        "clause_dependencies",
        "window_outputs",
    ):
        with pytest.raises(ValueError, match="exact owner"):
            replace(first, **{attribute: getattr(second, attribute)})
    assert first.resolution is not None and second.resolution is not None
    with pytest.raises(ValueError, match="exact owner"):
        replace(first, resolution=second.resolution)
    for foreign_resolution in (None, replace(first.resolution)):
        foreign_relation = replace(first, resolution=foreign_resolution)
        with pytest.raises(ValueError, match="exact Slice 10 resolution"):
            _replace_relation_in_final_semantic(
                rich_semantic,
                first,
                foreign_relation,
            )
    assert (
        first.aggregate_grouped_clause_readiness is not None
        and second.aggregate_grouped_clause_readiness is not None
    )
    with pytest.raises(ValueError, match="exact definition"):
        replace(
            first,
            aggregate_grouped_clause_readiness=(
                second.aggregate_grouped_clause_readiness
            ),
        )

    first_let = first.let_bindings[0]
    assert first_let.value_type is not None
    missing_let_value_type = replace(first_let, value_type=None)
    with pytest.raises(ValueError, match="exact existing relation projection"):
        _replace_relation_in_final_semantic(
            rich_semantic,
            first,
            replace(first, let_bindings=(missing_let_value_type,)),
        )
    foreign_let_reference = replace(
        first_let.references[0],
        owner=second.owner,
    )
    with pytest.raises(ValueError, match="exact source ledger"):
        replace(first_let, references=(foreign_let_reference,))
    first_select = first.select_facts[0]
    foreign_select_reference = replace(
        first_select.references[0],
        owner=second.owner,
    )
    with pytest.raises(ValueError, match="exact source ledger"):
        replace(first_select, references=(foreign_select_reference,))

    group_dependency = first.clause_dependencies[0]
    with pytest.raises(TypeError, match="exact role"):
        replace(
            group_dependency,
            role=cast(
                preservation.ProjectModuleFactOccurrenceRole,
                "group_key",
            ),
        )
    cloned_group_item = replace(cast(GroupByItem, group_dependency.source_occurrence))
    with pytest.raises(ValueError, match="exact source occurrence"):
        replace(
            group_dependency,
            target_occurrences=(cloned_group_item,),
        )
    with pytest.raises(ValueError, match="exact source ledger"):
        replace(first, clause_dependencies=first.clause_dependencies[:-1])
    with pytest.raises(ValueError, match="exact source ledger"):
        replace(first, group_key_occurrences=second.group_key_occurrences)

    assert first.aggregate_grouped_clause_readiness is not None
    cloned_readiness = replace(first.aggregate_grouped_clause_readiness)
    with pytest.raises(ValueError, match="exact existing relation projection"):
        _replace_relation_in_final_semantic(
            rich_semantic,
            first,
            replace(
                first,
                aggregate_grouped_clause_readiness=cloned_readiness,
            ),
        )

    _assert_duplicate_let_refusal(
        tmp_path / "duplicate-carrier-let",
        _query(
            "\n"
            "    let id = amount\n"
            "    let id = category\n"
            "    select:\n"
            "        bare = id\n"
        ),
        ("id", "id"),
        (1,),
    )
    _, carrier_semantic = _semantic_project(
        tmp_path / "whole-relation-carrier-closure",
        {
            "main.pietto": _query(
                "\n"
                "    let id = amount\n"
                "    let other = missing\n"
                "    select:\n"
                "        bare = id\n"
            )
        },
    )
    carrier_relation = _relation(carrier_semantic, "main.pietto", "result")
    carrier_scope = carrier_relation.let_scope_facts
    assert carrier_scope is not None
    assert carrier_scope.status is ProjectLetScopeFactsStatus.UNKNOWN
    assert len(carrier_scope.bindings) == 2
    assert (
        carrier_scope.binding_expressions["id"] is carrier_scope.bindings[0].expression
    )
    carrier_select = carrier_relation.select_facts[0]
    carrier_reference = carrier_select.references[0]
    assert carrier_reference.input_field is not None
    assert (
        carrier_reference.status
        is preservation.ProjectModuleCandidateBucketStatus.CONCRETE
    )
    assert carrier_reference.let_candidates == (carrier_scope.bindings[0],)

    for forged_reference in (
        replace(carrier_reference),
        replace(
            carrier_reference,
            input_field=None,
            let_candidates=(),
            selected_output_candidates=(),
            status=preservation.ProjectModuleCandidateBucketStatus.ABSENT,
        ),
    ):
        forged_select = replace(carrier_select, references=(forged_reference,))
        with pytest.raises(ValueError, match="exact existing relation projection"):
            _replace_relation_in_final_semantic(
                carrier_semantic,
                carrier_relation,
                replace(carrier_relation, select_facts=(forged_select,)),
            )

    assert carrier_select.expression_schema is not None
    assert carrier_select.field is not None
    missing_select_payload = replace(
        carrier_select,
        expression_schema=None,
        field=None,
    )
    with pytest.raises(ValueError, match="exact existing relation projection"):
        _replace_relation_in_final_semantic(
            carrier_semantic,
            carrier_relation,
            replace(carrier_relation, select_facts=(missing_select_payload,)),
        )

    forged_scope = replace(
        carrier_scope,
        binding_expressions={
            **carrier_scope.binding_expressions,
            "id": carrier_scope.bindings[1].expression,
        },
    )
    forged_scope_bindings = tuple(
        replace(binding, scope_facts=forged_scope)
        for binding in carrier_relation.let_bindings
    )
    with pytest.raises(ValueError, match="exact existing relation projection"):
        _replace_relation_in_final_semantic(
            carrier_semantic,
            carrier_relation,
            replace(
                carrier_relation,
                let_scope_facts=forged_scope,
                let_bindings=forged_scope_bindings,
            ),
        )

    assert first.let_scope_facts is not None
    concrete_value_type = next(iter(first.let_scope_facts.value_types.values()))
    forged_concrete_scope = replace(
        carrier_scope,
        status=ProjectLetScopeFactsStatus.CONCRETE,
        value_types={"id": concrete_value_type, "other": concrete_value_type},
    )
    forged_concrete_bindings = tuple(
        replace(binding, scope_facts=forged_concrete_scope)
        for binding in carrier_relation.let_bindings
    )
    with pytest.raises(ValueError, match="exact existing relation projection"):
        _replace_relation_in_final_semantic(
            carrier_semantic,
            carrier_relation,
            replace(
                carrier_relation,
                let_scope_facts=forged_concrete_scope,
                let_bindings=forged_concrete_bindings,
            ),
        )

    _, aggregate_semantic = _semantic_project(
        tmp_path / "whole-relation-aggregate-closure",
        {"main.pietto": _query("    select:\n        total = count()\n")},
    )
    aggregate_relation = _relation(aggregate_semantic, "main.pietto", "result")
    aggregate_select = aggregate_relation.select_facts[0]
    assert len(aggregate_relation.aggregate_result_facts) == 1
    assert (
        aggregate_select.aggregate_result_fact
        is (aggregate_relation.aggregate_result_facts[0])
    )
    dropped_aggregate_select = replace(
        aggregate_select,
        aggregate_result_fact=None,
    )
    with pytest.raises(ValueError, match="exact existing relation projection"):
        _replace_relation_in_final_semantic(
            aggregate_semantic,
            aggregate_relation,
            replace(
                aggregate_relation,
                select_facts=(dropped_aggregate_select,),
                aggregate_result_facts=(),
            ),
        )

    first_window = first.window_outputs[0]
    second_window = second.window_outputs[0]
    first_analysis = cast(WindowExpressionAnalysis, first_window.analysis)
    second_analysis = cast(WindowExpressionAnalysis, second_window.analysis)
    assert first_window.project_fact is not None
    assert second_window.project_fact is not None
    assert first_window.retained_project_fact is first_window.project_fact
    assert second_window.retained_project_fact is second_window.project_fact
    with pytest.raises(ValueError, match="exact owner source occurrence"):
        replace(first_window, analysis=second_analysis)
    with pytest.raises(ValueError, match="exact owner source occurrence"):
        replace(first_window, analysis=replace(second_analysis))
    with pytest.raises(ValueError, match="exact analysis identity"):
        replace(
            first_window,
            project_fact=second_window.project_fact,
            retained_project_fact=second_window.project_fact,
        )
    with pytest.raises(ValueError, match="share its exact retained fact"):
        replace(
            first_window,
            retained_project_fact=replace(first_window.project_fact),
        )
    assert first_analysis.ranking_fact is not None
    with pytest.raises(ValueError, match="exact existing family payload"):
        replace(
            first_window,
            analysis=replace(
                first_analysis,
                ranking_fact=replace(
                    first_analysis.ranking_fact,
                    advance_policy=RankingAdvancePolicy.PER_ROW,
                ),
            ),
        )

    first_project_fact = first_window.project_fact
    foreign_definition = replace(cast(QueryDef, first.owner.definition))
    foreign_definition_identity = replace(
        first_project_fact.result_identity,
        definition=foreign_definition,
    )
    foreign_definition_fact = replace(
        first_project_fact,
        result_identity=foreign_definition_identity,
    )
    with pytest.raises(ValueError, match="exact analysis identity"):
        replace(
            first_window,
            project_fact=foreign_definition_fact,
            retained_project_fact=foreign_definition_fact,
        )
    cloned_occurrence = replace(first_analysis.semantic_fact.occurrence)
    cloned_occurrence_identity = replace(
        first_project_fact.result_identity,
        occurrence=cloned_occurrence,
    )
    cloned_occurrence_fact = replace(
        first_project_fact,
        result_identity=cloned_occurrence_identity,
    )
    with pytest.raises(ValueError, match="exact analysis identity"):
        replace(
            first_window,
            project_fact=cloned_occurrence_fact,
            retained_project_fact=cloned_occurrence_fact,
        )
    wrong_output_identity = replace(
        first_project_fact.result_identity,
        output_name="foreign",
    )
    wrong_output_fact = replace(
        first_project_fact,
        result_identity=wrong_output_identity,
    )
    with pytest.raises(ValueError, match="exact analysis identity"):
        replace(
            first_window,
            project_fact=wrong_output_fact,
            retained_project_fact=wrong_output_fact,
        )

    unsupported_query = (
        "    from rows\n"
        "    select:\n"
        "        bad = row_number(1) window(\n"
        "            order by\n"
        "                id)\n"
    )
    _, unsupported_semantic = _semantic_project(
        tmp_path / "unsupported-owner-closure",
        {
            "main.pietto": (
                _prefix()
                + "query first:\n"
                + unsupported_query
                + "query second:\n"
                + unsupported_query
            )
        },
    )
    unsupported_first = _relation(
        unsupported_semantic,
        "main.pietto",
        "first",
    ).window_outputs[0]
    unsupported_second = _relation(
        unsupported_semantic,
        "main.pietto",
        "second",
    ).window_outputs[0]
    assert isinstance(unsupported_first.analysis, WindowExpressionUnsupported)
    assert isinstance(unsupported_second.analysis, WindowExpressionUnsupported)
    with pytest.raises(ValueError, match="exact owner source occurrence"):
        replace(unsupported_first, analysis=unsupported_second.analysis)

    with pytest.raises(ValueError, match="exact static signature"):
        replace(first_window, signature_fact=None)
    assert first_window.signature_fact is not None
    rich_facts = _fact_set(rich_semantic)
    foreign_signature = next(
        signature
        for signature in rich_facts.capabilities.window_signatures
        if signature.identity != first_window.signature_fact.identity
    )
    with pytest.raises(ValueError, match="exact window identity"):
        replace(first_window, signature_fact=foreign_signature)
    with pytest.raises(TypeError, match="exact analysis carrier"):
        replace(first_window, analysis=None, project_fact=None)
    with pytest.raises(ValueError, match="exact project fact"):
        replace(first_window, project_fact=None)
    with pytest.raises(ValueError, match="exact analysis availability"):
        replace(
            first_window,
            status=preservation.ProjectModuleCandidateBucketStatus.UNKNOWN,
        )
    with pytest.raises(ValueError, match="exact analysis availability"):
        replace(first_window, reason="foreign")
    with pytest.raises(
        ValueError,
        match="cannot publish concrete project evidence",
    ):
        replace(
            unsupported_first,
            status=preservation.ProjectModuleCandidateBucketStatus.CONCRETE,
        )
    for status, reason in (
        (
            preservation.ProjectModuleCandidateBucketStatus.UNKNOWN,
            "foreign",
        ),
        (
            preservation.ProjectModuleCandidateBucketStatus.DEFERRED,
            unsupported_first.analysis.reason,
        ),
        (
            preservation.ProjectModuleCandidateBucketStatus.BLOCKED,
            unsupported_first.analysis.reason,
        ),
    ):
        mutated_unsupported = replace(
            unsupported_first,
            status=status,
            reason=reason,
        )
        unsupported_relation = _relation(
            unsupported_semantic,
            "main.pietto",
            "first",
        )
        with pytest.raises(ValueError, match="exact analyzer availability"):
            _replace_window_in_final_semantic(
                unsupported_semantic,
                unsupported_relation,
                unsupported_first,
                mutated_unsupported,
            )
    for status in (
        preservation.ProjectModuleCandidateBucketStatus.ABSENT,
        preservation.ProjectModuleCandidateBucketStatus.AMBIGUOUS,
    ):
        with pytest.raises(ValueError, match="cannot be absent or ambiguous"):
            replace(unsupported_first, status=status)
    with pytest.raises(ValueError, match="retain analyzer diagnostics"):
        replace(unsupported_first, diagnostics=())
    with pytest.raises(ValueError, match="exact analyzer source evidence"):
        replace(
            unsupported_first,
            diagnostics=unsupported_second.diagnostics,
        )
    unsupported_relation = _relation(
        unsupported_semantic,
        "main.pietto",
        "first",
    )
    diagnostic = unsupported_first.diagnostics[0]
    with pytest.raises(ValueError, match="exact existing relation projection"):
        _replace_relation_in_final_semantic(
            rich_semantic,
            first,
            replace(first, helper_diagnostics=(diagnostic,)),
        )
    diagnostic_mutations = (
        (replace(diagnostic),),
        (replace(diagnostic, message="foreign"),),
        (diagnostic, diagnostic),
    )
    for diagnostics in diagnostic_mutations:
        mutated_diagnostics = replace(
            unsupported_first,
            diagnostics=diagnostics,
        )
        with pytest.raises(ValueError, match="exact analyzer payload and diagnostics"):
            _replace_window_in_final_semantic(
                unsupported_semantic,
                unsupported_relation,
                unsupported_first,
                mutated_diagnostics,
            )
    forged_analysis = replace(
        unsupported_first.analysis,
        reason="forged analyzer availability",
    )
    forged_output = replace(
        unsupported_first,
        analysis=forged_analysis,
        reason=forged_analysis.reason,
    )
    with pytest.raises(ValueError, match="exact analyzer payload and diagnostics"):
        _replace_window_in_final_semantic(
            unsupported_semantic,
            unsupported_relation,
            unsupported_first,
            forged_output,
        )
    external_analysis = replace(
        unsupported_first.analysis,
        reason="grouped context does not admit forged",
    )
    external_output = replace(
        unsupported_first,
        analysis=external_analysis,
        diagnostics=(),
        reason=external_analysis.reason,
    )
    with pytest.raises(ValueError, match="exact analyzer payload and diagnostics"):
        _replace_window_in_final_semantic(
            unsupported_semantic,
            unsupported_relation,
            unsupported_first,
            external_output,
        )

    unavailable_supported = replace(
        first_window,
        project_fact=None,
        status=preservation.ProjectModuleCandidateBucketStatus.BLOCKED,
        reason="foreign",
    )
    with pytest.raises(ValueError, match="Concrete relation window outputs"):
        replace(first, window_outputs=(unavailable_supported,))

    with pytest.raises(ValueError, match="exact static signature"):
        replace(
            first_window,
            signature_fact=replace(first_window.signature_fact),
        )
    assert not hasattr(preservation, "_bind_existing_fact_projections")
    unbound_authority = replace(rich_facts.authority)
    with pytest.raises(ValueError, match="authority projections"):
        replace(rich_facts, authority=unbound_authority)

    foreign_window_body = (
        "    select:\n"
        "        position = rank() window(\n"
        "            order by\n"
        "                id)\n"
    )
    _, foreign_semantic = _semantic_project(
        tmp_path / "foreign-window-roots",
        {
            "main.pietto": (
                _prefix()
                + 'source other: Row = postgres.table("other")\n'
                + "query first:\n"
                + "    from rows\n"
                + foreign_window_body
                + "query second:\n"
                + "    from other\n"
                + foreign_window_body
            )
        },
    )
    foreign_first = _relation(foreign_semantic, "main.pietto", "first")
    foreign_second = _relation(foreign_semantic, "main.pietto", "second")
    foreign_first_window = foreign_first.window_outputs[0]
    foreign_second_window = foreign_second.window_outputs[0]
    assert foreign_first_window.project_fact is not None
    assert foreign_second_window.project_fact is not None
    foreign_provenance = replace(
        foreign_first_window.project_fact.provenance,
        symbol=foreign_second_window.project_fact.provenance.symbol,
    )
    provenance_project = replace(
        foreign_first_window.project_fact,
        provenance=foreign_provenance,
    )
    provenance_window = replace(
        foreign_first_window,
        project_fact=provenance_project,
        retained_project_fact=provenance_project,
    )
    with pytest.raises(ValueError, match="exact resolution authority"):
        _replace_window_in_final_semantic(
            foreign_semantic,
            foreign_first,
            foreign_first_window,
            provenance_window,
        )

    first_occurrences = foreign_first_window.project_fact.dependency_occurrences
    second_occurrences = foreign_second_window.project_fact.dependency_occurrences
    first_relation_input = next(
        occurrence
        for occurrence in first_occurrences
        if occurrence.role is WindowDependencyRole.RELATION_INPUT
    )
    second_relation_input = next(
        occurrence
        for occurrence in second_occurrences
        if occurrence.role is WindowDependencyRole.RELATION_INPUT
    )
    dependency_occurrences = tuple(
        replace(occurrence, target=second_relation_input.target)
        if occurrence is first_relation_input
        else occurrence
        for occurrence in first_occurrences
    )
    dependency_project = replace(
        foreign_first_window.project_fact,
        dependency_occurrences=dependency_occurrences,
        dependency_edges=deduplicate_window_dependency_edges(dependency_occurrences),
    )
    dependency_window = replace(
        foreign_first_window,
        project_fact=dependency_project,
        retained_project_fact=dependency_project,
    )
    with pytest.raises(ValueError, match="exact source and target authority"):
        _replace_window_in_final_semantic(
            foreign_semantic,
            foreign_first,
            foreign_first_window,
            dependency_window,
        )


def test_zero_relation_fact_environment_and_lookup_are_exact(tmp_path: Path) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(tmp_path / "p0", {"types.pietto": "type Age = Int\n"}) == (
        (0, [], [])
    )


def test_source_relation_fact_retains_exact_slice10_owner_state_and_order(
    tmp_path: Path,
) -> None:
    source = (
        _prefix()
        + "query first:\n    from rows\n    select:\n        id\n"
        + "query second:\n    from first\n    select:\n        id\n"
    )
    _, semantic = _semantic_project(tmp_path, {"main.pietto": source})
    facts = _fact_set(semantic)
    source = _relation(semantic, "main.pietto", "rows")
    base = semantic.module_relation_resolutions
    assert base is not None
    base_source = base.environments[0].find_definition(
        cast(SourceDef, source.owner.definition)
    )[0]
    assert source.base_row_fact is base_source
    assert source.owner is base_source.owner
    assert source.state is base_source.state
    with pytest.raises(ValueError, match="exact Slice 10 row state"):
        replace(source, state=replace(source.state))
    semantic_environment = facts.environments[0]
    row_facts = base.environments[0].row_facts
    assert len(semantic_environment.relation_facts) == len(row_facts) == 3
    for fact, row_fact in zip(
        semantic_environment.relation_facts,
        row_facts,
        strict=True,
    ):
        assert fact.base_row_fact is row_fact
        assert fact.owner is row_fact.owner
    invalid_sequences = (
        (),
        semantic_environment.relation_facts[:-1],
        (
            semantic_environment.relation_facts[0],
            *semantic_environment.relation_facts,
        ),
        tuple(reversed(semantic_environment.relation_facts)),
    )
    for invalid in invalid_sequences:
        with pytest.raises(ValueError, match="exact ordered Slice 10 row facts"):
            replace(semantic_environment, relation_facts=invalid)
    foreign_base = replace(row_facts[0])
    foreign_fact = replace(
        semantic_environment.relation_facts[0],
        base_row_fact=foreign_base,
    )
    with pytest.raises(ValueError, match="exact ordered Slice 10 row facts"):
        replace(
            semantic_environment,
            relation_facts=(
                foreign_fact,
                *semantic_environment.relation_facts[1:],
            ),
        )


def test_local_computed_output_preserves_expression_type_nullability_origin_and_role(
    tmp_path: Path,
) -> None:
    _, semantic = _semantic_project(
        tmp_path,
        {"main.pietto": _query("    select:\n        total = id + 1\n")},
    )
    relation = _relation(semantic, "main.pietto", "result")
    selected = relation.select_facts[0]
    assert (
        relation.base_row_fact.state.status is ProjectRelationRowSchemaStatus.DEFERRED
    )
    assert relation.state.status is ProjectRelationRowSchemaStatus.CONCRETE
    assert selected.expression_schema is not None
    assert selected.field is not None
    assert selected.expression_schema.resolved_type == selected.field.resolved_type
    assert selected.field.nullability is ProjectRowFieldNullability.UNKNOWN
    assert selected.field.result_role is ProjectRowResultRole.ORDINARY_ROW_VALUE
    assert selected.field.provenance is not None
    assert selected.field.provenance.kind.value == "derived_expression"

    nested_source = (
        "shape Row:\n"
        "    id: Int\n"
        "    amount: Int\n"
        "    tax: Int | None\n"
        'source rows: Row = postgres.table("rows")\n'
        "query result:\n"
        "    from rows\n"
        "\n"
        "    let gross = amount + tax\n"
        "    select:\n"
        "        adjusted = gross + 1\n"
    )
    _, nested_semantic = _semantic_project(
        tmp_path / "nested-let",
        {"main.pietto": nested_source},
    )
    nested_relation = _relation(nested_semantic, "main.pietto", "result")
    nested_selected = nested_relation.select_facts[0]
    nested_schema = nested_relation.state.schema
    nested_let_scope = nested_relation.let_scope_facts

    assert nested_let_scope is not None
    assert nested_let_scope.status is ProjectLetScopeFactsStatus.CONCRETE
    assert nested_let_scope.value_types["gross"].resolved_type.name == "Int"
    assert nested_relation.state.status is ProjectRelationRowSchemaStatus.CONCRETE
    assert nested_schema is not None
    assert nested_selected.expression_schema is not None
    assert nested_selected.expression_schema.status.value == "concrete"
    assert nested_selected.expression_schema.reason.value == "known_expression_value"
    assert nested_selected.expression_schema.origin.value == "derived_expression"
    assert nested_selected.expression_schema.resolved_type is not None
    assert nested_selected.expression_schema.resolved_type.name == "Int"
    assert (
        nested_selected.expression_schema.nullability
        is ProjectRowFieldNullability.UNKNOWN
    )
    nested_field = nested_selected.field
    assert nested_field is not None
    assert nested_field is nested_schema.fields["adjusted"]
    assert nested_field.resolved_type.name == "Int"
    assert nested_field.nullability is ProjectRowFieldNullability.UNKNOWN
    assert nested_field.provenance is not None
    assert nested_field.provenance.kind.value == "derived_expression"
    assert len(nested_selected.references) == 1
    nested_reference = nested_selected.references[0]
    assert nested_reference.local_name == "gross"
    assert nested_reference.input_field is None
    assert nested_reference.let_candidates == (nested_relation.let_bindings[0].binding,)
    assert (
        nested_reference.status
        is preservation.ProjectModuleCandidateBucketStatus.CONCRETE
    )

    with pytest.raises(ValueError, match="exact existing relation projection"):
        _replace_relation_in_final_semantic(
            nested_semantic,
            nested_relation,
            replace(
                nested_relation,
                select_facts=(
                    replace(
                        nested_selected,
                        expression_schema=replace(nested_selected.expression_schema),
                    ),
                ),
            ),
        )

    invalid_let_prefix = (
        "shape Row:\n"
        "    id: Int\n"
        "    amount: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query result:\n"
        "    from rows\n"
        "\n"
        "    let gross = missing + 1\n"
        "    select:\n"
    )
    unavailable_expressions = (
        "gross",
        "gross < 0",
        "gross <= 0",
        "gross > 0",
        "gross >= 0",
        "gross == 0",
        "gross != 0",
        "gross is None",
        "gross is not None",
        "0 <= gross <= 1",
        "-gross",
        "gross + 1",
        "lower(gross)",
        "(gross > 0) is None",
    )
    for position, expression in enumerate(unavailable_expressions):
        _, unavailable_semantic = _semantic_project(
            tmp_path / f"unknown-let-{position}",
            {
                "main.pietto": (
                    invalid_let_prefix + f"        adjusted = {expression}\n"
                )
            },
        )
        unavailable_relation = _relation(
            unavailable_semantic,
            "main.pietto",
            "result",
        )
        unavailable_selected = unavailable_relation.select_facts[0]
        unavailable_let_scope = unavailable_relation.let_scope_facts
        assert unavailable_let_scope is not None
        assert unavailable_let_scope.status is ProjectLetScopeFactsStatus.UNKNOWN
        assert unavailable_let_scope.reason.value == "let_diagnostics_suppressed"
        assert dict(unavailable_let_scope.value_types) == {}
        assert unavailable_let_scope.binding_expressions["gross"] is (
            unavailable_relation.let_bindings[0].binding.expression
        )
        assert unavailable_relation.state.status is not (
            ProjectRelationRowSchemaStatus.CONCRETE
        )
        unavailable_schema = unavailable_relation.state.schema
        assert unavailable_schema is None or (
            unavailable_schema.is_unknown and not unavailable_schema.fields
        )
        # A read of the let is never an unknown field, even untyped.
        assert unavailable_relation.helper_diagnostics == ()
        assert unavailable_selected.expression_schema is not None
        assert unavailable_selected.expression_schema.status.value == "unknown"
        assert unavailable_selected.expression_schema.reason.value in {
            "missing_input_field",
            "missing_value_type",
        }
        assert unavailable_selected.expression_schema.resolved_type is None
        assert unavailable_selected.expression_schema.nullability is None
        assert unavailable_selected.field is None
        assert unavailable_selected.aggregate_result_fact is None
        gross_references = tuple(
            reference
            for reference in unavailable_selected.references
            if reference.local_name == "gross"
        )
        assert gross_references
        assert all(
            reference.input_field is None
            and reference.let_candidates
            == (unavailable_relation.let_bindings[0].binding,)
            and reference.status
            is preservation.ProjectModuleCandidateBucketStatus.UNKNOWN
            for reference in gross_references
        )

    downstream_source = (
        invalid_let_prefix
        + "        adjusted = gross > 0\n"
        + "query downstream:\n"
        + "    from result\n"
        + "    select:\n"
        + "        adjusted\n"
    )
    _, downstream_semantic = _semantic_project(
        tmp_path / "unknown-let-downstream",
        {"main.pietto": downstream_source},
    )
    downstream_relation = _relation(
        downstream_semantic,
        "main.pietto",
        "downstream",
    )
    assert downstream_relation.state.status is ProjectRelationRowSchemaStatus.DEFERRED
    assert downstream_relation.state.reason is (
        ProjectRelationRowSchemaReason.UPSTREAM_DEFERRED
    )
    assert downstream_relation.state.schema is None
    assert downstream_relation.select_facts[0].field is None

    for position, expressions in enumerate(
        (
            ("missing > 0", "missing"),
            ("missing", "missing > 0"),
            ("missing is None", "missing is None"),
        )
    ):
        selection = "".join(
            f"        output{ordinal} = {expression}\n"
            for ordinal, expression in enumerate(expressions)
        )
        _, permutation_semantic = _semantic_project(
            tmp_path / f"root-isolation-{position}",
            {"main.pietto": _query("    select:\n" + selection)},
        )
        permutation_relation = _relation(
            permutation_semantic,
            "main.pietto",
            "result",
        )
        assert tuple(
            selected.output_name for selected in permutation_relation.select_facts
        ) == ("output0", "output1")
        assert all(
            selected.expression_schema is not None
            and selected.expression_schema.status.value == "unknown"
            and selected.expression_schema.resolved_type is None
            and selected.field is None
            for selected in permutation_relation.select_facts
        )

    shadowing_source = _query(
        "\n"
        "    let id = missing + 1\n"
        "    select:\n"
        "        direct = id\n"
        "        compared = id > 0\n"
        "        qualified = rows.id\n"
    )
    _, shadowing_semantic = _semantic_project(
        tmp_path / "invalid-shadowing-let",
        {"main.pietto": shadowing_source},
    )
    shadowing_relation = _relation(
        shadowing_semantic,
        "main.pietto",
        "result",
    )
    assert shadowing_relation.let_scope_facts is not None
    assert (
        shadowing_relation.let_scope_facts.status is ProjectLetScopeFactsStatus.UNKNOWN
    )
    assert shadowing_relation.state.status is ProjectRelationRowSchemaStatus.CONCRETE
    assert shadowing_relation.state.schema is not None
    assert tuple(shadowing_relation.state.schema.fields) == (
        "direct",
        "compared",
        "qualified",
    )
    assert all(
        selected.expression_schema is not None
        and selected.expression_schema.status.value == "concrete"
        and selected.field is not None
        for selected in shadowing_relation.select_facts
    )
    direct_reference = shadowing_relation.select_facts[0].references[0]
    assert direct_reference.input_field is not None
    assert direct_reference.status is (
        preservation.ProjectModuleCandidateBucketStatus.CONCRETE
    )
    assert direct_reference.let_candidates == (
        shadowing_relation.let_bindings[0].binding,
    )

    aggregate_source = invalid_let_prefix + "        total = sum(gross)\n"
    _, aggregate_semantic = _semantic_project(
        tmp_path / "unknown-let-aggregate",
        {"main.pietto": aggregate_source},
    )
    aggregate_relation = _relation(aggregate_semantic, "main.pietto", "result")
    assert (
        aggregate_relation.state.status is not ProjectRelationRowSchemaStatus.CONCRETE
    )
    assert aggregate_relation.aggregate_result_facts == ()
    assert aggregate_relation.select_facts[0].aggregate_result_fact is None
    assert aggregate_relation.select_facts[0].field is None


def test_imported_computed_output_preserves_local_lookup_and_nominal_target(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "a.pietto": 'from "b.pietto" import (\n'
            "    table projected as Input)\n"
            "query result:\n"
            "    from Input\n"
            "    select:\n"
            "        total = id + 1\n",
            "b.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    name: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table projected:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        name\n"
            "export (\n"
            "    table projected)\n",
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "b.pietto",
                    "table",
                    "projected",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("name", "Text", "nullable"),
                    ],
                ),
                ("a.pietto", "query", "result", [("total", "Int", "unknown")]),
            ],
        )
    )


def test_aliased_import_keeps_qualifier_separate_from_nominal_target_identity(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "a.pietto": 'from "b.pietto" import (\n'
            "    table projected as Local)\n"
            "query result:\n"
            "    from Local\n"
            "    select:\n"
            "        total = Local.id + 1\n",
            "b.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    name: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table projected:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        name\n"
            "export (\n"
            "    table projected)\n",
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "b.pietto",
                    "table",
                    "projected",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("name", "Text", "nullable"),
                    ],
                ),
                ("a.pietto", "query", "result", [("total", "Int", "unknown")]),
            ],
        )
    )


def test_explicit_reexport_keeps_direct_facade_lookup_and_original_nominal_target(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "a.pietto": 'from "b.pietto" import (\n'
            "    table Public as Local)\n"
            "query result:\n"
            "    from Local\n"
            "    select:\n"
            "        total = Local.id + 1\n",
            "b.pietto": 'from "c.pietto" import (\n'
            "    table projected as Public)\n"
            "export (\n"
            "    table Public)\n",
            "c.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    name: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table projected:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        name\n"
            "export (\n"
            "    table projected)\n",
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "c.pietto",
                    "table",
                    "projected",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("name", "Text", "nullable"),
                    ],
                ),
                ("a.pietto", "query", "result", [("total", "Int", "unknown")]),
            ],
        )
    )


def test_same_spelling_cross_module_relations_and_fields_never_merge(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "a.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    name: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table projected:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        name\n"
            "export (\n"
            "    table projected)\n",
            "b.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    name: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table projected:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        name\n"
            "export (\n"
            "    table projected)\n",
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "a.pietto",
                    "table",
                    "projected",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("name", "Text", "nullable"),
                    ],
                ),
                (
                    "b.pietto",
                    "table",
                    "projected",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("name", "Text", "nullable"),
                    ],
                ),
            ],
        )
    )


def test_same_target_through_two_local_aliases_retains_two_identity_distinct_facts(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "a.pietto": 'from "z.pietto" import (\n'
            "    table projected as First,\n"
            "    table projected as Second)\n"
            "query one:\n"
            "    from First\n"
            "    select:\n"
            "        id\n"
            "query two:\n"
            "    from Second\n"
            "    select:\n"
            "        id\n",
            "z.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    name: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table projected:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        name\n"
            "export (\n"
            "    table projected)\n",
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "z.pietto",
                    "table",
                    "projected",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("name", "Text", "nullable"),
                    ],
                ),
                ("a.pietto", "query", "one", [("id", "Int", "non_null")]),
                ("a.pietto", "query", "two", [("id", "Int", "non_null")]),
            ],
        )
    )


def test_relation_and_output_cardinalities_zero_one_two_three_have_no_truncation(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "one.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n',
            "three.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        category\n",
            "two.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n",
            "zero.pietto": "type Age = Int\n",
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "three.pietto",
                    "query",
                    "result",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("category", "Text", "nullable"),
                    ],
                ),
                (
                    "two.pietto",
                    "query",
                    "result",
                    [("id", "Int", "non_null"), ("amount", "Int", "non_null")],
                ),
            ],
        )
    )


def test_module_definition_and_fact_permutations_change_only_explicit_tuple_order(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 6 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            'source rows: Row = postgres.table("rows")\n'
            "query first:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "query second:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            0,
            [],
            [
                ("main.pietto", "query", "first", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "second", [("id", "Int", "non_null")]),
            ],
        )
    )
    assert _public(
        tmp_path / "p1",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            'source rows: Row = postgres.table("rows")\n'
            "query second:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "query first:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            0,
            [],
            [
                ("main.pietto", "query", "second", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "first", [("id", "Int", "non_null")]),
            ],
        )
    )
    assert _public(
        tmp_path / "p2",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "query first:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            'source rows: Row = postgres.table("rows")\n'
            "query second:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            0,
            [],
            [
                ("main.pietto", "query", "first", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "second", [("id", "Int", "non_null")]),
            ],
        )
    )
    assert _public(
        tmp_path / "p3",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "query first:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "query second:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            'source rows: Row = postgres.table("rows")\n'
        },
    ) == (
        (
            0,
            [],
            [
                ("main.pietto", "query", "first", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "second", [("id", "Int", "non_null")]),
            ],
        )
    )
    assert _public(
        tmp_path / "p4",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "query second:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            'source rows: Row = postgres.table("rows")\n'
            "query first:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            0,
            [],
            [
                ("main.pietto", "query", "second", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "first", [("id", "Int", "non_null")]),
            ],
        )
    )
    assert _public(
        tmp_path / "p5",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "query second:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "query first:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            'source rows: Row = postgres.table("rows")\n'
        },
    ) == (
        (
            0,
            [],
            [
                ("main.pietto", "query", "second", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "first", [("id", "Int", "non_null")]),
            ],
        )
    )


def test_complete_tuple_lookups_retain_middle_tail_and_duplicate_occurrences(
    tmp_path: Path,
) -> None:
    _, semantic = _semantic_project(
        tmp_path,
        {
            "main.pietto": _query(
                "    select:\n        a = id\n        b = id\n        c = id\n"
            )
        },
    )
    facts = _fact_set(semantic)
    relation = _relation(semantic, "main.pietto", "result")
    assert facts.find_owner(relation.owner) == (relation,)
    assert facts.find_owner(replace(relation.owner)) == ()
    assert (
        facts.environments[0].find_definition(
            cast(QueryDef, replace(relation.owner.definition))
        )
        == ()
    )
    assert tuple(item.output_name for item in relation.select_facts) == ("a", "b", "c")
    assert [item.references[0].local_name for item in relation.select_facts] == [
        "id",
        "id",
        "id",
    ]


def test_unknown_upstream_state_and_reason_propagate_without_child_inference(
    tmp_path: Path,
) -> None:
    _assert_unavailable_candidate_matrix(
        tmp_path,
        source_head=(
            'source unknown = postgres.table("unknown")\n'
            "query result:\n"
            "    from unknown\n"
        ),
        relation_status=ProjectRelationRowSchemaStatus.UNKNOWN,
        relation_reason=ProjectRelationRowSchemaReason.UPSTREAM_UNKNOWN,
        bucket_status=preservation.ProjectModuleCandidateBucketStatus.UNKNOWN,
        relation_qualifier="unknown",
    )


def test_deferred_upstream_state_and_reason_propagate_without_concretization(
    tmp_path: Path,
) -> None:
    _assert_unavailable_candidate_matrix(
        tmp_path,
        source_head=(
            _prefix() + "query pending:\n"
            "    from rows\n"
            "    group by:\n"
            "        id\n"
            "        amount\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "query result:\n"
            "    from pending\n"
        ),
        relation_status=ProjectRelationRowSchemaStatus.DEFERRED,
        relation_reason=ProjectRelationRowSchemaReason.UPSTREAM_DEFERRED,
        bucket_status=preservation.ProjectModuleCandidateBucketStatus.DEFERRED,
        relation_qualifier="pending",
    )


def test_blocked_unresolved_reference_retains_issue_root_and_empty_candidates(
    tmp_path: Path,
) -> None:
    _assert_unavailable_candidate_matrix(
        tmp_path,
        source_head="query result:\n    from missing\n",
        relation_status=ProjectRelationRowSchemaStatus.BLOCKED,
        relation_reason=ProjectRelationRowSchemaReason.UNRESOLVED_RELATION_BLOCKED,
        bucket_status=preservation.ProjectModuleCandidateBucketStatus.BLOCKED,
        relation_qualifier="missing",
        expect_issues=True,
    )


def test_ambiguous_relation_bucket_retains_every_occurrence_without_winner(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query duplicated:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "query duplicated:\n"
            "    from rows\n"
            "    select:\n"
            "        amount\n"
            "query result:\n"
            "    from duplicated\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    10,
                    1,
                    "PIE-S2001",
                    "Duplicate symbol name in relation namespace: duplicated",
                )
            ],
            None,
        )
    )


def test_local_and_module_cycles_retain_complete_roots_without_guessed_facts(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 2 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "query a:\n"
            "    from b\n"
            "\n"
            "    let qualified = b.id\n"
            "    let wrong = other.id\n"
            "    select:\n"
            "        id\n"
            "        qualified = b.id\n"
            "        wrong = other.id\n"
            "        position = rank() window(\n"
            "            order by\n"
            "                id)\n"
            "query b:\n"
            "    from a\n"
            "\n"
            "    let qualified = a.id\n"
            "    let wrong = other.id\n"
            "    select:\n"
            "        id\n"
            "        qualified = a.id\n"
            "        wrong = other.id\n"
            "        position = rank() window(\n"
            "            order by\n"
            "                id)\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    14,
                    5,
                    "PIE-S2302",
                    "Relation cycle detected: a -> b -> a",
                ),
                (
                    "main.pietto",
                    10,
                    20,
                    "PIE-S2103",
                    "Unsupported window computation for function rank: relation context requires "
                    "canonical window input scope facts",
                ),
                (
                    "main.pietto",
                    22,
                    20,
                    "PIE-S2103",
                    "Unsupported window computation for function rank: relation context requires "
                    "canonical window input scope facts",
                ),
            ],
            None,
        )
    )
    assert _public(
        tmp_path / "p1",
        {
            "a.pietto": 'from "b.pietto" import (\n    query b as B)\n',
            "b.pietto": 'from "a.pietto" import (\n    query a as A)\n',
        },
    ) == (
        (
            1,
            [
                (
                    "b.pietto",
                    1,
                    6,
                    "PIE-S2703",
                    "Module import cycle detected: a.pietto -> b.pietto -> a.pietto",
                ),
                (
                    "a.pietto",
                    2,
                    11,
                    "PIE-S2705",
                    'Unknown imported declaration: query b from "b.pietto"',
                ),
                (
                    "b.pietto",
                    2,
                    11,
                    "PIE-S2705",
                    'Unknown imported declaration: query a from "a.pietto"',
                ),
            ],
            None,
        )
    )


def test_let_binding_ledger_preserves_source_order_duplicates_visibility_and_status(
    tmp_path: Path,
) -> None:
    source = _query(
        "\n"
        "    let first = id + 1\n"
        "    let repeated = first + 1\n"
        "    let repeated = amount + 1\n"
        "    group by:\n"
        "        id\n"
        "    select:\n"
        "        id\n"
        "        projected = repeated\n"
        "        total = sum(id)\n"
        "    having:\n"
        "        sum(repeated) > 0\n"
        "    order by:\n"
        "        repeated\n"
    )
    _assert_duplicate_let_refusal(
        tmp_path / "duplicate-ledger-let",
        source,
        ("first", "repeated", "repeated"),
        (2,),
    )
    _, semantic = _semantic_project(
        tmp_path / "distinct-ledger-lets",
        {
            "main.pietto": _query(
                "    let first = id + 1\n"
                "    let second = first + 1\n"
                "    let third = amount + 1\n"
                "    select:\n"
                "        a = first\n"
                "        b = second\n"
                "        c = third\n"
            )
        },
    )
    relation = _relation(semantic, "main.pietto", "result")
    assert tuple(item.binding.name for item in relation.let_bindings) == (
        "first",
        "second",
        "third",
    )
    assert tuple(item.binding_ordinal for item in relation.let_bindings) == (0, 1, 2)
    assert relation.let_bindings[1].references[0].let_candidates == (
        relation.let_bindings[0].binding,
    )
    assert relation.let_scope_facts is not None
    assert relation.let_scope_facts.status is ProjectLetScopeFactsStatus.CONCRETE
    assert tuple(item.output_name for item in relation.select_facts) == ("a", "b", "c")
    for binding, selected in zip(
        relation.let_bindings, relation.select_facts, strict=True
    ):
        assert len(selected.references) == 1
        assert selected.references[0].let_candidates == (binding.binding,)
        assert selected.references[0].let_candidates[0] is binding.binding
        assert (
            selected.references[0].status
            is preservation.ProjectModuleCandidateBucketStatus.CONCRETE
        )

    _, qualified_semantic = _semantic_project(
        tmp_path / "qualified",
        {
            "main.pietto": _query(
                "\n"
                "    let id = amount\n"
                "    let missing = amount\n"
                "    let qualified = rows.id\n"
                "    select:\n"
                "        existing = rows.id\n"
                "        absent = rows.missing\n"
                "        bare = id\n"
            )
        },
    )
    qualified_relation = _relation(qualified_semantic, "main.pietto", "result")
    qualified_let = qualified_relation.let_bindings[2].references[0]
    existing = qualified_relation.select_facts[0].references[0]
    absent = qualified_relation.select_facts[1].references[0]
    bare = qualified_relation.select_facts[2].references[0]
    for reference in (qualified_let, existing):
        assert type(reference.expression) is DottedNameExpr
        assert reference.input_field is not None
        assert reference.input_field.name == "id"
        assert reference.let_candidates == ()
        assert reference.selected_output_candidates == ()
        assert (
            reference.status is preservation.ProjectModuleCandidateBucketStatus.CONCRETE
        )
    assert type(absent.expression) is DottedNameExpr
    assert absent.input_field is None
    assert absent.let_candidates == ()
    assert absent.selected_output_candidates == ()
    assert absent.status is preservation.ProjectModuleCandidateBucketStatus.ABSENT
    assert bare.input_field is not None
    assert bare.let_candidates == (qualified_relation.let_bindings[0].binding,)
    with pytest.raises(ValueError, match="cannot carry local candidates"):
        replace(
            existing,
            let_candidates=(qualified_relation.let_bindings[0].binding,),
        )
    with pytest.raises(ValueError, match="cannot carry local candidates"):
        replace(
            existing,
            selected_output_candidates=(qualified_relation.select_facts[0].item,),
        )
    with pytest.raises(ValueError, match="require an input field"):
        replace(
            absent,
            status=preservation.ProjectModuleCandidateBucketStatus.CONCRETE,
        )


def test_let_derived_output_preserves_type_nullability_origin_dependency_and_role(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "\n"
            "    let total = id + 1\n"
            "    select:\n"
            "        total\n"
        },
    ) == ((0, [], [("main.pietto", "query", "result", [("total", "Int", "unknown")])]))


def test_select_output_collision_preserves_every_candidate_and_never_overwrites(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 2 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        value = id\n"
            "        value = amount\n"
        },
    ) == (
        (
            1,
            [("main.pietto", 10, 9, "PIE-S2305", "Duplicate projection field: value")],
            None,
        )
    )
    assert _public(
        tmp_path / "p1",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    group by:\n"
            "        category\n"
            "    select:\n"
            "        category\n"
            "        total = sum(id)\n"
            "        total = sum(amount)\n"
            "    having:\n"
            "        total > 0\n"
            "    order by:\n"
            "        total\n"
        },
    ) == (
        (
            1,
            [("main.pietto", 13, 9, "PIE-S2305", "Duplicate projection field: total")],
            None,
        )
    )


def test_group_keys_preserve_source_order_visibility_fields_and_result_roles(
    tmp_path: Path,
) -> None:
    source = _query(
        "    group by:\n        category\n        id\n"
        "    select:\n        category\n        id\n        total = sum(amount)\n"
    )
    _, semantic = _semantic_project(tmp_path, {"main.pietto": source})
    relation = _relation(semantic, "main.pietto", "result")
    assert tuple(
        cast(NameExpr, item.key).name for item in relation.group_key_occurrences
    ) == (
        "category",
        "id",
    )
    assert relation.state.schema is not None
    assert tuple(
        field.result_role for field in relation.state.schema.fields.values()
    ) == (
        ProjectRowResultRole.GROUP_KEY,
        ProjectRowResultRole.GROUP_KEY,
        ProjectRowResultRole.AGGREGATE_RESULT,
    )

    _, let_semantic = _semantic_project(
        tmp_path / "let-backed",
        {
            "main.pietto": _query(
                "\n"
                "    let category_key = rows.category\n"
                "    let bucket = category_key\n"
                "    let id_key = id\n"
                "    group by:\n"
                "        bucket\n"
                "        id_key\n"
                "    select:\n"
                "        category\n"
                "        id\n"
                "        total = count()\n"
            )
        },
    )
    let_relation = _relation(let_semantic, "main.pietto", "result")
    let_group_dependencies = tuple(
        fact
        for fact in let_relation.clause_dependencies
        if fact.role is preservation.ProjectModuleFactOccurrenceRole.GROUP_KEY
    )
    assert tuple(fact.source_ordinal for fact in let_group_dependencies) == (0, 1)
    assert (
        tuple(fact.source_occurrence for fact in let_group_dependencies)
        == let_relation.group_key_occurrences
    )
    assert tuple(
        tuple(field.name for field in fact.target_fields)
        for fact in let_group_dependencies
    ) == (("category",), ("id",))
    assert all(
        fact.target_occurrences == (fact.source_occurrence,)
        and fact.status is preservation.ProjectModuleCandidateBucketStatus.CONCRETE
        for fact in let_group_dependencies
    )

    for case, body in {
        "nonconcrete-let": (
            "\n"
            "    let key = category\n"
            "    let key = id\n"
            "    group by:\n"
            "        key\n"
            "    select:\n"
            "        category\n"
            "        total = count()\n"
        ),
        "nonconcrete-shadowing-input": (
            "\n"
            "    let category = id\n"
            "    let category = amount\n"
            "    group by:\n"
            "        category\n"
            "    select:\n"
            "        category\n"
            "        total = count()\n"
        ),
        "wrong-qualifier": (
            "    group by:\n"
            "        other.category\n"
            "    select:\n"
            "        category\n"
            "        total = count()\n"
        ),
        "non-direct-let": (
            "\n"
            "    let key = id + 1\n"
            "    group by:\n"
            "        key\n"
            "    select:\n"
            "        id\n"
            "        total = count()\n"
        ),
    }.items():
        if case in {"nonconcrete-let", "nonconcrete-shadowing-input"}:
            name = "key" if case == "nonconcrete-let" else "category"
            _assert_duplicate_let_refusal(
                tmp_path / case, _query(body), (name, name), (1,)
            )
            continue
        _, unavailable_semantic = _semantic_project(
            tmp_path / case,
            {"main.pietto": _query(body)},
        )
        unavailable_relation = _relation(unavailable_semantic, "main.pietto", "result")
        unavailable = next(
            fact
            for fact in unavailable_relation.clause_dependencies
            if fact.role is preservation.ProjectModuleFactOccurrenceRole.GROUP_KEY
        )
        assert unavailable.target_occurrences == ()
        assert unavailable.target_fields == ()
        assert (
            unavailable.status
            is preservation.ProjectModuleCandidateBucketStatus.UNKNOWN
        )

    for case, body in {
        "unsupported-aggregate": (
            "    group by:\n"
            "        category\n"
            "    select:\n"
            "        category\n"
            "        total = sum(category)\n"
        ),
        "duplicate-aggregate-alias-reversed": (
            "    group by:\n"
            "        category\n"
            "    select:\n"
            "        category\n"
            "        total = sum(amount)\n"
            "        total = sum(id)\n"
        ),
    }.items():
        _, independent_failure_semantic = _semantic_project(
            tmp_path / case,
            {"main.pietto": _query(body)},
        )
        independent_failure = _relation(
            independent_failure_semantic,
            "main.pietto",
            "result",
        )
        group_dependency = next(
            fact
            for fact in independent_failure.clause_dependencies
            if fact.role is preservation.ProjectModuleFactOccurrenceRole.GROUP_KEY
        )
        assert group_dependency.target_occurrences == (
            group_dependency.source_occurrence,
        )
        assert tuple(field.name for field in group_dependency.target_fields) == (
            "category",
        )
        assert (
            group_dependency.status
            is preservation.ProjectModuleCandidateBucketStatus.CONCRETE
        )

    _, duplicate_group_semantic = _semantic_project(
        tmp_path / "duplicate-group",
        {
            "main.pietto": _query(
                "    group by:\n"
                "        category\n"
                "        category\n"
                "    select:\n"
                "        category\n"
                "        total = count()\n"
            )
        },
    )
    duplicate_group = _relation(duplicate_group_semantic, "main.pietto", "result")
    duplicate_dependencies = tuple(
        fact
        for fact in duplicate_group.clause_dependencies
        if fact.role is preservation.ProjectModuleFactOccurrenceRole.GROUP_KEY
    )
    assert len(duplicate_dependencies) == 2
    assert tuple(fact.source_ordinal for fact in duplicate_dependencies) == (0, 1)
    assert (
        tuple(fact.source_occurrence for fact in duplicate_dependencies)
        == duplicate_group.group_key_occurrences
    )
    assert all(
        fact.target_occurrences == (fact.source_occurrence,)
        and tuple(field.name for field in fact.target_fields) == ("category",)
        and fact.status is preservation.ProjectModuleCandidateBucketStatus.CONCRETE
        for fact in duplicate_dependencies
    )
    assert duplicate_group.state.status is ProjectRelationRowSchemaStatus.UNKNOWN
    assert (
        duplicate_group.state.reason
        is ProjectRelationRowSchemaReason.DUPLICATE_GROUP_KEY
    )

    for case, keys in {
        "valid-before-wrong": ("category", "other.id"),
        "wrong-before-valid": ("other.id", "category"),
    }.items():
        _, mixed_semantic = _semantic_project(
            tmp_path / case,
            {
                "main.pietto": _query(
                    "    group by:\n"
                    + "".join(f"        {key}\n" for key in keys)
                    + "    select:\n"
                    "        category\n"
                    "        total = count()\n"
                )
            },
        )
        mixed = _relation(mixed_semantic, "main.pietto", "result")
        mixed_dependencies = tuple(
            fact
            for fact in mixed.clause_dependencies
            if fact.role is preservation.ProjectModuleFactOccurrenceRole.GROUP_KEY
        )
        assert tuple(fact.source_ordinal for fact in mixed_dependencies) == (0, 1)
        for key, dependency in zip(keys, mixed_dependencies, strict=True):
            if key == "category":
                assert dependency.target_occurrences == (dependency.source_occurrence,)
                assert tuple(field.name for field in dependency.target_fields) == (
                    "category",
                )
                assert (
                    dependency.status
                    is preservation.ProjectModuleCandidateBucketStatus.CONCRETE
                )
            else:
                assert dependency.target_occurrences == ()
                assert dependency.target_fields == ()
                assert (
                    dependency.status
                    is preservation.ProjectModuleCandidateBucketStatus.UNKNOWN
                )


def test_aggregate_results_preserve_function_arguments_type_nullability_origin_and_role(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
            "        total = sum(amount)\n"
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "main.pietto",
                    "query",
                    "result",
                    [("id", "Int", "non_null"), ("total", "Int", "nullable")],
                )
            ],
        )
    )


def test_aggregate_dependency_occurrences_preserve_repetition_before_derived_dedup(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        total = sum(amount + amount)\n"
        },
    ) == ((0, [], [("main.pietto", "query", "result", [("total", "Int", "nullable")])]))


def test_satisfying_aggregate_candidate_bucket_preserves_all_matches_without_first_winner(
    tmp_path: Path,
) -> None:
    source = _query(
        "\n"
        "    let gross = amount\n"
        "    group by:\n"
        "        id\n"
        "    select:\n"
        "        id\n"
        "        first = sum(gross)\n"
        "        second = sum(gross)\n"
        "        position = rank() window(\n"
        "            order by\n"
        "                id)\n"
        "        sequence = row_number() window(\n"
        "            order by\n"
        "                first)\n"
        "        dense = dense_rank() window(\n"
        "            order by\n"
        "                second)\n"
        "    having:\n"
        "        sum(gross) > 0\n"
    )
    _, semantic = _semantic_project(tmp_path, {"main.pietto": source})
    relation = _relation(semantic, "main.pietto", "result")
    satisfying = tuple(
        fact
        for fact in relation.clause_dependencies
        if fact.role is preservation.ProjectModuleFactOccurrenceRole.SATISFYING
    )
    assert len(satisfying) == 1
    assert tuple(
        cast(SelectItem, item).alias for item in satisfying[0].target_occurrences
    ) == (
        "first",
        "second",
    )
    assert (
        satisfying[0].status
        is preservation.ProjectModuleCandidateBucketStatus.AMBIGUOUS
    )
    assert relation.state.status is ProjectRelationRowSchemaStatus.BLOCKED
    assert tuple(
        output.selected_output_ordinal for output in relation.window_outputs
    ) == (3, 4, 5)
    assert all(
        isinstance(output.analysis, WindowExpressionAnalysis)
        and output.project_fact is None
        and output.retained_project_fact is not None
        and output.retained_project_fact.semantic_fact
        is cast(WindowExpressionAnalysis, output.analysis).semantic_fact
        and output.status is preservation.ProjectModuleCandidateBucketStatus.BLOCKED
        and output.reason == relation.state.reason.value
        for output in relation.window_outputs
    )
    assert tuple(output.output_name for output in relation.window_outputs) == (
        "position",
        "sequence",
        "dense",
    )

    for count, window_source in (
        (0, ""),
        (
            1,
            "        position = rank() window(\n"
            "            order by\n"
            "                id)\n",
        ),
    ):
        matrix_source = _query(
            "\n"
            "    let gross = amount\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
            "        first = sum(gross)\n"
            "        second = sum(gross)\n"
            + window_source
            + "    having:\n        sum(gross) > 0\n"
        )
        _, matrix_semantic = _semantic_project(
            tmp_path / f"window-count-{count}",
            {"main.pietto": matrix_source},
        )
        matrix_relation = _relation(matrix_semantic, "main.pietto", "result")
        matrix_satisfying = next(
            fact
            for fact in matrix_relation.clause_dependencies
            if fact.role is preservation.ProjectModuleFactOccurrenceRole.SATISFYING
        )
        assert tuple(
            cast(SelectItem, item).alias
            for item in matrix_satisfying.target_occurrences
        ) == ("first", "second")
        assert (
            matrix_satisfying.status
            is preservation.ProjectModuleCandidateBucketStatus.AMBIGUOUS
        )
        assert matrix_relation.state.status is ProjectRelationRowSchemaStatus.BLOCKED
        assert len(matrix_relation.window_outputs) == count
        assert all(
            output.project_fact is None
            and output.retained_project_fact is not None
            and output.status is preservation.ProjectModuleCandidateBucketStatus.BLOCKED
            and output.reason == matrix_relation.state.reason.value
            for output in matrix_relation.window_outputs
        )

    upstream = _relation(semantic, "main.pietto", "rows")
    assert relation.resolution is not None
    assert relation.let_scope_facts is not None
    assert relation.aggregate_grouped_clause_readiness is not None
    assert upstream.state.schema is not None
    _, raw_window_outputs = preservation._window_output_facts(
        owner=relation.owner,
        definition=cast(QueryDef, relation.owner.definition),
        input_schema=upstream.state.schema,
        upstream_symbol=preservation._project_symbol_for_resolution(
            relation.resolution
        ),
        let_scope=relation.let_scope_facts,
        base_state=relation.aggregate_grouped_clause_readiness.finalization.state,
        capabilities=_fact_set(semantic).capabilities,
    )
    assert all(output.project_fact is not None for output in raw_window_outputs)
    assert all(
        output.retained_project_fact is output.project_fact
        for output in raw_window_outputs
    )
    suppressed_window_outputs = (
        preservation._suppress_window_project_facts_after_clause_ambiguity(
            state=relation.state,
            clause_dependencies=relation.clause_dependencies,
            window_outputs=raw_window_outputs,
        )
    )
    for raw_output, suppressed_output in zip(
        raw_window_outputs,
        suppressed_window_outputs,
        strict=True,
    ):
        assert suppressed_output.item is raw_output.item
        assert suppressed_output.signature_fact is raw_output.signature_fact
        assert suppressed_output.analysis is raw_output.analysis
        assert suppressed_output.diagnostics is raw_output.diagnostics
        assert suppressed_output.project_fact is None
        assert suppressed_output.retained_project_fact is raw_output.project_fact
    retained_roles = tuple(
        tuple(
            (
                occurrence.role,
                occurrence.target.name,
                occurrence.target_result_role,
            )
            for occurrence in cast(
                preservation.WindowResultProjectFact,
                output.retained_project_fact,
            ).dependency_occurrences
        )
        for output in relation.window_outputs
    )
    assert retained_roles == (
        (
            (WindowDependencyRole.RELATION_INPUT, "rows", None),
            (WindowDependencyRole.WINDOW_ORDER, "id", ProjectRowResultRole.GROUP_KEY),
        ),
        (
            (WindowDependencyRole.RELATION_INPUT, "rows", None),
            (
                WindowDependencyRole.WINDOW_ORDER,
                "first",
                ProjectRowResultRole.AGGREGATE_RESULT,
            ),
        ),
        (
            (WindowDependencyRole.RELATION_INPUT, "rows", None),
            (
                WindowDependencyRole.WINDOW_ORDER,
                "second",
                ProjectRowResultRole.AGGREGATE_RESULT,
            ),
        ),
    )

    _, navigation_semantic = _semantic_project(
        tmp_path / "navigation-window",
        {
            "main.pietto": _query(
                "\n"
                "    let gross = amount\n"
                "    group by:\n"
                "        id\n"
                "    select:\n"
                "        id\n"
                "        first = sum(gross)\n"
                "        second = sum(gross)\n"
                "        previous = lag(first, 2, second) window(\n"
                "            partition by\n"
                "                id,\n"
                "                id\n"
                "            order by\n"
                "                first,\n"
                "                first)\n"
                "    having:\n"
                "        sum(gross) > 0\n"
            )
        },
    )
    navigation_relation = _relation(
        navigation_semantic,
        "main.pietto",
        "result",
    )
    navigation_output = navigation_relation.window_outputs[0]
    navigation_project = navigation_output.retained_project_fact
    assert navigation_output.project_fact is None
    assert navigation_project is not None
    assert tuple(
        (
            occurrence.global_ordinal,
            occurrence.role_ordinal,
            occurrence.role,
            occurrence.target.name,
            occurrence.target_result_role,
        )
        for occurrence in navigation_project.dependency_occurrences
    ) == (
        (
            0,
            0,
            WindowDependencyRole.WINDOW_ARGUMENT,
            "first",
            ProjectRowResultRole.AGGREGATE_RESULT,
        ),
        (
            1,
            0,
            WindowDependencyRole.WINDOW_DEFAULT,
            "second",
            ProjectRowResultRole.AGGREGATE_RESULT,
        ),
        (
            2,
            0,
            WindowDependencyRole.WINDOW_PARTITION,
            "id",
            ProjectRowResultRole.GROUP_KEY,
        ),
        (
            3,
            1,
            WindowDependencyRole.WINDOW_PARTITION,
            "id",
            ProjectRowResultRole.GROUP_KEY,
        ),
        (
            4,
            0,
            WindowDependencyRole.WINDOW_ORDER,
            "first",
            ProjectRowResultRole.AGGREGATE_RESULT,
        ),
        (
            5,
            1,
            WindowDependencyRole.WINDOW_ORDER,
            "first",
            ProjectRowResultRole.AGGREGATE_RESULT,
        ),
    )
    assert tuple(
        (edge.role, edge.target.name, edge.target_result_role)
        for edge in navigation_project.dependency_edges
    ) == (
        (
            WindowDependencyRole.WINDOW_ARGUMENT,
            "first",
            ProjectRowResultRole.AGGREGATE_RESULT,
        ),
        (
            WindowDependencyRole.WINDOW_DEFAULT,
            "second",
            ProjectRowResultRole.AGGREGATE_RESULT,
        ),
        (
            WindowDependencyRole.WINDOW_PARTITION,
            "id",
            ProjectRowResultRole.GROUP_KEY,
        ),
        (
            WindowDependencyRole.WINDOW_ORDER,
            "first",
            ProjectRowResultRole.AGGREGATE_RESULT,
        ),
    )
    with pytest.raises(
        ValueError,
        match="Clause-ambiguous supported window output must retain",
    ):
        _replace_window_in_final_semantic(
            semantic,
            relation,
            relation.window_outputs[0],
            replace(
                relation.window_outputs[0],
                retained_project_fact=None,
            ),
        )
    with pytest.raises(
        ValueError,
        match="Clause-ambiguous semantic facts cannot publish window project evidence",
    ):
        replace(relation, window_outputs=raw_window_outputs)


def test_grouped_order_let_candidate_bucket_preserves_all_matching_outputs(
    tmp_path: Path,
) -> None:
    source = _query(
        "\n"
        "    let key = id\n"
        "    group by:\n"
        "        id\n"
        "    select:\n"
        "        first = id\n"
        "        second = id\n"
        "        total = sum(amount)\n"
        "        position = rank() window(\n"
        "            order by\n"
        "                first)\n"
        "        sequence = row_number() window(\n"
        "            order by\n"
        "                second)\n"
        "        dense = dense_rank() window(\n"
        "            order by\n"
        "                first)\n"
        "    order by:\n"
        "        key\n"
    )
    _, semantic = _semantic_project(tmp_path, {"main.pietto": source})
    relation = _relation(semantic, "main.pietto", "result")
    order = tuple(
        fact
        for fact in relation.clause_dependencies
        if fact.role is preservation.ProjectModuleFactOccurrenceRole.GROUPED_ORDER
    )[0]
    assert tuple(cast(SelectItem, item).alias for item in order.target_occurrences) == (
        "first",
        "second",
    )
    assert order.status is preservation.ProjectModuleCandidateBucketStatus.AMBIGUOUS
    assert relation.state.status is ProjectRelationRowSchemaStatus.BLOCKED
    assert tuple(
        output.selected_output_ordinal for output in relation.window_outputs
    ) == (3, 4, 5)
    assert all(
        isinstance(output.analysis, WindowExpressionAnalysis)
        and output.project_fact is None
        and output.retained_project_fact is not None
        and output.retained_project_fact.semantic_fact
        is cast(WindowExpressionAnalysis, output.analysis).semantic_fact
        and output.status is preservation.ProjectModuleCandidateBucketStatus.BLOCKED
        and output.reason == relation.state.reason.value
        for output in relation.window_outputs
    )
    for count, window_source in (
        (0, ""),
        (
            1,
            "        position = rank() window(\n"
            "            order by\n"
            "                first)\n",
        ),
    ):
        matrix_source = _query(
            "\n"
            "    let key = id\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        first = id\n"
            "        second = id\n"
            "        total = sum(amount)\n"
            + window_source
            + "    order by:\n        key\n"
        )
        _, matrix_semantic = _semantic_project(
            tmp_path / f"window-count-{count}",
            {"main.pietto": matrix_source},
        )
        matrix_relation = _relation(matrix_semantic, "main.pietto", "result")
        matrix_order = next(
            fact
            for fact in matrix_relation.clause_dependencies
            if fact.role is preservation.ProjectModuleFactOccurrenceRole.GROUPED_ORDER
        )
        assert tuple(
            cast(SelectItem, item).alias for item in matrix_order.target_occurrences
        ) == ("first", "second")
        assert (
            matrix_order.status
            is preservation.ProjectModuleCandidateBucketStatus.AMBIGUOUS
        )
        assert matrix_relation.state.status is ProjectRelationRowSchemaStatus.BLOCKED
        assert len(matrix_relation.window_outputs) == count
        assert all(
            output.project_fact is None
            and output.retained_project_fact is not None
            and output.status is preservation.ProjectModuleCandidateBucketStatus.BLOCKED
            and output.reason == matrix_relation.state.reason.value
            for output in matrix_relation.window_outputs
        )
    forged_order = replace(
        order,
        status=preservation.ProjectModuleCandidateBucketStatus.CONCRETE,
    )
    forged_clause_dependencies = tuple(
        forged_order if fact is order else fact for fact in relation.clause_dependencies
    )
    assert relation.aggregate_grouped_clause_readiness is not None
    assert relation.input_state is not None
    forged_state = preservation._reduce_window_outputs_to_state(
        definition=cast(QueryDef, relation.owner.definition),
        base_state=relation.aggregate_grouped_clause_readiness.finalization.state,
        outputs=relation.window_outputs,
        input_schema=relation.input_state.schema,
    )
    forged_relation = replace(
        relation,
        clause_dependencies=forged_clause_dependencies,
        state=forged_state,
    )
    with pytest.raises(ValueError, match="exact existing-fact projection"):
        _replace_relation_in_final_semantic(
            semantic,
            relation,
            forged_relation,
        )

    _, chained_semantic = _semantic_project(
        tmp_path / "chained",
        {
            "main.pietto": _query(
                "\n"
                "    let key = category\n"
                "    let bucket = key\n"
                "    group by:\n"
                "        category\n"
                "    select:\n"
                "        category\n"
                "        total = count()\n"
                "    order by:\n"
                "        bucket\n"
            )
        },
    )
    chained_relation = _relation(chained_semantic, "main.pietto", "result")
    chained_order = next(
        fact
        for fact in chained_relation.clause_dependencies
        if fact.role is preservation.ProjectModuleFactOccurrenceRole.GROUPED_ORDER
    )
    assert chained_order.target_occurrences == (chained_relation.select_facts[0].item,)
    assert tuple(field.name for field in chained_order.target_fields) == ("category",)
    assert (
        chained_order.status is preservation.ProjectModuleCandidateBucketStatus.CONCRETE
    )


def test_aggregate_grouped_concrete_unknown_deferred_and_blocked_states_are_atomic(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 4 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        total = sum(amount)\n"
        },
    ) == ((0, [], [("main.pietto", "query", "result", [("total", "Int", "nullable")])]))
    assert _public(
        tmp_path / "p1",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        total = sum(missing)\n"
        },
    ) == ((1, [("main.pietto", 9, 21, "PIE-S2102", "Unknown field: missing")], None))
    assert _public(
        tmp_path / "p2",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    8,
                    5,
                    "PIE-S2320",
                    "Grouped output without an aggregate is not supported yet",
                )
            ],
            None,
        )
    )
    assert _public(
        tmp_path / "p3",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "\n"
            "    let gross = amount\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
            "        a = sum(gross)\n"
            "        b = sum(gross)\n"
            "    having:\n"
            "        sum(gross) > 0\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    6,
                    1,
                    "PIE-S2333",
                    "Project relation semantic completion is unavailable: result",
                )
            ],
            None,
        )
    )


def test_all_window_families_preserve_complete_composite_analysis(
    tmp_path: Path,
) -> None:
    identities = (
        "row_number",
        "rank",
        "dense_rank",
        "percent_rank",
        "cume_dist",
        "ntile",
        "lag",
        "lead",
        "first_value",
        "last_value",
        "nth_value",
    )
    _, semantic = _semantic_project(
        tmp_path,
        {"main.pietto": _query(_window_lines(identities))},
    )
    relation = _relation(semantic, "main.pietto", "result")
    assert relation.state.status is ProjectRelationRowSchemaStatus.CONCRETE
    assert (
        tuple(
            cast(WindowExpressionAnalysis, output.analysis).semantic_fact.identity.name
            for output in relation.window_outputs
        )
        == identities
    )
    assert all(
        isinstance(output.analysis, WindowExpressionAnalysis)
        and output.project_fact is not None
        and output.retained_project_fact is output.project_fact
        for output in relation.window_outputs
    )
    canonical_by_identity = {
        fact.identity.name: fact
        for fact in preservation._CANONICAL_WINDOW_SIGNATURE_FACTS
    }
    assert all(
        output.signature_fact
        is canonical_by_identity[
            cast(WindowExpressionAnalysis, output.analysis).semantic_fact.identity.name
        ]
        for output in relation.window_outputs
    )
    ntile_output = relation.window_outputs[5]
    ntile_analysis = cast(WindowExpressionAnalysis, ntile_output.analysis)
    assert ntile_analysis.distribution_fact is not None
    with pytest.raises(ValueError, match="exact existing family payload"):
        replace(
            ntile_output,
            analysis=replace(
                ntile_analysis,
                distribution_fact=replace(
                    ntile_analysis.distribution_fact,
                    bucket_count=7,
                ),
            ),
        )
    foreign_state = replace(
        relation.state,
        status=ProjectRelationRowSchemaStatus.BLOCKED,
        schema=None,
        reason=ProjectRelationRowSchemaReason.CONFLICTING_WINDOW_RESULT_FACTS,
    )
    foreign_relation = replace(relation, state=foreign_state)
    with pytest.raises(ValueError, match="deterministic existing window reduction"):
        _replace_relation_in_final_semantic(
            semantic,
            relation,
            foreign_relation,
        )


def test_named_windows_publish_project_facts_after_semantic_resolution(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    let root = window()\n"
            "    let ordered = window(\n"
            "        partition by\n"
            "            category\n"
            "        order by\n"
            "            id)\n"
            "    let alias_window = window ordered\n"
            "    let framed = window ordered(\n"
            "        rows current row)\n"
            "    select:\n"
            "        inline = row_number() window(\n"
            "            order by\n"
            "                id)\n"
            "        direct = row_number() window ordered\n"
            "        extended = row_number() window root(\n"
            "            order by\n"
            "                id)\n"
            "        alias = row_number() window alias_window\n"
            "        frame_value = first_value(amount) ignore nulls window "
            "ordered\n"
            "        frame_value_inherited = first_value(amount) window "
            "framed\n"
            "        inherited_frame = row_number() window framed\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    28,
                    27,
                    "PIE-S2104",
                    "Invalid window frame for function row_number: explicit ROWS frame is not allowed",
                )
            ],
            None,
        )
    )


@pytest.mark.parametrize(
    ("reference", "declarations", "code"),
    (
        (
            "duplicate",
            "    let duplicate = window(\n"
            "        order by\n"
            "            id)\n"
            "    let duplicate = window(\n"
            "        order by\n"
            "            id)\n",
            "PIE-S2110",
        ),
        ("missing", "", "PIE-S2111"),
        (
            "a",
            "    let a = window b\n    let b = window a\n",
            "PIE-S2112",
        ),
        (
            "child",
            "    let base = window(\n"
            "        order by\n"
            "            id)\n"
            "    let child = window base(\n"
            "        order by\n"
            "            id)\n",
            "PIE-S2113",
        ),
        (
            "keyed",
            "    let keyed = window(\n        order by\n            nothere)\n",
            "PIE-S2102",
        ),
    ),
)
def test_named_window_resolution_diagnostics_remain_project_failures(
    tmp_path: Path,
    reference: str,
    declarations: str,
    code: str,
) -> None:
    checked = _checked(
        tmp_path,
        {
            "main.pietto": _query(
                declarations
                + "    select:\n"
                + f"        result = row_number() window {reference}\n"
            )
        },
    )
    assert [item.code for item in checked.diagnostics] == [code]


def test_a_binding_of_unknown_type_or_with_an_error_leaves_other_clauses_typed(
    tmp_path: Path,
) -> None:
    """Beside a binding of unknown type (`k = null`) or with an error of its
    own, a window that reads no binding or only bindings of known type is
    analyzed, the WHERE is typed and a selected read of a binding of known
    type is typed, so each reports only its own errors, as in a single file;
    a window that reads the binding of unknown type then leaves the relation
    to PIE-S2333. Before, every window there was PIE-S2103 `relation context
    requires canonical window input scope facts`, the WHERE was not checked,
    `v = h` was PIE-S2333, and a window that read `f` was PIE-S2333 too."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query erroneous:\n"
            "    from rows\n"
            "\n"
            "    let w = lower(amount)\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window(\n"
            "            order by\n"
            "                id)\n"
            "query unread:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window(\n"
            "            order by\n"
            "                id)\n"
            "query known:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let f = id\n"
            "    let h = f\n"
            "    select:\n"
            "        id\n"
            "        v = h\n"
            "        rn = row_number() window(\n"
            "            order by\n"
            "                id)\n"
            "query reading:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let f = id\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window(\n"
            "            partition by\n"
            "                f\n"
            "            order by\n"
            "                id)\n"
            "query nulled:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let f = id\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window(\n"
            "            partition by\n"
            "                k\n"
            "            order by\n"
            "                id)\n"
            "query never:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    where amount == k\n"
            "    select:\n"
            "        id\n"
            "query filtered:\n"
            "    from rows\n"
            "\n"
            "    let w = lower(amount)\n"
            '    where w == "a" and lower(id) == "b"\n'
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    9,
                    13,
                    "PIE-S2104",
                    "Invalid argument type for function lower at position 1: expected Text, got Int",
                ),
                (
                    "main.pietto",
                    48,
                    1,
                    "PIE-S2333",
                    "Project relation semantic completion is unavailable: nulled",
                ),
                (
                    "main.pietto",
                    64,
                    11,
                    "PIE-S2105",
                    "Invalid operands for operator ==: comparison with null is never true; write `is "
                    "None` instead",
                ),
                (
                    "main.pietto",
                    70,
                    13,
                    "PIE-S2104",
                    "Invalid argument type for function lower at position 1: expected Text, got Int",
                ),
                (
                    "main.pietto",
                    71,
                    24,
                    "PIE-S2104",
                    "Invalid argument type for function lower at position 1: expected Text, got Int",
                ),
            ],
            None,
        )
    )


def test_a_repeated_output_name_is_pie_s2305_at_each_later_item(tmp_path: Path) -> None:
    """A SELECT item of a relation without JOIN inputs that repeats an
    earlier output name is PIE-S2305 at the item, as in a single file, also
    for a computed, aggregate or window output and beside a `let:` binding of
    unknown type. Before, such a relation reported only a bare PIE-S2333."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query direct:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        id\n"
            "        id\n"
            "query renamed:\n"
            "    from rows\n"
            "    select:\n"
            "        x = id\n"
            "        x = lower(category)\n"
            "query grouped:\n"
            "    from rows\n"
            "    group by:\n"
            "        category\n"
            "    select:\n"
            "        category\n"
            "        c = count()\n"
            "        c = max(id)\n"
            "query windowed:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        r = rank() window(\n"
            "            order by\n"
            "                id)\n"
            "        r = rank() window(\n"
            "            order by\n"
            "                id)\n"
            "query nulled:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    select:\n"
            "        id\n"
            "        id\n"
        },
    ) == (
        (
            1,
            [
                ("main.pietto", 10, 9, "PIE-S2305", "Duplicate projection field: id"),
                ("main.pietto", 11, 9, "PIE-S2305", "Duplicate projection field: id"),
                ("main.pietto", 16, 9, "PIE-S2305", "Duplicate projection field: x"),
                ("main.pietto", 24, 9, "PIE-S2305", "Duplicate projection field: c"),
                ("main.pietto", 32, 9, "PIE-S2305", "Duplicate projection field: r"),
                ("main.pietto", 41, 9, "PIE-S2305", "Duplicate projection field: id"),
            ],
            None,
        )
    )


def test_a_repeated_output_name_reports_as_in_a_single_file(
    tmp_path: Path,
) -> None:
    """Each query reports as in a single file: its diagnostics equal those
    of a single-file `check` of the same text, and the pins below fix the examples.

    - a repeated unknown bare name, aliased or not, is PIE-S2305 alone, and
      the earlier item reports its unknown field (`plain`, `renamed`,
      `known`, `grouped`, `joined`, `joined_grouped`,
      `joined_grouped_renamed`), also in a grouped JOIN whose WHERE or
      `let:` fails (`joined_grouped_filtered`, `joined_grouped_let`,
      `joined_grouped_renamed_filtered`, `joined_grouped_renamed_let`);
    - a repeated dotted field, computed output or bare name that is ambiguous
      in a JOIN (PIE-S2335), aliased or not, also reports its own errors
      (`fields`, `joined_fields`, `ambiguous`, `aliased`, `aliased_filtered`,
      `aliased_let`), also in a grouped JOIN whose WHERE holds, where a
      repeated aggregate's PIE-S2305 and own errors come in position order,
      with GROUP BY or without (`joined_grouped_repeats`,
      `joined_counted_repeats`);
    - in a joined relation with a repeated name, every other item reports its
      own errors, also a computed one with several, in single-file order even
      where the project's analysis finds them in another (`matched`,
      `several`, `ordered`), and so after a joined WHERE or `let:` that fails
      (`filtered`, `let`);
    - in a grouped JOIN whose WHERE or `let:` fails, an item that repeats no
      name is a non-grouped field (PIE-S2318), a grouped scalar (PIE-S2319)
      beside its own errors, or its own unknown or ambiguous field, and a
      repeated one reports only its own errors beside PIE-S2305
      (`joined_grouped_items_filtered`, `joined_grouped_items_let`,
      `joined_grouped_repeats_filtered`, `joined_grouped_repeats_let`);
    - a grouped JOIN whose repeated name is a group key or an aggregate
      reports PIE-S2305 alone (`joined_grouped_keys`, `joined_grouped_counts`);
    - a relation without a repeated name is equal to it too
      (`unrepeated`, `several_filtered`)."""
    join = "    let other = others\n    inner join other on rows.id == other.id\n"
    names = "        nosuch\n        nosuch\n"
    dotted = "        rows.nosuch\n        rows.nosuch\n"
    computed = "        x = nosuch + 1\n        x = nosuch + 1\n"
    ambiguous = "        id\n        id\n"
    several = (
        "        y = rows.nosuch4 + other.nosuch5 * 2\n"
        '        z = ("a" + 1) + rows.nosuch6\n'
    )
    aliased = "        x = rows.nosuch\n        x = rows.nosuch\n"
    grouped_join = f"{join}    group by:\n        rows.id\n    select:\n"
    filtered = "    where nosuch2 > 1\n"
    unbound = "    let v = nosuch3 + 1\n"
    holding = "    where rows.amount > 1\n"
    renamed = "        x = nosuch\n        x = nosuch\n"
    counted = "        n = sum(rows.nosuch)\n        n = sum(rows.nosuch)\n"
    grouped = "    group by:\n        rows.id\n    select:\n        rows.id\n"
    grouped_items = (
        "        rows.amount\n"
        "        x = rows.amount + 1\n"
        "        y = rows.nosuch + 1\n"
        "        w = 1 + rows.nosuch\n"
    )
    grouped_repeats = (
        "        x = nosuch + 1\n"
        "        x = rows.nosuch + 1\n"
        "        y = nosuch\n"
        "        y = rows.nosuch\n"
    )
    queries = {
        "plain": f"    select:\n        id\n{names}",
        "renamed": "    select:\n        x = nosuch\n        x = nosuch\n",
        "known": "    select:\n        x = id\n        x = nosuch\n",
        "grouped": f"    group by:\n        id\n    select:\n        id\n{names}",
        "fields": f"    select:\n{dotted}{computed}",
        "joined": f"{join}    select:\n        rows.id\n{names}"
        "        x = nosuch\n        x = nosuch\n",
        "joined_fields": f"{join}    select:\n{dotted}{computed}",
        "matched": f"{join}    where rows.amount > 1\n    select:\n        rows.id\n"
        f"        rows.nosuch2\n{names}        x = rows.nosuch3 + 1\n",
        "several": f"{join}    select:\n        rows.id\n{names}{several}",
        "ordered": f"{join}    select:\n{names}        z = abs(rows.nosuch, 1)\n",
        "unrepeated": f"{join}    where rows.amount > 1\n    select:\n"
        "        rows.id\n        rows.nosuch2\n",
        "several_filtered": f"{join}    where nosuch2 > 1\n    select:\n{several}",
        "ambiguous": f"{join}    select:\n{ambiguous}",
        "filtered": f"{join}    where nosuch2 > 1\n    select:\n{names}{dotted}"
        f"{ambiguous}",
        "let": f"{join}    let v = nosuch3 + 1\n    select:\n{names}{dotted}",
        "joined_grouped": f"{grouped_join}        rows.id\n{names}"
        "        rows.nosuch2\n",
        "joined_grouped_keys": f"{grouped_join}        rows.id\n        id = rows.id\n",
        "joined_grouped_counts": f"{grouped_join}        rows.id\n"
        "        n = count()\n        n = count()\n",
        "joined_grouped_filtered": f"{join}{filtered}{grouped}{names}",
        "joined_grouped_let": f"{join}{unbound}{grouped}{names}",
        "joined_grouped_items_filtered": f"{join}{filtered}{grouped}{grouped_items}"
        "        z = id\n",
        "joined_grouped_items_let": f"{join}{unbound}{grouped}{grouped_items}",
        "joined_grouped_repeats_filtered": f"{join}{filtered}{grouped}"
        f"        rows.amount\n        amount\n{grouped_repeats}",
        "joined_grouped_repeats_let": f"{join}{unbound}{grouped}{grouped_repeats}",
        "aliased": f"{join}    select:\n{aliased}        y = id\n        y = id\n",
        "aliased_filtered": f"{join}{filtered}    select:\n{aliased}"
        "        y = id\n        y = id\n",
        "aliased_let": f"{join}{unbound}    select:\n{aliased}",
        "joined_grouped_renamed": f"{join}{holding}{grouped}{renamed}",
        "joined_grouped_renamed_filtered": f"{join}{filtered}{grouped}{renamed}",
        "joined_grouped_renamed_let": f"{join}{unbound}{grouped}{renamed}",
        "joined_grouped_repeats": f"{join}{holding}{grouped}{dotted}{aliased}"
        f"        y = id\n        y = id\n{counted}",
        "joined_counted_repeats": f"{join}{holding}    select:\n{counted}",
    }
    text = (
        _prefix()
        + 'source others: Row = postgres.table("others")\n'
        + "".join(
            f"query {name}:\n    from rows\n{body}" for name, body in queries.items()
        )
    )
    lines = text.splitlines()
    # The 1-based line of each query's header.
    starts = [lines.index(f"query {name}:") + 1 for name in queries]
    project = _checked(tmp_path, {"main.pietto": text}).diagnostics

    def by_query(
        diagnostics: Any,
    ) -> dict[str, list[tuple[str, str, int, int]]]:
        return {
            name: [
                (item.code, item.message, item.location.line, item.location.column)
                for item in diagnostics
                if start <= item.location.line < end
            ]
            for name, start, end in zip(
                queries, starts, [*starts[1:], len(lines) + 1], strict=True
            )
        }

    reported = by_query(project)
    single = check(text, "main.pietto").diagnostics
    assert reported == by_query(single)
    # Neither reports a diagnostic outside the queries.
    assert sum(map(len, reported.values())) == len(project) == len(single)
    at = dict(zip(queries, starts, strict=True))
    unknown, repeated = "Unknown field: ", "Duplicate projection field: "
    assert reported["plain"] == [
        ("PIE-S2102", f"{unknown}nosuch", at["plain"] + 4, 9),
        ("PIE-S2305", f"{repeated}nosuch", at["plain"] + 5, 9),
    ]
    assert reported["joined"] == [
        ("PIE-S2102", f"{unknown}nosuch", at["joined"] + 6, 9),
        ("PIE-S2305", f"{repeated}nosuch", at["joined"] + 7, 9),
        ("PIE-S2102", f"{unknown}nosuch", at["joined"] + 8, 13),
        ("PIE-S2305", f"{repeated}x", at["joined"] + 9, 9),
    ]
    assert reported["matched"] == [
        ("PIE-S2102", f"{unknown}rows.nosuch2", at["matched"] + 7, 9),
        ("PIE-S2102", f"{unknown}nosuch", at["matched"] + 8, 9),
        ("PIE-S2305", f"{repeated}nosuch", at["matched"] + 9, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch3", at["matched"] + 10, 13),
    ]
    assert reported["unrepeated"] == [
        ("PIE-S2102", f"{unknown}rows.nosuch2", at["unrepeated"] + 7, 9),
    ]
    both = ("PIE-S2335", "Ambiguous field: id; write rows.id or other.id")
    assert reported["ambiguous"] == [
        (*both, at["ambiguous"] + 5, 9),
        ("PIE-S2305", f"{repeated}id", at["ambiguous"] + 6, 9),
        (*both, at["ambiguous"] + 6, 9),
    ]
    assert reported["several"] == [
        ("PIE-S2102", f"{unknown}nosuch", at["several"] + 6, 9),
        ("PIE-S2305", f"{repeated}nosuch", at["several"] + 7, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch4", at["several"] + 8, 13),
        ("PIE-S2102", f"{unknown}other.nosuch5", at["several"] + 8, 28),
        (
            "PIE-S2105",
            ANY,
            at["several"] + 9,
            14,
        ),
        ("PIE-S2102", f"{unknown}rows.nosuch6", at["several"] + 9, 25),
    ]
    # The project's analysis finds the unknown argument before the call's
    # arity error; a single file sorts them by position.
    assert reported["ordered"] == [
        ("PIE-S2102", f"{unknown}nosuch", at["ordered"] + 5, 9),
        ("PIE-S2305", f"{repeated}nosuch", at["ordered"] + 6, 9),
        (
            "PIE-S2104",
            "Invalid arguments for function abs: expected 1, got 2",
            at["ordered"] + 7,
            13,
        ),
        ("PIE-S2102", f"{unknown}rows.nosuch", at["ordered"] + 7, 17),
    ]
    assert reported["joined_grouped"] == [
        ("PIE-S2102", f"{unknown}nosuch", at["joined_grouped"] + 8, 9),
        ("PIE-S2305", f"{repeated}nosuch", at["joined_grouped"] + 9, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch2", at["joined_grouped"] + 10, 9),
    ]
    where_error = ("PIE-S2102", f"{unknown}nosuch2")
    let_error = ("PIE-S2102", f"{unknown}nosuch3")
    for name, failed in (
        (
            "joined_grouped_filtered",
            (*where_error, at["joined_grouped_filtered"] + 4, 11),
        ),
        ("joined_grouped_let", (*let_error, at["joined_grouped_let"] + 4, 13)),
    ):
        assert reported[name] == [
            failed,
            ("PIE-S2102", f"{unknown}nosuch", at[name] + 9, 9),
            ("PIE-S2305", f"{repeated}nosuch", at[name] + 10, 9),
        ]
    scalar = (
        "PIE-S2319",
        "Grouped scalar projection expressions are not supported yet",
    )
    non_grouped = (
        "PIE-S2318",
        "Grouped projection is not a GROUP BY key: rows.amount",
    )
    start = at["joined_grouped_items_filtered"]
    assert reported["joined_grouped_items_filtered"] == [
        (*where_error, start + 4, 11),
        (*non_grouped, start + 9, 9),
        (*scalar, start + 10, 13),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 11, 13),
        (*scalar, start + 11, 13),
        (*scalar, start + 12, 13),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 12, 17),
        (*both, start + 13, 13),
    ]
    start = at["joined_grouped_repeats_filtered"]
    assert reported["joined_grouped_repeats_filtered"] == [
        (*where_error, start + 4, 11),
        (*non_grouped, start + 9, 9),
        ("PIE-S2305", f"{repeated}amount", start + 10, 9),
        (
            "PIE-S2335",
            "Ambiguous field: amount; write rows.amount or other.amount",
            start + 10,
            9,
        ),
        ("PIE-S2102", f"{unknown}nosuch", start + 11, 13),
        (*scalar, start + 11, 13),
        ("PIE-S2305", f"{repeated}x", start + 12, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 12, 13),
        ("PIE-S2102", f"{unknown}nosuch", start + 13, 13),
        ("PIE-S2305", f"{repeated}y", start + 14, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 14, 13),
    ]
    start = at["joined_grouped_repeats_let"]
    assert reported["joined_grouped_repeats_let"] == [
        (*let_error, start + 4, 13),
        ("PIE-S2102", f"{unknown}nosuch", start + 9, 13),
        (*scalar, start + 9, 13),
        ("PIE-S2305", f"{repeated}x", start + 10, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 10, 13),
        ("PIE-S2102", f"{unknown}nosuch", start + 11, 13),
        ("PIE-S2305", f"{repeated}y", start + 12, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 12, 13),
    ]
    start = at["aliased"]
    assert reported["aliased"] == [
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 5, 13),
        ("PIE-S2305", f"{repeated}x", start + 6, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 6, 13),
        (*both, start + 7, 13),
        ("PIE-S2305", f"{repeated}y", start + 8, 9),
        (*both, start + 8, 13),
    ]
    for name, failed in (
        ("joined_grouped_renamed", ()),
        (
            "joined_grouped_renamed_filtered",
            ((*where_error, at["joined_grouped_renamed_filtered"] + 4, 11),),
        ),
        (
            "joined_grouped_renamed_let",
            ((*let_error, at["joined_grouped_renamed_let"] + 4, 13),),
        ),
    ):
        assert reported[name] == [
            *failed,
            ("PIE-S2102", f"{unknown}nosuch", at[name] + 9, 13),
            ("PIE-S2305", f"{repeated}x", at[name] + 10, 9),
        ]
    start = at["joined_grouped_repeats"]
    assert reported["joined_grouped_repeats"] == [
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 9, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 10, 9),
        ("PIE-S2305", f"{repeated}nosuch", start + 10, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 11, 13),
        ("PIE-S2305", f"{repeated}x", start + 12, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 12, 13),
        (*both, start + 13, 13),
        ("PIE-S2305", f"{repeated}y", start + 14, 9),
        (*both, start + 14, 13),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 15, 17),
        ("PIE-S2305", f"{repeated}n", start + 16, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 16, 17),
    ]
    start = at["joined_counted_repeats"]
    assert reported["joined_counted_repeats"] == [
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 6, 17),
        ("PIE-S2305", f"{repeated}n", start + 7, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 7, 17),
    ]


def test_a_built_in_call_of_null_values_is_a_condition_of_its_result_type(
    tmp_path: Path,
) -> None:
    """A built-in call whose always-null argument leaves its type unknown is a
    condition of the result type its signature fixes, as in a single file,
    also beside a binding of unknown type: a WHERE is PIE-S2202 and an `and`
    operand or a conditional's condition PIE-S2105. Before, such a WHERE
    passed `check --project` and the conditional was a bare PIE-S2333."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query plain:\n"
            "    from rows\n"
            "    where lower(coalesce(None, None))\n"
            "    select:\n"
            "        id\n"
            "query beside:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    where len(coalesce(k, k))\n"
            "    select:\n"
            "        id\n"
            "query lines:\n"
            "    from rows\n"
            "    where:\n"
            "        len(coalesce(None, None))\n"
            "        id > 1\n"
            "    select:\n"
            "        id\n"
            "query chosen:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        v = 1 if len(coalesce(None, None)) else 2\n"
            "query fine:\n"
            "    from rows\n"
            "    where contains(coalesce(None, None), 'x')\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    8,
                    11,
                    "PIE-S2202",
                    "Expected Bool expression in where clause",
                ),
                (
                    "main.pietto",
                    15,
                    11,
                    "PIE-S2202",
                    "Expected Bool expression in where clause",
                ),
                (
                    "main.pietto",
                    21,
                    9,
                    "PIE-S2105",
                    "Invalid operands for operator and: expected Bool operands",
                ),
                (
                    "main.pietto",
                    29,
                    13,
                    "PIE-S2105",
                    "Invalid operands for operator conditional: expected Bool condition",
                ),
            ],
            None,
        )
    )


def test_a_selected_read_of_a_binding_bound_to_null_is_typed_where_it_stands(
    tmp_path: Path,
) -> None:
    """A selected read of a binding bound to `null`, such as `k` in
    `coalesce(k, 1)` or as the condition of `1 if k else 2`, takes its type
    from where it stands, as `null` written there does, so the output is
    typed and a def argument or function that reads it is checked as written,
    as in a single file. Before, such a relation was a bare PIE-S2333."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "def ni(x: Int) -> Int: return x\n"
            "query reads:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    select:\n"
            "        v = coalesce(k, 1)\n"
            "        w = 1 if k else 2\n"
            "        d = ni(coalesce(k, amount))\n"
            "query unfit:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    select:\n"
            "        d = ni(coalesce(k, category))\n"
            "query wrong:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    select:\n"
            "        e = lower(coalesce(k, amount))\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    20,
                    13,
                    "PIE-S2395",
                    "Invalid argument for def ni at position 1 (x): expected Int, got Text | None",
                ),
                (
                    "main.pietto",
                    26,
                    13,
                    "PIE-S2104",
                    "Invalid argument type for function lower at position 1: expected Text, got Int",
                ),
            ],
            None,
        )
    )


def test_a_window_value_of_an_enum_field_is_a_column_of_that_enum(
    tmp_path: Path,
) -> None:
    """`lag`, `lead`, `first_value`, `last_value` and `nth_value` of an enum
    field, nullable or not, of an alias of one or of a grouped enum key give a
    nullable column of that enum, as in a single file, which a later relation
    reads as the enum. Before, the project window fact refused the enum result
    while keeping it, and the check crashed with a ValueError."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "enum Status:\n"
            "    active\n"
            "    gone\n"
            "type Phase = Status\n"
            "shape Row:\n"
            "    id: Int\n"
            "    status: Status\n"
            "    phase: Phase\n"
            "    maybe: Status | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table navigated:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        previous = lag(status) window(\n"
            "            order by\n"
            "                id)\n"
            "        prior = lag(maybe) window(\n"
            "            order by\n"
            "                id)\n"
            "        following = lead(phase) window(\n"
            "            order by\n"
            "                id)\n"
            "        first = first_value(status) window(\n"
            "            order by\n"
            "                id)\n"
            "        last = last_value(phase) window(\n"
            "            order by\n"
            "                id)\n"
            "        nth = nth_value(status, 2) window(\n"
            "            order by\n"
            "                id)\n"
            "query grouped:\n"
            "    from rows\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        n = count()\n"
            "        last = last_value(status) window(\n"
            "            order by\n"
            "                status)\n"
            "query later:\n"
            "    from navigated\n"
            "    select:\n"
            "        id\n"
            "        v = lower(previous)\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    47,
                    13,
                    "PIE-S2104",
                    "Invalid argument type for function lower at position 1: expected Text, got "
                    "Status",
                )
            ],
            None,
        )
    )


def test_a_window_of_a_join_relation_computed_column_completes(tmp_path: Path) -> None:
    """A JOIN relation's computed column, `v4 = o.m + 1` or `v2 = k2 + 1` with
    `k2 = o.m`, has a known type and an unknown nullability. A later
    relation's `last_value` or `lag` of it completes with a nullable column of
    that type, as without the JOIN; `lag(v4, 1, 0)`, whose result would have
    the column's unknown nullability, stays PIE-S2104. Before, each window
    was PIE-S2104 `value type must be concrete`."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape S:\n"
            "    id: Int\n"
            "    n: Int | None\n"
            "    m: Int\n"
            "    s_key = unique(id)\n"
            'source src: S = postgres.table("app.src")\n'
            "table t1:\n"
            "    from src\n"
            "    let o = src\n"
            "    inner join o on src.n == o.n\n"
            "\n"
            "    let k2 = o.m\n"
            "    select:\n"
            "        id = src.id\n"
            "        v2 = k2 + 1\n"
            "        v4 = o.m + 1\n"
            "query q2:\n"
            "    from t1\n"
            "    select:\n"
            "        id\n"
            "        r0 = last_value(v2) window(\n"
            "            order by\n"
            "                id)\n"
            "query q4:\n"
            "    from t1\n"
            "    select:\n"
            "        id\n"
            "        r0 = last_value(v4) window(\n"
            "            order by\n"
            "                id)\n"
            "        r1 = lag(v4) window(\n"
            "            order by\n"
            "                id)\n"
            "query refused:\n"
            "    from t1\n"
            "    select:\n"
            "        id\n"
            "        r0 = lag(v4, 1, 0) window(\n"
            "            order by\n"
            "                id)\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    38,
                    14,
                    "PIE-S2104",
                    "Invalid arguments for function lag: value type must be concrete",
                )
            ],
            None,
        )
    )


def test_a_window_value_of_a_shape_field_is_a_column_of_that_shape(
    tmp_path: Path,
) -> None:
    """`lag`, `lead`, `first_value`, `last_value` and `nth_value` of a shape
    field, nullable or not, also as the default beside a `null` value, give a
    nullable column of that shape, as in a single file; `lag(id, 1, payload)`
    is PIE-S2104 `value and default must have the same exact type`, as in a
    single file. A partition or order by such a field stays PIE-S2103, also
    beside a shape value. A later relation selects the column and windows it,
    while a computed read of it, as of any shape column, fails closed with
    PIE-S2333. Before, each window value was PIE-S2104 `value type must be
    concrete` (`default type must be concrete` for a default)."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Payload:\n"
            "    a: Int\n"
            "shape Row:\n"
            "    id: Int\n"
            "    payload: Payload | None\n"
            "    q: Payload\n"
            'source rows: Row = postgres.table("rows")\n'
            "table navigated:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        payload\n"
            "        previous = lag(payload) window(\n"
            "            order by\n"
            "                id)\n"
            "        following = lead(q, 2) window(\n"
            "            order by\n"
            "                id)\n"
            "        defaulted = lag(None, 1, payload) window(\n"
            "            order by\n"
            "                id)\n"
            "        first = first_value(q) window(\n"
            "            order by\n"
            "                id)\n"
            "        last = last_value(payload) window(\n"
            "            order by\n"
            "                id)\n"
            "        nth = nth_value(q, 2) window(\n"
            "            order by\n"
            "                id)\n"
            "query mismatched:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        p = lag(id, 1, payload) window(\n"
            "            order by\n"
            "                id)\n"
            "query keyed:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        ranked = rank() window(\n"
            "            partition by\n"
            "                payload\n"
            "            order by\n"
            "                id)\n"
            "        ordered = lag(payload) window(\n"
            "            order by\n"
            "                q)\n"
            "query later:\n"
            "    from navigated\n"
            "    select:\n"
            "        id\n"
            "        previous\n"
            "        r = first_value(previous) window(\n"
            "            order by\n"
            "                id)\n"
            "query computed:\n"
            "    from navigated\n"
            "    select:\n"
            "        id\n"
            "        c = coalesce(previous, payload)\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    35,
                    13,
                    "PIE-S2104",
                    "Invalid arguments for function lag: value and default must have the same exact "
                    "type",
                ),
                (
                    "main.pietto",
                    42,
                    18,
                    "PIE-S2103",
                    "Unsupported window computation for function rank: window partition field type must "
                    "be concrete",
                ),
                (
                    "main.pietto",
                    47,
                    19,
                    "PIE-S2103",
                    "Unsupported window computation for function lag: window order field type must be "
                    "concrete",
                ),
                (
                    "main.pietto",
                    58,
                    1,
                    "PIE-S2333",
                    "Project relation semantic completion is unavailable: computed",
                ),
            ],
            None,
        )
    )


def test_a_window_value_finds_its_declaration_by_kind_and_name(tmp_path: Path) -> None:
    """A window value of an enum or shape field takes the declaration of that
    kind and name among the row's fields, so `lag` of an enum `Status` and of a
    shape `Status` declared in another module each complete beside the other,
    while a row with two shapes `Payload` from different modules fails closed
    with PIE-S2333 at a window over either. Before, the shape windows were
    PIE-S2104 `value type must be concrete`."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "b.pietto": "shape Status:\n"
            "    b: Text\n"
            "shape Payload:\n"
            "    b: Text\n"
            "export (\n"
            "    shape Status,\n"
            "    shape Payload)\n",
            "main.pietto": 'from "b.pietto" import (\n'
            "    shape Status as Box,\n"
            "    shape Payload as Other)\n"
            "enum Status:\n"
            "    active\n"
            "    paused\n"
            "shape Payload:\n"
            "    a: Int\n"
            "shape Row:\n"
            "    id: Int\n"
            "    state: Status | None\n"
            "    box: Box | None\n"
            "    mine: Payload | None\n"
            "    other: Other | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query states:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        previous = lag(state) window(\n"
            "            order by\n"
            "                id)\n"
            "        boxed = lag(box) window(\n"
            "            order by\n"
            "                id)\n"
            "query payloads:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        previous = lag(mine) window(\n"
            "            order by\n"
            "                id)\n",
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    26,
                    1,
                    "PIE-S2333",
                    "Project relation semantic completion is unavailable: payloads",
                )
            ],
            None,
        )
    )


def test_a_lag_or_lead_of_an_enum_completes_where_its_relation_is_read(
    tmp_path: Path,
) -> None:
    """`lag` and `lead` of an enum field give that enum with its declaration,
    as `first_value` does, so a relation that selects one completes under
    `select distinct`, as the input of a JOIN, a union or `exists`, with JOIN
    inputs of its own (whose row has two fields of the enum) and with QUALIFY.
    Before, the result named the enum without its declaration, and each of
    these crashed `check --project` and `emit-sql --project` with a
    ValueError (`DISTINCT computed field cannot substitute its type
    evidence.`)."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "enum Status:\n"
            "    active\n"
            "    gone\n"
            "shape Row:\n"
            "    id: Int\n"
            "    status: Status\n"
            "    maybe: Status | None\n"
            "    row_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "table navigated:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        previous = lag(status) window(\n"
            "            order by\n"
            "                id)\n"
            "        following = lead(maybe) window(\n"
            "            order by\n"
            "                id)\n"
            "query joined:\n"
            "    from navigated\n"
            "    let r = rows\n"
            "    inner join r on r.id == navigated.id\n"
            "    select:\n"
            "        id = navigated.id\n"
            "        previous = navigated.previous\n"
            "query distinct_lag:\n"
            "    from rows\n"
            "    select distinct:\n"
            "        id\n"
            "        previous = lag(status) window(\n"
            "            order by\n"
            "                id)\n"
            "table joined_window:\n"
            "    from rows\n"
            "    let r = rows\n"
            "    left join r on r.id == rows.id\n"
            "    select:\n"
            "        id = rows.id\n"
            "        previous = lag(r.status) window(\n"
            "            order by\n"
            "                rows.id)\n"
            "query unioned:\n"
            "    union all:\n"
            "        from joined_window\n"
            "        from joined_window\n"
            "query existing:\n"
            "    from rows\n"
            "    where exists joined_window\n"
            "    select:\n"
            "        id\n"
            "query semi_reader:\n"
            "    from joined_window\n"
            "    let r = rows\n"
            "    where any(r.id == joined_window.id for r in r)\n"
            "    select:\n"
            "        id\n"
            "table qualified:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        previous = lag(status) window(\n"
            "            order by\n"
            "                id)\n"
            "    qualify:\n"
            "        previous is not None\n"
            "query unioned_qualified:\n"
            "    union all:\n"
            "        from qualified\n"
            "        from qualified\n"
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "main.pietto",
                    "table",
                    "navigated",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                        ("following", "enum main.pietto:Status", "nullable"),
                    ],
                ),
                (
                    "main.pietto",
                    "query",
                    "joined",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                    ],
                ),
                (
                    "main.pietto",
                    "query",
                    "distinct_lag",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                    ],
                ),
                (
                    "main.pietto",
                    "table",
                    "joined_window",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                    ],
                ),
                (
                    "main.pietto",
                    "query",
                    "unioned",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                    ],
                ),
                ("main.pietto", "query", "existing", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "semi_reader", [("id", "Int", "non_null")]),
                (
                    "main.pietto",
                    "table",
                    "qualified",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                    ],
                ),
                (
                    "main.pietto",
                    "query",
                    "unioned_qualified",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                    ],
                ),
            ],
        )
    )


def test_a_window_result_that_no_project_column_carries_fails_closed(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A concrete window result whose project fact does not match the
    relation's row publishes no project fact: the window is unsupported and
    the relation fails closed with PIE-S2333. Before, the output kept the
    fact beside a BLOCKED status, which its own check refused with a
    ValueError."""
    monkeypatch.setattr(preservation, "_window_fact_matches_source", lambda **_: False)
    _, semantic = _semantic_project(
        tmp_path,
        {
            "main.pietto": _query(
                "    select:\n"
                "        id\n"
                "        rn = row_number() window(\n"
                "            order by\n"
                "                id)\n"
            )
        },
    )

    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for item in build_project_completed_semantic_result(semantic).diagnostics
    ] == [
        (
            "PIE-S2333",
            "Project relation semantic completion is unavailable: result",
            6,
            1,
        )
    ]
    relation = _relation(semantic, "main.pietto", "result")
    assert (relation.state.status, relation.state.reason) == (
        ProjectRelationRowSchemaStatus.UNKNOWN,
        ProjectRelationRowSchemaReason.INVALID_WINDOW_OUTPUT,
    )
    (output,) = relation.window_outputs
    assert type(output.analysis) is WindowExpressionUnsupported
    assert output.analysis.reason == "window result has no project row column"
    assert output.project_fact is None
    assert output.retained_project_fact is None
    assert output.diagnostics == ()


def test_a_window_reads_only_the_named_windows_it_uses(tmp_path: Path) -> None:
    """Beside a binding of unknown type (`k = null`), a window is analyzed
    when neither it, nor the named window it uses, nor that window's bases
    read that binding, whatever another named window of the relation reads;
    one whose named window or base reads it leaves the relation to
    PIE-S2333. A base that reads `f = id`, a binding of known type, is
    analyzed with it, as in a single file. Before, any named window that read
    a binding made every named use fail closed, and a base that read `f`
    left the relation to PIE-S2333."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query other:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let w = coalesce(k, amount)\n"
            "    let f = id\n"
            "    let ordered = window(\n"
            "        order by\n"
            "            id)\n"
            "    let split = window(\n"
            "        partition by\n"
            "            w)\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window ordered\n"
            "query based:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let w = coalesce(k, amount)\n"
            "    let f = id\n"
            "    let child = window base\n"
            "    let base = window(\n"
            "        order by\n"
            "            id)\n"
            "    let split = window(\n"
            "        partition by\n"
            "            w)\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window child\n"
            "query extended:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let w = coalesce(k, amount)\n"
            "    let f = id\n"
            "    let base = window(\n"
            "        partition by\n"
            "            id)\n"
            "    let split = window(\n"
            "        partition by\n"
            "            w)\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window base(\n"
            "            order by\n"
            "                id)\n"
            "query reading:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let w = coalesce(k, amount)\n"
            "    let f = id\n"
            "    let child = window base\n"
            "    let base = window(\n"
            "        partition by\n"
            "            k\n"
            "        order by\n"
            "            id)\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window child\n"
            "query aliased:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let w = coalesce(k, amount)\n"
            "    let f = id\n"
            "    let child = window base\n"
            "    let base = window(\n"
            "        partition by\n"
            "            f\n"
            "        order by\n"
            "            id)\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window child\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    54,
                    1,
                    "PIE-S2333",
                    "Project relation semantic completion is unavailable: reading",
                )
            ],
            None,
        )
    )


def test_navigation_offset_default_generic_and_nullability_formula_evidence_is_exact(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        w0 = lag(amount, 2, amount) window(partition by "
            "category order by id desc)\n"
            "        w1 = lead(amount, 0, amount) window(partition by "
            "category order by id desc)\n"
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "main.pietto",
                    "query",
                    "result",
                    [
                        ("id", "Int", "non_null"),
                        ("w0", "Int", "non_null"),
                        ("w1", "Int", "non_null"),
                    ],
                )
            ],
        )
    )


def test_window_partition_order_and_direction_bindings_preserve_order_and_duplicates(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        w = rank() window(\n"
            "            partition by\n"
            "                category,\n"
            "                category\n"
            "            order by\n"
            "                id desc,\n"
            "                id desc)\n"
        },
    ) == ((0, [], [("main.pietto", "query", "result", [("w", "Int", "non_null")])]))


def test_multiple_window_outputs_preserve_global_ordinals_and_every_output(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        w0 = row_number() window(partition by category order "
            "by id desc)\n"
            "        w1 = ntile(4) window(partition by category order by "
            "id desc)\n"
            "        w2 = lead(amount, 0, amount) window(partition by "
            "category order by id desc)\n"
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "main.pietto",
                    "query",
                    "result",
                    [
                        ("id", "Int", "non_null"),
                        ("w0", "Int", "non_null"),
                        ("w1", "Int", "non_null"),
                        ("w2", "Int", "non_null"),
                    ],
                )
            ],
        )
    )


def test_mixed_window_outcomes_scan_all_candidates_and_publish_no_partial_schema(
    tmp_path: Path,
) -> None:
    bodies = (
        (
            "    select:\n"
            "        good = row_number() window(\n"
            "            order by\n"
            "                id)\n"
            "        bad = ntile(0) window(\n"
            "            order by\n"
            "                id)\n"
        ),
        (
            "    select:\n"
            "        bad = ntile(0) window(\n"
            "            order by\n"
            "                id)\n"
            "        good = row_number() window(\n"
            "            order by\n"
            "                id)\n"
        ),
    )
    for position, body in enumerate(bodies):
        _, semantic = _semantic_project(
            tmp_path / str(position),
            {"main.pietto": _query(body)},
        )
        relation = _relation(semantic, "main.pietto", "result")
        assert len(relation.window_outputs) == 2
        assert {output.status for output in relation.window_outputs} == {
            preservation.ProjectModuleCandidateBucketStatus.CONCRETE,
            preservation.ProjectModuleCandidateBucketStatus.UNKNOWN,
        }
        assert relation.state.status is ProjectRelationRowSchemaStatus.BLOCKED
        assert relation.state.schema is None
        outputs_by_name = {
            output.output_name: output for output in relation.window_outputs
        }
        assert (
            outputs_by_name["good"].status
            is preservation.ProjectModuleCandidateBucketStatus.CONCRETE
        )
        assert outputs_by_name["good"].project_fact is not None
        assert (
            outputs_by_name["good"].retained_project_fact
            is outputs_by_name["good"].project_fact
        )
        assert (
            outputs_by_name["bad"].status
            is preservation.ProjectModuleCandidateBucketStatus.UNKNOWN
        )
        assert outputs_by_name["bad"].project_fact is None
        assert outputs_by_name["bad"].retained_project_fact is None
        assert all(
            fact.status is not preservation.ProjectModuleCandidateBucketStatus.AMBIGUOUS
            for fact in relation.clause_dependencies
        )

    _, local_nonconcrete_semantic = _semantic_project(
        tmp_path / "local-nonconcrete",
        {
            "main.pietto": _query(
                "    select:\n"
                "        missing\n"
                "        position = rank() window(\n"
                "            order by\n"
                "                id)\n"
            )
        },
    )
    local_nonconcrete = _relation(
        local_nonconcrete_semantic,
        "main.pietto",
        "result",
    )
    assert local_nonconcrete.state.status is ProjectRelationRowSchemaStatus.UNKNOWN
    assert len(local_nonconcrete.window_outputs) == 1
    local_window = local_nonconcrete.window_outputs[0]
    assert isinstance(local_window.analysis, WindowExpressionAnalysis)
    assert local_window.project_fact is None
    assert local_window.retained_project_fact is None
    assert (
        local_window.status is preservation.ProjectModuleCandidateBucketStatus.UNKNOWN
    )
    assert local_window.reason == local_nonconcrete.state.reason.value

    _, missing_order_semantic = _semantic_project(
        tmp_path / "missing-order",
        {
            "main.pietto": _query(
                "    select:\n"
                "        position = rank() window(\n"
                "            order by\n"
                "                missing)\n"
            )
        },
    )
    missing_order = _relation(missing_order_semantic, "main.pietto", "result")
    missing_window = missing_order.window_outputs[0]
    assert isinstance(missing_window.analysis, WindowExpressionUnsupported)
    assert missing_window.analysis.reason == "window order field type must be concrete"
    assert len(missing_window.diagnostics) == 1
    missing_diagnostic = missing_window.diagnostics[0]
    missing_expression = (
        cast(
            WindowExpr,
            missing_window.item.expression,
        )
        .spec.order_by[0]
        .expression
    )
    assert missing_diagnostic.code == "PIE-S2102"
    assert missing_diagnostic.message == "Unknown field: missing"
    assert (
        missing_diagnostic.location.path,
        missing_diagnostic.location.line,
        missing_diagnostic.location.column,
        missing_diagnostic.location.end_line,
        missing_diagnostic.location.end_column,
    ) == (
        missing_expression.span.path,
        missing_expression.span.line,
        missing_expression.span.column,
        missing_expression.span.end_line,
        missing_expression.span.end_column,
    )

    def unavailable_body(field_name: str) -> str:
        return (
            "    select:\n"
            "        first = rank() window(\n"
            "            order by\n"
            f"                {field_name})\n"
            "        bad = row_number(1) window(\n"
            "            order by\n"
            f"                {field_name})\n"
            "        last = dense_rank() window(\n"
            "            order by\n"
            f"                {field_name})\n"
        )

    unavailable_cases = (
        (
            "unknown",
            'source unknown = postgres.table("unknown")\n'
            "query result:\n"
            "    from unknown\n" + unavailable_body("id"),
            ProjectRelationRowSchemaStatus.UNKNOWN,
            preservation.ProjectModuleCandidateBucketStatus.UNKNOWN,
        ),
        (
            "deferred",
            _prefix() + "query pending:\n"
            "    from rows\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
            "query result:\n"
            "    from pending\n" + unavailable_body("id"),
            ProjectRelationRowSchemaStatus.DEFERRED,
            preservation.ProjectModuleCandidateBucketStatus.DEFERRED,
        ),
        (
            "blocked",
            "query result:\n    from missing\n" + unavailable_body("id"),
            ProjectRelationRowSchemaStatus.BLOCKED,
            preservation.ProjectModuleCandidateBucketStatus.BLOCKED,
        ),
    )
    for name, source, relation_status, output_status in unavailable_cases:
        _, semantic = _semantic_project(
            tmp_path / name,
            {"main.pietto": source},
        )
        relation = _relation(semantic, "main.pietto", "result")
        assert relation.state.status is relation_status
        assert len(relation.window_outputs) == 3
        assert all(
            output.status is output_status
            and output.analysis is not None
            and output.project_fact is None
            and output.retained_project_fact is None
            and output.reason == relation.state.reason.value
            for output in relation.window_outputs
        )
        invalid = relation.window_outputs[1]
        assert isinstance(invalid.analysis, WindowExpressionUnsupported)
        assert invalid.analysis.reason == "row_number requires 0 arguments"
        assert tuple(diagnostic.code for diagnostic in invalid.diagnostics) == (
            "PIE-S2104",
        )
        if relation_status is ProjectRelationRowSchemaStatus.UNKNOWN:
            assert relation.state.schema is not None
            assert relation.state.schema.is_unknown
        else:
            assert relation.state.schema is None
        baseline = relation.window_outputs[0]
        for status in (
            preservation.ProjectModuleCandidateBucketStatus.UNKNOWN,
            preservation.ProjectModuleCandidateBucketStatus.DEFERRED,
            preservation.ProjectModuleCandidateBucketStatus.BLOCKED,
        ):
            for reason in (baseline.reason, "foreign"):
                if status is baseline.status and reason == baseline.reason:
                    continue
                mutated = replace(baseline, status=status, reason=reason)
                with pytest.raises(ValueError, match="exact upstream availability"):
                    _replace_window_in_final_semantic(
                        semantic,
                        relation,
                        baseline,
                        mutated,
                    )
        for status in (
            preservation.ProjectModuleCandidateBucketStatus.ABSENT,
            preservation.ProjectModuleCandidateBucketStatus.AMBIGUOUS,
        ):
            with pytest.raises(ValueError, match="cannot be absent or ambiguous"):
                replace(baseline, status=status)


def test_window_dependency_occurrences_preserve_duplicates_and_edges_first_dedupe_only(
    tmp_path: Path,
) -> None:
    source = _query(
        "    select:\n"
        "        w = rank() window(\n"
        "            partition by\n"
        "                category,\n"
        "                category\n"
        "            order by\n"
        "                id,\n"
        "                id)\n"
    )
    _, semantic = _semantic_project(tmp_path, {"main.pietto": source})
    project_fact = (
        _relation(semantic, "main.pietto", "result").window_outputs[0].project_fact
    )
    assert project_fact is not None
    assert len(project_fact.dependency_occurrences) == 5
    assert len(project_fact.dependency_edges) == 3

    grouped_relations: list[
        tuple[ProjectSemanticResult, preservation.ProjectModuleRelationSemanticFacts]
    ] = []
    for index, (first_name, second_name) in enumerate(
        (("first", "second"), ("second", "first"))
    ):
        _, grouped_semantic = _semantic_project(
            tmp_path / f"grouped-let-{index}",
            {
                "main.pietto": _query(
                    (
                        "\n"
                        "    let key = id\n"
                        "    group by:\n"
                        "        id\n"
                        "    select:\n"
                        f"        {first_name} = id\n"
                        f"        {second_name} = id\n"
                        "        total = count()\n"
                        "        position = rank() window(\n"
                        "            order by\n"
                        "                key)\n"
                    )
                )
            },
        )
        grouped_relation = _relation(grouped_semantic, "main.pietto", "result")
        grouped_relations.append((grouped_semantic, grouped_relation))
        grouped_window = grouped_relation.window_outputs[0]
        assert grouped_window.project_fact is not None
        grouped_order = next(
            occurrence
            for occurrence in grouped_window.project_fact.dependency_occurrences
            if occurrence.role is WindowDependencyRole.WINDOW_ORDER
        )
        assert grouped_order.target.output_name == first_name
        assert grouped_order.target_result_role is ProjectRowResultRole.GROUP_KEY

    _, collision_semantic = _semantic_project(
        tmp_path / "grouped-let-output-collision",
        {
            "main.pietto": _query(
                "\n"
                "    let key = id\n"
                "    group by:\n"
                "        id\n"
                "    select:\n"
                "        key = id\n"
                "        first = id\n"
                "        total = count()\n"
                "        key = rank() window(\n"
                "            order by\n"
                "                key)\n"
            )
        },
    )
    collision_relation = _relation(collision_semantic, "main.pietto", "result")
    collision_window = collision_relation.window_outputs[0]
    assert collision_window.project_fact is None
    assert (
        collision_window.status
        is preservation.ProjectModuleCandidateBucketStatus.UNKNOWN
    )
    assert collision_window.reason == "invalid_aggregate_or_grouped_output"

    provider_sources = {
        "qualified": _query(
            "\n"
            "    let key = rows.id\n"
            "    group by:\n"
            "        key\n"
            "    select:\n"
            "        first = rows.id\n"
            "        total = count()\n"
            "        position = rank() window(\n"
            "            order by\n"
            "                key)\n"
        ),
    }
    for name, provider_source in provider_sources.items():
        _, provider_semantic = _semantic_project(
            tmp_path / f"grouped-provider-{name}",
            {"main.pietto": provider_source},
        )
        provider_window = _relation(
            provider_semantic,
            "main.pietto",
            "result",
        ).window_outputs[0]
        assert provider_window.project_fact is not None
        provider_order = next(
            occurrence
            for occurrence in provider_window.project_fact.dependency_occurrences
            if occurrence.role is WindowDependencyRole.WINDOW_ORDER
        )
        assert provider_order.target.output_name == "first"
        assert provider_order.target_result_role is ProjectRowResultRole.GROUP_KEY

    grouped_semantic, grouped_relation = grouped_relations[0]
    grouped_window = grouped_relation.window_outputs[0]
    assert grouped_window.project_fact is not None
    grouped_order = next(
        occurrence
        for occurrence in grouped_window.project_fact.dependency_occurrences
        if occurrence.role is WindowDependencyRole.WINDOW_ORDER
    )
    forged_occurrences = tuple(
        replace(
            occurrence,
            target=replace(
                occurrence.target,
                name="second",
                output_name="second",
            ),
        )
        if occurrence is grouped_order
        else occurrence
        for occurrence in grouped_window.project_fact.dependency_occurrences
    )
    forged_project_fact = replace(
        grouped_window.project_fact,
        dependency_occurrences=forged_occurrences,
        dependency_edges=deduplicate_window_dependency_edges(forged_occurrences),
    )
    forged_window = replace(
        grouped_window,
        project_fact=forged_project_fact,
        retained_project_fact=forged_project_fact,
    )
    with pytest.raises(ValueError, match="exact source and target authority"):
        _replace_window_in_final_semantic(
            grouped_semantic,
            grouped_relation,
            grouped_window,
            forged_window,
        )


def test_ordinary_group_aggregate_and_window_result_roles_remain_distinct_in_one_relation(
    tmp_path: Path,
) -> None:
    source = _query(
        "    group by:\n"
        "        id\n"
        "    select:\n"
        "        id\n"
        "        total = sum(amount)\n"
        "        position = rank() window(\n"
        "            order by\n"
        "                total desc)\n"
        "    order by:\n"
        "        position\n"
        "        position desc\n"
    )
    _, semantic = _semantic_project(tmp_path, {"main.pietto": source})
    relation = _relation(semantic, "main.pietto", "result")
    assert relation.state.status is ProjectRelationRowSchemaStatus.CONCRETE
    assert relation.state.schema is not None
    assert tuple(
        field.result_role for field in relation.state.schema.fields.values()
    ) == (
        ProjectRowResultRole.GROUP_KEY,
        ProjectRowResultRole.AGGREGATE_RESULT,
        ProjectRowResultRole.WINDOW_RESULT,
    )
    assert preservation._capability_inventory().result_roles[0] is (
        ProjectRowResultRole.ORDINARY_ROW_VALUE
    )
    grouped_order = tuple(
        fact
        for fact in relation.clause_dependencies
        if fact.role is preservation.ProjectModuleFactOccurrenceRole.GROUPED_ORDER
    )
    assert tuple(fact.source_ordinal for fact in grouped_order) == (0, 1)
    assert all(
        fact.target_occurrences == (relation.select_facts[2].item,)
        and fact.target_fields == (relation.state.schema.fields["position"],)
        and fact.target_fields[0].result_role is ProjectRowResultRole.WINDOW_RESULT
        and fact.status is preservation.ProjectModuleCandidateBucketStatus.CONCRETE
        for fact in grouped_order
    )

    _, satisfying_semantic = _semantic_project(
        tmp_path / "satisfying-stage",
        {
            "main.pietto": (
                _query(
                    "    group by:\n"
                    "        id\n"
                    "    select:\n"
                    "        id\n"
                    "        total = sum(amount)\n"
                    "        position = rank() window(\n"
                    "            order by\n"
                    "                total desc)\n"
                    "    having:\n"
                    "        position > 0\n"
                )
                + "query downstream:\n"
                + "    from result\n"
                + "    select:\n"
                + "        total\n"
            )
        },
    )
    satisfying_relation = _relation(satisfying_semantic, "main.pietto", "result")
    satisfying = next(
        fact
        for fact in satisfying_relation.clause_dependencies
        if fact.role is preservation.ProjectModuleFactOccurrenceRole.SATISFYING
    )
    assert satisfying.target_occurrences == (satisfying_relation.select_facts[2].item,)
    assert satisfying.target_fields == ()
    assert satisfying.status is preservation.ProjectModuleCandidateBucketStatus.UNKNOWN
    assert satisfying_relation.aggregate_grouped_clause_readiness is not None
    assert satisfying_relation.aggregate_grouped_clause_readiness.status is (
        preservation.ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN
    )
    assert satisfying_relation.aggregate_grouped_clause_readiness.reason is (
        preservation.ProjectAggregateGroupedClauseReadinessReason.INVALID_CLAUSE_OUTPUT_REFERENCE
    )
    assert satisfying_relation.state.status is ProjectRelationRowSchemaStatus.UNKNOWN
    assert satisfying_relation.state.reason is (
        ProjectRelationRowSchemaReason.INVALID_AGGREGATE_OR_GROUPED_OUTPUT
    )
    assert satisfying_relation.state.schema is not None
    assert satisfying_relation.state.schema.is_unknown
    assert not satisfying_relation.state.schema.fields
    assert satisfying_relation.aggregate_result_facts == ()
    assert all(
        fact.aggregate_result_fact is None for fact in satisfying_relation.select_facts
    )
    assert len(satisfying_relation.window_outputs) == 1
    assert satisfying_relation.window_outputs[0].analysis is not None
    assert satisfying_relation.window_outputs[0].project_fact is None
    assert satisfying_relation.window_outputs[0].status is (
        preservation.ProjectModuleCandidateBucketStatus.UNKNOWN
    )
    satisfying_downstream = _relation(
        satisfying_semantic,
        "main.pietto",
        "downstream",
    )
    assert satisfying_downstream.state.status is ProjectRelationRowSchemaStatus.UNKNOWN
    assert (
        satisfying_downstream.state.reason
        is ProjectRelationRowSchemaReason.UPSTREAM_UNKNOWN
    )
    assert satisfying_downstream.state.schema is not None
    assert satisfying_downstream.state.schema.is_unknown
    assert not satisfying_downstream.state.schema.fields
    assert satisfying_downstream.aggregate_result_facts == ()
    assert satisfying_downstream.select_facts[0].field is None
    with pytest.raises(
        ValueError,
        match="Non-concrete clause readiness must control the relation state",
    ):
        replace(
            satisfying_relation,
            state=satisfying_relation.aggregate_grouped_clause_readiness.finalization.state,
        )

    missing_grouped_order_source = (
        _query(
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
            "        total = sum(amount)\n"
            "    order by:\n"
            "        missing\n"
        )
        + "query downstream:\n"
        + "    from result\n"
        + "    select:\n"
        + "        total\n"
    )
    _, missing_semantic = _semantic_project(
        tmp_path / "missing-grouped-order",
        {"main.pietto": missing_grouped_order_source},
    )
    missing_relation = _relation(missing_semantic, "main.pietto", "result")
    assert missing_relation.aggregate_grouped_clause_readiness is not None
    assert missing_relation.aggregate_grouped_clause_readiness.status is (
        preservation.ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN
    )
    assert missing_relation.aggregate_grouped_clause_readiness.reason is (
        preservation.ProjectAggregateGroupedClauseReadinessReason.UNAVAILABLE_CLAUSE_DEPENDENCY
    )
    assert missing_relation.state.status is ProjectRelationRowSchemaStatus.UNKNOWN
    assert missing_relation.state.reason is (
        ProjectRelationRowSchemaReason.UNAVAILABLE_AGGREGATE_OR_GROUPED_FACT
    )
    assert missing_relation.aggregate_result_facts == ()
    assert all(
        fact.aggregate_result_fact is None for fact in missing_relation.select_facts
    )
    missing_grouped_order = next(
        fact
        for fact in missing_relation.clause_dependencies
        if fact.role is preservation.ProjectModuleFactOccurrenceRole.GROUPED_ORDER
    )
    assert missing_grouped_order.status is (
        preservation.ProjectModuleCandidateBucketStatus.UNKNOWN
    )
    assert missing_grouped_order.target_occurrences == ()
    assert missing_grouped_order.target_fields == ()
    missing_downstream = _relation(missing_semantic, "main.pietto", "downstream")
    assert missing_downstream.state.status is ProjectRelationRowSchemaStatus.UNKNOWN
    assert (
        missing_downstream.state.reason
        is ProjectRelationRowSchemaReason.UPSTREAM_UNKNOWN
    )
    assert missing_downstream.state.schema is not None
    assert missing_downstream.state.schema.is_unknown
    assert not missing_downstream.state.schema.fields
    assert missing_downstream.select_facts[0].field is None

    concrete_readiness = relation.aggregate_grouped_clause_readiness
    assert concrete_readiness is not None
    assert (
        preservation._relation_state_from_aggregate_grouped_clause_readiness(
            concrete_readiness
        )
        is concrete_readiness.finalization.state
    )
    unknown_finalization_state = preservation.ProjectRelationRowSchemaState(
        status=ProjectRelationRowSchemaStatus.UNKNOWN,
        schema=preservation.ProjectRowSchema(is_unknown=True),
        reason=ProjectRelationRowSchemaReason.UPSTREAM_UNKNOWN,
    )
    mirrored_readiness = replace(
        concrete_readiness,
        finalization=replace(
            concrete_readiness.finalization,
            state=unknown_finalization_state,
            aggregate_result_facts={},
        ),
        status=preservation.ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN,
        reason=(
            preservation.ProjectAggregateGroupedClauseReadinessReason.SCHEMA_FINALIZATION_NON_CONCRETE
        ),
        dependency_facts=(),
        limit_present=False,
    )
    assert (
        preservation._relation_state_from_aggregate_grouped_clause_readiness(
            mirrored_readiness
        )
        is unknown_finalization_state
    )
    for readiness_reason, expected_reason in (
        (
            preservation.ProjectAggregateGroupedClauseReadinessReason.UNAVAILABLE_CLAUSE_DEPENDENCY,
            ProjectRelationRowSchemaReason.UNAVAILABLE_AGGREGATE_OR_GROUPED_FACT,
        ),
        (
            preservation.ProjectAggregateGroupedClauseReadinessReason.INVALID_CLAUSE_OUTPUT_REFERENCE,
            ProjectRelationRowSchemaReason.INVALID_AGGREGATE_OR_GROUPED_OUTPUT,
        ),
        (
            preservation.ProjectAggregateGroupedClauseReadinessReason.INVALID_CLAUSE_EXPRESSION,
            ProjectRelationRowSchemaReason.INVALID_AGGREGATE_OR_GROUPED_OUTPUT,
        ),
    ):
        unknown_readiness = replace(
            concrete_readiness,
            status=preservation.ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN,
            reason=readiness_reason,
            dependency_facts=(),
        )
        unknown_state = (
            preservation._relation_state_from_aggregate_grouped_clause_readiness(
                unknown_readiness
            )
        )
        assert unknown_state.status is ProjectRelationRowSchemaStatus.UNKNOWN
        assert unknown_state.reason is expected_reason
        assert unknown_state.schema is not None
        assert unknown_state.schema.is_unknown
        assert not unknown_state.schema.fields

    for readiness_reason in (
        preservation.ProjectAggregateGroupedClauseReadinessReason.MISSING_REQUIRED_CLAUSE_FACT,
        preservation.ProjectAggregateGroupedClauseReadinessReason.CONFLICTING_CLAUSE_FACTS,
    ):
        blocked_readiness = replace(
            concrete_readiness,
            status=preservation.ProjectAggregateGroupedClauseReadinessStatus.BLOCKED,
            reason=readiness_reason,
            dependency_facts=(),
        )
        blocked_state = (
            preservation._relation_state_from_aggregate_grouped_clause_readiness(
                blocked_readiness
            )
        )
        assert blocked_state.status is ProjectRelationRowSchemaStatus.BLOCKED
        assert blocked_state.reason is (
            ProjectRelationRowSchemaReason.CONFLICTING_AGGREGATE_OR_GROUPED_FACTS
        )
        assert blocked_state.schema is None

    _, deferred_semantic = _semantic_project(
        tmp_path / "unsupported-no-group-order",
        {
            "main.pietto": _query(
                "    select:\n"
                "        total = sum(amount)\n"
                "    order by:\n"
                "        amount desc\n"
            )
        },
    )
    deferred_relation = _relation(deferred_semantic, "main.pietto", "result")
    deferred_readiness = deferred_relation.aggregate_grouped_clause_readiness
    assert deferred_readiness is not None
    assert deferred_readiness.status is (
        preservation.ProjectAggregateGroupedClauseReadinessStatus.DEFERRED
    )
    assert deferred_readiness.reason is (
        preservation.ProjectAggregateGroupedClauseReadinessReason.UNSUPPORTED_CLAUSE_FAMILY
    )
    deferred_state = (
        preservation._relation_state_from_aggregate_grouped_clause_readiness(
            deferred_readiness
        )
    )
    assert deferred_state.status is ProjectRelationRowSchemaStatus.DEFERRED
    assert deferred_state.reason is (
        ProjectRelationRowSchemaReason.AGGREGATE_OR_GROUPED_DEFERRED
    )
    assert deferred_state.schema is None
    assert deferred_relation.state == deferred_state
    assert deferred_relation.aggregate_result_facts == ()
    assert all(
        fact.aggregate_result_fact is None for fact in deferred_relation.select_facts
    )

    invalid_readiness = replace(
        concrete_readiness,
        status=preservation.ProjectAggregateGroupedClauseReadinessStatus.UNKNOWN,
        reason=(
            preservation.ProjectAggregateGroupedClauseReadinessReason.UNAVAILABLE_CLAUSE_DEPENDENCY
        ),
        dependency_facts=(),
    )
    object.__setattr__(
        invalid_readiness,
        "reason",
        preservation.ProjectAggregateGroupedClauseReadinessReason.CLAUSES_READY,
    )
    with pytest.raises(
        ValueError,
        match="Unsupported aggregate/grouped clause-readiness outcome",
    ):
        preservation._relation_state_from_aggregate_grouped_clause_readiness(
            invalid_readiness
        )

    _, collision_semantic = _semantic_project(
        tmp_path / "collision",
        {
            "main.pietto": _query(
                "    group by:\n"
                "        id\n"
                "    select:\n"
                "        id\n"
                "        duplicate = sum(amount)\n"
                "        duplicate = rank() window(\n"
                "            order by\n"
                "                id)\n"
                "    having:\n"
                "        duplicate > 0\n"
                "    order by:\n"
                "        duplicate\n"
            )
        },
    )
    collision_relation = _relation(collision_semantic, "main.pietto", "result")
    assert collision_relation.state.status is ProjectRelationRowSchemaStatus.UNKNOWN
    assert (
        collision_relation.state.reason
        is ProjectRelationRowSchemaReason.DUPLICATE_OUTPUT_NAME
    )
    collision_order = next(
        fact
        for fact in collision_relation.clause_dependencies
        if fact.role is preservation.ProjectModuleFactOccurrenceRole.GROUPED_ORDER
    )
    assert collision_order.target_occurrences == tuple(
        fact.item
        for fact in collision_relation.select_facts
        if fact.output_name == "duplicate"
    )
    assert collision_order.target_fields == ()
    collision_satisfying = next(
        fact
        for fact in collision_relation.clause_dependencies
        if fact.role is preservation.ProjectModuleFactOccurrenceRole.SATISFYING
    )
    collision_occurrences = tuple(
        fact.item
        for fact in collision_relation.select_facts
        if fact.output_name == "duplicate"
    )
    assert collision_satisfying.target_occurrences == collision_occurrences
    assert collision_order.target_occurrences == collision_occurrences
    assert len(collision_satisfying.target_fields) == 1
    assert (
        collision_satisfying.target_fields[0].result_role
        is ProjectRowResultRole.AGGREGATE_RESULT
    )
    assert len(collision_satisfying.aggregate_result_facts) == 1
    assert collision_order.aggregate_result_facts == (
        collision_satisfying.aggregate_result_facts[0],
    )
    assert collision_relation.aggregate_result_facts == ()
    assert all(
        fact.aggregate_result_fact is None for fact in collision_relation.select_facts
    )
    assert (
        collision_satisfying.status
        is preservation.ProjectModuleCandidateBucketStatus.UNKNOWN
    )
    assert (
        collision_order.status
        is preservation.ProjectModuleCandidateBucketStatus.UNKNOWN
    )


def test_nominal_generic_same_spelling_types_fail_closed_without_cross_module_merge(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "a.pietto": "enum Status:\n"
            "    active\n"
            "shape Row:\n"
            "    status: Status\n"
            'source rows: Row = postgres.table("rows")\n',
            "b.pietto": "enum Status:\n"
            "    active\n"
            "shape Row:\n"
            "    status: Status\n"
            'source rows: Row = postgres.table("rows")\n',
        },
    ) == ((0, [], []))


def test_schema_v2_public_api_cli_json_metadata_ir_sql_dependencies_version_and_goldens_are_unchanged(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path,
        {"main.pietto": _query("    select:\n        total = id + 1\n")},
    )
    encoded = run("check", "--project", root, "--format", "json").out.decode("utf-8")
    assert "module_semantic_facts" not in encoded
    assert "semantic_fact_preservation" not in encoded


def test_unknown_direct_name_leaf_fails_closed() -> None:
    from pietto import ast_nodes as ast

    class UnknownExpression(ast.Expression):
        pass

    unknown = UnknownExpression(
        span=ast.Span(path=None, line=1, column=1, end_line=1, end_column=2)
    )
    with pytest.raises(ValueError, match="Unsupported expression"):
        preservation._direct_name_leaves(unknown)


def test_unknown_satisfying_occurrence_fails_closed() -> None:
    from pietto import ast_nodes as ast

    class UnknownExpression(ast.Expression):
        pass

    unknown = UnknownExpression(
        span=ast.Span(path=None, line=1, column=1, end_line=1, end_column=2)
    )
    with pytest.raises(ValueError, match="Unsupported satisfying expression"):
        preservation._satisfying_occurrences(unknown)
