"""Phase 64 Slice 1 product gate, source audit, architecture and route-lock principal."""

from __future__ import annotations

from itertools import combinations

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


def _scalars(*values: oracle.ProjectBagNullScalar) -> ProjectFiniteBag:
    return ProjectFiniteBag(
        entries=tuple(
            ProjectBagNullEntry(row=ProjectBagNullRow(values=(value,)), multiplicity=1)
            for value in values
        )
    )


def test_bag_null_oracle_r1_triple_and_r3_distinct_laws() -> None:
    null, one, two = (
        oracle.project_bag_null(),
        oracle.project_bag_int(1),
        oracle.project_bag_int(2),
    )
    domain = (null, one, two)
    rows = ProjectFiniteBag(
        entries=tuple(
            ProjectBagNullEntry(row=ProjectBagNullRow(values=(value,)), multiplicity=2)
            for value in domain
        )
    )

    def kept(members: ProjectFiniteBag, *, guarded: bool) -> ProjectFiniteBag:
        return oracle.evaluate_project_bag_null_where_not_in(
            rows, width=1, position=0, members=members, guarded=guarded
        )

    def plain(value: oracle.ProjectBagNullScalar, members: ProjectFiniteBag) -> bool:
        # The nearest wrong form: `NOT EXISTS (... c = value)` alone.
        return all(
            oracle.evaluate_project_bag_null_equality(value, entry.row.values[0])
            is not oracle.ProjectBagNullTruth.TRUE
            for entry in members.entries
        )

    wrong = 0
    for size in range(len(domain) + 1):
        for chosen in combinations(domain, size):
            members = _scalars(*chosen)
            # R1's lemma over every bounded r and x: the triple keeps exactly the rows that
            # the authored WHERE keeps, with their multiplicities.
            assert kept(members, guarded=True) == kept(members, guarded=False)
            for value in domain:
                authored = oracle.evaluate_project_bag_null_not_in(value, members)
                guarded = oracle.evaluate_project_bag_null_guarded_not_in(
                    value, members
                )
                assert (authored is oracle.ProjectBagNullTruth.TRUE) is (
                    guarded is oracle.ProjectBagNullTruth.TRUE
                )
                wrong += plain(value, members) != (
                    authored is oracle.ProjectBagNullTruth.TRUE
                )
    # The plain NOT EXISTS keeps a row where `r` holds a NULL, or where `x` is NULL and `r`
    # has rows; the authored test drops both.
    assert oracle.evaluate_project_bag_null_not_in(two, _scalars(one, null)) is (
        oracle.ProjectBagNullTruth.UNKNOWN
    )
    assert plain(two, _scalars(one, null)) and plain(null, _scalars(one))
    assert wrong > 0
    # With a tied LIMIT 1 the equality probe could read NULL and the NULL probe
    # could read 1. Each stable choice drops x = 1, but the split probes keep it.
    first, second = _scalars(null), _scalars(one)
    assert all(
        oracle.evaluate_project_bag_null_not_in(one, bag)
        is not oracle.ProjectBagNullTruth.TRUE
        for bag in (first, second)
    )
    assert plain(one, first) and all(
        entry.row.values[0] != null for entry in second.entries
    )
    # R3: DISTINCT over input already distinct is the identity; over a bag with a repeated
    # row (a violated declared key) it is not, so dropping it there would be wrong.
    distinct = _scalars(null, one, two)
    assert oracle.evaluate_project_bag_null_distinct(distinct, width=1) == distinct
    assert oracle.evaluate_project_bag_null_distinct(rows, width=1) == distinct
    assert oracle.evaluate_project_bag_null_distinct(rows, width=1) != rows


def test_bag_null_oracle_r3_lemma_over_every_state_keys() -> None:
    """R3 (docs/language.md, Rewrite rules): over every bounded bag, a DISTINCT whose input
    has a key that holds in every state with NULLs equal, among the compared fields, is the
    identity; a key the selection drops, or a declared key the data violates, is not one."""

    values = (
        oracle.project_bag_null(),
        oracle.project_bag_int(1),
        oracle.project_bag_int(2),
    )
    rows = [ProjectBagNullRow(values=(a, b)) for a in values for b in values]

    def distinct(bag: ProjectFiniteBag, width: int) -> ProjectFiniteBag:
        return oracle.evaluate_project_bag_null_distinct(bag, width=width)

    dropped = violated = repeated = partial = 0
    for size in range(1, 4):
        for chosen in combinations(rows, size):
            for multiplicities in ((1,) * size, (2,) + (1,) * (size - 1)):
                bag = ProjectFiniteBag(
                    entries=tuple(
                        ProjectBagNullEntry(row=row, multiplicity=m)
                        for row, m in zip(chosen, multiplicities, strict=True)
                    )
                )
                # GROUP BY v, its key {v} selected: the input is distinct already.
                grouped = oracle.evaluate_project_bag_null_group_count(
                    bag, width=2, keys=(1,)
                )
                assert distinct(grouped, 2) == grouped
                # A DISTINCT below; an input of at most one row (LIMIT 1).
                below = distinct(
                    oracle.evaluate_project_bag_null_project(
                        bag, width=2, positions=(1,)
                    ),
                    1,
                )
                assert distinct(below, 1) == below
                one = ProjectFiniteBag(
                    entries=(ProjectBagNullEntry(row=chosen[0], multiplicity=1),)
                )
                assert distinct(one, 2) == one
                # The selection drops the key: equal counts merge.
                counts = oracle.evaluate_project_bag_null_project(
                    grouped, width=2, positions=(1,)
                )
                dropped += distinct(counts, 1) != counts
                # A declared unique(id) the rows violate: GROUP BY id, v, then id alone.
                by_both = oracle.evaluate_project_bag_null_group_count(
                    bag, width=2, keys=(0, 1)
                )
                ids = oracle.evaluate_project_bag_null_project(
                    by_both, width=3, positions=(0,)
                )
                violated += distinct(ids, 1) != ids
                # The composite key survives reordering and aliases, including
                # NULLs. A duplicate field or an equal count can hide a collision.
                for positions in ((1, 0, 0), (1, 0, 2)):
                    complete = oracle.evaluate_project_bag_null_project(
                        by_both, width=3, positions=positions
                    )
                    assert distinct(complete, 3) == complete
                aliases = oracle.evaluate_project_bag_null_project(
                    by_both, width=3, positions=(0, 0)
                )
                counts_by_v = oracle.evaluate_project_bag_null_project(
                    by_both, width=3, positions=(1, 2)
                )
                repeated += distinct(aliases, 2) != aliases
                partial += distinct(counts_by_v, 2) != counts_by_v
    assert min(dropped, violated, repeated, partial) > 0
