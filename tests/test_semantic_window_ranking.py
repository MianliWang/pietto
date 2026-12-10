"""RANK and DENSE_RANK windows as `pietto check`, `explain` and `emit-sql` report them.

The ranking fact's advance policy and peer posture are public as the SQL
window function that emit-sql writes; the analyzer's other facts only as
explain's relation input and projections and the project relation column view.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

from _pietto_cli_public import Run, check, emit_sql, project, run
from pietto.ast_nodes import Expression
from pietto.ast_nodes import NameExpr
from pietto.ast_nodes import QueryDef
from pietto.ast_nodes import Script
from pietto.ast_nodes import SourceDef
from pietto.ast_nodes import TableDef
from pietto.ast_nodes import WindowExpr
from pietto.ast_nodes import WindowSpec
from pietto.errors import Diagnostic
from pietto.parser_api import parse_source
from pietto.semantic import analyze
from pietto.semantic.model import ValueType
from pietto.semantic.window_semantics import RankingAdvancePolicy
from pietto.semantic.window_semantics import RankingWindowSemanticFact
from pietto.semantic.window_semantics import WindowExpressionAnalysis
from pietto.semantic.window_semantics import WindowExpressionUnsupported
from typing import cast
import dataclasses
import pietto.semantic.window_analysis as window_analysis

FUNCTIONS = ("rank", "dense_rank")
LET_HINT = "; compute it in a `let` and name that `let` in the window"
MATRIX = (
    ("query", False, False),
    ("query", True, False),
    ("table", False, False),
    ("table", True, False),
    ("query", False, True),
    ("query", True, True),
    ("table", False, True),
    ("table", True, True),
)


def _program(
    *,
    kind: str = "query",
    call: str = "rank()",
    order: tuple[str, ...] = ("observed_at",),
    partition: tuple[str, ...] = (),
    direction: str | None = None,
    upstream: bool = False,
    before: tuple[str, ...] = (),
    after: tuple[str, ...] = (),
    clause: str = "",
    where: bool = False,
    final_order: bool = False,
    limit: bool = False,
) -> str:
    prefix = (
        "shape Row:\n"
        "    id: Int\n"
        "    observed_at: Timestamp\n"
        "    label: Text\n"
        'source rows: Row = postgres.table("rows")\n'
    )
    input_name = "rows"
    if upstream:
        prefix += (
            "table intermediate:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        observed_at\n"
            "        label\n"
        )
        input_name = "intermediate"
    lines = [f"{kind} ranked:", f"    from {input_name}"]
    if clause == "let":
        lines.append("    let local_id = id")
    if where:
        lines.append("    where id > 0")
    if clause.startswith("group by "):
        lines.append(f"    {clause}")
    lines.append("    select:")
    lines.extend(f"        {value}" for value in before)
    lines.append(f"        ranking_value = {call} window(")
    if partition:
        lines.append("            partition by")
        lines.extend(
            ",\n".join(f"                {value}" for value in partition).splitlines()
        )
    if order:
        lines.append("            order by")
        suffix = f" {direction}" if direction is not None else ""
        lines.extend(
            ",\n".join(
                f"                {value}{suffix}" for value in order
            ).splitlines()
        )
    lines[-1] += ")"
    lines.extend(f"        {value}" for value in after)
    if clause == "having":
        lines.append("    having id")
    if final_order:
        lines.extend(("    order by:", "        observed_at"))
    if limit:
        lines.append("    limit 10")
    return prefix + "\n".join(lines) + "\n"


def _diagnostics(result: Run) -> list[tuple[Any, ...]]:
    """Code, message, line, column, end line and end column of each diagnostic."""
    assert result.code == 1
    return [
        (
            item["code"],
            item["message"],
            *(
                item["location"][key]
                for key in ("line", "column", "end_line", "end_column")
            ),
        )
        for item in result.json["diagnostics"]
    ]


def _call_diagnostic(code: str, message: str, call: str) -> tuple[Any, ...]:
    """A diagnostic on the window call of the `ranking_value` line."""
    return (code, message, 9, 25, 9, 25 + len(call))


def _ranked(directory: Path) -> dict[str, Any]:
    """The `ranked` relation of `pietto explain main.pietto --format json`."""
    explained = run("explain", "main.pietto", "--format", "json", cwd=directory)
    assert explained.code == 0
    (relation,) = (
        item
        for item in explained.json["metadata"]["relations"]
        if item["name"] == "ranked"
    )
    return relation


def _accepted(
    directory: Path, text: str
) -> list[tuple[str, str, str, tuple[int, ...]]]:
    """Check is clean; explain's projections (name, type, nullability, location)."""
    result = check(directory, text)
    assert (result.code, result.json["diagnostics"]) == (0, [])
    return [
        (
            item["name"],
            item["type"]["name"],
            item["type"]["nullability"],
            tuple(
                item["location"][key]
                for key in ("line", "column", "end_line", "end_column")
            ),
        )
        for item in _ranked(directory)["projections"]
    ]


RANKING_VALUE = ("ranking_value", "Int", "non_null", (9, 9, 11, 29))


@pytest.mark.parametrize(
    ("call", "function", "type_name"),
    (
        ("row_number()", "ROW_NUMBER", "Int"),
        ("rank()", "RANK", "Int"),
        ("dense_rank()", "DENSE_RANK", "Int"),
        ("percent_rank()", "PERCENT_RANK", "Float"),
    ),
)
def test_ranking_policy_is_the_emitted_window_function(
    tmp_path: Path, call: str, function: str, type_name: str
) -> None:
    source = _program(call=call)
    assert _accepted(tmp_path, source) == [
        ("ranking_value", type_name, "non_null", (9, 9, 11, 29))
    ]
    emitted = emit_sql(tmp_path, source, "postgres", "--format", "json")
    assert emitted.code == 0
    assert [
        item["sql"] for item in emitted.json["artifacts"] if item["name"] == "ranked"
    ] == [
        f"SELECT\n    {function}() OVER "
        '(ORDER BY "observed_at" ASC) AS "ranking_value"\nFROM "rows"'
    ]


@pytest.mark.parametrize(
    ("call", "outcome"),
    (
        ("row_number()", None),
        ("dense_rank()", None),
        ("Rank()", ("PIE-S2103", "Unknown function: Rank")),
        ("RANK()", ("PIE-S2103", "Unknown function: RANK")),
        ("Dense_Rank()", ("PIE-S2103", "Unknown function: Dense_Rank")),
        ("ext.rank()", ("PIE-S2103", "Unknown function: ext.rank")),
        (
            "first_value()",
            (
                "PIE-S2104",
                "Invalid arguments for function first_value: expected 1, got 0",
            ),
        ),
        (
            "last_value()",
            (
                "PIE-S2104",
                "Invalid arguments for function last_value: expected 1, got 0",
            ),
        ),
        (
            "nth_value()",
            (
                "PIE-S2104",
                "Invalid arguments for function nth_value: expected 2, got 0",
            ),
        ),
        (
            "lag()",
            (
                "PIE-S2104",
                "Invalid arguments for function lag: expected 1 through 3, got 0",
            ),
        ),
        (
            "lead()",
            (
                "PIE-S2104",
                "Invalid arguments for function lead: expected 1 through 3, got 0",
            ),
        ),
    ),
)
def test_exact_ranking_identity_legality_case_namespace_and_later_functions(
    tmp_path: Path, call: str, outcome: tuple[str, str] | None
) -> None:
    source = _program(call=call)
    if outcome is None:
        assert _accepted(tmp_path, source) == [RANKING_VALUE]
    else:
        assert _diagnostics(check(tmp_path, source)) == [
            _call_diagnostic(*outcome, call)
        ]


@pytest.mark.parametrize(
    ("function_name", "kind", "qualified", "upstream"),
    tuple(
        (function_name, *case)
        for function_name in ("row_number", *FUNCTIONS)
        for case in MATRIX
    ),
)
def test_ranking_result_is_int_non_null_in_explain_and_project_columns(
    tmp_path: Path, function_name: str, kind: str, qualified: bool, upstream: bool
) -> None:
    input_name = "intermediate" if upstream else "rows"
    order = f"{input_name}.observed_at" if qualified else "observed_at"
    source = _program(
        kind=kind, call=f"{function_name}()", order=(order,), upstream=upstream
    )
    first = 15 if upstream else 9
    assert _accepted(tmp_path, source) == [
        (
            "ranking_value",
            "Int",
            "non_null",
            (first, 9, first + 2, 29 + len(order) - 11),
        )
    ]
    relation = _ranked(tmp_path)
    assert (relation["kind"], relation["input"]) == (
        kind,
        {"name": input_name, "kind": "table" if upstream else "source"},
    )
    root = project(tmp_path, {"main.pietto": source})
    columns = run("explain", "--project", root, "--format", "json")
    assert columns.code == 0
    assert [
        (item["kind"], item["columns"])
        for item in columns.json["relations"]
        if item["name"] == "ranked"
    ] == [
        (
            kind,
            [
                {
                    "name": "ranking_value",
                    "nullability": "non_null",
                    "type": {"kind": "builtin", "name": "Int"},
                }
            ],
        )
    ]


@pytest.mark.parametrize("function_name", FUNCTIONS)
@pytest.mark.parametrize(
    ("ordinary", "first"),
    (
        ("id", ("id", "Int", "non_null", (9, 9, 9, 11))),
        ("renamed = id", ("renamed", "Int", "non_null", (9, 9, 9, 21))),
        ("literal = 1", ("literal", "Int", "non_null", (9, 9, 9, 20))),
        ("text = label", ("text", "Text", "non_null", (9, 9, 9, 21))),
        ("sum_id = id + 1", ("sum_id", "Int", "unknown", (9, 9, 9, 24))),
        ("lowered = lower(label)", ("lowered", "Text", "non_null", (9, 9, 9, 31))),
    ),
)
def test_rank_dense_rank_coexist_with_ordinary_outputs(
    tmp_path: Path,
    function_name: str,
    ordinary: str,
    first: tuple[str, str, str, tuple[int, ...]],
) -> None:
    source = _program(call=f"{function_name}()", before=(ordinary,))
    assert _accepted(tmp_path, source) == [
        first,
        ("ranking_value", "Int", "non_null", (10, 9, 12, 29)),
    ]


@pytest.mark.parametrize("function_name", FUNCTIONS)
@pytest.mark.parametrize("arguments", ("id", "id, observed_at", "label", "id, label"))
def test_wrong_rank_dense_rank_arity_uses_pie_s2104(
    tmp_path: Path, function_name: str, arguments: str
) -> None:
    call = f"{function_name}({arguments})"
    message = (
        f"Invalid arguments for function {function_name}: expected 0, got "
        f"{len(arguments.split(', '))}"
    )
    assert _diagnostics(check(tmp_path, _program(call=call))) == [
        _call_diagnostic("PIE-S2104", message, call)
    ]


@pytest.mark.parametrize("function_name", FUNCTIONS)
@pytest.mark.parametrize(
    "partition", (("id",), ("id", "label"), ("rows.id",), ("id + 1",))
)
def test_ranking_partition_shapes_remain_unsupported(
    tmp_path: Path, function_name: str, partition: tuple[str, ...]
) -> None:
    call = f"{function_name}()"
    source = _program(call=call, partition=partition)
    if partition != ("id + 1",):
        assert [item[0] for item in _accepted(tmp_path, source)] == ["ranking_value"]
        return
    message = (
        f"Unsupported window computation for function {function_name}: "
        f"window partition expression must be a direct field{LET_HINT}"
    )
    assert _diagnostics(check(tmp_path, source)) == [
        _call_diagnostic("PIE-S2103", message, call)
    ]


@pytest.mark.parametrize("function_name", FUNCTIONS)
@pytest.mark.parametrize(
    ("order", "direction"),
    (
        ((), None),
        (("observed_at", "id"), None),
        (("observed_at", "id", "label"), None),
        (("observed_at",), "asc"),
        (("observed_at",), "desc"),
        (("rows.observed_at",), "asc"),
    ),
)
def test_ranking_order_cardinality_and_direction_remain_unsupported(
    tmp_path: Path,
    function_name: str,
    order: tuple[str, ...],
    direction: str | None,
) -> None:
    call = f"{function_name}()"
    source = _program(
        call=call,
        order=order,
        partition=("id",) if not order else (),
        direction=direction,
    )
    if order:
        assert [item[0] for item in _accepted(tmp_path, source)] == ["ranking_value"]
        return
    message = (
        f"Unsupported window computation for function {function_name}: "
        "requires at least one window order field"
    )
    assert _diagnostics(check(tmp_path, source)) == [
        _call_diagnostic("PIE-S2103", message, call)
    ]


@pytest.mark.parametrize("function_name", FUNCTIONS)
@pytest.mark.parametrize(
    ("order", "hint"),
    (("id + 1", LET_HINT), ("lower(label)", LET_HINT), ("1", "")),
)
def test_ranking_computed_order_fields_fail_closed(
    tmp_path: Path, function_name: str, order: str, hint: str
) -> None:
    call = f"{function_name}()"
    message = (
        f"Unsupported window computation for function {function_name}: "
        f"window order expression must be a direct field{hint}"
    )
    result = check(tmp_path, _program(call=call, order=(order,)))
    assert _diagnostics(result) == [_call_diagnostic("PIE-S2103", message, call)]


@pytest.mark.parametrize("function_name", FUNCTIONS)
@pytest.mark.parametrize(
    "order",
    (
        "missing",
        "other.observed_at",
        "rows.missing",
        "rows.extra.observed_at",
        "ranking_value",
    ),
)
def test_ranking_unknown_and_invalid_qualified_order_fields_fail_closed(
    tmp_path: Path, function_name: str, order: str
) -> None:
    result = check(tmp_path, _program(call=f"{function_name}()", order=(order,)))
    assert _diagnostics(result) == [
        ("PIE-S2102", f"Unknown field: {order}", 11, 17, 11, 17 + len(order))
    ]


@pytest.mark.parametrize("function_name", FUNCTIONS)
@pytest.mark.parametrize("kind", ("table", "query"))
def test_ranking_original_source_qualifier_does_not_cross_upstream(
    tmp_path: Path, function_name: str, kind: str
) -> None:
    source = _program(
        kind=kind,
        call=f"{function_name}()",
        upstream=True,
        order=("rows.observed_at",),
    )
    assert _diagnostics(check(tmp_path, source)) == [
        ("PIE-S2102", "Unknown field: rows.observed_at", 17, 17, 17, 33)
    ]


MIXED_AGGREGATE = (
    "PIE-S2312",
    "Aggregate projections cannot be mixed with non-aggregate projections without GROUP BY",
    12,
    27,
    12,
    34,
)
GROUPED_WITHOUT_AGGREGATE = "Grouped output without an aggregate is not supported yet"


@pytest.mark.parametrize("function_name", FUNCTIONS)
@pytest.mark.parametrize(
    ("clause", "after", "diagnostics"),
    (
        (
            "group by id",
            (),
            [("PIE-S2320", GROUPED_WITHOUT_AGGREGATE, 8, 5, 8, 16)],
        ),
        (
            "group by label",
            (),
            [("PIE-S2320", GROUPED_WITHOUT_AGGREGATE, 8, 5, 8, 19)],
        ),
        ("", ("aggregate_value = count()",), [MIXED_AGGREGATE]),
        ("", ("aggregate_value = sum(id)",), [MIXED_AGGREGATE]),
        ("having", (), [("PIE-S2323", "`having` requires GROUP BY", 12, 5, 12, 14)]),
        ("let", (), []),
    ),
)
def test_ranking_group_aggregate_satisfying_and_let_contexts_fail_closed(
    tmp_path: Path,
    function_name: str,
    clause: str,
    after: tuple[str, ...],
    diagnostics: list[tuple[Any, ...]],
) -> None:
    source = _program(call=f"{function_name}()", clause=clause, after=after)
    if diagnostics:
        assert _diagnostics(check(tmp_path, source)) == diagnostics
    else:
        assert _accepted(tmp_path, source) == [
            ("ranking_value", "Int", "non_null", (10, 9, 12, 29))
        ]


@pytest.mark.parametrize("function_name", FUNCTIONS)
def test_ranking_windows_in_one_select_are_separate_occurrences(
    tmp_path: Path, function_name: str
) -> None:
    second = f"ranking_value_0 = {function_name}() window(order by observed_at)"
    source = _program(call=f"{function_name}()", after=(second,))
    assert _accepted(tmp_path, source) == [
        RANKING_VALUE,
        ("ranking_value_0", "Int", "non_null", (12, 9, 12, 9 + len(second))),
    ]


@pytest.mark.parametrize("function_name", FUNCTIONS)
@pytest.mark.parametrize(
    ("where", "final_order", "limit"),
    (
        (True, False, False),
        (False, True, False),
        (False, False, True),
        (True, True, False),
        (True, True, True),
    ),
)
def test_ranking_where_final_order_and_limit_coexist_without_alias_visibility(
    tmp_path: Path,
    function_name: str,
    where: bool,
    final_order: bool,
    limit: bool,
) -> None:
    source = _program(
        call=f"{function_name}()",
        where=where,
        final_order=final_order,
        limit=limit,
    )
    line = 10 if where else 9
    assert _accepted(tmp_path, source) == [
        ("ranking_value", "Int", "non_null", (line, 9, line + 2, 29))
    ]


@pytest.mark.parametrize("function_name", FUNCTIONS)
def test_ranking_diagnostic_code_message_location_and_order_are_exact(
    tmp_path: Path, function_name: str
) -> None:
    unknown = check(tmp_path, _program(call=f"{function_name}()", order=("missing",)))
    assert _diagnostics(unknown) == [
        ("PIE-S2102", "Unknown field: missing", 11, 17, 11, 24)
    ]
    call = f"X{function_name}()"
    identity = check(tmp_path, _program(call=call))
    assert _diagnostics(identity) == [
        _call_diagnostic("PIE-S2103", f"Unknown function: X{function_name}", call)
    ]


def _forge_program(
    *,
    kind: str = "query",
    call: str = "rank()",
    order: tuple[str, ...] = ("observed_at",),
    partition: tuple[str, ...] = (),
    direction: str | None = None,
    upstream: bool = False,
    before: tuple[str, ...] = (),
    after: tuple[str, ...] = (),
    where: bool = False,
    final_order: bool = False,
    limit: bool = False,
) -> str:
    prefix = (
        "shape Row:\n"
        "    id: Int\n"
        "    observed_at: Timestamp\n"
        "    label: Text\n"
        'source rows: Row = postgres.table("rows")\n'
    )
    input_name = "rows"
    if upstream:
        prefix += (
            "table intermediate:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        observed_at\n"
            "        label\n"
        )
        input_name = "intermediate"
    lines = [f"{kind} ranked:", f"    from {input_name}"]
    if where:
        lines.append("    where id > 0")
    lines.append("    select:")
    lines.extend(f"        {value}" for value in before)
    lines.append(f"        ranking_value = {call} window(")
    if partition:
        lines.append("            partition by")
        lines.extend(
            ",\n".join(f"                {value}" for value in partition).splitlines()
        )
    if order:
        lines.append("            order by")
        suffix = f" {direction}" if direction is not None else ""
        lines.extend(
            ",\n".join(
                f"                {value}{suffix}" for value in order
            ).splitlines()
        )
    lines[-1] += ")"
    lines.extend(f"        {value}" for value in after)
    if final_order:
        lines.extend(("    order by:", "        observed_at"))
    if limit:
        lines.append("    limit 10")
    return prefix + "\n".join(lines) + "\n"


def _parsed_relation(
    source: str, *, path: str = "slice8.pietto"
) -> tuple[Script, TableDef | QueryDef]:
    parsed = parse_source(source, path=path)
    assert parsed.diagnostics == ()
    assert parsed.ast is not None
    relation = parsed.ast.definitions[-1]
    assert isinstance(relation, (TableDef, QueryDef))
    return parsed.ast, relation


def _direct_analysis(
    source: str,
    *,
    selected_output_ordinal: int | None = None,
) -> tuple[
    RankingWindowSemanticFact | WindowExpressionUnsupported,
    list[Diagnostic],
    dict[Expression, ValueType],
    TableDef | QueryDef,
]:
    script, relation = _parsed_relation(source)
    semantic = analyze(script)
    target = semantic.model.from_resolutions[relation.from_clause]
    if isinstance(target, SourceDef):
        input_schema = semantic.model.source_row_schemas[target]
    else:
        assert isinstance(target, (TableDef, QueryDef))
        input_schema = semantic.model.relation_row_schemas[target]
    ordinal = selected_output_ordinal
    if ordinal is None:
        ordinal = next(
            index
            for index, selected in enumerate(relation.select_items)
            if isinstance(selected.expression, WindowExpr)
        )
    item = relation.select_items[ordinal]
    assert isinstance(item.expression, WindowExpr)
    values: dict[Expression, ValueType] = {}
    diagnostics: list[Diagnostic] = []
    result = window_analysis.analyze_window_expression(
        definition=relation,
        item=item,
        selected_output_ordinal=ordinal,
        source_id=item.expression.span.path or relation.name,
        input_schema=input_schema,
        field_qualifier=relation.from_clause.source_name,
        value_types=values,
        diagnostics=diagnostics,
    )
    if type(result) is WindowExpressionUnsupported:
        return result, diagnostics, values, relation
    assert type(result) is WindowExpressionAnalysis
    assert result.ranking_fact is not None
    return result.ranking_fact, diagnostics, values, relation


def _canonical_ranking_fact(
    *,
    function_name: str = "rank",
    kind: str = "query",
    qualified: bool = False,
    upstream: bool = False,
    before: tuple[str, ...] = (),
) -> tuple[RankingWindowSemanticFact, TableDef | QueryDef]:
    input_name = "intermediate" if upstream else "rows"
    order = f"{input_name}.observed_at" if qualified else "observed_at"
    result, diagnostics, _, relation = _direct_analysis(
        _forge_program(
            kind=kind,
            call=f"{function_name}()",
            order=(order,),
            upstream=upstream,
            before=before,
        )
    )
    assert diagnostics == []
    assert isinstance(result, RankingWindowSemanticFact)
    return result, relation


@pytest.mark.parametrize("case", range(12))
def test_ranking_window_semantic_fact_malformed_matrix_fails_closed(
    case: int,
) -> None:
    valid, _ = _canonical_ranking_fact(function_name="rank")
    if case < 7:
        bad_semantic: Any = (None, "fact", 0, False, object(), (), valid)[case]
        with pytest.raises(TypeError):
            RankingWindowSemanticFact(
                semantic_fact=cast(Any, bad_semantic),
                advance_policy=RankingAdvancePolicy.GAPPED_PEER_RANK,
            )
        return
    if case < 10:
        bad_policy: Any = (None, "per_row", 1)[case - 7]
        with pytest.raises(TypeError):
            RankingWindowSemanticFact(
                semantic_fact=valid.semantic_fact,
                advance_policy=cast(Any, bad_policy),
            )
        return
    expression = valid.semantic_fact.expression
    partition_only = dataclasses.replace(
        expression,
        spec=WindowSpec(
            span=expression.spec.span,
            partition_by=(NameExpr(span=expression.span, name="id"),),
            order_by=(),
        ),
    )
    core = dataclasses.replace(valid.semantic_fact, expression=partition_only)
    policy = (
        RankingAdvancePolicy.GAPPED_PEER_RANK
        if case == 10
        else RankingAdvancePolicy.DENSE_PEER_RANK
    )
    with pytest.raises(ValueError, match="nonempty structural order tuple"):
        RankingWindowSemanticFact(semantic_fact=core, advance_policy=policy)


@pytest.mark.parametrize(
    ("function_name", "qualified"),
    (
        ("row_number", False),
        ("row_number", True),
        ("rank", False),
        ("rank", True),
        ("dense_rank", False),
        ("dense_rank", True),
    ),
)
def test_ranking_analysis_is_structurally_repeatable(
    function_name: str, qualified: bool
) -> None:
    first, _ = _canonical_ranking_fact(
        function_name=function_name,
        qualified=qualified,
    )
    second, _ = _canonical_ranking_fact(
        function_name=function_name,
        qualified=qualified,
    )
    assert first == second
    assert hash(first) == hash(second)
