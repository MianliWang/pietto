"""Field lineage as `pietto explain` describes it: each output's field leaves,
in source order and with every occurrence, through renames, computations,
selected lets and aggregate arguments."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

from _pietto_cli_public import run, source


REPO_ROOT = Path(__file__).resolve().parents[1]


SPEC = REPO_ROOT / "docs/spec/phase59-slice8-semantic-field-lineage-integration-v1.md"


def _explain(tmp_path: Path, text: str) -> dict[str, Any]:
    """`pietto explain main.pietto --format json` on `text`."""
    result = run(
        "explain", source(tmp_path, text).name, "--format", "json", cwd=tmp_path
    )
    assert result.err == b"", result
    return result.json


def _lineage(tmp_path: Path, text: str) -> dict[str, list[tuple[str, str, int, int]]]:
    """explain's lineage of the one relation: each output's field leaves, in
    order, as (relation, field, line, column)."""
    document = _explain(tmp_path, text)
    assert document["ok"] and document["diagnostics"] == [], document
    (relation,) = document["metadata"]["relations"]
    return {
        item["output"]: [
            (
                leaf["relation"],
                leaf["field"],
                leaf["location"]["line"],
                leaf["location"]["column"],
            )
            for leaf in item["field_leaves"]
        ]
        for item in relation["lineage"]
    }


def test_direct_field_occurrences_join_existing_semantic_authority(
    tmp_path: Path,
) -> None:
    text = (
        "shape Row:\n"
        "    id: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query result:\n"
        "    from rows\n"
        "    select:\n"
        "        renamed = id\n"
    )
    assert _lineage(tmp_path, text) == {"renamed": [("rows", "id", 7, 19)]}
    (relation,) = _explain(tmp_path, text)["metadata"]["relations"]
    assert [item["expression_kind"] for item in relation["projections"]] == [
        "field_ref"
    ]


def test_computed_lineage_preserves_nary_order_and_repeated_input_occurrences(
    tmp_path: Path,
) -> None:
    # Each operand occurrence is its own leaf, in source order.
    assert _lineage(
        tmp_path,
        "shape Row:\n"
        "    amount: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query result:\n"
        "    from rows\n"
        "    select:\n"
        "        gross = amount * amount\n",
    ) == {"gross": [("rows", "amount", 7, 17), ("rows", "amount", 7, 26)]}


def test_let_lineage_retains_binding_and_reference_occurrence_ledgers(
    tmp_path: Path,
) -> None:
    # A selected let reaches the fields its binding reads, at the binding.
    assert _lineage(
        tmp_path,
        "shape Row:\n"
        "    id: Int\n"
        "    amount: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query result:\n"
        "    from rows\n"
        "    let gross = amount + id\n"
        "    select:\n"
        "        gross\n",
    ) == {"gross": [("rows", "amount", 7, 17), ("rows", "id", 7, 26)]}


def test_aggregate_lineage_retains_ordered_inputs_and_exact_aggregate_evidence(
    tmp_path: Path,
) -> None:
    text = (
        "shape Row:\n"
        "    amount: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query result:\n"
        "    from rows\n"
        "    select:\n"
        "        total = sum(amount + amount)\n"
    )
    leaves = [("rows", "amount", 7, 21), ("rows", "amount", 7, 30)]
    assert _lineage(tmp_path, text) == {"total": leaves}
    (relation,) = _explain(tmp_path, text)["metadata"]["relations"]
    (aggregate,) = relation["aggregates"]
    (argument,) = aggregate["arguments"]
    assert aggregate["function"] == "sum"
    assert [
        (
            leaf["relation"],
            leaf["field"],
            leaf["location"]["line"],
            leaf["location"]["column"],
        )
        for leaf in argument["field_leaves"]
    ] == leaves


@pytest.mark.parametrize(
    ("select", "diagnostic"),
    (
        (
            "        value = id\n        value = amount\n",
            ("PIE-S2305", "Duplicate projection field: value", 9, 9),
        ),
        (
            "        mystery = mystery_window() window(order by id)\n",
            ("PIE-S2103", "Unknown function: mystery_window", 8, 19),
        ),
    ),
    ids=("duplicate", "unsupported"),
)
def test_non_concrete_states_retain_exact_typed_evidence_without_partial_edges(
    tmp_path: Path, select: str, diagnostic: tuple[str, str, int, int]
) -> None:
    # A relation whose outputs are not concrete is reported, never described
    # with partial lineage.
    document = _explain(
        tmp_path,
        "shape Row:\n"
        "    id: Int\n"
        "    amount: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query result:\n"
        "    from rows\n"
        "    select:\n" + select,
    )
    assert not document["ok"] and document.get("metadata") is None
    assert [
        (
            item["code"],
            item["message"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in document["diagnostics"]
    ] == [diagnostic]


def test_slice8_surface_is_private_typed_on_demand_and_has_no_later_behavior() -> None:
    normalized = " ".join(SPEC.read_text(encoding="utf-8").split())
    for required in (
        "snapshot-scoped",
        "package/module/declaration-qualified",
        "source",
        "direct",
        "renamed",
        "computed",
        "let",
        "aggregate",
        "current-window",
        "Phase 60",
        "Project Explain v1",
        "Slice 8 current",
        "Slice 9 next/unstarted",
        "Add Phase 59 semantic field lineage",
    ):
        assert required in normalized
