"""JOIN row filters (where over a joined row), as `check --project` reports
them: each read resolves in the joined bindings or fails with the single-file
diagnostic, and a where predicate must be Bool."""

from __future__ import annotations

from dataclasses import dataclass, replace
from typing import cast

import pytest

from _pietto_cli_public import project, run
import _pietto_project_completion_ledger as slice7
from _pietto_semantic_check import check
from pietto._project import project_completion as completion
from pietto._project import project_completed_semantics as completed_semantics
from pietto._project import project_joined_row_filter as row_filter
from pietto.semantic.model import EffectiveNullability


FILTER_SOURCE = """query where_base_qualified:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where customers.id > 0
    select:
        id
query where_target_unqualified:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where amount > 0
    select:
        id
query where_binding_qualified:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where purchase.amount > 0
    select:
        id
query where_let_chain:
    from customers
    let purchase = orders
    left join purchase on customer_orders(customers, purchase)
    let floor = 1
    let adjusted = purchase.amount + floor
    where adjusted > floor
    select:
        id
query where_nullable_comparison:
    from customers
    let purchase = orders
    left join purchase on customer_orders(customers, purchase)
    where purchase.amount > 0
    select:
        id
query where_is_null:
    from customers
    let purchase = orders
    left join purchase on customer_orders(customers, purchase)
    where purchase.id is None
    select:
        id
query where_is_not_null:
    from customers
    let purchase = orders
    left join purchase on customer_orders(customers, purchase)
    where purchase.id is not None
    select:
        id
query where_builtin_call:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where len("x") > 0
    select:
        id
query where_ambiguous:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where id > 0
    select:
        id
query where_unknown_field:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where missing > 0
    select:
        id
query where_projection_alias:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where projected > 0
    select:
        projected = purchase.amount
query where_relation_name_fallback:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where orders.amount > 0
    select:
        id
query where_known_int:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where purchase.customer_id
    select:
        id
query where_known_text:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where "text"
    select:
        id
query where_invalid_operator:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where "text" + 1
    select:
        id
query where_unknown_function:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where not_a_builtin(purchase.amount) > 0
    select:
        id
query where_invalid_window_call:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where row_number() > 0
    select:
        id
query where_aggregate:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where sum(purchase.amount) > 0
    select:
        id
query where_equality_no_refinement:
    from customers
    let purchase = orders
    inner join purchase on customer_orders(customers, purchase)
    where customers.id == purchase.customer_id
    select:
        id
"""

SINGLE_INPUT_PREFIX = """shape Row:
    id: Int
    amount: Int | None
source rows: Row = postgres.table("rows")
"""


@dataclass(frozen=True, slots=True)
class _Built:
    completion: completion.ProjectCompletion
    filters: tuple[row_filter.ProjectJoinedRowFilterSet, ...]


@pytest.fixture(scope="module")
def built(tmp_path_factory: pytest.TempPathFactory) -> _Built:
    files = slice7._project_files()
    files["c.pietto"] += FILTER_SOURCE
    semantic = slice7._semantic_project(
        tmp_path_factory.mktemp("p63s8") / "project",
        files,
        reverse_creation=False,
    )
    completed = completed_semantics.build_project_completed_semantic_result(semantic)
    assert type(completed) is completed_semantics.ProjectConcreteCompletedSemanticResult
    filters = tuple(
        tail.window_set.aggregation_set.filter_set
        for tail in completed.effective_outputs.current_tails
    )
    assert filters
    built = _Built(completion=completed.completion, filters=filters)
    for name in (
        "joined_a",
        "where_base_qualified",
        "where_target_unqualified",
        "where_binding_qualified",
        "where_let_chain",
        "where_nullable_comparison",
        "where_is_null",
        "where_is_not_null",
        "where_builtin_call",
        "where_ambiguous",
        "where_unknown_field",
        "where_projection_alias",
        "where_relation_name_fallback",
        "where_known_int",
        "where_known_text",
        "where_invalid_operator",
        "where_unknown_function",
        "where_invalid_window_call",
        "where_aggregate",
        "where_equality_no_refinement",
    ):
        _result(built, name)
    return built


def _result(
    built: _Built,
    name: str,
) -> row_filter.ProjectJoinedRowFilterResult:
    matches = tuple(
        result
        for filters in built.filters
        for result in filters.results
        if result.entry.owner.identity.declared_name == name
    )
    assert len(matches) == 1
    return matches[0]


@pytest.fixture(scope="module")
def row_errors(
    tmp_path_factory: pytest.TempPathFactory,
) -> dict[str, tuple[tuple[str, str], ...]]:
    """Each FILTER_SOURCE query's `check --project` diagnostics before its
    `select:` (its from, let, join and where lines), as (code, message)."""
    files = slice7._project_files()
    files["c.pietto"] += FILTER_SOURCE
    result = run(
        "check",
        "--project",
        project(tmp_path_factory.mktemp("filters"), files),
        "--format",
        "json",
    )
    assert result.code == 1 and result.err == b"", result
    owners: dict[int, str] = {}
    name = None
    for number, line in enumerate(files["c.pietto"].splitlines(), 1):
        if line.startswith("query "):
            name = line.removeprefix("query ").removesuffix(":")
        elif line == "    select:":
            name = None
        elif name is not None and name.startswith("where_"):
            owners[number] = name
    found: dict[str, tuple[tuple[str, str], ...]] = {
        name: () for name in owners.values()
    }
    for item in result.json["diagnostics"]:
        name = owners.get(item["location"]["line"])
        if item["location"]["path"] == "c.pietto" and name is not None:
            found[name] += ((item["code"], item["message"]),)
    return found


def test_generic_adapter_retains_exact_post_let_fields_lets_and_function_identity(
    row_errors: dict[str, tuple[tuple[str, str], ...]],
) -> None:
    # Base, target and binding reads, a let chain over a LEFT JOIN, and a
    # builtin call all resolve in the joined row and type as Bool.
    for name in (
        "where_base_qualified",
        "where_target_unqualified",
        "where_binding_qualified",
        "where_let_chain",
        "where_builtin_call",
    ):
        assert row_errors[name] == (), name


@pytest.mark.parametrize(
    ("name", "status"),
    (
        (
            "where_ambiguous",
            ("PIE-S2335", "Ambiguous field: id; write customers.id or purchase.id"),
        ),
        ("where_unknown_field", ("PIE-S2102", "Unknown field: missing")),
        ("where_projection_alias", ("PIE-S2102", "Unknown field: projected")),
        ("where_relation_name_fallback", ("PIE-S2102", "Unknown field: orders.amount")),
    ),
)
def test_where_visibility_blockers_remain_complete_and_fail_closed(
    row_errors: dict[str, tuple[tuple[str, str], ...]],
    name: str,
    status: tuple[str, str],
) -> None:
    # A select alias and the joined relation's own name are not visible to
    # where; an ambiguous bare name names both bindings.
    assert row_errors[name] == (status,)


@pytest.mark.parametrize(
    ("name", "code"),
    (
        (
            "where_invalid_operator",
            (
                "PIE-S2105",
                "Invalid operands for operator +: expected numeric operands; "
                "use `concat(...)` with `Text(n)` to join Text values",
            ),
        ),
        ("where_unknown_function", ("PIE-S2103", "Unknown function: not_a_builtin")),
        (
            "where_invalid_window_call",
            (
                "PIE-S2103",
                "Window function needs a `window` specification: row_number "
                "(write `row_number() window(order by ...)` in a SELECT item)",
            ),
        ),
    ),
)
def test_existing_kernel_and_invalid_window_behavior_remain_fail_closed(
    row_errors: dict[str, tuple[tuple[str, str], ...]],
    name: str,
    code: tuple[str, str],
) -> None:
    assert row_errors[name] == (code,)


def test_predicate_consumer_accepts_bool_and_rejects_only_known_non_bool(
    row_errors: dict[str, tuple[tuple[str, str], ...]],
) -> None:
    # A nullable comparison and IS [NOT] NULL over a LEFT JOIN are Bool.
    for name in (
        "where_nullable_comparison",
        "where_is_null",
        "where_is_not_null",
        "where_equality_no_refinement",
    ):
        assert row_errors[name] == (), name
    for name in ("where_known_int", "where_known_text"):
        assert row_errors[name] == (
            ("PIE-S2202", "Expected Bool expression in where clause"),
        )
    # An unknown field's type is unknown, never a non-Bool.
    assert row_errors["where_unknown_field"] == (
        ("PIE-S2102", "Unknown field: missing"),
    )
    assert row_errors["where_aggregate"] == (
        (
            "PIE-S2308",
            "Aggregate sum() is not allowed in where clause; "
            "use it only as a direct aliased select projection",
        ),
    )


def test_three_valued_effect_is_declarative_and_distinct_from_nullability(
    built: _Built,
) -> None:
    result = _result(built, "where_nullable_comparison")
    assert type(result) is row_filter.ProjectConcreteJoinedRowFilter
    assert tuple(
        (effect.truth, effect.retain_row) for effect in result.retention_effects
    ) == (
        (row_filter.ProjectSQLPredicateTruth.TRUE, True),
        (row_filter.ProjectSQLPredicateTruth.FALSE, False),
        (row_filter.ProjectSQLPredicateTruth.UNKNOWN, False),
    )
    assert row_filter.ProjectSQLPredicateTruth.UNKNOWN != (EffectiveNullability.UNKNOWN)
    with pytest.raises(ValueError, match="Only SQL TRUE"):
        row_filter.ProjectJoinedRowRetentionEffect(
            truth=row_filter.ProjectSQLPredicateTruth.UNKNOWN,
            retain_row=True,
        )


def test_completion_admission_is_exact_canonical_and_ledger_preserving(
    built: _Built,
) -> None:
    entries_before = built.completion.entries
    for filters in built.filters:
        assert filters.completion is built.completion
        current = filters.current_semantics
        assert current is not None
        owner = current.namespaces.binding_environment.ledger.owner
        expected = tuple(
            entry
            for entry in entries_before
            if type(entry) is completion.ProjectEffectiveOutputTerminal
            and entry.owner is owner
        )
        assert expected
        assert tuple(result.entry for result in filters.results) == expected
        assert all(
            result.current_semantics is current and result.joined_semantics is current
            for result in filters.results
        )
        ignored = tuple(
            entry
            for entry in entries_before
            if not any(entry is item for item in expected)
        )
        assert ignored
        assert not any(
            result.entry is entry for result in filters.results for entry in ignored
        )
        eligible = cast(completion.ProjectEffectiveOutputTerminal, expected[0])
        with pytest.raises(ValueError, match="exact ledger membership"):
            row_filter.build_project_joined_row_filter(
                built.completion, replace(eligible), current_semantics=current
            )
    assert built.completion.entries is entries_before

    absent = _result(built, "joined_a")
    assert type(absent) is row_filter.ProjectConcreteJoinedRowFilter
    assert absent.kind is row_filter.ProjectJoinedRowFilterKind.ABSENT
    assert absent.where_clause is absent.expression_analysis is None
    assert absent.retention_effects == ()
    assert absent.preservation.input_property_bridge is (
        absent.joined_semantics.property_bridge
    )


@pytest.mark.parametrize(
    ("joined_name", "body", "expected_code"),
    (
        (
            "where_target_unqualified",
            "    from rows\n    where amount > 0\n    select:\n        id\n",
            None,
        ),
        (
            "where_let_chain",
            "    from rows\n"
            "    let floor = 1\n"
            "    let adjusted = amount + floor\n"
            "    where adjusted > floor\n"
            "    select:\n"
            "        id\n",
            None,
        ),
        (
            "where_known_int",
            "    from rows\n    where id\n    select:\n        id\n",
            "PIE-S2202",
        ),
        (
            "where_unknown_field",
            "    from rows\n    where missing > 0\n    select:\n        id\n",
            "PIE-S2102",
        ),
        (
            "where_aggregate",
            "    from rows\n    where sum(amount) > 0\n    select:\n        id\n",
            "PIE-S2308",
        ),
    ),
)
def test_equivalent_single_input_where_decisions_remain_compatible(
    row_errors: dict[str, tuple[tuple[str, str], ...]],
    joined_name: str,
    body: str,
    expected_code: str | None,
) -> None:
    single = tuple(
        (item.code, item.message)
        for item in check(
            SINGLE_INPUT_PREFIX + "query filtered:\n" + body,
            "single-input-where.pietto",
        ).diagnostics
    )
    assert tuple(code for code, _ in single) == (
        () if expected_code is None else (expected_code,)
    )
    assert row_errors[joined_name] == single
