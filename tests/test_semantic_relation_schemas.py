from __future__ import annotations

import json
from pathlib import Path


import pytest

import pietto.cli as cli

from _pietto_semantic_expressions import Analysis, analysis
from pietto.ast_nodes import QueryDef
from pietto.ast_nodes import Script
from pietto.ast_nodes import SourceDef
from pietto.ast_nodes import TableDef
from pietto.parser_api import parse_source
from pietto.semantic import RowSchema
from pietto.semantic import SemanticResult
from pietto.semantic import analyze


SOURCE = (
    "shape User:\n"
    "    id: UUID\n"
    "    email: Text | None\n"
    'source users: User = postgres.table("users")\n'
)


def test_table_from_typed_source_builds_known_schema() -> None:
    result = analysis(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        id\n"
        "        email\n"
    )

    schema = result.schema("projected")

    assert list(schema) == ["id", "email"]
    assert result.diagnostics == ()


def test_query_from_typed_source_builds_known_schema() -> None:
    result = analysis(
        SOURCE + "query output:\n    from users\n    select:\n        email\n"
    )

    assert list(result.schema("output")) == ["email"]


def test_query_from_table_uses_table_schema() -> None:
    result = analysis(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        email\n"
        "query output:\n"
        "    from projected\n"
        "    select:\n"
        "        email\n"
    )

    assert result.schema("output")["email"] == result.schema("projected")["email"]


def test_output_field_order_and_type_information_are_preserved() -> None:
    result = analysis(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        email\n"
        "        id\n"
    )

    schema = result.schema("projected")

    assert list(schema) == ["email", "id"]
    # The source's declared type, as explain prints it for `users.email`.
    assert schema["email"].resolved_type == ("Text", "builtin")
    assert schema["email"].nullability == "nullable"
    assert schema["id"].nullability == "non_null"


def test_unknown_selected_field_reports_p2102_and_unknown_schema() -> None:
    result = analysis(
        SOURCE + "table projected:\n    from users\n    select:\n        missing\n"
    )

    assert _diagnostics(result) == [("PIE-S2102", "error", "Unknown field: missing")]


@pytest.mark.parametrize(
    ("selected", "name", "column"),
    (
        ("total = emial", "emial", 17),
        ("first = email\n        second = first", "first", 18),
    ),
)
def test_aliased_bare_name_that_is_no_field_reports_s2102_and_unknown_schema(
    selected: str, name: str, column: int
) -> None:
    result = analysis(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    let normalized = lower(email)\n"
        "    select:\n"
        f"        {selected}\n"
        "        kept = normalized\n"
        "query downstream:\n"
        "    from projected\n"
        "    where total > 3\n"
        "    select:\n"
        "        t2 = second\n"
    )

    assert [
        (code, message, diagnostic.location.column)
        for (code, _, message), diagnostic in zip(
            _diagnostics(result), result.diagnostics, strict=True
        )
    ] == [("PIE-S2102", f"Unknown field: {name}", column)]


_UNKNOWN_TYPED_INPUT = (
    "shape Row:\n"
    "    id: Int\n"
    "    amount: Int\n"
    "    price: Float\n"
    "    qty: Float\n"
    'source rows: Row = postgres.table("rows")\n'
    "table rates:\n"
    "    from rows\n"
    "    select:\n"
    "        id\n"
    "        per = amount / id\n"
    "        unit_price = price / qty\n"
)


@pytest.mark.parametrize(
    ("body", "output"),
    (
        # R1: rename an input field whose type is unknown.
        ("    from rates\n    select:\n        id\n        ratio = per\n", "ratio"),
        # R4: the same through a WHERE on the renamed field.
        (
            "    from rates\n    where unit_price > 1.0\n    select:\n"
            "        id\n        p = unit_price\n",
            "p",
        ),
        # R5: an alias equal to the field name.
        ("    from rates\n    select:\n        id\n        per = per\n", "per"),
        # R9: with ORDER BY on the input field.
        (
            "    from rates\n    select:\n        id\n        ratio = per\n"
            "    order by:\n        per desc\n",
            "ratio",
        ),
        # R10: beside a window item.
        (
            "    from rates\n    select:\n        id\n        ratio = per\n"
            "        rn = row_number() window(order by id asc)\n",
            "ratio",
        ),
        # R11: through a pass-through table.
        (
            "    from passed\n    select:\n        r = per\n",
            "r",
        ),
    ),
)
def test_aliased_read_of_an_input_field_of_unknown_type_is_a_computed_output(
    body: str, output: str
) -> None:
    result = analysis(
        _UNKNOWN_TYPED_INPUT
        + "table passed:\n    from rates\n    select:\n        id\n        per\n"
        + "query q:\n"
        + body
    )
    schema = result.schema("q")

    # `amount / id` in rates divides two Int values (PIE-S2106).
    assert [
        (item.code, item.severity, item.message, item.location.line)
        for item in result.diagnostics
    ] == [
        (
            "PIE-S2106",
            "warning",
            "`/` of two Int values truncates in SQL (`7 / 2` is 3, not 3.5); "
            "write `Float(x) / y` for a fractional result",
            11,
        ),
    ]
    assert output in schema


def test_semantic_diagnostic_uses_canonical_code_format() -> None:
    result = analysis(
        SOURCE + "table projected:\n    from users\n    select:\n        missing\n"
    )

    assert result.diagnostics[0].code == "PIE-S2102"


def test_unknown_field_diagnostic_uses_expression_span() -> None:
    (diagnostic,) = analysis(
        SOURCE + "query output:\n    from users\n    select:\n        missing\n"
    ).diagnostics

    # The span of `missing`.
    assert tuple(diagnostic.location) == (8, 9, 8, 16)


def test_duplicate_projection_reports_p2305_and_keeps_first_field() -> None:
    result = analysis(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        email\n"
        "        email\n"
    )

    assert _diagnostics(result) == [
        ("PIE-S2305", "error", "Duplicate projection field: email")
    ]


def test_duplicate_projection_diagnostic_uses_later_item_span() -> None:
    diagnostic = analysis(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        id\n"
        "        id\n"
    ).diagnostics[0]

    # The span of the second `id`.
    assert tuple(diagnostic.location) == (9, 9, 9, 11)


def test_unknown_input_schema_suppresses_field_diagnostics() -> None:
    result = analysis(
        'source raw = postgres.table("raw")\n'
        "table projected:\n"
        "    from raw\n"
        "    select:\n"
        "        missing\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2303"]


def test_unknown_from_target_produces_unknown_schema_without_field_cascade() -> None:
    result = analysis(
        "query output:\n    from missing_relation\n    select:\n        missing_field\n"
    )

    assert [
        (
            diagnostic.code,
            diagnostic.message,
            diagnostic.location.line,
            diagnostic.location.column,
        )
        for diagnostic in result.diagnostics
    ] == [("PIE-S2301", "Unknown relation: missing_relation", 2, 5)]


def test_mixed_projections_validate_names_without_checking_calls() -> None:
    result = analysis(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    where unknown_predicate(missing_field)\n"
        "    select:\n"
        "        lower(email)\n"
        "        normalized = unknown_call(missing_field)\n"
        "        missing\n"
    )

    # A call's callee is resolved first: an unknown function is the error,
    # and the bare name it is given is no field read.
    assert _diagnostics(result) == [
        ("PIE-S2103", "error", "Unknown function: unknown_predicate"),
        (
            "PIE-S2304",
            "warning",
            "Computed projection requires an explicit alias",
        ),
        ("PIE-S2103", "error", "Unknown function: unknown_call"),
        ("PIE-S2102", "error", "Unknown field: missing"),
    ]


def test_unknown_upstream_schema_suppresses_downstream_field_diagnostics() -> None:
    result = analysis(
        SOURCE + "table first:\n"
        "    from users\n"
        "    select:\n"
        "        missing\n"
        "query second:\n"
        "    from first\n"
        "    select:\n"
        "        another_missing\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2102"]


def test_relation_cycles_produce_unknown_schemas_with_cycle_diagnostic() -> None:
    result = analysis(
        "table first:\n"
        "    from second\n"
        "    select:\n"
        "        id\n"
        "table second:\n"
        "    from first\n"
        "    select:\n"
        "        id\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2302"]


@pytest.mark.parametrize("reverse", [False, True])
def test_a_long_chain_of_computed_tables_is_refined_in_linear_work(
    reverse: bool,
) -> None:
    # Each table computes its output from the one before, so refinement types
    # one more table per pass; the last one reads a field none of them has.
    count = 150
    tables = [
        f"table t{index}:\n    from t{index - 1}\n    select:\n        a = a + 1\n"
        for index in range(1, count + 1)
    ]
    source = 'shape T:\n    a: Int\nsource t0: T = postgres.table("t0")\n' + "".join(
        reversed(tables) if reverse else tables
    )
    result = analysis(source)

    for index in range(1, count + 1):
        field = result.schema(f"t{index}")["a"]
        assert (field.resolved_type.name, field.nullability) == ("Int", "unknown")
    found = analysis(
        source + f"table last:\n    from t{count}\n    select:\n        b = missing\n"
    ).diagnostics
    assert [
        (diagnostic.code, diagnostic.location.line, diagnostic.location.column)
        for diagnostic in found
    ] == [("PIE-S2102", 4 * count + 7, 13)]


def _diagnostics(result: Analysis) -> list[tuple[str, str, str]]:
    return [
        (diagnostic.code, diagnostic.severity, diagnostic.message)
        for diagnostic in result.diagnostics
    ]


@pytest.mark.parametrize("target_first", [False, True])
def test_join_target_projection_types_propagate_through_forward_dependencies(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target_first: bool,
) -> None:
    target = (
        "table named_users:\n"
        "    from users\n"
        "    select:\n"
        "        uid = id\n"
        "        address = upper(email)\n"
    )
    consumer = (
        "table matched_users:\n"
        "    from users\n"
        "    let peer = named_users\n"
        "    inner join peer on users.id == peer.uid\n"
        "    select:\n"
        "        address = peer.address\n"
    )
    source = (
        SOURCE
        + (target + consumer if target_first else consumer + target)
        + "query output:\n"
        "    from matched_users\n"
        "    select:\n"
        "        address\n"
    )

    assert analysis(source).diagnostics == ()
    # Single-file explain describes no JOIN relation; the project column view does.
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(source, encoding="utf-8")
    assert cli.main(["explain", "--project", str(tmp_path), "--format", "json"]) == 0
    columns = {
        relation["name"]: {
            column["name"]: (column["type"]["name"], column["nullability"])
            for column in relation["columns"]
        }
        for relation in json.loads(capsys.readouterr().out)["relations"]
    }
    for name in ("named_users", "matched_users", "output"):
        assert columns[name]["address"] == ("Text", "nullable")


def test_refused_join_has_no_projected_fields_for_downstream_let_shadowing() -> None:
    result = analysis(
        SOURCE + "table refused:\n"
        "    from users\n"
        "    inner join missing on users.id == missing.id\n"
        "    select:\n"
        "        out = users.id\n"
        "query output:\n"
        "    from refused\n"
        "    let out = 1\n"
        "    select:\n"
        "        value = out\n"
    )
    assert [
        (
            diagnostic.code,
            diagnostic.message,
            diagnostic.location.line,
            diagnostic.location.column,
        )
        for diagnostic in result.diagnostics
    ] == [("PIE-S2301", "Unknown relation: missing", 7, 5)]


def test_relation_row_schema_mapping_is_readonly() -> None:
    result = analyze(
        _parse(SOURCE + "table projected:\n    from users\n    select:\n        id\n")
    )
    table = _relation(result, "projected", TableDef)

    with pytest.raises(TypeError):
        result.model.relation_row_schemas[table] = RowSchema()  # type: ignore[index]


def _parse(source: str, *, path: Path | None = None) -> Script:
    result = parse_source(source, path=path)
    assert result.diagnostics == ()
    assert result.ast is not None
    return result.ast


def _relation[RelationT: (SourceDef, TableDef, QueryDef)](
    result: SemanticResult,
    name: str,
    expected_type: type[RelationT],
) -> RelationT:
    definition = result.model.relation_symbols[name]
    assert isinstance(definition, expected_type)
    return definition
