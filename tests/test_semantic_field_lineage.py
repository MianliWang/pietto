"""Field lineage as `pietto explain` describes it: each output's field leaves,
in source order and with every occurrence, through renames, computations,
selected lets and aggregate arguments."""

from __future__ import annotations

from dataclasses import fields, replace
from pathlib import Path
from typing import Any, cast

import pytest

from _pietto_cli_public import run, source
import _pietto_semantic_identity as semantic_upstream
import _pietto_project_package as package_upstream

from _pietto_project_graph_model import (
    PackageGraphCurrentWindowLineage,
    PackageGraphDeclarationRef,
    PackageGraphExpressionLineageKind,
    PackageGraphField,
    PackageGraphFieldRef,
    PackageGraphOutcome,
    PackageGraphSnapshot,
    PackageGraphWindowSemanticProvenance,
    _build_package_graph,
)
from pietto._project.package_inspection import (
    _build_package_inspection_fact_set,
)
from pietto._project.window_semantics import WindowDependencyRole


REPO_ROOT = Path(__file__).resolve().parents[1]


SPEC = REPO_ROOT / "docs/spec/phase59-slice8-semantic-field-lineage-integration-v1.md"


def _snapshot(tmp_path: Path, source: bytes) -> PackageGraphSnapshot:
    package_root = tmp_path / "package"
    digest = package_upstream._write_package(
        package_root,
        "root",
        assets=(("main.pietto", source),),
    )
    inspection = _build_package_inspection_fact_set(
        package_upstream._plan(package_root, "root", digest)
    )
    _, semantic = semantic_upstream._semantic_project(
        tmp_path / "semantic",
        {"main.pietto": source.decode("utf-8")},
    )
    authority = semantic.module_package_identity_facts
    assert authority is not None
    result = _build_package_graph(
        inspection,
        module_identity_facts=(authority,),
    )
    assert result.outcome is PackageGraphOutcome.SUCCESS
    assert result.snapshot is not None
    return result.snapshot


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


def test_current_window_lineage_retains_roles_order_multiplicity_without_frames(
    tmp_path: Path,
) -> None:
    snapshot = _snapshot(
        tmp_path,
        (
            "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        previous = lag(amount, 2, amount) window(partition by category order by id desc)\n"
        ).encode(),
    )

    window = snapshot.current_window_lineage
    assert len(window) == 4
    assert tuple(item.role for item in window) == (
        WindowDependencyRole.WINDOW_ARGUMENT,
        WindowDependencyRole.WINDOW_DEFAULT,
        WindowDependencyRole.WINDOW_PARTITION,
        WindowDependencyRole.WINDOW_ORDER,
    )
    assert tuple(item.global_position for item in window) == (0, 1, 2, 3)
    assert tuple(item.role_position for item in window) == (0, 0, 0, 0)
    assert window[0].upstream == window[1].upstream
    assert window[0].witness is not window[1].witness
    assert all(type(item) is PackageGraphCurrentWindowLineage for item in window)
    assert len(snapshot.window_semantic_provenance) == 1
    semantic = snapshot.window_semantic_provenance[0]
    assert type(semantic) is PackageGraphWindowSemanticProvenance
    assert semantic.output == window[0].output
    assert semantic.named_target is None
    assert semantic.witness.frame_applicability.value == "not_applicable"
    assert not any(
        "frame" in item.name
        for carrier in (
            PackageGraphCurrentWindowLineage,
            PackageGraphSnapshot,
            PackageGraphField,
        )
        for item in fields(carrier)
    )


def test_foreign_wrong_domain_and_impossible_semantic_joins_fail_closed(
    tmp_path: Path,
) -> None:
    source = (
        "shape Row:\n"
        "    id: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query result:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
    ).encode()
    first = _snapshot(tmp_path / "first", source)
    second = _snapshot(tmp_path / "second", source)
    with pytest.raises(ValueError, match="foreign snapshot"):
        first.field(second.fields[0].ref)
    with pytest.raises(TypeError, match="exact field ref"):
        first.field(cast(PackageGraphFieldRef, first.packages[0].ref))
    with pytest.raises(ValueError, match="one snapshot scope"):
        replace(first.source_lineage[0], upstream=second.fields[0].ref)
    with pytest.raises(TypeError, match="declaration ref"):
        PackageGraphFieldRef(
            first.scope,
            cast(PackageGraphDeclarationRef, first.packages[0].ref),
            0,
        )

    package_root = tmp_path / "impossible-package"
    digest = package_upstream._write_package(
        package_root,
        "root",
        assets=(("main.pietto", source),),
    )
    inspection = _build_package_inspection_fact_set(
        package_upstream._plan(package_root, "root", digest)
    )
    _, foreign_semantic = semantic_upstream._semantic_project(
        tmp_path / "foreign-semantic",
        {
            "main.pietto": source.decode()
            .replace("    id: Int\n", "    other: Int\n", 1)
            .replace("        id\n", "        other\n", 1)
        },
    )
    foreign_authority = foreign_semantic.module_package_identity_facts
    assert foreign_authority is not None
    failed = _build_package_graph(
        inspection,
        module_identity_facts=(foreign_authority,),
    )
    assert failed.outcome is PackageGraphOutcome.ERROR
    assert failed.snapshot is None
    assert "exact package module bytes and order" in failed.errors[0].message


def test_snapshot_rejects_lossy_projection_relabeling_and_equal_window_grafts(
    tmp_path: Path,
) -> None:
    computed = _snapshot(
        tmp_path / "computed",
        (
            "shape Row:\n"
            "    amount: Int\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        gross = amount + amount\n"
        ).encode(),
    )
    with pytest.raises(ValueError, match="complete exact semantic projection"):
        replace(computed, expression_lineage=())
    with pytest.raises(ValueError, match="kind must retain exact evidence"):
        replace(
            computed.expression_lineage[0],
            kind=PackageGraphExpressionLineageKind.LET_OUTPUT,
        )

    window = _snapshot(
        tmp_path / "window",
        (
            "shape Row:\n"
            "    id: Int\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        position = rank() window(order by id)\n"
        ).encode(),
    )
    with pytest.raises(ValueError, match="exact input order"):
        replace(
            window.current_window_lineage[0],
            witness=replace(window.current_window_lineage[0].witness),
        )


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
