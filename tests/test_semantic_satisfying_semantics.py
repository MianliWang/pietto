from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

import pietto.cli as cli
from _pietto_semantic_expressions import Analysis, analysis, emitted_sql, run_json

SOURCE_PREFIX = (
    "shape Order:\n"
    "    region: Text\n"
    "    status: Text\n"
    "    active: Bool\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    score: Float\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize("relation_kind", ["table", "query"])
def test_grouped_satisfying_over_aggregate_alias_is_accepted(
    relation_kind: str,
) -> None:
    result = analysis(
        _grouped_relation(
            relation_kind=relation_kind,
            projections=(
                "region",
                "total_amount = sum(amount)",
            ),
            satisfying="total_amount > 1000",
        )
    )

    assert _errors(result) == []


def test_grouped_satisfying_over_group_key_alias_is_accepted() -> None:
    result = analysis(
        _grouped_relation(
            projections=(
                "r = region",
                "total_orders = count()",
            ),
            satisfying='r != "test"',
        )
    )

    assert _errors(result) == []


@pytest.mark.parametrize(
    ("selected", "repeated"),
    [
        ("sum(amount)", "sum(tax)"),
        ("sum(amount)", "avg(amount)"),
        ("sum(amount)", "sum(other.amount)"),
        ("sum(status)", "sum(status)"),
    ],
)
def test_having_does_not_suggest_a_different_or_invalid_output(
    selected: str, repeated: str
) -> None:
    text = _grouped_relation(
        projections=("region", f"total = {selected}"),
        satisfying=f"{repeated} > 0",
    )
    diagnostics = run_json("check", text)["diagnostics"]
    assert [d["suggestion"] for d in diagnostics if d["code"] == "PIE-S2308"] == [None]


def test_no_group_satisfying_is_rejected() -> None:
    result = analysis(
        SOURCE_PREFIX + "table high_value_orders:\n"
        "    from orders\n"
        "    select:\n"
        "        amount\n"
        "    having:\n"
        "        amount > 1000\n"
    )

    assert _errors(result) == [
        ("PIE-S2323", "`having` requires GROUP BY"),
    ]


def test_no_group_direct_aggregate_call_in_satisfying_uses_aggregate_context_diagnostic() -> (
    None
):
    result = analysis(
        SOURCE_PREFIX + "table high_value_orders:\n"
        "    from orders\n"
        "    select:\n"
        "        amount\n"
        "    having:\n"
        "        sum(amount) > 1000\n"
    )

    assert _errors(result) == [
        (
            "PIE-S2308",
            "Aggregate sum() is not allowed in having clause; use it only as a direct aliased select projection; `having` reads it by the name its select item gives it in a query with `group by`, such as `having total > 0` after `total = sum(x)`",
        ),
    ]


def test_unknown_select_output_name_in_satisfying_is_rejected() -> None:
    result = analysis(
        _grouped_relation(
            projections=(
                "region",
                "total_orders = count()",
            ),
            satisfying="missing > 0",
        )
    )

    assert _errors(result) == [
        ("PIE-S2324", "Unknown select output in having: missing"),
    ]


def test_input_field_reference_in_satisfying_must_use_select_output() -> None:
    result = analysis(
        _grouped_relation(
            projections=(
                "region",
                "total_orders = count()",
            ),
            satisfying="amount > 1000",
        )
    )

    assert _errors(result) == [
        (
            "PIE-S2325",
            "Having reference must use select output name, not input field: amount",
        ),
    ]


def test_renamed_group_key_exposes_only_alias_to_satisfying() -> None:
    valid = analysis(
        _grouped_relation(
            projections=(
                "r = region",
                "total_orders = count()",
            ),
            satisfying='r == "east"',
        )
    )
    invalid = analysis(
        _grouped_relation(
            projections=(
                "r = region",
                "total_orders = count()",
            ),
            satisfying='region == "east"',
        )
    )

    assert _errors(valid) == []
    assert _errors(invalid) == [
        (
            "PIE-S2325",
            "Having reference must use select output name, not input field: region",
        ),
    ]


@pytest.mark.parametrize(
    ("satisfying", "form", "column"),
    (
        ("None", "null literal", 9),
        ("n > None", "null literal", 13),
    ),
)
def test_satisfying_that_cannot_be_validated_reports_s2327(
    satisfying: str, form: str, column: int
) -> None:
    result = analysis(
        SOURCE_PREFIX + "table rates:\n"
        "    from orders\n"
        "    select:\n"
        "        per = amount / None\n"
        "table buckets:\n"
        "    from rates\n"
        "    group by:\n"
        "        per\n"
        "    select:\n"
        "        per\n"
        "        n = count()\n"
        "    having:\n"
        f"        {satisfying}\n"
    )

    assert [
        (
            diagnostic.code,
            diagnostic.severity,
            diagnostic.message,
            diagnostic.location.line,
            diagnostic.location.column,
        )
        for diagnostic in result.diagnostics
    ] == [
        (
            "PIE-S2327",
            "error",
            f"Unsupported having expression form: {form}",
            21,
            column,
        ),
    ]


@pytest.mark.parametrize(
    ("satisfying", "form"),
    (
        ('upper(r) == "A"', "function call"),
        ('high_value_regions.r == "A"', "qualified name"),
        ("total_amount + 1 > 1000", "operator `+`"),
    ),
)
def test_unsupported_satisfying_forms_are_named_in_plain_words(
    satisfying: str, form: str
) -> None:
    result = analysis(
        _grouped_relation(
            projections=("r = region", "total_amount = sum(amount)"),
            satisfying=satisfying,
        )
    )

    assert _errors(result) == [
        ("PIE-S2327", f"Unsupported having expression form: {form}")
    ]


def test_satisfying_over_an_output_of_unknown_type_is_not_refused_at_check() -> None:
    result = analysis(
        SOURCE_PREFIX + "table rates:\n"
        "    from orders\n"
        "    select:\n"
        "        per = amount / None\n"
        "table buckets:\n"
        "    from rates\n"
        "    group by:\n"
        "        per\n"
        "    select:\n"
        "        per\n"
        "        n = count()\n"
        "    having:\n"
        "        per >= 0\n"
    )

    assert result.diagnostics == ()
    # Kept for lowering: the predicate reaches the SQL.
    assert "HAVING" in emitted_sql(result.source)["buckets"]


def test_satisfying_over_an_unknown_row_reads_a_count_output_as_an_int() -> None:
    """Over a source without a shape a `count()` output is an `Int` to
    `satisfying`, as over a source with a shape, whatever the row: alone it is
    PIE-S2202, beside an operand of unknown type an `and` operand that is not
    a Bool is PIE-S2105, and it compares only with numbers (before: each
    accepted). A predicate that passes keeps the facts it had."""

    def relation(name: str, satisfying: str) -> str:
        return (
            f"table {name}:\n    from raw\n    group by t\n    select:\n"
            "        c = count()\n        m = max(n)\n"
            f"    having {satisfying}\n"
        )

    result = analysis(
        'source raw = postgres.table("raw")\n'
        + relation("a", "c")
        + relation("b", "c and m > 1")
        + relation("d", "c > 'x'")
        + relation("e", "c > 1 and m > 1")
    )

    assert [
        (d.code, d.location.line, d.location.column, d.message)
        for d in result.diagnostics
        if d.severity == "error"
    ] == [
        ("PIE-S2202", 8, 12, "Expected Bool expression in having clause"),
        (
            "PIE-S2105",
            15,
            12,
            "Invalid operands for operator and: expected Bool operands",
        ),
        (
            "PIE-S2105",
            22,
            12,
            "Invalid operands for operator >: expected comparable operands, got Int "
            "and Text; compare a number with a number, such as an unquoted literal",
        ),
    ]
    # Typed as before, so that emission refuses it as before (PIE-B1000).
    emission = run_json(
        "emit-sql",
        'source raw = postgres.table("raw")\n' + relation("e", "c > 1 and m > 1"),
        "--dialect",
        "postgres",
    )
    assert "PIE-B1000" in [item["code"] for item in emission["diagnostics"]]


def test_computed_projection_output_in_satisfying_is_deferred() -> None:
    result = analysis(
        _grouped_relation(
            projections=(
                "region",
                "doubled = amount + amount",
                "total_orders = count()",
            ),
            satisfying="doubled > 1000",
        )
    )

    assert _errors(result) == [
        (
            "PIE-S2319",
            "Grouped scalar projection expressions are not supported yet; select the GROUP BY keys and aggregates by name here, then compute or add the column in another query that reads this one with `from` and has no `group by`",
        ),
        (
            "PIE-S2326",
            "Having output is not a group-key or direct aggregate projection: doubled",
        ),
    ]


@pytest.mark.parametrize(
    "satisfying",
    [
        "sum(amount) > 1000",
        "sum(amount + tax) > 1000",
        "sum(avg(amount)) > 1000",
        "sum() > 1000",
    ],
)
def test_aggregate_calls_inside_satisfying_use_invalid_context_diagnostic(
    satisfying: str,
) -> None:
    result = analysis(
        _grouped_relation(
            projections=(
                "region",
                "total_orders = count()",
            ),
            satisfying=satisfying,
        )
    )

    assert _errors(result) == [
        (
            "PIE-S2308",
            "Aggregate sum() is not allowed in having clause; use it only as a direct aliased select projection; `having` reads it by the name its select item gives it in a query with `group by`, such as `having total > 0` after `total = sum(x)`",
        ),
    ]


def test_satisfying_resolves_aggregate_expression_projection_alias() -> None:
    result = analysis(
        _grouped_relation(
            projections=(
                "region",
                "total_amount = sum(amount + tax)",
            ),
            satisfying="total_amount > 1000",
        )
    )

    assert _errors(result) == []


@pytest.mark.parametrize(
    "satisfying",
    [
        "orders.region == region",
        'lower(region) == "east"',
        "total_amount + 1 > 1000",
        "-total_amount > 1000",
        'region like "e%"',
        "1 <= total_amount <= 1000",
        "region is None",
        "region is not None",
    ],
)
def test_unsupported_satisfying_expression_forms_are_deferred(
    satisfying: str,
) -> None:
    result = analysis(
        _grouped_relation(
            projections=(
                "region",
                "total_amount = sum(amount)",
            ),
            satisfying=satisfying,
        )
    )

    assert _error_codes(result) == ["PIE-S2327"]


def test_non_bool_satisfying_predicate_reuses_predicate_diagnostic() -> None:
    result = analysis(
        _grouped_relation(
            projections=(
                "region",
                "total_amount = sum(amount)",
            ),
            satisfying="total_amount",
        )
    )

    assert _errors(result) == [
        ("PIE-S2202", "Expected Bool expression in having clause"),
    ]


def test_and_or_bool_composition_is_accepted() -> None:
    result = analysis(
        _grouped_relation(
            projections=(
                "region",
                "total_amount = sum(amount)",
            ),
            satisfying='total_amount > 1000 and region != "test" or total_amount < 10',
        )
    )

    assert _errors(result) == []


def test_invalid_and_or_operands_reuse_operator_diagnostic() -> None:
    result = analysis(
        _grouped_relation(
            projections=(
                "region",
                "total_amount = sum(amount)",
            ),
            satisfying='total_amount and region != "test"',
        )
    )

    assert _errors(result) == [
        (
            "PIE-S2105",
            "Invalid operands for operator and: expected Bool operands",
        ),
    ]


def test_comparison_operands_of_different_families_reuse_operator_diagnostic() -> None:
    result = analysis(
        _grouped_relation(
            projections=(
                "region",
                "total_amount = sum(amount)",
            ),
            satisfying='total_amount > "1000" and region != 1',
        )
    )

    assert _errors(result) == [
        (
            "PIE-S2105",
            "Invalid operands for operator >: expected comparable operands, got Int "
            "and Text; compare a number with a number, such as an unquoted literal",
        ),
        (
            "PIE-S2105",
            "Invalid operands for operator !=: expected comparable operands, got Text "
            "and Int; compare a Text with a Text, such as a quoted literal",
        ),
    ]


def test_satisfying_compares_an_enum_key_only_with_its_enum_and_labels() -> None:
    """Before: an enum operand was not checked, so `having status == 1`
    passed and emitted `HAVING "status" = 1`, which PostgreSQL rejects
    (operator does not exist: status = integer)."""
    predicates = (
        'status == "active"',
        'status == "gone"',
        "status == 1",
        "n == status",
        "status == status",
    )
    result = analysis(
        "enum Status:\n    active\n    suspended\n"
        "shape Account:\n    id: Int\n    status: Status\n"
        'source accounts: Account = postgres.table("accounts")\n'
        + "".join(
            f"query q{index}:\n    from accounts\n    group by status\n"
            "    select:\n        status\n        n = count()\n"
            f"    having {predicate}\n"
            for index, predicate in enumerate(predicates)
        )
    )

    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
    ] == [
        (
            "PIE-S2105",
            f"Invalid operands for operator ==: expected comparable operands, got {got}",
            line,
            12,
        )
        for line, got in (
            (21, "Status and Text; write the literal in the other operand's type"),
            (28, "Status and Int; write the literal in the other operand's type"),
            (
                35,
                "Int and Status; compare two values of one type; in a JOIN `on`, "
                "match keys of one type",
            ),
        )
    ]


def test_emit_sql_text_invalid_satisfying_fails_before_ir_and_sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "satisfying.pietto",
        _grouped_relation(
            projections=("region", "total_amount = sum(amount)"),
            satisfying="missing > 1000",
        ),
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "PIE-S2324 error: Unknown select output in having: missing" in captured.err
    assert "SELECT" not in captured.out


def test_emit_sql_json_invalid_satisfying_fails_without_artifacts(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "satisfying.pietto",
        _grouped_relation(
            projections=("region", "total_amount = sum(amount)"),
            satisfying="missing > 1000",
        ),
    )

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format=json",
            ]
        )
        == 1
    )

    captured = capsys.readouterr()
    assert captured.err == ""
    result = cast(dict[str, object], json.loads(captured.out))
    assert result["ok"] is False
    assert result["artifacts"] == []
    diagnostics = cast(list[dict[str, object]], result["diagnostics"])
    assert [diagnostic["code"] for diagnostic in diagnostics] == ["PIE-S2324"]


def _grouped_relation(
    *,
    projections: tuple[str, ...],
    satisfying: str,
    relation_kind: str = "table",
) -> str:
    select_body = "".join(f"        {projection}\n" for projection in projections)
    return (
        SOURCE_PREFIX + f"{relation_kind} high_value_regions:\n"
        "    from orders\n"
        "    group by:\n"
        "        region\n"
        "    select:\n"
        f"{select_body}"
        "    having:\n"
        f"        {satisfying}\n"
    )


def _errors(result: Analysis) -> list[tuple[str, str]]:
    return [
        (diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]


def _error_codes(result: Analysis) -> list[str]:
    return [code for code, _message in _errors(result)]


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path


@pytest.mark.parametrize("predicate", ['peer_status != "test"', 'status != "test"'])
def test_join_satisfying_reads_grouped_outputs_and_recognizes_input_fields(
    predicate: str,
) -> None:
    result = analysis(
        SOURCE_PREFIX + "query grouped_orders:\n"
        "    from orders\n"
        "    let peer = orders\n"
        "    cross join peer\n"
        "    group by:\n"
        "        peer.status\n"
        "    select:\n"
        "        peer_status = peer.status\n"
        "        total = count()\n"
        "    having:\n"
        f"        {predicate}\n"
    )

    if predicate.startswith("peer_status"):
        assert result.diagnostics == ()
        assert "HAVING" in emitted_sql(result.source)["grouped_orders"]
    else:
        assert _errors(result) == [
            (
                "PIE-S2325",
                "Having reference must use select output name, not input field: status",
            )
        ]
        diagnostic = result.diagnostics[0]
        assert (diagnostic.location.line, diagnostic.location.column) == (19, 9)


@pytest.mark.parametrize("predicate", ["total + 1 > 0", "coalesce(total, 0) > 0"])
def test_composed_output_alias_does_not_expand_having_expression_forms(
    predicate: str,
) -> None:
    source = (
        "shape Order:\n    region: Text\n    amount: Int\n"
        'source orders: Order = postgres.table("orders")\n'
        + f"query summary:\n    from orders\n    group by region\n    select region, total = coalesce(sum(amount), 0)\n    having {predicate}\n"
    )
    semantic = analysis(source)
    assert any(d.code == "PIE-S2327" for d in semantic.diagnostics)


@pytest.mark.parametrize(
    "projection",
    ["count() + raw", "coalesce(count(), sign(raw))", "count() + len(raw)"],
)
def test_unknown_row_having_does_not_admit_a_raw_composition_sibling(
    projection: str,
) -> None:
    source = f'source rows = postgres.table("rows")\nquery q:\n    from rows\n    group by key\n    select total = {projection}\n    having total > 0\n'
    semantic = analysis(source)
    assert any(d.code == "PIE-S2310" for d in semantic.diagnostics)
