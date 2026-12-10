"""Phase 64 Slice 1 product gate, source audit, architecture and route-lock principal."""

from __future__ import annotations

import _pietto_ir_bag_null_oracle as oracle
from _pietto_ir_bag_null_oracle import (
    ProjectBagNullEntry,
    ProjectBagNullEqualityCorrespondence,
    ProjectBagNullJoinKind,
    ProjectBagNullJoinSpecification,
    ProjectBagNullRow,
    ProjectFiniteBag,
    evaluate_project_bag_null_join,
    project_bag_int,
)

# Historical facts: exact member sets frozen at the immutable baseline only.
# Historical facts: member presence frozen at the immutable baseline only.
# Durable laws: existing members must survive every future legal extension.


def _bag(*rows: tuple[int, ...]) -> ProjectFiniteBag:
    return ProjectFiniteBag(
        entries=tuple(
            ProjectBagNullEntry(
                row=ProjectBagNullRow(
                    values=tuple(project_bag_int(value) for value in row)
                ),
                multiplicity=1,
            )
            for row in rows
        )
    )


def _join(
    kind: ProjectBagNullJoinKind,
    left: ProjectFiniteBag,
    right: ProjectFiniteBag,
    *,
    left_width: int,
    right_width: int,
    pairs: tuple[tuple[int, int], ...],
) -> ProjectFiniteBag:
    return evaluate_project_bag_null_join(
        ProjectBagNullJoinSpecification(
            kind=kind,
            left_width=left_width,
            right_width=right_width,
            correspondences=tuple(
                ProjectBagNullEqualityCorrespondence(
                    left_position=left_position,
                    right_position=right_position,
                )
                for left_position, right_position in pairs
            ),
        ),
        left,
        right,
    )


def _total(bag: ProjectFiniteBag) -> int:
    return sum(entry.multiplicity for entry in bag.entries)


def test_stepwise_whole_path_and_required_hop_multiplicities_are_reproduced() -> None:
    """Reproduce C01 through the existing bounded BAG/NULL oracle."""

    a = _bag((1,))
    b = _bag((1, 10), (1, 11))
    empty_c = ProjectFiniteBag(entries=())

    a_left_b = _join(
        ProjectBagNullJoinKind.LEFT,
        a,
        b,
        left_width=1,
        right_width=2,
        pairs=((0, 0),),
    )
    assert _total(a_left_b) == 2

    stepwise = _join(
        ProjectBagNullJoinKind.LEFT,
        a_left_b,
        empty_c,
        left_width=3,
        right_width=2,
        pairs=((2, 0),),
    )
    required = _join(
        ProjectBagNullJoinKind.INNER,
        a_left_b,
        empty_c,
        left_width=3,
        right_width=2,
        pairs=((2, 0),),
    )
    b_inner_c = _join(
        ProjectBagNullJoinKind.INNER,
        b,
        empty_c,
        left_width=2,
        right_width=2,
        pairs=((1, 0),),
    )
    whole_path = _join(
        ProjectBagNullJoinKind.LEFT,
        a,
        b_inner_c,
        left_width=1,
        right_width=4,
        pairs=((0, 0),),
    )

    assert (_total(stepwise), _total(whole_path), _total(required)) == (2, 1, 0)


def _row(*values: oracle.ProjectBagNullScalar) -> oracle.ProjectBagNullRow:
    return oracle.ProjectBagNullRow(values=values)


def _weighted(
    *entries: tuple[oracle.ProjectBagNullRow, int],
) -> oracle.ProjectFiniteBag:
    return oracle.ProjectFiniteBag(
        entries=tuple(
            oracle.ProjectBagNullEntry(row=row, multiplicity=multiplicity)
            for row, multiplicity in entries
        )
    )


def _specification(
    kind: oracle.ProjectBagNullJoinKind,
    left_width: int,
    right_width: int,
    *pairs: tuple[int, int],
) -> oracle.ProjectBagNullJoinSpecification:
    return oracle.ProjectBagNullJoinSpecification(
        kind=kind,
        left_width=left_width,
        right_width=right_width,
        correspondences=tuple(
            oracle.ProjectBagNullEqualityCorrespondence(
                left_position=left,
                right_position=right,
            )
            for left, right in pairs
        ),
    )


def _contents(bag: oracle.ProjectFiniteBag) -> dict[oracle.ProjectBagNullRow, int]:
    return {item.row: item.multiplicity for item in bag.entries}


def test_bag_null_oracle_witnesses_fanout_left_null_and_composite_equality() -> None:
    one = oracle.project_bag_int(1)
    two = oracle.project_bag_int(2)
    null = oracle.project_bag_null()
    left = _weighted((_row(one), 2))
    right_rows = (
        (_row(one, oracle.project_bag_text("first")), 1),
        (_row(one, oracle.project_bag_text("second")), 1),
    )
    inner = oracle.evaluate_project_bag_null_join(
        _specification(oracle.ProjectBagNullJoinKind.INNER, 1, 2, (0, 0)),
        left,
        _weighted(*right_rows),
    )
    assert _contents(inner) == {
        _row(one, one, oracle.project_bag_text("first")): 2,
        _row(one, one, oracle.project_bag_text("second")): 2,
    }
    reversed_inner = oracle.evaluate_project_bag_null_join(
        _specification(oracle.ProjectBagNullJoinKind.INNER, 1, 2, (0, 0)),
        left,
        _weighted(*reversed(right_rows)),
    )
    assert _contents(reversed_inner) == _contents(inner)
    scaled_right = oracle.evaluate_project_bag_null_join(
        _specification(oracle.ProjectBagNullJoinKind.INNER, 1, 2, (0, 0)),
        _weighted((_row(one), 1)),
        _weighted(*((row, multiplicity * 3) for row, multiplicity in right_rows)),
    )
    assert _contents(scaled_right) == {
        row: multiplicity * 3
        for row, multiplicity in _contents(
            oracle.evaluate_project_bag_null_join(
                _specification(
                    oracle.ProjectBagNullJoinKind.INNER,
                    1,
                    2,
                    (0, 0),
                ),
                _weighted((_row(one), 1)),
                _weighted(*right_rows),
            )
        ).items()
    }

    unknown_left = _weighted((_row(null), 3))
    right = _weighted((_row(one), 1))
    inner_unknown = oracle.evaluate_project_bag_null_join(
        _specification(oracle.ProjectBagNullJoinKind.INNER, 1, 1, (0, 0)),
        unknown_left,
        right,
    )
    left_unknown = oracle.evaluate_project_bag_null_join(
        _specification(oracle.ProjectBagNullJoinKind.LEFT, 1, 1, (0, 0)),
        unknown_left,
        right,
    )
    assert inner_unknown.entries == ()
    assert _contents(left_unknown) == {_row(null, null): 3}
    swapped_left = oracle.evaluate_project_bag_null_join(
        _specification(oracle.ProjectBagNullJoinKind.LEFT, 1, 1, (0, 0)),
        right,
        unknown_left,
    )
    assert _contents(swapped_left) != _contents(left_unknown)

    composite = _specification(
        oracle.ProjectBagNullJoinKind.INNER,
        2,
        2,
        (0, 0),
        (1, 1),
    )
    assert (
        oracle.evaluate_project_bag_null_join(
            composite,
            _weighted((_row(one, null), 1)),
            _weighted((_row(one, two), 1)),
        ).entries
        == ()
    )


def test_bag_null_oracle_chasm_and_dependent_chain_witnesses_are_distinct() -> None:
    customer = _weighted((_row(oracle.project_bag_int(1)), 1))
    orders = _weighted(
        (_row(oracle.project_bag_int(1), oracle.project_bag_int(10)), 1),
        (_row(oracle.project_bag_int(1), oracle.project_bag_int(11)), 1),
    )
    customer_orders = oracle.evaluate_project_bag_null_join(
        _specification(oracle.ProjectBagNullJoinKind.INNER, 1, 2, (0, 0)),
        customer,
        orders,
    )
    returns = _weighted(
        (_row(oracle.project_bag_int(1), oracle.project_bag_int(20)), 1),
        (_row(oracle.project_bag_int(1), oracle.project_bag_int(21)), 1),
        (_row(oracle.project_bag_int(1), oracle.project_bag_int(22)), 1),
    )
    chasm = oracle.evaluate_project_bag_null_join(
        _specification(oracle.ProjectBagNullJoinKind.INNER, 3, 2, (0, 0)),
        customer_orders,
        returns,
    )
    assert sum(_contents(chasm).values()) == 2 * 3 == 6

    items = _weighted(
        (_row(oracle.project_bag_int(10), oracle.project_bag_text("a")), 1),
        (_row(oracle.project_bag_int(10), oracle.project_bag_text("b")), 1),
        (_row(oracle.project_bag_int(11), oracle.project_bag_text("c")), 1),
    )
    dependent = oracle.evaluate_project_bag_null_join(
        _specification(oracle.ProjectBagNullJoinKind.INNER, 3, 2, (2, 0)),
        customer_orders,
        items,
    )
    assert sum(_contents(dependent).values()) == 3
    assert sum(_contents(dependent).values()) != 2 * 3
    swapped = oracle.evaluate_project_bag_null_join(
        _specification(oracle.ProjectBagNullJoinKind.INNER, 2, 3, (0, 2)),
        items,
        customer_orders,
    )
    permuted = {
        _row(*row.values[2:], *row.values[:2]): multiplicity
        for row, multiplicity in _contents(swapped).items()
    }
    assert permuted == _contents(dependent)
