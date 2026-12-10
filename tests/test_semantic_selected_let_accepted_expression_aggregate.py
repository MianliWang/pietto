"""Aggregate results over a selected row `let` or an inline expression, as
`pietto explain --project --format json` reports the relation's columns."""

from __future__ import annotations

from pathlib import Path

import pytest

import pietto
from _pietto_cli_public import project, run
from pietto._project.aggregate_grouped_schema import ProjectAggregateSchemaFacts
from pietto._project.aggregate_grouped_schema import ProjectGroupedSchemaFacts
from pietto._project.aggregate_grouped_schema import (
    build_project_aggregate_schema_facts,
)
from pietto._project.aggregate_grouped_schema import build_project_grouped_schema_facts
from pietto._project.check import check_project_parse_only
from pietto._project.let_scope_facts import ProjectLetScopeFactsReason
from pietto._project.let_scope_facts import ProjectLetScopeFactsStatus
from pietto._project.let_scope_facts import ProjectRelationLetScopeFacts
from pietto._project.model import ProjectParseCheckResult
from pietto._project.model import ProjectRowSchema
from pietto._project.model import ProjectSemanticResult
from pietto._project.model import ProjectSymbol
from pietto._project.model import build_empty_project_semantic_result
from pietto.ast_nodes import QueryDef
from pietto.ast_nodes import SourceDef
from pietto.ast_nodes import TableDef
import pietto._project.aggregate_grouped_schema as aggregate_module

MODELS = (
    "shape User:\n"
    "    active: Bool\n"
    "    optional_active: Bool | None\n"
    "    amount: Int\n"
    "    tax: Int | None\n"
    "    discount: Int\n"
    "    score: Float\n"
    "    weight: Float | None\n"
    "    price: Decimal\n"
    "    fee: Decimal | None\n"
    "    status: Text\n"
    "    region: Text | None\n"
    "    created_at: Timestamp\n"
    "    customer_id: UUID\n"
    "    raw: Bytes\n"
    "    payload: Json\n"
    "    anything: Any | None\n"
    'source users: User = postgres.table("users")\n'
)
REGION = ("region", "Text", "nullable")


@pytest.mark.parametrize("relation_kind", ("table", "query"))
@pytest.mark.parametrize("grouped", (False, True))
def test_selected_let_is_direct_aliased_call_with_table_query_wrapper_parity(
    tmp_path: Path,
    relation_kind: str,
    grouped: bool,
) -> None:
    relations = _relation_body(
        relation_kind=relation_kind,
        name="candidate",
        grouped=grouped,
        let_lines=("gross = amount + tax",),
        select_lines=("total = sum(gross)",),
    )

    assert _columns(tmp_path, relations) == _grouped(
        grouped, ("total", "Int", "nullable")
    )


@pytest.mark.parametrize("grouped", (False, True))
def test_exact_current_inline_expression_matrix_has_canonical_results(
    tmp_path: Path,
    grouped: bool,
) -> None:
    expected = (
        ("count_plus = count(amount + tax)", "Int", "non_null"),
        ("count_unary = count(-amount)", "Int", "non_null"),
        ("count_modulo = count(amount % discount)", "Int", "non_null"),
        ("count_float = count(score * weight)", "Int", "non_null"),
        ("count_text = count(lower(trim(status)))", "Int", "non_null"),
        ("count_len = count(len(status))", "Int", "non_null"),
        ("count_bool = count(active and True)", "Int", "non_null"),
        ("count_literal = count(amount + 1)", "Int", "non_null"),
        ("distinct_text = count_distinct(lower(trim(status)))", "Int", "non_null"),
        ("sum_int = sum(amount + tax)", "Int", "nullable"),
        ("sum_unary = sum(-amount)", "Int", "nullable"),
        ("sum_literal = sum(amount + 1)", "Int", "nullable"),
        ("avg_float = avg(score * weight)", "Float", "nullable"),
        ("avg_literal = avg(score + 1.5)", "Float", "nullable"),
        ("sum_decimal = sum(price + fee)", "Decimal", "nullable"),
        ("avg_decimal = avg(price - fee)", "Decimal", "nullable"),
    )
    relations = _relation_body(
        relation_kind="query",
        name="candidate",
        grouped=grouped,
        select_lines=tuple(line for line, _, _ in expected),
    )

    assert _columns(tmp_path, relations) == _grouped(
        grouped,
        *((line.partition(" = ")[0], kind, null) for line, kind, null in expected),
    )


@pytest.mark.parametrize("grouped", (False, True))
def test_concrete_direct_qualified_chained_and_computed_row_let_matrix(
    tmp_path: Path,
    grouped: bool,
) -> None:
    let_lines = (
        "amount_value = amount",
        "qualified_amount = users.amount",
        "chained_amount = qualified_amount",
        "gross = amount + tax",
        "net = gross - discount",
        "weighted = score * weight",
        "normalized = lower(trim(status))",
        "normalized_again = normalized",
        "status_length = len(status)",
        "active_value = active and True",
    )
    expected = (
        ("count_direct = count(amount_value)", "Int", "non_null"),
        ("count_qualified = count(qualified_amount)", "Int", "non_null"),
        ("count_chained = count(chained_amount)", "Int", "non_null"),
        ("count_computed = count(net)", "Int", "non_null"),
        ("count_length = count(status_length)", "Int", "non_null"),
        ("count_active = count(active_value)", "Int", "non_null"),
        ("distinct_normalized = count_distinct(normalized)", "Int", "non_null"),
        ("distinct_chained = count_distinct(normalized_again)", "Int", "non_null"),
        ("sum_gross = sum(gross)", "Int", "nullable"),
        ("sum_chained = sum(net)", "Int", "nullable"),
        ("avg_weighted = avg(weighted)", "Float", "nullable"),
    )
    relations = _relation_body(
        relation_kind="table",
        name="candidate",
        grouped=grouped,
        let_lines=let_lines,
        select_lines=tuple(line for line, _, _ in expected),
    )

    assert _columns(tmp_path, relations) == _grouped(
        grouped,
        *((line.partition(" = ")[0], kind, null) for line, kind, null in expected),
    )


@pytest.mark.parametrize(
    ("relations", "outcome"),
    (
        (
            "query candidate:\n"
            "    from users\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        exported = gross\n",
            [("exported", "Int", "unknown")],
        ),
        (
            "query candidate:\n"
            "    from users\n"
            "    let total_value = sum(amount)\n"
            "    select:\n"
            "        total = total_value\n",
            [("PIE-S2308", 21)],
        ),
        (
            "query candidate:\n"
            "    from users\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        total = sum(users.gross)\n",
            [("PIE-S2102", 23)],
        ),
        (
            "query candidate:\n"
            "    from users\n"
            "    select:\n"
            "        subtotal = amount + tax\n"
            "        total = sum(subtotal)\n",
            [("PIE-S2102", 23)],
        ),
        (
            "query candidate:\n"
            "    from users\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        total = sum(gross) + amount\n",
            [("PIE-S2310", 23)],
        ),
    ),
)
def test_selected_let_direct_call_boundary_rejects_ordinary_hidden_qualified_alias_and_composed_forms(
    tmp_path: Path,
    relations: str,
    outcome: list[tuple[str, ...]],
) -> None:
    assert _outcome(tmp_path, relations) == outcome


@pytest.mark.parametrize(
    ("expression", "code"),
    (
        ("count(1)", "PIE-S2315"),
        ("sum(1)", "PIE-S2315"),
        ("count(amount / tax)", "PIE-S2315"),
        ("sum(amount / tax)", "PIE-S2315"),
        ("count(amount > 1)", "PIE-S2315"),
        ('count(matches(status, "x"))', "PIE-S2315"),
        ("count_distinct(len(status))", "PIE-S2315"),
        ("min(amount + tax)", "PIE-S2315"),
        ("max(score * weight)", "PIE-S2315"),
        ("sum(avg(amount))", "PIE-S2311"),
        ("sum(amount) + amount", "PIE-S2310"),
    ),
)
def test_unsupported_inline_literal_division_comparison_call_extrema_nested_and_composed_forms_are_rejected(
    tmp_path: Path,
    expression: str,
    code: str,
) -> None:
    relations = _relation_body(
        relation_kind="query",
        name="candidate",
        grouped=False,
        select_lines=(f"result = {expression}",),
    )

    assert _outcome(tmp_path, relations) == [(code, 22)]


@pytest.mark.parametrize(
    ("let_lines", "select_lines", "outcome"),
    (
        (
            ("value = amount",),
            ("keep = count()", "result = min(value)"),
            [("keep", "Int", "non_null"), ("result", "Int", "nullable")],
        ),
        (
            ("value = amount",),
            ("keep = count()", "result = max(value)"),
            [("keep", "Int", "non_null"), ("result", "Int", "nullable")],
        ),
        (("one = 1",), ("keep = count()", "result = sum(one)"), [("PIE-S2315", 24)]),
        (
            ("ratio = amount / tax",),
            ("keep = count()", "result = sum(ratio)"),
            [("PIE-S2315", 24)],
        ),
        (
            ("flag = amount > 1",),
            ("keep = count()", "result = count(flag)"),
            [("PIE-S2315", 24)],
        ),
        (
            ("normalized = lower(status)",),
            ("keep = count()", "result = sum(normalized)"),
            [("PIE-S2314", 24)],
        ),
        (
            ("gross = net + tax", "net = amount"),
            ("keep = count()",),
            [("PIE-S2330", 21)],
        ),
        (("gross = gross + tax",), ("keep = count()",), [("PIE-S2330", 21)]),
        (("gross = net", "net = gross"), ("keep = count()",), [("PIE-S2330", 21)]),
        (("gross = amount", "gross = tax"), ("keep = count()",), [("PIE-S2604", 22)]),
        (("amount = tax",), ("keep = count()",), [("PIE-S2329", 21)]),
        (("users = amount",), ("keep = count()",), [("PIE-S2329", 21)]),
        (("gross = missing",), ("keep = count()",), [("PIE-S2102", 21)]),
        (("gross = wrong.amount",), ("keep = count()",), [("PIE-S2102", 21)]),
        (("gross = sum(amount)",), ("keep = count()",), [("PIE-S2308", 21)]),
        (("gross = amount",), ("gross = count()",), [("PIE-S2329", 21)]),
    ),
)
def test_unsupported_or_invalid_row_let_scope_blocks_the_complete_wrapper(
    tmp_path: Path,
    let_lines: tuple[str, ...],
    select_lines: tuple[str, ...],
    outcome: list[tuple[str, ...]],
) -> None:
    relations = _relation_body(
        relation_kind="query",
        name="candidate",
        grouped=False,
        let_lines=let_lines,
        select_lines=select_lines,
    )

    assert _outcome(tmp_path, relations) == outcome


@pytest.mark.parametrize("grouped", (False, True))
def test_repeated_duplicate_alias_occurrences_keep_source_call_identity(
    tmp_path: Path,
    grouped: bool,
) -> None:
    relations = _relation_body(
        relation_kind="query",
        name="candidate",
        grouped=grouped,
        let_lines=("gross = amount + tax",),
        select_lines=("repeated = sum(gross)", "repeated = sum(gross)"),
    )

    assert _outcome(tmp_path, relations) == [("PIE-S2305", 27 if grouped else 24)]


@pytest.mark.parametrize("grouped", (False, True))
def test_valid_member_plus_invalid_expression_returns_no_partial_candidate(
    tmp_path: Path,
    grouped: bool,
) -> None:
    relations = _relation_body(
        relation_kind="query",
        name="candidate",
        grouped=grouped,
        select_lines=("valid = count()", "invalid = min(amount + tax)"),
    )

    assert _outcome(tmp_path, relations) == [("PIE-S2315", 26 if grouped else 23)]


def test_expression_and_row_let_aggregate_relations_are_concrete_private_and_persisted(
    tmp_path: Path,
) -> None:
    relations = (
        "query aggregate_expression:\n"
        "    from users\n"
        "    select:\n"
        "        total = sum(amount + tax)\n"
        "table grouped_row_let:\n"
        "    from users\n"
        "    let gross = amount + tax\n"
        "    group by:\n"
        "        region\n"
        "    select:\n"
        "        region\n"
        "        total = sum(gross)\n"
    )
    root = project(tmp_path, {"models.pietto": MODELS + relations})
    explained = run("explain", "--project", root, "--format", "json")
    checked = run("check", "--project", root, "--format", "json")

    assert explained.code == 0
    assert [
        (relation["kind"], relation["name"], _fields(relation))
        for relation in explained.json["relations"]
    ] == [
        ("query", "aggregate_expression", [("total", "Int", "nullable")]),
        ("table", "grouped_row_let", [REGION, ("total", "Int", "nullable")]),
    ]
    assert checked.code == 0
    for name in (
        "ProjectAggregateSchemaFacts",
        "ProjectGroupedSchemaFacts",
        "build_project_aggregate_schema_facts",
        "build_project_grouped_schema_facts",
    ):
        assert not hasattr(pietto, name)
        assert name.encode() not in checked.out + explained.out


def test_selected_let_composition_retains_original_argument_scope(
    tmp_path: Path,
) -> None:
    relations = (
        "query candidate:\n"
        "    from users\n"
        "    let gross = amount + tax\n"
        "    select:\n"
        "        total = coalesce(sum(gross), 0)\n"
    )

    assert _columns(tmp_path, relations) == [("total", "Int", "non_null")]


def _fields(relation: dict) -> list[tuple[str, str, str]]:
    return [
        (column["name"], column["type"]["name"], column["nullability"])
        for column in relation["columns"]
    ]


def _outcome(tmp_path: Path, relations: str) -> list[tuple[str, ...]]:
    """The candidate's columns, or each diagnostic's code and line."""
    root = project(tmp_path, {"models.pietto": MODELS + relations})
    document = run("explain", "--project", root, "--format", "json").json
    if document["ok"]:
        assert document["diagnostics"] == []
        (relation,) = document["relations"]
        return _fields(relation)
    return [
        (diagnostic["code"], diagnostic["location"]["line"])
        for diagnostic in document["diagnostics"]
    ]


def _columns(tmp_path: Path, relations: str) -> list[tuple[str, ...]]:
    root = project(tmp_path, {"models.pietto": MODELS + relations})
    result = run("explain", "--project", root, "--format", "json")
    assert result.code == 0, result.text
    (relation,) = result.json["relations"]
    assert (relation["module"], relation["name"]) == ("models.pietto", "candidate")
    return _fields(relation)


def _grouped(grouped: bool, *columns: tuple[str, str, str]) -> list[tuple[str, ...]]:
    return [REGION, *columns] if grouped else list(columns)


def _relation_body(
    *,
    relation_kind: str,
    name: str,
    grouped: bool,
    select_lines: tuple[str, ...],
    let_lines: tuple[str, ...] = (),
) -> str:
    body = f"{relation_kind} {name}:\n    from users\n"
    if let_lines:
        body += "".join(f"    let {line}\n" for line in let_lines)
    if grouped:
        body += "    group by:\n        region\n"
    body += "    select:\n"
    if grouped:
        body += "        region\n"
    body += "".join(f"        {line}\n" for line in select_lines)
    return body


@pytest.mark.parametrize("grouped", (False, True))
@pytest.mark.parametrize(
    ("status", "reason"),
    (
        (
            ProjectLetScopeFactsStatus.UNKNOWN,
            ProjectLetScopeFactsReason.LET_DIAGNOSTICS_SUPPRESSED,
        ),
        (
            ProjectLetScopeFactsStatus.DEFERRED,
            ProjectLetScopeFactsReason.UPSTREAM_DEFERRED,
        ),
        (
            ProjectLetScopeFactsStatus.BLOCKED,
            ProjectLetScopeFactsReason.UPSTREAM_BLOCKED,
        ),
    ),
)
def test_wrappers_build_one_relation_level_let_scope_and_accept_only_absent_or_concrete(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    grouped: bool,
    status: ProjectLetScopeFactsStatus,
    reason: ProjectLetScopeFactsReason,
) -> None:
    relations = _relation_body(
        relation_kind="query",
        name="candidate",
        grouped=grouped,
        let_lines=("gross = amount + tax",),
        select_lines=("total = sum(gross)",),
    )
    _, _, definition, input_schema, upstream_symbol = _candidate_inputs(
        tmp_path,
        relations,
    )
    clause = definition.let_clause
    assert clause is not None
    calls: list[dict[str, object]] = []

    def fake_let_scope_builder(**kwargs: object) -> ProjectRelationLetScopeFacts:
        calls.append(dict(kwargs))
        return ProjectRelationLetScopeFacts(
            status=status,
            reason=reason,
            clause=clause,
            bindings=clause.bindings,
            binding_expressions={
                binding.name: binding.expression for binding in clause.bindings
            },
        )

    monkeypatch.setattr(
        aggregate_module,
        "build_project_relation_let_scope_facts",
        fake_let_scope_builder,
    )

    assert (
        _candidate(
            definition,
            input_schema,
            upstream_symbol,
            grouped=grouped,
        )
        is None
    )
    assert len(calls) == 1
    assert calls[0] == {
        "definition": definition,
        "input_schema": input_schema,
        "upstream_definition": upstream_symbol.definition,
    }


def _candidate(
    definition: TableDef | QueryDef,
    input_schema: ProjectRowSchema,
    upstream_symbol: ProjectSymbol,
    *,
    grouped: bool = False,
) -> ProjectAggregateSchemaFacts | ProjectGroupedSchemaFacts | None:
    if grouped:
        return build_project_grouped_schema_facts(
            definition=definition,
            input_schema=input_schema,
            upstream_symbol=upstream_symbol,
            fallback_path="models.pietto",
        )
    return build_project_aggregate_schema_facts(
        definition=definition,
        input_schema=input_schema,
        upstream_symbol=upstream_symbol,
        fallback_path="models.pietto",
    )


def _candidate_inputs(
    root: Path,
    relations: str,
    *,
    definition_name: str = "candidate",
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


def _project_semantic_result(
    root: Path,
) -> tuple[ProjectParseCheckResult, ProjectSemanticResult]:
    parse_result = check_project_parse_only(root)
    assert parse_result.ok
    return parse_result, build_empty_project_semantic_result(parse_result)


def _project(root: Path, relations: str) -> Path:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        'schema_version = 1\n\n[sources]\ninclude = ["models.pietto"]\n',
        encoding="utf-8",
    )
    (root / "models.pietto").write_text(
        "shape User:\n"
        "    active: Bool\n"
        "    optional_active: Bool | None\n"
        "    amount: Int\n"
        "    tax: Int | None\n"
        "    discount: Int\n"
        "    score: Float\n"
        "    weight: Float | None\n"
        "    price: Decimal\n"
        "    fee: Decimal | None\n"
        "    status: Text\n"
        "    region: Text | None\n"
        "    created_at: Timestamp\n"
        "    customer_id: UUID\n"
        "    raw: Bytes\n"
        "    payload: Json\n"
        "    anything: Any | None\n"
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
