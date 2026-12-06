from __future__ import annotations

import json
import re
from dataclasses import dataclass, replace
from pathlib import Path
from typing import cast

import pytest

import _pietto_project_completion_ledger as slice7
from pietto._project import project_completion as completion
from pietto._project import project_joined_aggregation as aggregation
from pietto._project import project_joined_row_filter as row_filter
from pietto._project import project_multifact as multifact
from pietto._project import project_ir_relational_properties as relational
from pietto._project.check import check_project_parse_only
from pietto._project.project_current_join_inputs import ProjectCurrentPreMatchInputs
from pietto._project.model import (
    ProjectSemanticResult,
    build_empty_project_semantic_result,
)
from pietto._project.project_completed_semantics import (
    ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result,
)
from pietto._project.project_final_outputs import (
    ProjectCompletedEffectiveOutput,
    ProjectEffectiveOutputCompletionTerminal,
)
from pietto.ast_nodes import DottedNameExpr, QueryDef
from pietto.errors import Diagnostic, Severity
from pietto.parser_api import parse_source
from pietto.semantic import analyze
from pietto.semantic.model import EffectiveNullability


PROJECT_SOURCE = """shape AccountRow:
    id: Int
    dimension_id: Int
    metric: Int
    label: Text
    account_key = unique(id)
    account_dimension_key = unique(dimension_id)
shape DimensionRow:
    id: Int
    dimension_key = unique(id)
shape EventRow:
    id: Int
    account_id: Int
    dimension_id: Int
    parent_id: Int
    metric: Int | None
    label: Text
    event_key = unique(id)
shape SignalRow:
    id: Int
    dimension_id: Int
    metric: Int | None
    label: Text
    signal_key = unique(id)
source accounts: AccountRow = postgres.table("accounts")
source dimensions: DimensionRow = postgres.table("dimensions")
source events: EventRow = postgres.table("events")
source signals: SignalRow = postgres.table("signals")
relationship account_dimension(account: AccountRow, dimension: DimensionRow):
    account.dimension_id == dimension.id
relationship account_events(account: AccountRow, event: EventRow):
    account.id == event.account_id
relationship dimension_signals(dimension: DimensionRow, signal: SignalRow):
    dimension.id == signal.dimension_id
relationship event_parent(child: EventRow, parent: EventRow):
    child.parent_id == parent.id
query absent_stage:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    select:
        account_id = accounts.id
query grouped_safe:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    where event.metric is not None
    group by:
        accounts.id
    select:
        account_id = accounts.id
        total = sum(event.metric)
        average = avg(event.metric)
        counted = count()
        distinct_labels = count_distinct(event.label)
        minimum = min(event.metric)
        maximum = max(event.metric)
query global_safe:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    select:
        total = sum(event.metric)
        average = avg(event.metric)
        counted = count()
query grouped_let:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    let key = event.id
    let amount = event.metric
    group by:
        key
    select:
        event_id = event.id
        total = sum(amount)
query multi_field_argument:
    from accounts
    let dimension = dimensions
    inner join dimension on account_dimension(accounts, dimension)
    let event = events
    inner join event on account_events(accounts, event)
    let signal = signals
    inner join signal on dimension_signals(dimension, signal)
    select:
        total = sum(event.metric + signal.metric)
query duplicate_group_key:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        account_id
        event.account_id
    select:
        account_id = event.account_id
        total = count()
query distinct_same_spelling_keys:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        accounts.id
        event.id
    select:
        account_id = accounts.id
        event_id = event.id
        total = count()
query unknown_group_key:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        missing
    select:
        total = count()
query ambiguous_group_key:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        id
    select:
        total = count()
query computed_alias_group_key:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    let computed = event.metric + 1
    let alias = computed
    group by:
        alias
    select:
        total = count()
query computed_both_sides_key:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    let band = accounts.metric > event.metric
    group by:
        band
        accounts.id
    select:
        high = band
        account_id = accounts.id
        total = sum(event.metric)
query computed_fanout_key:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    let same_event = event.id + 0
    group by:
        same_event
    select:
        event_id = same_event
        total = sum(accounts.metric)
query computed_self_key:
    from events
    let parent = events
    inner join parent on event_parent(events, parent)
    let older = events.id > parent.id
    group by:
        older
    select:
        older
        total = count()
query computed_duplicate_key:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    let band = accounts.metric > event.metric
    group by:
        band
        band
    select:
        total = count()
query computed_extrema:
    from events
    let parent = events
    inner join parent on event_parent(events, parent)
    let gap = parent.id + events.id * 0
    group by:
        events.id
    select:
        event_id = events.id
        low = min(gap)
        high = max(gap)
query computed_extrema_blocked:
    from events
    let parent = events
    inner join parent on event_parent(events, parent)
    let fixed = 3
    let tag = parent.label
    group by:
        events.id
    select:
        event_id = events.id
        top = max(fixed)
        name = min(tag)
query extremum_fanout_let:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    let same_event = event.id + 0
    let measured = accounts.metric + 0
    group by:
        same_event
    select:
        event_id = same_event
        top = max(measured)
query extremum_fanout_field:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    let same_event = event.id + 0
    group by:
        same_event
    select:
        event_id = same_event
        top = max(accounts.metric)
query extremum_fanout_constant:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    let same_event = event.id + 0
    let constant = 7
    group by:
        same_event
    select:
        event_id = same_event
        top = max(constant)
query pure_grouping:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        event.id
    select:
        event_id = event.id
query non_grouped_projection:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        accounts.id
    select:
        account_id = accounts.id
        event_metric = event.metric
        total = count()
query aggregate_errors:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    let amount = event.metric
    group by:
        event.id
    select:
        event_id = event.id
        nested = sum(count())
        composed = sum(event.metric) + 1
        wrong_type = sum(event.label)
        wrong_arity = sum(event.metric, accounts.metric)
        sum(event.metric)
        unsupported = min(event.metric + accounts.metric)
        unapproved_let = min(amount + 1)
query wrong_type_only:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        event.id
    select:
        event_id = event.id
        total = sum(event.label)
query fanout_risk:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    select:
        total = sum(accounts.metric)
query fanout_absorbed:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        event.id
    select:
        event_id = event.id
        total = sum(accounts.metric)
query fanout_unrelated_group:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        event.account_id
    select:
        account_id = event.account_id
        total = sum(accounts.metric)
query repeated_self:
    from events
    let parent = events
    inner join parent on event_parent(events, parent)
    group by:
        events.id
    select:
        event_id = events.id
        child_total = sum(events.metric)
        parent_total = sum(parent.metric)
query ambiguous_chasm:
    from accounts
    let dimension = dimensions
    inner join dimension on account_dimension(accounts, dimension)
    let event = events
    inner join event on account_events(accounts, event)
    let signal = signals
    inner join signal on dimension_signals(dimension, signal)
    select:
        event_total = sum(event.metric)
        signal_total = sum(signal.metric)
query satisfying_outputs:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        event.id
    select:
        key = event.id
        total = sum(accounts.metric)
    having:
        key > 0 and total > 0
query satisfying_aggregate_let:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    let amount = accounts.metric
    group by:
        event.id
    select:
        key = event.id
        total = sum(amount)
    having:
        sum(amount) > 0
query satisfying_input_field:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        event.id
    select:
        key = event.id
        total = sum(accounts.metric)
    having:
        account_id > 0
query satisfying_unknown_output:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        event.id
    select:
        key = event.id
        total = sum(accounts.metric)
    having:
        missing > 0
query satisfying_non_bool:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        event.id
        event.label
    select:
        key = event.id
        label = event.label
        total = sum(accounts.metric)
    having:
        label
query satisfying_invalid_bool_operands:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        event.id
    select:
        key = event.id
        total = sum(accounts.metric)
    having:
        key and total
query satisfying_cross_family_comparison:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        event.id
    select:
        key = event.id
        total = sum(accounts.metric)
    having:
        total > "0"
query satisfying_unsupported_output:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        event.id
    select:
        key = event.id
        unsupported = event.metric
        total = sum(accounts.metric)
    having:
        unsupported > 0
query satisfying_unmatched_aggregate:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        event.id
    select:
        key = event.id
        total = sum(accounts.metric)
    having:
        sum(event.metric) > 0
query global_satisfying:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    select:
        total = sum(event.metric)
    having:
        total > 0
query upstream_filter_blocked:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    where missing > 0
    group by:
        event.id
    select:
        event_id = event.id
        total = count()
"""

SINGLE_INPUT_PREFIX = """shape Row:
    id: Int
    account_id: Int
    metric: Int | None
    label: Text
source rows: Row = postgres.table("rows")
"""


@dataclass(frozen=True, slots=True)
class _Built:
    semantic: ProjectSemanticResult
    completion: completion.ProjectCompletion
    filters: tuple[row_filter.ProjectJoinedRowFilterSet, ...]
    aggregations: tuple[aggregation.ProjectJoinedAggregationSet, ...]


@pytest.fixture(scope="module")
def built(tmp_path_factory: pytest.TempPathFactory) -> _Built:
    semantic = slice7._semantic_project(
        tmp_path_factory.mktemp("joined-grouping") / "project",
        {"main.pietto": PROJECT_SOURCE},
        reverse_creation=False,
    )
    completed = build_project_completed_semantic_result(semantic)
    assert type(completed) is ProjectConcreteCompletedSemanticResult
    aggregations = tuple(
        tail.window_set.aggregation_set
        for tail in completed.effective_outputs.current_tails
    )
    assert aggregations
    expected = tuple(
        owner
        for owner in completed.completion.schedule
        if type(owner.definition) is QueryDef and owner.definition.join_clauses
    )
    actual = tuple(
        result.input_filter.entry.owner
        for values in aggregations
        for result in values.results
    )
    assert len(actual) == len(expected) and expected
    assert all(
        owner is retained for owner, retained in zip(actual, expected, strict=True)
    )
    return _Built(
        semantic=completed.semantic_result,
        completion=completed.completion,
        filters=tuple(values.filter_set for values in aggregations),
        aggregations=aggregations,
    )


def _result(
    built: _Built,
    name: str,
) -> aggregation.ProjectJoinedAggregationResult:
    matches = tuple(
        result
        for values in built.aggregations
        for result in values.results
        if result.input_filter.entry.owner.identity.declared_name == name
    )
    assert len(matches) == 1
    return matches[0]


def _error_codes(
    result: aggregation.ProjectJoinedAggregationResult,
) -> tuple[str, ...]:
    return tuple(
        diagnostic.code
        for diagnostic in result.diagnostics
        if diagnostic.severity is Severity.ERROR
    )


def test_real_join_fixture_builds_closed_absent_grouped_global_and_upstream_modes(
    built: _Built,
) -> None:
    absent = _result(built, "absent_stage")
    grouped = _result(built, "grouped_safe")
    global_ = _result(built, "global_safe")
    upstream = _result(built, "upstream_filter_blocked")
    assert type(absent) is aggregation.ProjectConcreteJoinedAggregation
    assert type(grouped) is aggregation.ProjectConcreteJoinedAggregation
    assert type(global_) is aggregation.ProjectConcreteJoinedAggregation
    assert type(upstream) is aggregation.ProjectNonConcreteJoinedAggregation
    assert absent.mode is aggregation.ProjectJoinedAggregationMode.ABSENT
    assert grouped.mode is aggregation.ProjectJoinedAggregationMode.GROUPED
    assert global_.mode is aggregation.ProjectJoinedAggregationMode.GLOBAL
    assert upstream.reason is (
        aggregation.ProjectJoinedAggregationNonConcreteReason.UPSTREAM_FILTER_NON_CONCRETE
    )
    assert absent.post_aggregate.input_namespace is absent.input_filter.namespace
    assert upstream.post_aggregate is None


def test_group_keys_preserve_direct_let_duplicate_and_occurrence_identity(
    built: _Built,
) -> None:
    grouped = _result(built, "grouped_safe")
    grouped_let = _result(built, "grouped_let")
    distinct = _result(built, "distinct_same_spelling_keys")
    assert type(grouped) is aggregation.ProjectConcreteJoinedAggregation
    assert type(grouped_let) is aggregation.ProjectConcreteJoinedAggregation
    assert type(distinct) is aggregation.ProjectConcreteJoinedAggregation
    assert len(grouped.group_keys) == 1
    grouped_key = _field_key(grouped.group_keys[0])
    assert type(grouped_key.item.key) is DottedNameExpr
    assert grouped_key.item.key.parts == ("accounts", "id")
    assert grouped_key.value_type is (
        grouped_key.field_semantics.scalar_field.value_type
    )

    let_key = _field_key(grouped_let.group_keys[0])
    first, second = (_field_key(key) for key in distinct.group_keys)
    assert tuple(type(item) for item in let_key.resolutions) == (
        aggregation.ProjectJoinedLetReferenceResolution,
        aggregation.ProjectScalarReferenceResolution,
    )
    assert let_key.effective_expression is let_key.resolutions[-1].reference.expression
    assert let_key.field_semantics.joined_field.evidence.name == "id"
    assert (first.field_semantics, second.field_semantics) == tuple(
        _field_key(output.group_key).field_semantics
        for output in distinct.stage_outputs
        if output.role is aggregation.ProjectJoinedStageOutputRole.GROUP_KEY
    )
    assert first.field_semantics is not second.field_semantics
    assert (
        first.field_semantics.joined_field.evidence.name
        == second.field_semantics.joined_field.evidence.name
        == "id"
    )

    duplicate = _result(built, "duplicate_group_key")
    assert type(duplicate) is aggregation.ProjectNonConcreteJoinedAggregation
    assert duplicate.reason is (
        aggregation.ProjectJoinedAggregationNonConcreteReason.GROUP_KEY_NON_CONCRETE
    )
    assert tuple(type(item) for item in duplicate.group_key_results) == (
        aggregation.ProjectJoinedGroupKeyOccurrence,
        aggregation.ProjectJoinedGroupKeyIssue,
    )
    issue = duplicate.group_key_results[1]
    assert type(issue) is aggregation.ProjectJoinedGroupKeyIssue
    assert issue.kind is (
        aggregation.ProjectJoinedGroupKeyIssueKind.DUPLICATE_EFFECTIVE_FIELD
    )
    assert issue.duplicate_of is duplicate.group_key_results[0]
    assert _error_codes(duplicate) == ("PIE-S2317",)


@pytest.mark.parametrize(
    ("name", "kind"),
    (
        (
            "unknown_group_key",
            aggregation.ProjectJoinedGroupKeyIssueKind.REFERENCE_NON_CONCRETE,
        ),
        (
            "ambiguous_group_key",
            aggregation.ProjectJoinedGroupKeyIssueKind.REFERENCE_NON_CONCRETE,
        ),
        (
            "computed_alias_group_key",
            aggregation.ProjectJoinedGroupKeyIssueKind.COMPUTED_LET_EXPRESSION,
        ),
    ),
)
def test_unknown_ambiguous_and_computed_group_keys_fail_closed(
    built: _Built,
    name: str,
    kind: aggregation.ProjectJoinedGroupKeyIssueKind,
) -> None:
    result = _result(built, name)
    assert type(result) is aggregation.ProjectNonConcreteJoinedAggregation
    assert result.post_aggregate is None
    issue = next(
        item
        for item in result.group_key_results
        if type(item) is aggregation.ProjectJoinedGroupKeyIssue
    )
    assert issue.kind is kind
    if name == "ambiguous_group_key":
        # A key that two inputs have names both, as in a single file.
        assert [
            (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
        ] == [("PIE-S2335", "Ambiguous field: id; write accounts.id or event.id")]
    else:
        assert _error_codes(result)[0] == "PIE-S2102"
    if name == "computed_alias_group_key":
        # S05j admits a key naming its computed LET; an alias of one stays refused.
        assert [
            (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
        ] == [("PIE-S2102", "Unknown field: alias")]


def _field_key(key: object) -> aggregation.ProjectJoinedGroupKeyOccurrence:
    assert type(key) is aggregation.ProjectJoinedGroupKeyOccurrence
    return key


def _protection_root(
    protection: aggregation.ProjectJoinedGroupProtection,
) -> tuple[object, object]:
    return protection.input_properties, protection.introduction_use


def test_computed_key_records_both_join_sides_and_seeds_no_protection(
    built: _Built,
) -> None:
    result = _result(built, "computed_both_sides_key")
    assert type(result) is aggregation.ProjectConcreteJoinedAggregation
    band, account_id = result.group_keys
    assert type(band) is aggregation.ProjectJoinedComputedGroupKeyOccurrence
    assert type(account_id) is aggregation.ProjectJoinedGroupKeyOccurrence
    assert band.let_value.occurrence.binding.name == "band"
    assert band.value_type is band.let_value.value_type
    # The exact JOIN-side occurrences the value reads, in source leaf order.
    accounts_metric, event_metric = band.field_dependencies
    assert accounts_metric.joined_field.evidence.name == "metric"
    assert event_metric.joined_field.evidence.name == "metric"
    assert accounts_metric.introduction_use is (
        account_id.field_semantics.introduction_use
    )
    assert event_metric.introduction_use is not accounts_metric.introduction_use
    # Protection: the accounts side is proven by its direct STRICT key only; the
    # events side is recorded for the computed key and seeds no class at all.
    accounts_side, events_side = result.group_protections
    assert _protection_root(accounts_side) == (
        accounts_metric.input_properties,
        accounts_metric.introduction_use,
    )
    assert _protection_root(events_side) == (
        event_metric.input_properties,
        event_metric.introduction_use,
    )
    assert accounts_side.group_keys == (account_id,)
    assert accounts_side.computed_keys == events_side.computed_keys == (band,)
    assert events_side.group_keys == () and events_side.seed.classes == ()
    assert accounts_side.protected_factors and not events_side.protected_factors
    assert all(
        determination.status is relational.ProjectIROutputDeterminationStatus.NOT_PROVEN
        for determination in events_side.determinations
    )
    # Grain linkage records both computed sides; only proven factors are seeded.
    (linkage,) = result.grain_linkages
    assert set(linkage.computed_key_factors) == {
        *multifact._localized_input_factors(
            grain=accounts_metric.input_properties.grain,
            introduction_use=accounts_metric.introduction_use,
            final_grain=linkage.final_grain,
        ),
        *multifact._localized_input_factors(
            grain=event_metric.input_properties.grain,
            introduction_use=event_metric.introduction_use,
            final_grain=linkage.final_grain,
        ),
    }
    assert set(linkage.group_protection_factors) == set(accounts_side.protected_factors)
    assert linkage.requirements == ()
    (high, account_output, _) = result.stage_outputs
    assert high.role is aggregation.ProjectJoinedStageOutputRole.GROUP_KEY
    assert high.group_key is band and high.output_name == "high"
    assert account_output.group_key is account_id


def test_computed_key_never_protects_against_fanout(built: _Built) -> None:
    """`event.id + 0` is not assumed injective, so the accounts sum fans out."""
    absorbed = _result(built, "fanout_absorbed")
    computed = _result(built, "computed_fanout_key")
    assert type(absorbed) is aggregation.ProjectConcreteJoinedAggregation
    assert type(computed) is aggregation.ProjectNonConcreteJoinedAggregation
    assert computed.reason is (
        aggregation.ProjectJoinedAggregationNonConcreteReason.AGGREGATE_ALGEBRA_REQUIRED
    )
    (key,) = (
        item
        for item in computed.group_key_results
        if type(item) is aggregation.ProjectJoinedComputedGroupKeyOccurrence
    )
    (protection,) = computed.group_protections
    assert protection.computed_keys == (key,) and protection.group_keys == ()
    assert protection.protected_factors == ()
    (linkage,) = computed.grain_linkages
    (events_side,) = key.field_dependencies
    assert set(linkage.computed_key_factors) == set(
        multifact._localized_input_factors(
            grain=events_side.input_properties.grain,
            introduction_use=events_side.introduction_use,
            final_grain=linkage.final_grain,
        )
    )
    assert linkage.computed_key_factors
    assert linkage.group_protection_factors == ()
    assert not set(linkage.computed_key_factors) & set(linkage.combined_seed.factors)
    assert linkage.requirements == (
        multifact.ProjectMultiFactRequirement.AGGREGATE_ALGEBRA_REQUIRED,
    )
    assert absorbed.grain_linkages[0].requirements == ()
    assert computed.diagnostics == ()


def test_computed_key_keeps_self_join_occurrences_distinct(built: _Built) -> None:
    result = _result(built, "computed_self_key")
    assert type(result) is aggregation.ProjectConcreteJoinedAggregation
    (key,) = result.group_keys
    assert type(key) is aggregation.ProjectJoinedComputedGroupKeyOccurrence
    child, parent = key.field_dependencies
    assert child.joined_field.evidence.name == parent.joined_field.evidence.name
    assert child is not parent
    assert child.introduction_use is not parent.introduction_use
    assert tuple(_protection_root(p) for p in result.group_protections) == (
        (child.input_properties, child.introduction_use),
        (parent.input_properties, parent.introduction_use),
    )
    assert all(
        protection.computed_keys == (key,) and not protection.protected_factors
        for protection in result.group_protections
    )
    (output, _) = result.stage_outputs
    assert output.group_key is key and output.output_name == "older"


def test_repeated_computed_key_is_one_duplicate_without_a_winner(
    built: _Built,
) -> None:
    result = _result(built, "computed_duplicate_key")
    assert type(result) is aggregation.ProjectNonConcreteJoinedAggregation
    first, second = result.group_key_results
    assert type(first) is aggregation.ProjectJoinedComputedGroupKeyOccurrence
    assert type(second) is aggregation.ProjectJoinedGroupKeyIssue
    assert second.kind is (
        aggregation.ProjectJoinedGroupKeyIssueKind.DUPLICATE_EFFECTIVE_FIELD
    )
    assert second.duplicate_of is first
    assert [(d.code, d.message) for d in result.diagnostics] == [
        ("PIE-S2317", "Duplicate GROUP BY key: band")
    ]


def test_computed_key_evidence_rejects_forged_sides(built: _Built) -> None:
    result = _result(built, "computed_both_sides_key")
    assert type(result) is aggregation.ProjectConcreteJoinedAggregation
    band = result.group_keys[0]
    assert type(band) is aggregation.ProjectJoinedComputedGroupKeyOccurrence
    with pytest.raises(ValueError, match="exact LET authority"):
        replace(band, field_dependencies=band.field_dependencies[:1])
    with pytest.raises(ValueError, match="complete exact key evidence"):
        replace(result.group_protections[1], computed_keys=())
    (linkage,) = result.grain_linkages
    with pytest.raises(ValueError, match="exact source order"):
        replace(result, grain_linkages=(replace(linkage, computed_key_factors=()),))
    # The concrete stage re-derives every side's record from the keys: a
    # dropped, reordered or re-membered record is refused, and so is a dropped
    # proving record whose factors the linkage still seeds.
    accounts_side, events_side = result.group_protections
    for forged in (
        (accounts_side,),
        (events_side, accounts_side),
        (replace(accounts_side, computed_keys=()), events_side),
    ):
        with pytest.raises(ValueError, match="cover every group key"):
            replace(result, group_protections=forged)
    with pytest.raises(ValueError, match="exact source order"):
        replace(result, group_protections=(events_side,))


def test_extrema_over_a_joined_let_value_read_its_exact_join_sides(
    built: _Built,
) -> None:
    """A12: MIN/MAX accept one row LET name with JOIN inputs; the argument
    reaches every field occurrence the value reads and the result admits NULL."""
    result = _result(built, "computed_extrema")
    assert type(result) is aggregation.ProjectConcreteJoinedAggregation
    (key,) = result.group_keys
    child_key = _field_key(key)
    low, high = result.aggregates
    assert (low.function_name, high.function_name) == ("min", "max")
    for aggregate in (low, high):
        assert aggregate.argument_analysis is not None
        argument_type = aggregate.argument_analysis.value_type
        assert aggregate.result_value_type.resolved_type == argument_type.resolved_type
        assert aggregate.result_value_type.nullability is EffectiveNullability.NULLABLE
        parent_id, child_id = aggregate.field_dependencies
        path = tuple(value.occurrence.binding.name for value in parent_id.let_path)
        assert path == ("gap",)
        assert child_id.field_semantics.introduction_use is (
            child_key.field_semantics.introduction_use
        )
        assert parent_id.field_semantics.introduction_use is not (
            child_id.field_semantics.introduction_use
        )
        assert parent_id.field_semantics.joined_field.evidence.name == "id"
    assert all(linkage.argument_factors for linkage in result.grain_linkages)


def test_extrema_over_a_joined_let_value_need_no_fanout_proof(
    built: _Built,
) -> None:
    """MIN and MAX depend only on the set of values a group holds, which rows
    a JOIN repeats cannot change: over a LET value, a field or a field-free
    value they read the full JOIN grain, as `count()` does, and need no
    fan-out proof."""
    for name in (
        "extremum_fanout_let",
        "extremum_fanout_field",
        "extremum_fanout_constant",
    ):
        result = _result(built, name)
        assert type(result) is aggregation.ProjectConcreteJoinedAggregation, name
        (linkage,) = result.grain_linkages
        assert linkage.argument_factors == linkage.final_grain.active != ()
        assert linkage.multiplicity_exposures == ()
        assert linkage.requirements == ()


def _source_position(text: str) -> tuple[int, int]:
    (line,) = (
        number
        for number, value in enumerate(PROJECT_SOURCE.splitlines(), start=1)
        if text in value
    )
    return line, PROJECT_SOURCE.splitlines()[line - 1].index(text) + 1


def test_extrema_over_a_field_free_joined_let_value_link_no_side(
    built: _Built,
) -> None:
    """A12: `fixed = 3` reads no joined field, so MIN/MAX over it is admitted as
    without JOIN and its argument links no JOIN side; only the Text value keeps
    its type refusal."""
    result = _result(built, "computed_extrema_blocked")
    assert type(result) is aggregation.ProjectNonConcreteJoinedAggregation
    assert result.reason is (
        aggregation.ProjectJoinedAggregationNonConcreteReason.AGGREGATE_NON_CONCRETE
    )
    top, name = result.aggregate_results
    assert type(top) is aggregation.ProjectJoinedAggregateOccurrence
    assert top.field_dependencies == ()
    assert top.result_value_type.nullability is EffectiveNullability.NULLABLE
    assert type(name) is aggregation.ProjectJoinedAggregateIssue
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
    ] == [
        (
            "PIE-S2314",
            "Aggregate function min expects Int, Float, Decimal, Date, or "
            "Timestamp field argument, got Text",
            *_source_position("min(tag)"),
        ),
    ]


_JOINED_KEY_QUERY = """query computed_key_tail:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)

    let band = accounts.metric > event.metric
    group by:
        band
    select:
        high = band
        total = count()
"""


@pytest.mark.parametrize(
    ("tail", "expected"),
    (
        (
            "        position = row_number() window(\n"
            "            order by\n"
            "                high)\n",
            [("PIE-S2102", "Unknown field: high", 14, 17)],
        ),
        (
            "        position = row_number() window(\n"
            "            partition by\n                high)\n",
            [("PIE-S2102", "Unknown field: high", 14, 17)],
        ),
        (
            "        position = row_number() window(\n"
            "            order by\n"
            "                total)\n"
            "    qualify:\n"
            "        high\n",
            [("PIE-S2332", "Unknown QUALIFY reference: high", 16, 9)],
        ),
        (
            "        position = row_number() window(\n"
            "            order by\n"
            "                total)\n"
            "    qualify:\n"
            "        row_number() window(\n"
            "            order by\n"
            "                high) <= 1\n",
            [("PIE-S2102", "Unknown field: high", 18, 17)],
        ),
        ("    having:\n        high\n    order by:\n        high desc\n", []),
    ),
    ids=("window_order", "window_partition", "qualify", "hidden_window", "ordered"),
)
def test_a_joined_computed_key_output_orders_but_stays_outside_windows(
    tmp_path: Path, tail: str, expected: list[tuple[str, str, int, int]]
) -> None:
    """Grouped ORDER BY and satisfying name the selected key; windows and
    QUALIFY keep their unknown-name refusals with every diagnostic."""
    header = PROJECT_SOURCE.split("query absent_stage:")[0]
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(
        header + _JOINED_KEY_QUERY + tail, encoding="utf-8"
    )
    parsed = check_project_parse_only(tmp_path)
    assert parsed.ok, parsed.diagnostics
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(parsed)
    )
    offset = header.count("\n")
    assert completed.ok is not expected
    assert [
        (d.code, d.message, d.location.line - offset, d.location.column)
        for d in completed.diagnostics
    ] == expected


def test_pure_grouping_and_non_grouped_projection_keep_current_diagnostics(
    built: _Built,
) -> None:
    pure = _result(built, "pure_grouping")
    non_grouped = _result(built, "non_grouped_projection")
    assert type(pure) is aggregation.ProjectNonConcreteJoinedAggregation
    assert type(non_grouped) is aggregation.ProjectNonConcreteJoinedAggregation
    assert pure.mode is aggregation.ProjectJoinedAggregationMode.GROUPED
    assert _error_codes(pure) == ("PIE-S2320",)
    assert "PIE-S2318" in _error_codes(non_grouped)
    assert pure.post_aggregate is non_grouped.post_aggregate is None


def test_grouped_and_global_aggregate_inventory_types_and_stage_outputs_are_exact(
    built: _Built,
) -> None:
    grouped = _result(built, "grouped_safe")
    global_ = _result(built, "global_safe")
    assert type(grouped) is aggregation.ProjectConcreteJoinedAggregation
    assert type(global_) is aggregation.ProjectConcreteJoinedAggregation
    assert tuple(item.function_name for item in grouped.aggregates) == (
        "sum",
        "avg",
        "count",
        "count_distinct",
        "min",
        "max",
    )
    assert tuple(item.item.alias for item in grouped.aggregates) == (
        "total",
        "average",
        "counted",
        "distinct_labels",
        "minimum",
        "maximum",
    )
    nullability = {
        item.item.alias: item.result_value_type.nullability
        for item in grouped.aggregates
    }
    assert nullability == {
        "total": EffectiveNullability.NULLABLE,
        "average": EffectiveNullability.NULLABLE,
        "counted": EffectiveNullability.NON_NULL,
        "distinct_labels": EffectiveNullability.NON_NULL,
        "minimum": EffectiveNullability.NULLABLE,
        "maximum": EffectiveNullability.NULLABLE,
    }
    assert tuple(
        output.selected_output_ordinal for output in grouped.stage_outputs
    ) == (
        0,
        1,
        2,
        3,
        4,
        5,
        6,
    )
    assert tuple(output.output_name for output in grouped.stage_outputs) == (
        "account_id",
        "total",
        "average",
        "counted",
        "distinct_labels",
        "minimum",
        "maximum",
    )
    assert all(
        grouped.post_aggregate.find_output(output.output_name) == (output,)
        for output in grouped.stage_outputs
    )
    assert grouped.post_aggregate.input_namespace is None

    assert global_.mode is aggregation.ProjectJoinedAggregationMode.GLOBAL
    assert tuple(item.function_name for item in global_.aggregates) == (
        "sum",
        "avg",
        "count",
    )
    assert global_.group_keys == global_.group_protections == ()
    assert global_.post_aggregate.input_namespace is None
    assert all(item.call.arguments for item in global_.aggregates[:2])
    assert global_.aggregates[2].call.arguments == ()
    assert global_.aggregates[2].field_dependencies == ()


def test_approved_let_and_multi_field_aggregate_dependencies_are_complete(
    built: _Built,
) -> None:
    grouped_let = _result(built, "grouped_let")
    multi = _result(built, "multi_field_argument")
    assert type(grouped_let) is aggregation.ProjectConcreteJoinedAggregation
    assert type(multi) is aggregation.ProjectConcreteJoinedAggregation
    let_aggregate = grouped_let.aggregates[0]
    assert let_aggregate.function_name == "sum"
    assert len(let_aggregate.field_dependencies) == 1
    dependency = let_aggregate.field_dependencies[0]
    assert tuple(value.occurrence.binding.name for value in dependency.let_path) == (
        "amount",
    )
    assert dependency.field_semantics.joined_field.evidence.name == "metric"
    assert dependency.field_semantics.introduction_use is (
        _field_key(grouped_let.group_keys[0]).field_semantics.introduction_use
    )

    aggregate = multi.aggregates[0]
    assert tuple(
        dependency.field_semantics.joined_field.evidence.name
        for dependency in aggregate.field_dependencies
    ) == ("metric", "metric")
    assert aggregate.field_dependencies[0].field_semantics is not (
        aggregate.field_dependencies[1].field_semantics
    )
    assert aggregate.field_dependencies[0].reference.expression is not (
        aggregate.field_dependencies[1].reference.expression
    )
    linkage = multi.grain_linkages[0]
    assert len(linkage.argument_factors) == 2
    assert linkage.requirements == ()
    assert linkage.closure.factors == linkage.final_grain.active


def test_nested_arity_type_alias_shape_and_unapproved_let_fail_closed(
    built: _Built,
) -> None:
    result = _result(built, "aggregate_errors")
    assert type(result) is aggregation.ProjectNonConcreteJoinedAggregation
    assert result.reason is (
        aggregation.ProjectJoinedAggregationNonConcreteReason.AGGREGATE_NON_CONCRETE
    )
    issues = tuple(
        item
        for item in result.aggregate_results
        if type(item) is aggregation.ProjectJoinedAggregateIssue
    )
    assert tuple(item.kind for item in issues) == (
        aggregation.ProjectJoinedAggregateIssueKind.NESTED,
        aggregation.ProjectJoinedAggregateIssueKind.WRONG_ARGUMENT_TYPE,
        aggregation.ProjectJoinedAggregateIssueKind.WRONG_ARITY,
        aggregation.ProjectJoinedAggregateIssueKind.ALIAS_REQUIRED,
        aggregation.ProjectJoinedAggregateIssueKind.ARGUMENT_EXPRESSION_UNSUPPORTED,
        aggregation.ProjectJoinedAggregateIssueKind.ARGUMENT_EXPRESSION_UNSUPPORTED,
    )
    assert _error_codes(result) == (
        "PIE-S2311",
        "PIE-S2314",
        "PIE-S2309",
        "PIE-S2313",
        "PIE-S2315",
        "PIE-S2315",
    )
    assert result.post_aggregate is None


def test_fanout_risk_and_group_key_protection_use_exact_phase62_proofs(
    built: _Built,
) -> None:
    risky = _result(built, "fanout_risk")
    absorbed = _result(built, "fanout_absorbed")
    unrelated = _result(built, "fanout_unrelated_group")
    assert type(risky) is aggregation.ProjectNonConcreteJoinedAggregation
    assert type(absorbed) is aggregation.ProjectConcreteJoinedAggregation
    assert type(unrelated) is aggregation.ProjectNonConcreteJoinedAggregation
    assert risky.reason is (
        aggregation.ProjectJoinedAggregationNonConcreteReason.AGGREGATE_ALGEBRA_REQUIRED
    )
    risk = risky.grain_linkages[0]
    assert risk.final_comparison.status is (
        relational.ProjectIRGrainComparisonStatus.RIGHT_FINER
    )
    assert risk.multiplicity_risks == (
        multifact.ProjectMultiFactMultiplicityRisk.FANOUT_RISK,
    )
    assert risk.requirements == (
        multifact.ProjectMultiFactRequirement.AGGREGATE_ALGEBRA_REQUIRED,
    )
    assert risk.multiplicity_exposures
    assert all(
        exposure.join in risk.multifact_region.region.joins
        for exposure in risk.multiplicity_exposures
    )
    assert risky.post_aggregate is None

    assert len(absorbed.group_protections) == 1
    protection = absorbed.group_protections[0]
    assert protection.input_properties is (
        _field_key(absorbed.group_keys[0]).field_semantics.input_properties
    )
    assert protection.protected_factors
    assert all(
        determination.status is relational.ProjectIROutputDeterminationStatus.PROVEN
        for determination in protection.determinations
    )
    assert absorbed.grain_linkages[0].combined_seed.factors == (
        absorbed.grain_linkages[0].final_grain.active
    )
    assert absorbed.grain_linkages[0].requirements == ()

    unrelated_protection = unrelated.group_protections[0]
    assert unrelated_protection.protected_factors == ()
    assert all(
        determination.status is relational.ProjectIROutputDeterminationStatus.NOT_PROVEN
        for determination in unrelated_protection.determinations
    )
    assert unrelated.grain_linkages[0].requirements == (
        multifact.ProjectMultiFactRequirement.AGGREGATE_ALGEBRA_REQUIRED,
    )


_UNAVAILABLE = "Project relation semantic completion is unavailable: "


def test_fanout_refusal_names_the_repeating_joins_only_for_its_own_relation(
    tmp_path: Path,
) -> None:
    """Current JOIN refusals name their own repeating inputs; a reader of a
    refused relation follows its error and reports nothing of its own."""

    def query(name: str) -> str:
        start = PROJECT_SOURCE.index(f"query {name}:")
        return PROJECT_SOURCE[start : PROJECT_SOURCE.index("\nquery ", start) + 1]

    header = PROJECT_SOURCE.split("query absent_stage:")[0]
    source = (
        header
        + query("fanout_risk")
        + query("ambiguous_chasm")
        + "query reader:\n    from fanout_risk\n    select:\n        total\n"
        + "query qualified_risk:\n    from accounts\n    let event = events\n"
        "    inner join event on account_events(accounts, event)\n"
        "    let weight = accounts.metric\n    group by:\n        accounts.label\n"
        "    select:\n        label = accounts.label\n        top = sum(weight)\n"
        "        rk = rank() window(order by top desc)\n    qualify:\n        rk <= 3\n"
        + query("fanout_risk")
        .replace("fanout_risk", "on_risk")
        .replace("account_events(accounts, event)", "accounts.id == event.account_id")
        # Lane F: a `stddev` reads the repeated rows as `sum` does.
        + query("fanout_risk")
        .replace("fanout_risk", "stddev_risk")
        .replace("sum(accounts.metric)", "stddev(accounts.metric)")
    )
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(source, encoding="utf-8")
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(tmp_path))
    )
    assert not completed.ok

    def at(name: str) -> int:
        return source[: source.index(f"query {name}:")].count("\n") + 1

    event = " (an aggregate may read rows repeated by JOIN event; match a unique key of event in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)"
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in completed.diagnostics
    ] == [
        ("PIE-S2333", f"{_UNAVAILABLE}fanout_risk{event}", at("fanout_risk"), 1),
        (
            "PIE-S2333",
            f"{_UNAVAILABLE}ambiguous_chasm (an aggregate may read rows repeated by JOIN event and JOIN signal; match unique keys of event and signal in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)",
            at("ambiguous_chasm"),
            1,
        ),
        ("PIE-S2333", f"{_UNAVAILABLE}qualified_risk{event}", at("qualified_risk"), 1),
        ("PIE-S2333", f"{_UNAVAILABLE}on_risk{event}", at("on_risk"), 1),
        ("PIE-S2333", f"{_UNAVAILABLE}stddev_risk{event}", at("stddev_risk"), 1),
    ]


_FANOUT_SHAPES = {
    "orders": ("Order", ("customer_id: Int", "amount: Int")),
    "customers": ("Customer", ("name: Text", "region_id: Int")),
    "regions": ("Region", ("name: Text",)),
    "emps": ("Emp", ("manager_id: Int", "name: Text")),
}
_FANOUT_RELATIONSHIPS = (
    ("order_customer", "order", "orders", "customer", "customers"),
    ("customer_region", "customer", "customers", "region", "regions"),
    ("report_manager", "report", "emps", "manager", "emps"),
    ("order_customer_dup", "order", "orders", "customer", "customers"),
    ("order_customer_twice", "order", "orders", "customer", "customers"),
)
_FANOUT_REPEATED = frozenset({"order_customer_dup", "order_customer_twice"})
_FANOUT_CONDITIONS = {
    "order_customer": "order.customer_id == customer.id",
    "customer_region": "customer.region_id == region.id",
    "report_manager": "report.manager_id == manager.id",
    # An ON that repeats an operand: one equality twice, one field twice.
    "order_customer_dup": (
        "order.customer_id == customer.id and order.customer_id == customer.id"
    ),
    "order_customer_twice": (
        "order.customer_id == customer.id and order.amount == customer.id"
    ),
}
_FANOUT_BINDINGS = {
    "orders": "orders",
    "cust": "customers",
    "reg": "regions",
    "emps": "emps",
    "boss": "emps",
    "c1": "customers",
    "c2": "customers",
}
_CUST = "    let cust = customers\n    {} join cust on "
_VIA_CUST = "order_customer(orders, cust)\n"
_REG = "    let reg = regions\n    inner join reg on "
_VIA_REG = "customer_region(cust, reg)\n"
_SELF = "    let boss = emps\n    inner join boss on report_manager(emps, boss)\n"
_FROM_SIDE = (("cust.name",), ("cname = cust.name", "top = sum(orders.amount)"))
_TARGET_SIDE = (("orders.amount",), ("amt = orders.amount", "top = sum(cust.id)"))
_FANOUT_CASES: dict[str, tuple[str, str, tuple[str, ...], tuple[str, ...], str]] = {
    **{
        f"{kind}_{match}_{side}": (
            "orders",
            (_CUST.format(kind) + text)
            if kind != "cross"
            else "    let cust = customers\n    cross join cust\n",
            groups,
            outputs,
            "",
        )
        for kind, match, text in (
            ("inner", "typed", _VIA_CUST),
            ("left", "typed", _VIA_CUST),
            ("right", "typed", _VIA_CUST),
            ("full", "typed", _VIA_CUST),
            (
                "inner",
                "typed_refinement",
                'order_customer(orders, cust) and cust.name != "x"\n',
            ),
            ("inner", "on", "orders.customer_id == cust.id\n"),
            ("left", "on", "orders.customer_id == cust.id\n"),
            ("cross", "cross", ""),
        )
        for side, (groups, outputs) in (("from", _FROM_SIDE), ("target", _TARGET_SIDE))
    },
    "chain_last": (
        "orders",
        _CUST.format("inner") + _VIA_CUST + _REG + _VIA_REG,
        ("orders.amount",),
        ("amt = orders.amount", "top = sum(reg.id)"),
        "",
    ),
    "chain_first": (
        "orders",
        _CUST.format("inner") + _VIA_CUST + _REG + _VIA_REG,
        ("reg.name",),
        ("rname = reg.name", "top = sum(orders.amount)"),
        "",
    ),
    "chain_middle": (
        "orders",
        _CUST.format("inner") + _VIA_CUST + _REG + _VIA_REG,
        ("orders.amount",),
        ("amt = orders.amount", "top = sum(cust.id)"),
        "",
    ),
    "chain_on_last": (
        "orders",
        _CUST.format("inner") + _VIA_CUST + _REG + "cust.region_id == reg.id\n",
        ("orders.amount",),
        ("amt = orders.amount", "top = sum(reg.id)"),
        "",
    ),
    "chain_partly_proven_last": (
        "orders",
        _CUST.format("inner") + _VIA_CUST + _REG + _VIA_REG,
        ("orders.amount",),
        ("amt = orders.amount", "n = count(reg.id)"),
        "orders:proven = unique(customer_id)",
    ),
    "chain_partly_proven_first": (
        "orders",
        _CUST.format("inner") + _VIA_CUST + _REG + _VIA_REG,
        ("reg.name",),
        ("rname = reg.name", "top = sum(orders.amount)"),
        "customers:proven = unique(id)",
    ),
    "chain_left_first": (
        "orders",
        _CUST.format("left") + _VIA_CUST + _REG + _VIA_REG,
        ("reg.name",),
        ("rname = reg.name", "top = sum(orders.amount)"),
        "",
    ),
    "self_from": (
        "emps",
        _SELF,
        ("boss.name",),
        ("bname = boss.name", "top = sum(emps.id)"),
        "",
    ),
    "self_target": (
        "emps",
        _SELF,
        ("emps.name",),
        ("ename = emps.name", "top = sum(boss.id)"),
        "",
    ),
    "two_aggregates": (
        "orders",
        _CUST.format("inner") + _VIA_CUST,
        ("cust.name",),
        ("cname = cust.name", "top = sum(orders.amount)", "most = sum(cust.id)"),
        "",
    ),
    # An `any` filter repeats nothing and its binder is never named.
    "semi_then_via": (
        "orders",
        "    let sr = regions\n"
        "    where any(orders.amount == sr.id for sr in sr)\n"
        + _CUST.format("inner")
        + _VIA_CUST,
        ("cust.name",),
        ("cname = cust.name", "top = sum(orders.amount)"),
        "",
    ),
    **{
        f"{name}_{side}": (
            "orders",
            _CUST.format("inner") + f"{relationship}(orders, cust)\n",
            groups,
            outputs,
            "",
        )
        for name, relationship in (
            ("repeated_equality", "order_customer_dup"),
            ("repeated_field", "order_customer_twice"),
        )
        for side, (groups, outputs) in (("from", _FROM_SIDE), ("target", _TARGET_SIDE))
    },
    # Both aliases retain independent occurrences of the same producer.
    "two_joins_same_producer": (
        "orders",
        "".join(
            f"    let {name} = customers\n    inner join {name} on order_customer(orders, {name})\n"
            for name in ("c1", "c2")
        ),
        ("orders.amount",),
        ("amt = orders.amount", "top = sum(orders.amount)"),
        "",
    ),
}


def _fanout_source(
    case: tuple[str, str, tuple[str, ...], tuple[str, ...], str],
    declarations: tuple[str, ...] = (),
    groups: tuple[str, ...] = (),
) -> str:
    base, joins, case_groups, outputs, extra = case
    declared = tuple(filter(None, (extra, *declarations)))
    shapes = "".join(
        f"shape {shape}:\n    id: Int\n    uid: Int\n"
        + "".join(f"    {item}\n" for item in fields)
        + "".join(
            f"    {line.split(':', 1)[1]}\n"
            for line in dict.fromkeys(declared)
            if line.split(":", 1)[0] == relation
        )
        + f'source {relation}: {shape} = postgres.table("{relation}")\n'
        for relation, (shape, fields) in _FANOUT_SHAPES.items()
    )
    relationships = "".join(
        f"relationship {name}({left}: {_FANOUT_SHAPES[left_relation][0]}, {right}: {_FANOUT_SHAPES[right_relation][0]}):\n"
        f"    {_FANOUT_CONDITIONS[name]}\n"
        for name, left, left_relation, right, right_relation in _FANOUT_RELATIONSHIPS
        if name not in _FANOUT_REPEATED or f"{name}(" in joins
    )
    return (
        shapes
        + relationships
        + f"query q:\n    from {base}\n{joins}    group by:\n"
        + "".join(f"        {group}\n" for group in (*case_groups, *groups))
        + "    select:\n"
        + "".join(f"        {output}\n" for output in outputs)
    )


def _fanout_check(
    tmp_path: Path, name: str, source: str | dict[str, str]
) -> list[tuple[str, str]]:
    root = tmp_path / name
    root.mkdir()
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    for path, text in (
        {"main.pietto": source} if isinstance(source, str) else source
    ).items():
        (root / path).write_text(text, encoding="utf-8")
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(root))
    )
    return [(d.code, d.message) for d in completed.diagnostics]


@pytest.mark.parametrize("name", _FANOUT_CASES)
def test_every_current_fanout_group_remedy_applied_alone_clears_the_refusal(
    tmp_path: Path, name: str
) -> None:
    """Current typed/ordinary ON, CROSS, chains and repeated uses retain real remedies."""
    case = _FANOUT_CASES[name]
    ((code, message),) = _fanout_check(tmp_path, "refused", _fanout_source(case))
    assert code == "PIE-S2333"
    assert message.startswith(
        f"{_UNAVAILABLE}q (an aggregate may read rows repeated by JOIN "
    )
    assert "declare a unique key" not in message
    # The remedy names the inputs whose unique keys close the refusal; grouping
    # by those keys proves the names here without changing the ON.
    grouped = re.search(
        r"match (?:a unique key|unique keys) of (.+) in `on`",
        message,
    )
    assert grouped is not None
    names = re.split(r", | and ", grouped.group(1))
    assert names and len(names) == len(set(names))
    declarations = tuple(
        f"{_FANOUT_BINDINGS[item]}:group_key = unique(uid)" for item in names
    )
    groups = tuple(f"{item}.uid" for item in names)
    assert (
        _fanout_check(tmp_path, "group", _fanout_source(case, declarations, groups))
        == []
    )


_DECLARABLE_HEADER = (
    "shape Customer:\n"
    "    id: Int\n"
    "    uid: Int\n"
    "    code: Int\n"
    "    name: Text\n"
    "shape Order:\n"
    "    id: Int\n"
    "    uid: Int\n"
    "    customer_id: Int\n"
    "    amount: Int\n"
    'source customers: Customer = postgres.table("customers")\n'
    'source customers_b: Customer = postgres.table("customers_b")\n'
    'source orders: Order = postgres.table("orders")\n'
)


def _endpoint(kind: str, groups: str, aggregate: str) -> str:
    return (
        f"{kind} bc:\n    from customers\n    select:\n        id = code\n        name\n"
        "query q:\n    from orders\n    let j0 = bc\n"
        "    inner join j0 on orders.customer_id == j0.id\n"
        f"    group by:\n        {groups}\n    select:\n        g = {groups}\n        top = sum({aggregate})\n"
    )


def test_fanout_remedies_never_name_an_undeclarable_input(tmp_path: Path) -> None:
    """A UNION input, a query or table relationship endpoint, and an import
    alias: the clause never asks for a key that cannot be declared or for a
    group key that cannot exist, and each remedy it does offer clears it."""

    union = (
        "query su:\n"
        "    union all:\n"
        "        from customers\n"
        "        from customers_b\n"
        "query q:\n"
        "    from orders\n"
        "    let s = su\n"
        "    inner join s on orders.customer_id == s.id\n"
        "    group by:\n"
        "        s.name\n"
        "    select:\n"
        "        n = s.name\n"
        "        top = sum(orders.amount)\n"
    )
    bare = f"{_UNAVAILABLE}q (an aggregate may read rows repeated by JOIN "
    for name, body, message in (
        ("union", union, f"{bare}s)"),
        ("query", _endpoint("query", "j0.name", "orders.amount"), f"{bare}j0)"),
        ("table", _endpoint("table", "j0.name", "orders.amount"), f"{bare}j0)"),
    ):
        assert _fanout_check(tmp_path, name, _DECLARABLE_HEADER + body) == [
            ("PIE-S2333", message)
        ]

    target = _endpoint("query", "orders.amount", "j0.id")
    assert _fanout_check(tmp_path, "target", _DECLARABLE_HEADER + target) == [
        (
            "PIE-S2333",
            f"{bare}j0; match a unique key of orders in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)",
        )
    ]
    with_order = _DECLARABLE_HEADER.replace(
        "    amount: Int\n",
        "    amount: Int\n    group_key = unique(uid)\n",
        1,
    )
    fixed = with_order + target.replace(
        "        orders.amount\n    select",
        "        orders.amount\n        orders.uid\n    select",
    )
    assert _fanout_check(tmp_path, "target_group", fixed) == []

    module = (
        "shape Customer:\n    id: Int\n    uid: Int\n    name: Text\n{}"
        'source customers: Customer = postgres.table("customers")\nexport source customers\n'
    )
    main = (
        'from "a.pietto" import source customers as cs\n'
        "shape Order:\n    id: Int\n    customer_id: Int\n    amount: Int\n"
        'source orders: Order = postgres.table("orders")\n'
        "query q:\n    from orders\n    let cust = cs\n"
        "    inner join cust on orders.customer_id == cust.id\n"
        "    group by:\n        cust.name\n{}    select:\n        n = cust.name\n        top = sum(orders.amount)\n"
    )
    assert _fanout_check(
        tmp_path,
        "import",
        {"a.pietto": module.format(""), "main.pietto": main.format("")},
    ) == [
        (
            "PIE-S2333",
            f"{bare}cust; match a unique key of cust in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)",
        )
    ]
    files = {
        "a.pietto": module.format("    group_key = unique(uid)\n"),
        "main.pietto": main.format("        cust.uid\n"),
    }
    assert _fanout_check(tmp_path, "import_group", files) == []


_NULLING_HEADER = """shape Order:
    id: Int
    customer_id: Int | None
    amount: Int
    rush: Bool
    order_key = unique(id)
shape Customer:
    id: Int
    region_id: Int | None
    vip: Bool
    customer_key = unique(id)
shape Region:
    id: Int
    region_key = unique(id)
shape Payment:
    id: Int
    order_id: Int
    payment_key = unique(id)
source orders: Order = postgres.table("orders")
source customers: Customer = postgres.table("customers")
source regions: Region = postgres.table("regions")
source payments: Payment = postgres.table("payments")
relationship order_customer(orders: Order, customers: Customer):
    orders.customer_id == customers.id
relationship customer_region(customers: Customer, regions: Region):
    customers.region_id == regions.id
relationship payment_order(payments: Payment, orders: Order):
    payments.order_id == orders.id
"""
_RIGHT_C = "    from orders\n    let c = customers\n    right join c on order_customer(orders, c)\n"
_CROSS_R = "    let r = regions\n    cross join r\n"
_BY_ORDER = "    group by orders.id\n    select:\n        oid = orders.id\n"
_BY_PAYMENT = "    group by payments.id\n    select:\n        pid = payments.id\n"
_RIGHT_O = "    from payments\n    let o = orders\n    right join o on payment_order(payments, o)\n"


# Refused shapes (0.1.4 accepted them) with the JOINs and the group-key binding
# their clause names, then admitted shapes whose aggregate never reads a row
# that matches no order, or reads only such rows that a later JOIN's row pins.
_NULLING_CASES = {
    "right_then_left": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    left join r on customer_region(c, r)\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        ("JOIN c and JOIN r", "c"),
    ),
    "right_then_cross": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        ("JOIN c", "c"),
    ),
    "full_then_cross": (
        "    from orders\n"
        "    let c = customers\n"
        "    full join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        ("JOIN c", "c"),
    ),
    "or_reads_both_sides": (
        "    from customers\n"
        "    let r = regions\n"
        "    right join r on customer_region(customers, r)\n"
        "    let w = orders\n"
        "    cross join w\n"
        "    select:\n"
        "        n = count(customers.vip or w.rush)\n",
        ("JOIN r", "r"),
    ),
    "or_true": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    select:\n"
        "        n = count(orders.rush or True)\n",
        ("JOIN c", "c"),
    ),
    "where_or": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where orders.amount > 0 or c.vip\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        ("JOIN c", "c"),
    ),
    "where_not_not": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where not (not (orders.id is None))\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        ("JOIN c", "c"),
    ),
    "where_not_in_empty": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where orders.id not in ()\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        ("JOIN c", "c"),
    ),
    "where_not_of_in_empty": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where not (orders.id in ())\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        ("JOIN c", "c"),
    ),
    "where_in_empty_is_false": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where (orders.id in ()) == False\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        ("JOIN c", "c"),
    ),
    "where_not_in_empty_and": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where orders.id not in () and r.id > 0\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        ("JOIN c", "c"),
    ),
    "on_not_in_empty": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    inner join r on orders.id not in ()\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        ("JOIN c", "c"),
    ),
    "let_not_in_empty": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "\n"
        "    let keep = orders.id not in ()\n"
        "    where keep\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        ("JOIN c", "c"),
    ),
    "full_where_not_in_empty": (
        "    from orders\n"
        "    let c = customers\n"
        "    full join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where orders.amount not in ()\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        ("JOIN c", "c"),
    ),
    "anti_keeps_unmatched": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let p = payments\n"
        "    where not any(p.order_id == orders.id for p in p)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        ("JOIN c", "c"),
    ),
    # MAX depends only on the set of values it reads, so reading the rows
    # that match no order repeats no value: these are admitted.
    "conditional_else_literal": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "\n"
        "    let v = orders.amount if orders.rush else 0\n"
        "    select:\n"
        "        top = max(v)\n",
        None,
    ),
    "conditional_on_not_in_empty": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "\n"
        "    let v = 0 if orders.id not in () else orders.amount\n"
        "    select:\n"
        "        top = max(v)\n",
        None,
    ),
    "many_to_one_from_the_right": (
        "    from payments\n"
        "    let o = orders\n"
        "    right join o on payment_order(payments, o)\n"
        "    let c2 = customers\n"
        "    left join c2 on order_customer(o, c2)\n"
        "    group by payments.id\n"
        "    select:\n"
        "        pid = payments.id\n"
        "        n = count(c2.id)\n",
        ("JOIN o and JOIN c2", "o"),
    ),
    "on_or_from_the_right": (
        "    from payments\n"
        "    let o = orders\n"
        "    right join o on payment_order(payments, o)\n"
        "    let p2 = payments\n"
        "    left join p2 on p2.order_id == o.id or p2.id > 0\n"
        "    group by payments.id\n"
        "    select:\n"
        "        pid = payments.id\n"
        "        n = count(p2.id)\n",
        ("JOIN o and JOIN p2", "o"),
    ),
    "same_source_semi_removes_orphans": (
        "    from payments\n"
        "    let o = orders\n"
        "    right join o on payment_order(payments, o)\n"
        "    let p2 = payments\n"
        "    where any(payment_order(p2, o) for p2 in p2)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    group by payments.id\n"
        "    select:\n"
        "        pid = payments.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "same_source_full_semi_removes_orphans": (
        "    from payments\n"
        "    let o = orders\n"
        "    full join o on payment_order(payments, o)\n"
        "    let p2 = payments\n"
        "    where any(payment_order(p2, o) for p2 in p2)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    group by payments.id\n"
        "    select:\n"
        "        pid = payments.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "same_source_later_on_still_removes_orphans": (
        "    from payments\n"
        "    let o = orders\n"
        "    right join o on payment_order(payments, o)\n"
        "    let p2 = payments\n"
        "    where any(payment_order(p2, o) and p2.id > 0 for p2 in p2)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    group by payments.id\n"
        "    select:\n"
        "        pid = payments.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "same_source_anti_keeps_orphans": (
        "    from payments\n"
        "    let o = orders\n"
        "    right join o on payment_order(payments, o)\n"
        "    let p2 = payments\n"
        "    where not any(payment_order(p2, o) for p2 in p2)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    group by payments.id\n"
        "    select:\n"
        "        pid = payments.id\n"
        "        n = count(r.id)\n",
        ("JOIN o", "o"),
    ),
    "same_source_extra_on_keeps_orphans": (
        "    from payments\n"
        "    let o = orders\n"
        "    right join o on payment_order(payments, o) and o.rush\n"
        "    let p2 = payments\n"
        "    where any(payment_order(p2, o) for p2 in p2)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    group by payments.id\n"
        "    select:\n"
        "        pid = payments.id\n"
        "        n = count(r.id)\n",
        ("JOIN o", "o"),
    ),
    "strict_argument": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    select:\n"
        "        n = count(orders.id)\n",
        None,
    ),
    "full_strict_argument": (
        "    from orders\n"
        "    let c = customers\n"
        "    full join c on order_customer(orders, c)\n"
        "    select:\n"
        "        n = count(orders.amount)\n",
        None,
    ),
    "grouped_by_the_null_extended_key": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(c.id)\n",
        None,
    ),
    "or_of_one_side": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    select:\n"
        "        n = count(orders.rush or orders.rush)\n",
        None,
    ),
    "coalesce_of_two_left_inputs": (
        "    from orders\n"
        "    let p = payments\n"
        "    inner join p on payment_order(p, orders)\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "\n"
        "    let v = coalesce(p.id, orders.amount)\n"
        "    select:\n"
        "        top = max(v)\n",
        None,
    ),
    "let_extremum": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "\n"
        "    let amt = orders.amount * 2\n"
        "    select:\n"
        "        top = max(amt)\n",
        None,
    ),
    "conditional_of_null_branches": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "\n"
        "    let v = orders.amount if orders.rush else orders.amount + 1\n"
        "    select:\n"
        "        top = max(v)\n",
        None,
    ),
    "conditional_else_unmatched": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let p = payments\n"
        "    left join p on payment_order(p, orders)\n"
        "\n"
        "    let v = 1 if orders.rush else p.id\n"
        "    select:\n"
        "        top = max(v)\n",
        None,
    ),
    "conditional_on_in_empty": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "\n"
        "    let v = 0 if orders.id in () else orders.amount\n"
        "    select:\n"
        "        top = max(v)\n",
        None,
    ),
    "inner_from_the_left": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let p = payments\n"
        "    inner join p on payment_order(p, orders)\n"
        "    select:\n"
        "        n = count(p.id)\n",
        None,
    ),
    "left_from_the_left": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let p = payments\n"
        "    left join p on payment_order(p, orders)\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(p.id)\n",
        None,
    ),
    "full_from_the_left": (
        "    from orders\n"
        "    let c = customers\n"
        "    full join c on order_customer(orders, c)\n"
        "    let p = payments\n"
        "    full join p on payment_order(p, orders)\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(p.id)\n",
        None,
    ),
    "inner_on_from_the_left": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let p = payments\n"
        "    inner join p on p.order_id == orders.id\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(p.id)\n",
        None,
    ),
    "right_on_the_left": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let p = payments\n"
        "    right join p on p.order_id == orders.id\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    group by orders.id, p.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        pid = p.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "semi_removes_unmatched": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let p = payments\n"
        "    where any(payment_order(p, orders) for p in p)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "where_removes_unmatched": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where orders.id is not None\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "where_not_is_null": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where not (orders.id is None)\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "where_not_or": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where not (orders.id is None or c.region_id is None)\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "where_in": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where orders.id in (1, 2)\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "where_between": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where 1 <= orders.amount <= 10\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "where_in_empty": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where orders.id in ()\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "where_not_of_not_in_empty": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "    where not (orders.id not in ())\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "on_in_empty": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    inner join r on orders.id in ()\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "where_let_condition": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let r = regions\n"
        "    cross join r\n"
        "\n"
        "    let known = orders.id is not None\n"
        "    where known\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(r.id)\n",
        None,
    ),
    "left_from_the_right": (
        "    from orders\n"
        "    let c = customers\n"
        "    right join c on order_customer(orders, c)\n"
        "    let o2 = orders\n"
        "    left join o2 on order_customer(o2, c)\n"
        "    group by orders.id\n"
        "    select:\n"
        "        oid = orders.id\n"
        "        n = count(o2.id)\n",
        None,
    ),
    "on_key_from_the_right": (
        "    from payments\n"
        "    let o = orders\n"
        "    right join o on payment_order(payments, o)\n"
        "    let p2 = payments\n"
        "    left join p2 on p2.order_id == o.id\n"
        "    group by payments.id\n"
        "    select:\n"
        "        pid = payments.id\n"
        "        n = count(p2.id)\n",
        None,
    ),
}


def test_a_null_extended_join_side_proves_nothing_the_aggregate_may_read(
    tmp_path: Path,
) -> None:
    """A RIGHT or FULL JOIN keeps each right row that matches no left row beside
    a left side NULL-extended in every input, so with NULL as a value its
    at-most-one match proves nothing there: a group key of the NULL-extended
    side or an argument that is not NULL on such a row (`or` over both sides or
    with a literal, WHERE with `or` or `not (not ...)`, `not any`, a later JOIN
    that may match such a row more than once) no longer hides a repeated row,
    and the refusal names the rows the JOIN keeps without a match; MAX over a
    conditional whose else branch is a literal reads such rows but needs no
    proof, as it depends only on the values it reads; nor does an empty list, which
    is never NULL: `not in ()` is TRUE there in a WHERE or ON (also through
    `not`, `and`, `== False` or a LET) and as a condition. The match still
    proves an aggregate that never reads such a row: its argument is NULL when
    the left side is (`or` of one side, `coalesce` of two left inputs, a LET,
    a conditional with NULL branches or whose condition, such as `in ()`, is
    never TRUE), WHERE is never TRUE there (`is not None`, `not (... is None)`,
    `in`, `between`, `in ()`, a LET condition), or a later JOIN or `any` drops
    it (INNER, `any`, RIGHT) or NULL-extends what it reads (LEFT, FULL). It also
    proves one that reads only such rows holding a row of a later JOIN whose
    relationship or `on` equality matches a key of the right input."""

    source = _NULLING_HEADER + "".join(
        f"query {name}:\n{body}" for name, (body, _) in _NULLING_CASES.items()
    )
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(source, encoding="utf-8")
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(tmp_path))
    )
    lines = source.splitlines()
    actual = [
        (d.code, d.message, d.location.line, d.location.column)
        for d in completed.diagnostics
    ]
    expected = [
        (
            "PIE-S2333",
            f"{_UNAVAILABLE}{name} (an aggregate may read rows repeated by "
            f"{refusal[0]}; read no row that JOIN {refusal[1]} keeps without a "
            "match, use `any(...)` for an "
            "input that only filters rows, or aggregate in a separate query first)",
            lines.index(f"query {name}:") + 1,
            1,
        )
        for name, (_, refusal) in _NULLING_CASES.items()
        if refusal is not None
    ]

    if actual != expected:
        pytest.fail(
            "Complete null-extension diagnostic vectors:\n"
            + json.dumps({"expected": expected, "actual": actual}, indent=2),
            pytrace=False,
        )


_CROSS_BY_ORDER = (
    "    from orders\n"
    "    let c = customers\n"
    "    right join c on order_customer(orders, c)\n"
    "    let r = regions\n"
    "    {join}\n"
    "{where}"
    "    group by orders.id\n"
    "    select:\n"
    "        oid = orders.id\n"
    "        {aggregate}\n"
)


def _value_case(where=None, *, join="cross join r", aggregate="n = count(r.id)"):
    return _CROSS_BY_ORDER.format(
        join=join,
        where="" if where is None else f"    where {where}\n",
        aggregate=aggregate,
    )


# Each value proof (a field that is never None where it is read, a constant
# through `in ()`, `coalesce`, a conditional or `nullif`, contradictory bounds,
# a customer key held to one value) is admitted. 0.1.4 admitted the first ten
# and emitted VERIFIED SQL. Each neighbour that repeats leaves rows of two
# customers that match no order readable, and the CROSS JOIN repeats them, so
# such customers count each region twice. A conservative one reads no repeated
# row only through a correlation the laws do not use: a key range that admits
# a single Int, a FULL JOIN's unmatched customers (never None there), or a
# WHERE that keeps only rows whose argument is None.
_ADMITTED, _REPEATS, _CONSERVATIVE = "admitted", "repeats", "conservative"
_VALUE_PROOF_CASES = {
    "cross_field_is_none": (_value_case("r.id is None"), _ADMITTED),
    "preserved_field_is_none": (_value_case("c.id is None"), _ADMITTED),
    "or_with_a_vacuous_test": (
        _value_case("orders.id is not None or r.id is None"),
        _ADMITTED,
    ),
    "and_with_a_vacuous_test": (_value_case("r.id is None and c.vip"), _ADMITTED),
    "not_of_never_none": (_value_case("not (r.id is not None)"), _ADMITTED),
    "on_target_is_none": (_value_case(join="inner join r on r.id is None"), _ADMITTED),
    "or_null_extended_comparison": (
        _value_case("orders.amount > 0 or r.id is None"),
        _ADMITTED,
    ),
    "on_or_with_a_vacuous_test": (
        _value_case(join="inner join r on orders.id == r.id or r.id is None"),
        _ADMITTED,
    ),
    "contradictory_bounds": (_value_case("c.id > 5 and c.id < 3"), _ADMITTED),
    "bool_or_vacuous_test": (_value_case("orders.rush or c.id is None"), _ADMITTED),
    "conditional_constant": (
        _value_case("(orders.amount if orders.rush else 0) > 0"),
        _ADMITTED,
    ),
    "conditional_of_constants": (
        _value_case("(1 if orders.rush else 0) > 0"),
        _ADMITTED,
    ),
    "in_empty_is_true": (_value_case("(orders.id in ()) == True"), _ADMITTED),
    "coalesce_of_in_empty": (
        _value_case("coalesce(orders.id in (), False)"),
        _ADMITTED,
    ),
    "nullif_of_one_field": (
        _value_case(aggregate="low = min(lv)").replace(
            "    group by", "    let lv = nullif(r.id, r.id)\n    group by"
        ),
        _ADMITTED,
    ),
    "conjunct_never_none": (
        _value_case("(c.region_id > 0) and (r.id is None)"),
        _ADMITTED,
    ),
    "key_equals_a_constant": (_value_case("c.id == 3"), _ADMITTED),
    "key_in_one_value": (_value_case("c.id in (3)"), _ADMITTED),
    "equal_bounds": (_value_case("c.id >= 3 and c.id <= 3"), _ADMITTED),
    "preserved_field_is_not_none": (_value_case("c.id is not None"), _REPEATS),
    "no_where": (_value_case(), _REPEATS),
    "bounds_of_two_ids": (_value_case("c.id > 2 and c.id < 5"), _REPEATS),
    "or_of_contradictory_bounds": (_value_case("c.id > 5 or c.id < 3"), _REPEATS),
    "in_empty_is_false": (_value_case("(orders.id in ()) == False"), _REPEATS),
    "coalesce_of_not_in_empty": (
        _value_case("coalesce(orders.id not in (), False)"),
        _REPEATS,
    ),
    "conditional_reaching_a_true_constant": (
        _value_case("(orders.amount if orders.rush else 1) > 0"),
        _REPEATS,
    ),
    "vacuous_test_or_preserved_field": (_value_case("r.id is None or c.vip"), _REPEATS),
    "non_key_field_equals_a_constant": (_value_case("c.region_id == 3"), _REPEATS),
    "key_in_two_values": (_value_case("c.id in (3, 4)"), _REPEATS),
    "cross_target_key_equals_a_constant": (_value_case("r.id == 1"), _REPEATS),
    "bounds_of_one_id": (_value_case("c.id > 3 and c.id < 5"), _CONSERVATIVE),
    "full_target_is_none": (
        _value_case("c.id is None").replace("right join c", "full join c"),
        _CONSERVATIVE,
    ),
    "left_target_is_none": (
        _value_case("r.id is None", join="left join r on customer_region(c, r)"),
        _CONSERVATIVE,
    ),
}


def test_a_value_that_excludes_unmatched_rows_restores_the_match_proof(
    tmp_path: Path,
) -> None:
    """D-11: the RIGHT JOIN's left side again determines its right input when
    the aggregate reads no row that matches no order through values alone: a
    field that its input declares never None and no JOIN may NULL-extend is
    never None (CROSS and INNER targets, a RIGHT JOIN's preserved side), a
    comparison or `== True` of constants, `in ()`, `coalesce`, a conditional
    whose condition is decided there and `nullif` of one field are constants,
    and `and` of comparisons that no value satisfies together is never TRUE;
    a WHERE that holds a key of the customers to one value reads such rows of
    one customer at most. Satisfiable or `or`-ed bounds, a TRUE constant, a
    test that the preserved side passes and a value held for a field other
    than a customer key still read such rows of two customers, which the CROSS
    JOIN repeats; the conservative neighbours stay refused too."""

    cases = _VALUE_PROOF_CASES
    source = _NULLING_HEADER + "".join(
        f"query {name}:\n{body}" for name, (body, _) in cases.items()
    )
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(source, encoding="utf-8")
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(tmp_path))
    )
    lines = source.splitlines()
    actual = [
        (d.code, d.message, d.location.line, d.location.column)
        for d in completed.diagnostics
    ]
    expected = [
        (
            "PIE-S2333",
            f"{_UNAVAILABLE}{name} (an aggregate may read rows repeated by "
            f"{'JOIN c and JOIN r' if 'left join r' in body else 'JOIN c'}; "
            "read no row that JOIN c keeps without a match, use `any(...)` for an "
            "input that only filters rows, or aggregate in a separate query first)",
            lines.index(f"query {name}:") + 1,
            1,
        )
        for name, (body, status) in cases.items()
        if status != _ADMITTED
    ]
    if actual != expected:
        pytest.fail(
            "Complete value-proof diagnostic vectors:\n"
            + json.dumps({"expected": expected, "actual": actual}, indent=2),
            pytrace=False,
        )


def test_repeated_self_bindings_keep_argument_occurrences_and_factors_distinct(
    built: _Built,
) -> None:
    result = _result(built, "repeated_self")
    assert type(result) is aggregation.ProjectConcreteJoinedAggregation
    child, parent = result.aggregates
    assert child.field_dependencies[0].field_semantics is not (
        parent.field_dependencies[0].field_semantics
    )
    assert child.field_dependencies[0].field_semantics.introduction_use is not (
        parent.field_dependencies[0].field_semantics.introduction_use
    )
    child_link, parent_link = result.grain_linkages
    assert child_link.argument_factors != parent_link.argument_factors
    assert child_link.group_protection_factors == (parent_link.group_protection_factors)
    assert (
        child_link.closure.factors
        == parent_link.closure.factors
        == (child_link.final_grain.active)
    )
    assert result.pair_linkages[0].structural is (
        multifact.ProjectMultiFactStructuralAlignment.EXACTLY_ALIGNED
    )


def test_independent_fact_branches_retain_ambiguous_winner_free_chasm_evidence(
    built: _Built,
) -> None:
    result = _result(built, "ambiguous_chasm")
    assert type(result) is aggregation.ProjectNonConcreteJoinedAggregation
    assert result.reason is (
        aggregation.ProjectJoinedAggregationNonConcreteReason.AGGREGATE_ALGEBRA_REQUIRED
    )
    assert len(result.grain_linkages) == 2
    assert all(
        linkage.final_comparison.status
        is relational.ProjectIRGrainComparisonStatus.RIGHT_FINER
        for linkage in result.grain_linkages
    )
    pair = result.pair_linkages[0]
    assert pair.grain_comparison.status is (
        relational.ProjectIRGrainComparisonStatus.INCOMPARABLE
    )
    assert pair.common_grain.status is multifact.ProjectCommonGrainStatus.AMBIGUOUS
    assert len(pair.common_grain.common_candidates) >= len(pair.chasm_candidates) >= 2
    assert pair.chasm_candidates == pair.common_grain.candidates
    assert pair.structural is (
        multifact.ProjectMultiFactStructuralAlignment.REAGGREGATION_REQUIRED
    )
    assert pair.multiplicity_risks == (
        multifact.ProjectMultiFactMultiplicityRisk.FANOUT_RISK,
        multifact.ProjectMultiFactMultiplicityRisk.CROSS_FACT_MULTIPLICATION,
    )
    assert pair.requirements == (
        multifact.ProjectMultiFactRequirement.AGGREGATE_ALGEBRA_REQUIRED,
    )
    assert result.post_aggregate is None
    assert all(
        linkage.aggregate.call is linkage.aggregate.item.expression
        for linkage in result.grain_linkages
    )


def test_satisfying_resolves_exact_group_and_aggregate_outputs_with_sql_truth_law(
    built: _Built,
) -> None:
    result = _result(built, "satisfying_outputs")
    assert type(result) is aggregation.ProjectConcreteJoinedAggregation
    satisfying = result.satisfying
    assert type(satisfying) is aggregation.ProjectJoinedSatisfyingAnalysis
    assert satisfying.status is aggregation.ProjectJoinedSatisfyingStatus.CONCRETE
    assert tuple(
        reference.output.output_name
        for reference in satisfying.references
        if type(reference) is aggregation.ProjectJoinedSatisfyingOutputReference
    ) == ("key", "total")
    assert all(
        any(reference.output is output for output in result.stage_outputs)
        for reference in satisfying.references
        if type(reference) is aggregation.ProjectJoinedSatisfyingOutputReference
    )
    assert tuple(
        (effect.truth, effect.retain_row) for effect in satisfying.retention_effects
    ) == (
        (row_filter.ProjectSQLPredicateTruth.TRUE, True),
        (row_filter.ProjectSQLPredicateTruth.FALSE, False),
        (row_filter.ProjectSQLPredicateTruth.UNKNOWN, False),
    )
    assert row_filter.ProjectSQLPredicateTruth.UNKNOWN != (EffectiveNullability.UNKNOWN)


def test_satisfying_approved_aggregate_let_call_reuses_one_retained_occurrence(
    built: _Built,
) -> None:
    result = _result(built, "satisfying_aggregate_let")
    assert type(result) is aggregation.ProjectConcreteJoinedAggregation
    satisfying = result.satisfying
    assert type(satisfying) is aggregation.ProjectJoinedSatisfyingAnalysis
    aggregate_references = tuple(
        reference
        for reference in satisfying.references
        if type(reference) is aggregation.ProjectJoinedSatisfyingAggregateReference
    )
    assert len(aggregate_references) == 1
    assert aggregate_references[0].aggregate is result.aggregates[0]
    assert aggregate_references[0].expression is not result.aggregates[0].call
    assert aggregate_references[0].aggregate.call is (
        aggregate_references[0].aggregate.item.expression
    )


@pytest.mark.parametrize(
    ("name", "expected_code"),
    (
        ("satisfying_input_field", "PIE-S2325"),
        ("satisfying_unknown_output", "PIE-S2324"),
        ("satisfying_non_bool", "PIE-S2202"),
        ("satisfying_invalid_bool_operands", "PIE-S2105"),
        ("satisfying_cross_family_comparison", "PIE-S2105"),
        ("satisfying_unsupported_output", "PIE-S2326"),
        ("satisfying_unmatched_aggregate", "PIE-S2308"),
        ("global_satisfying", "PIE-S2323"),
    ),
)
def test_satisfying_failures_keep_existing_diagnostics_and_no_namespace(
    built: _Built,
    name: str,
    expected_code: str,
) -> None:
    result = _result(built, name)
    assert type(result) is aggregation.ProjectNonConcreteJoinedAggregation
    assert result.post_aggregate is None
    assert type(result.satisfying) is aggregation.ProjectJoinedSatisfyingAnalysis
    assert result.satisfying.status is (
        aggregation.ProjectJoinedSatisfyingStatus.NON_CONCRETE
    )
    assert expected_code in _error_codes(result)
    assert result.satisfying.retention_effects == ()
    if name == "satisfying_unsupported_output":
        assert "PIE-S2318" in _error_codes(result)
        assert result.reason is (
            aggregation.ProjectJoinedAggregationNonConcreteReason.SELECTED_OUTPUT_NON_CONCRETE
        )
    elif name == "global_satisfying":
        assert result.mode is aggregation.ProjectJoinedAggregationMode.GLOBAL
        assert result.reason is (
            aggregation.ProjectJoinedAggregationNonConcreteReason.SATISFYING_NON_CONCRETE
        )
    elif name == "satisfying_cross_family_comparison":
        line = PROJECT_SOURCE.splitlines().index('        total > "0"') + 1
        assert [
            (
                diagnostic.code,
                diagnostic.message,
                diagnostic.location.line,
                diagnostic.location.column,
            )
            for diagnostic in result.diagnostics
            if diagnostic.severity is Severity.ERROR
        ] == [
            (
                "PIE-S2105",
                "Invalid operands for operator >: expected comparable operands",
                line,
                9,
            )
        ]


def test_satisfying_reports_a_def_argument_that_does_not_fit_once(
    tmp_path: Path,
) -> None:
    """A `satisfying:` predicate that is a not-null def call whose argument
    does not fit is PIE-S2395 at the call; an output whose def argument does
    not fit is PIE-S2395 alone, also where the predicate reads it, as without
    JOIN inputs."""
    header = PROJECT_SOURCE.split("query absent_stage:")[0]
    queries = "".join(
        f"query {name}:\n    from accounts\n    let event = events\n"
        "    inner join event on event.account_id == accounts.id\n"
        f"    group by:\n        {key}\n    select:\n        key = {item}\n"
        f"        top = {top}\n        total = count(event.id)\n"
        f"    having:\n        {predicate}\n"
        for name, key, item, top, predicate in (
            (
                "null_predicate",
                "accounts.id",
                "accounts.id",
                "max(event.metric)",
                "nb(None)",
            ),
            (
                "comparison_predicate",
                "accounts.id",
                "accounts.id",
                "max(event.metric)",
                "nb(total > 0)",
            ),
            (
                "unfit_aggregate",
                "accounts.id",
                "accounts.id",
                "nn(max(event.metric))",
                "total > 0 and top > 0",
            ),
            (
                "unfit_key",
                "event.metric",
                "nn(event.metric)",
                "max(event.id)",
                "total > 0 and key > 0",
            ),
        )
    )
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(
        header
        + "def nb(x: Bool) -> Bool: return x\n"
        + "def nn(x: Int) -> Int: return x\n"
        + queries,
        encoding="utf-8",
    )
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(tmp_path))
    )
    offset = header.count("\n")
    assert [
        (d.code, d.message, d.location.line - offset, d.location.column)
        for d in completed.diagnostics
    ] == [
        (
            "PIE-S2395",
            f"Invalid argument for def {name} at position 1 (x): "
            f"expected {expected}, got {actual}",
            line,
            column,
        )
        for name, expected, actual, line, column in (
            ("nb", "Bool", "null", 14, 9),
            ("nb", "Bool", "Bool of unknown nullability", 26, 9),
            ("nn", "Int", "Int | None", 35, 15),
            ("nn", "Int", "Int | None", 46, 15),
        )
    ]


def test_an_aggregate_reports_its_unfit_def_argument_alone(tmp_path: Path) -> None:
    """A field or `let:` name passed to a def it does not fit is PIE-S2395
    alone as an aggregate argument, grouped or not, as in a single file: it is
    no expression argument (PIE-S2315), as one that fits shows. An expression
    argument written by hand keeps PIE-S2315."""
    header = PROJECT_SOURCE.split("query absent_stage:")[0]
    joined = (
        "    from accounts\n"
        "    let event = events\n"
        "    inner join event on event.account_id == accounts.id\n"
    )
    grouped = "    group by accounts.id\n    select:\n        key = accounts.id\n"
    queries = (
        f"query field:\n{joined}{grouped}        top = max(nn(event.metric))\n"
        f"query global:\n{joined}    select:\n"
        "        total = count(nn(event.metric))\n"
        f"query let_name:\n{joined}    let j = event.metric\n{grouped}"
        "        top = max(nn(j))\n"
        f"query wrong_type:\n{joined}{grouped}        top = max(tn(event.metric))\n"
        f"query fits:\n{joined}{grouped}        top = max(ni(event.metric))\n"
        f"query expression:\n{joined}{grouped}"
        "        top = max(lower(event.metric))\n"
    )
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(
        header
        + "def nn(x: Int) -> Int: return x\n"
        + "def ni(x: Int | None) -> Int | None: return x\n"
        + "def tn(x: Text) -> Text: return x\n"
        + queries,
        encoding="utf-8",
    )
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(tmp_path))
    )
    offset = header.count("\n") + 3
    assert [
        (d.code, d.message, d.location.line - offset, d.location.column)
        for d in completed.diagnostics
    ] == [
        *(
            (
                "PIE-S2395",
                f"Invalid argument for def {name} at position 1 (x): "
                f"expected {expected}, got Int | None",
                line,
                column,
            )
            for name, expected, line, column in (
                ("nn", "Int", 8, 19),
                ("nn", "Int", 14, 23),
                ("nn", "Int", 23, 19),
                ("tn", "Text", 31, 19),
            )
        ),
        (
            "PIE-S2104",
            "Invalid argument type for function lower at position 1: "
            "expected Text, got Int",
            47,
            19,
        ),
        (
            "PIE-S2315",
            "Aggregate function max requires a direct field argument; "
            "expression arguments are not supported yet",
            47,
            15,
        ),
    ]


def test_an_aggregate_keeps_the_s2315_of_an_unfit_def_argument_form(
    tmp_path: Path,
) -> None:
    """An aggregate argument passed to a def it does not fit adds PIE-S2315
    beside its PIE-S2395 only in a form the aggregate accepts for no
    argument type, as in a single file: not for `event.metric + 1` in
    `count` (before: PIE-S2315 too), but for a `let:` value the aggregate
    reads as `upper(event.label)` or a constant (before: PIE-S2395 alone),
    as the same forms are without the def. An expression that reads a
    `let:` name is read as its value, so `count(nn(j + 1))` with
    `j = event.metric` is PIE-S2395 alone, as `plus` is (PL.48 (1); before:
    PIE-S2315 too)."""
    header = PROJECT_SOURCE.split("query absent_stage:")[0]
    joined = (
        "    from accounts\n"
        "    let event = events\n"
        "    inner join event on event.account_id == accounts.id\n"
    )
    grouped = "    group by accounts.id\n    select:\n        key = accounts.id\n"
    queries = (
        f"query plus:\n{joined}{grouped}        c = count(nn(event.metric + 1))\n"
        f"query let_upper:\n{joined}    let j = upper(event.label)\n"
        f"{grouped}        c = count(nn(j))\n"
        f"query let_constant:\n{joined}    let j = 1.5\n{grouped}"
        "        s = sum(nn(j))\n"
        f"query let_read:\n{joined}    let j = event.metric\n{grouped}"
        "        c = count(nn(j + 1))\n"
    )
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(
        header + "def nn(x: Int) -> Int: return x\n" + queries,
        encoding="utf-8",
    )
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(tmp_path))
    )
    offset = header.count("\n") + 1

    def mismatch(line: int, column: int, actual: str) -> tuple[str, str, int, int]:
        return (
            "PIE-S2395",
            "Invalid argument for def nn at position 1 (x): "
            f"expected Int, got {actual}",
            line,
            column,
        )

    def expression_argument(name: str, line: int) -> tuple[str, str, int, int]:
        return (
            "PIE-S2315",
            f"Aggregate function {name} requires a direct field argument; "
            "expression arguments are not supported yet",
            line,
            13,
        )

    assert [
        (d.code, d.message, d.location.line - offset, d.location.column)
        for d in completed.diagnostics
    ] == [
        mismatch(8, 19, "Int of unknown nullability"),
        mismatch(17, 19, "Text"),
        expression_argument("count", 17),
        mismatch(26, 17, "Float"),
        expression_argument("sum", 26),
        mismatch(35, 19, "Int of unknown nullability"),
    ]


def test_an_aggregate_argument_part_that_does_not_fit_its_def_is_unknown(
    tmp_path: Path,
) -> None:
    """A def argument that does not fit and is only a part of an aggregate's
    argument is unknown to the aggregate as a whole one is, as in a single
    file: PIE-S2395 alone where the aggregate accepts the argument's form
    (`count(nn(event.metric) + 1)`; before: PIE-S2315 too), and both where it
    accepts the form for no argument type (`max(nn(event.metric) + 1)`)."""
    header = PROJECT_SOURCE.split("query absent_stage:")[0]
    joined = (
        "    from accounts\n"
        "    let event = events\n"
        "    inner join event on event.account_id == accounts.id\n"
    )
    grouped = "    group by accounts.id\n    select:\n        key = accounts.id\n"
    queries = (
        f"query part:\n{joined}{grouped}        c = count(nn(event.metric) + 1)\n"
        f"query extremum:\n{joined}{grouped}        m = max(nn(event.metric) + 1)\n"
    )
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(
        header + "def nn(x: Int) -> Int: return x\n" + queries,
        encoding="utf-8",
    )
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(tmp_path))
    )
    offset = header.count("\n") + 1
    mismatch = (
        "Invalid argument for def nn at position 1 (x): expected Int, got Int | None"
    )
    assert [
        (d.code, d.message, d.location.line - offset, d.location.column)
        for d in completed.diagnostics
    ] == [
        ("PIE-S2395", mismatch, 8, 19),
        ("PIE-S2395", mismatch, 16, 17),
        (
            "PIE-S2315",
            "Aggregate function max requires a direct field argument; "
            "expression arguments are not supported yet",
            16,
            13,
        ),
    ]


def test_an_aggregate_argument_that_reads_no_joined_field_is_pie_s2315(
    tmp_path: Path,
) -> None:
    """`string_agg` takes every `Text` argument form, so one that reads no
    JOIN field, written in place or through a `let:` name, over any JOIN,
    grouped or not, is PIE-S2315 at the call, as `count(lower(None))` is
    (before: `check --project` raised `ValueError`, as its occurrence links
    no JOIN side). One that reads a field, and the diagnostic of an order
    key that names no field or of a def that the result does not fit, are
    unchanged."""
    header = PROJECT_SOURCE.split("query absent_stage:")[0]
    header += "def f(x: Int) -> Int: return x\n"
    joined = (
        "    from accounts\n"
        "    let event = events\n"
        "    {} join event on event.account_id == accounts.id\n"
    )
    grouped = "    group by accounts.id\n    select:\n        key = accounts.id\n"
    flat = "    select:\n"
    order = ', ",", order by event.id)'
    calls = (
        ("inner", "", flat, 's = string_agg("x"' + order),
        ("inner", "", grouped, "s = string_agg(lower(None)" + order),
        ("left", '    let j = upper("x")\n', grouped, "s = string_agg(j" + order),
        ("inner", "", grouped, "s = string_agg(lower(event.label)" + order),
        ("inner", "", flat, "n = count(lower(None))"),
        ("inner", "", flat, 's = string_agg("x", ",", order by nosuch)'),
        ("inner", "", flat, 's = f(string_agg("x"' + order + ")"),
    )
    source = header + "".join(
        f"query q{index}:\n{joined.format(kind)}{let}{tail}        {call}\n"
        for index, (kind, let, tail, call) in enumerate(calls)
    )
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(source, encoding="utf-8")
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(tmp_path))
    )
    lines = source.splitlines()

    def line(position: int) -> int:
        return lines.index(f"        {calls[position][3]}") + 1

    def refused(position: int, name: str) -> tuple[str, str, int, int]:
        return (
            "PIE-S2315",
            f"Aggregate function {name} requires a direct field argument; "
            "expression arguments are not supported yet",
            line(position),
            13,
        )

    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in completed.diagnostics
    ] == [
        refused(0, "string_agg"),
        refused(1, "string_agg"),
        refused(2, "string_agg"),
        refused(4, "count"),
        ("PIE-S2102", "Unknown field: nosuch", line(5), 43),
        (
            "PIE-S2395",
            "Invalid argument for def f at position 1 (x): expected Int, "
            "got Text | None",
            line(6),
            13,
        ),
    ]


_OVER_GROUPED_SOURCE = """shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)
source lhs: Row = postgres.table("lhs")
source rhs: Row = postgres.table("rhs")
query per_id:
    from rhs
    group by:
        id
    select:
        id
        n = count()
query over_id:
    from per_id
    select:
        id
        n
"""


@pytest.mark.parametrize("kind", ("inner", "left", "right", "full"))
def test_an_aggregate_over_a_query_over_a_grouped_one_keeps_active_factors(
    tmp_path: Path, kind: str
) -> None:
    """`over_id` reads `per_id`, grouped by a unique key, and keeps the
    dependency of its groups on their source rows, which the JOIN's grain
    keeps inactive: an aggregate's grain passes through them and keeps the
    active factors. So over a JOIN of any kind onto it, grouped by the left
    key, `count(r.n)`, `count()` and `max(r.n)` read the JOIN's full grain
    and need no fan-out proof, as over the same JOIN onto `per_id` (before:
    `check --project` raised `ValueError`). The `on` matches the key of
    `over_id`, which completion materializes (PL.61 (1)), so `count(lhs.id)`
    checks too."""
    aggregates = "        m = count(r.n)\n        c = count()\n        x = max(r.n)\n"
    for name, extra, expected in (
        ("over_id", "", []),
        ("per_id", "", []),
        ("over_id", "        n = count(lhs.id)\n", []),
    ):
        root = tmp_path / f"{name}{len(extra)}"
        root.mkdir()
        (root / "pietto.toml").write_text(
            'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n',
            encoding="utf-8",
        )
        body = (
            f"query result:\n    from lhs\n    let r = {name}\n"
            f"    {kind} join r on r.id == lhs.key\n"
            "    group by lhs.id\n    select:\n        k = lhs.id\n"
        )
        (root / "main.pietto").write_text(
            _OVER_GROUPED_SOURCE + body + aggregates + extra, encoding="utf-8"
        )
        completed = build_project_completed_semantic_result(
            build_empty_project_semantic_result(check_project_parse_only(root))
        )
        assert [d.message for d in completed.diagnostics] == expected, name
        if expected:
            continue
        assert type(completed) is ProjectConcreteCompletedSemanticResult
        (result,) = (
            result
            for tail in completed.effective_outputs.current_tails
            for result in tail.window_set.aggregation_set.results
            if result.input_filter.entry.owner.identity.declared_name == "result"
        )
        assert type(result) is aggregation.ProjectConcreteJoinedAggregation
        assert len(result.grain_linkages) == 3 + bool(extra)
        for linkage in result.grain_linkages:
            assert linkage.contextual_grain.factors == linkage.final_grain.active
            assert linkage.multiplicity_exposures == ()
        # Only over `over_id` do the active groups determine an inactive factor.
        grain = result.grain_linkages[0].final_grain
        active = set(grain.active)
        assert any(
            set(fact.determinants) <= active and not set(fact.dependents) <= active
            for fact in grain.dependencies
        ) is (name == "over_id")


_JOINED_STAGE_SOURCE = """shape Point:
    code: Text
shape T:
    id: Int
    n: Int | None
    home: Point
    t_key = unique(id)
shape O:
    oid: Int
    tid: Int
    o_key = unique(oid)
source src: T = postgres.table("src")
source oth: O = postgres.table("oth")
def bl(x: Bool | None) -> Bool | None: return x
def ni(x: Int | None) -> Int | None: return x
def nn(x: Int) -> Int: return x
"""
_JOINED_STAGE_INPUT = (
    "    from oth\n    let r = src\n    inner join r on r.id == oth.tid\n"
)


def _joined_stage_diagnostics(
    root: Path, queries: str
) -> list[tuple[str, str, int, int]]:
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (root / "main.pietto").write_text(_JOINED_STAGE_SOURCE + queries, encoding="utf-8")
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(root))
    )
    offset = _JOINED_STAGE_SOURCE.count("\n")
    return [
        (d.code, d.message, d.location.line - offset, d.location.column)
        for d in completed.diagnostics
    ]


def test_satisfying_null_literal_is_pie_s2327_and_an_unknown_predicate_fails_closed(
    tmp_path: Path,
) -> None:
    """A null literal compared or combined in a joined `satisfying:` predicate,
    also the argument of a nullable def, is PIE-S2327 at the literal, as in a
    single file; any other predicate of unknown type, here a comparison of a
    shape-typed output, leaves the relation to PIE-S2333. Before, both raised
    ValueError."""
    predicates = (
        "a > 0",
        "None",
        "a == None",
        "None and a > 0",
        "bl(None)",
        "bl(a == None)",
        "ni(None) > 0",
    )
    queries = "".join(
        f"query q{ordinal}:\n{_JOINED_STAGE_INPUT}    group by:\n        oth.oid\n"
        "    select:\n        key = oth.oid\n        a = count(r.n)\n"
        f"    having:\n        {predicate}\n"
        for ordinal, predicate in enumerate(predicates)
    )
    shape_line = len(predicates) * 11 + 1
    queries += (
        f"query shaped:\n{_JOINED_STAGE_INPUT}    group by:\n        oth.oid\n"
        "        r.home\n    select:\n        key = oth.oid\n        h = r.home\n"
        "        a = count(r.n)\n    having:\n        h == h\n"
    )
    assert _joined_stage_diagnostics(tmp_path, queries) == [
        *(
            (
                "PIE-S2327",
                "Unsupported having expression form: null literal",
                ordinal * 11 + 11,
                column,
            )
            for ordinal, column in ((1, 9), (2, 14), (3, 9), (4, 12), (5, 17), (6, 12))
        ),
        (
            "PIE-S2333",
            "Project relation semantic completion is unavailable: shaped",
            shape_line,
            1,
        ),
    ]


def test_a_let_renaming_a_field_selects_that_field_group_key(tmp_path: Path) -> None:
    """A `let:` name that renames a field is that field's group key where it is
    selected, as a computed one is, and a def it is passed to must fit it
    (PIE-S2395); a `let:` name that selects no group key is no unknown field
    (PIE-S2102), and the relation fails closed with PIE-S2333."""
    queries = "".join(
        f"query {name}:\n{_JOINED_STAGE_INPUT}    let g1 = r.n\n"
        f"    let g2 = r.id\n    group by:\n        g1\n    select:\n"
        f"        k = {item}\n        c = count()\n"
        for name, item in (("alias", "g1"), ("unfit", "nn(g1)"), ("other", "g2"))
    )
    assert _joined_stage_diagnostics(tmp_path, queries) == [
        (
            "PIE-S2395",
            "Invalid argument for def nn at position 1 (x): "
            "expected Int, got Int | None",
            21,
            13,
        ),
        (
            "PIE-S2333",
            "Project relation semantic completion is unavailable: other",
            23,
            1,
        ),
    ]


def test_collection_preserves_exact_current_tail_order_and_base_ledger(
    built: _Built,
) -> None:
    entries_before = built.completion.entries
    assert len(built.aggregations) == len(built.filters) and built.aggregations
    for aggregations, filters in zip(built.aggregations, built.filters, strict=True):
        assert aggregations.filter_set is filters
        assert filters.completion is built.completion
        current = filters.current_semantics
        assert current is not None
        owner = current.namespaces.binding_environment.ledger.owner
        expected = tuple(entry for entry in entries_before if entry.owner is owner)
        assert len(expected) == 1
        assert tuple(result.entry for result in filters.results) == expected
        assert len(aggregations.results) == len(filters.results) and filters.results
        assert all(
            result.input_filter is input_filter
            for result, input_filter in zip(
                aggregations.results, filters.results, strict=True
            )
        )
        assert all(
            input_filter.current_semantics is current
            and input_filter.joined_semantics is current
            for input_filter in filters.results
        )
        with pytest.raises(ValueError, match="exact Slice-8 membership"):
            aggregation.build_project_joined_aggregation(
                filters, replace(filters.results[0])
            )
    assert built.completion.entries is entries_before


def test_evidence_carriers_reject_forged_protection_grain_pair_and_output(
    built: _Built,
) -> None:
    absorbed = _result(built, "fanout_absorbed")
    chasm = _result(built, "ambiguous_chasm")
    assert type(absorbed) is aggregation.ProjectConcreteJoinedAggregation
    assert type(chasm) is aggregation.ProjectNonConcreteJoinedAggregation
    with pytest.raises(ValueError, match="proven STRICT key"):
        replace(absorbed.group_protections[0], protected_factors=())
    with pytest.raises(ValueError, match="exact Phase-62 roots"):
        replace(absorbed.grain_linkages[0], argument_factors=())
    with pytest.raises(ValueError, match="replay exact grain evidence"):
        replace(chasm.pair_linkages[0], chasm_candidates=())
    with pytest.raises(ValueError, match="selected occurrence"):
        replace(absorbed.stage_outputs[0], output_name="forged")


def _single_input_errors(body: str) -> tuple[str, ...]:
    parsed = parse_source(
        SINGLE_INPUT_PREFIX + "query comparison:\n" + body,
        path="single-input-aggregation.pietto",
    )
    assert parsed.ast is not None and parsed.diagnostics == ()
    result = analyze(parsed.ast)
    definition = cast(QueryDef, result.model.relation_symbols["comparison"])
    assert definition.name == "comparison"
    return tuple(
        diagnostic.code
        for diagnostic in result.diagnostics
        if diagnostic.severity is Severity.ERROR
    )


@pytest.mark.parametrize(
    ("joined_name", "body", "expected"),
    (
        (
            "grouped_safe",
            "    from rows\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
            "        total = sum(metric)\n",
            (),
        ),
        (
            "global_safe",
            "    from rows\n    select:\n        total = sum(metric)\n",
            (),
        ),
        (
            "duplicate_group_key",
            "    from rows\n"
            "    group by:\n"
            "        account_id\n"
            "        rows.account_id\n"
            "    select:\n"
            "        account_id\n"
            "        total = count()\n",
            ("PIE-S2317",),
        ),
        (
            "non_grouped_projection",
            "    from rows\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
            "        metric\n"
            "        total = count()\n",
            ("PIE-S2318",),
        ),
        (
            "pure_grouping",
            "    from rows\n    group by:\n        id\n    select:\n        id\n",
            ("PIE-S2320",),
        ),
        (
            "wrong_type_only",
            "    from rows\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
            "        total = sum(label)\n",
            ("PIE-S2314",),
        ),
        (
            "satisfying_input_field",
            "    from rows\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        key = id\n"
            "        total = count()\n"
            "    having:\n"
            "        account_id > 0\n",
            ("PIE-S2325",),
        ),
        (
            "global_satisfying",
            "    from rows\n"
            "    select:\n"
            "        total = sum(metric)\n"
            "    having:\n"
            "        total > 0\n",
            ("PIE-S2323",),
        ),
    ),
)
def test_join_free_semantic_decisions_and_diagnostics_remain_compatible(
    built: _Built,
    joined_name: str,
    body: str,
    expected: tuple[str, ...],
) -> None:
    public_errors = _single_input_errors(body)
    joined = _result(built, joined_name)
    assert public_errors == expected
    assert tuple(code for code in _error_codes(joined) if code in expected) == expected
    assert (type(joined) is aggregation.ProjectConcreteJoinedAggregation) is (
        not expected
    )


def test_unknown_join_grain_with_an_aggregate_issue_reports_the_issue(
    tmp_path: Path,
) -> None:
    from _pietto_project_join import _completed

    result = _completed(
        tmp_path,
        "shape Customer:\n"
        "    id: Int\n"
        "    score: Int\n"
        'source customers: Customer = postgres.table("customers")\n'
        "query scores:\n"
        "    from customers\n"
        "    select:\n"
        "        score\n"
        "query q:\n"
        "    from generate_series(1, 5, 1) as gs\n"
        "    let j0 = scores\n"
        "    cross join j0\n"
        "    group by:\n"
        "        j0.score\n"
        "    select:\n"
        "        a1 = min(j0.score)\n"
        "        a2 = max(j0.id)\n",
    )

    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
    ] == [("PIE-S2102", "Unknown field: j0.id", 17, 18)]


@pytest.mark.parametrize("compound", (False, True))
@pytest.mark.parametrize("extra_on", (False, True))
def test_equality_non_null_unique_group_key_protects_its_final_join_rows(
    tmp_path: Path, compound: bool, extra_on: bool
) -> None:
    header = _NULLING_HEADER.replace(
        "    order_key = unique(id)\n",
        "    order_key = unique(id)\n    match_key = unique(customer_id"
        + (", amount" if compound else "")
        + ")\n",
    )
    if compound:
        header = header.replace("amount: Int", "amount: Int | None").replace(
            "orders.customer_id == customers.id\n",
            "orders.customer_id == customers.id and orders.amount == customers.region_id\n",
        )
    body = _RIGHT_C
    if extra_on:
        body = body.replace(
            "on order_customer(orders, c)\n",
            "on order_customer(orders, c) and c.vip\n",
        )
    body += (
        "    let o2 = orders\n    inner join o2 on order_customer(o2, c)\n" + _CROSS_R
    )
    groups = "orders.id"
    if extra_on:
        groups += ", o2.customer_id" + (", o2.amount" if compound else "")
    body += f"    group by {groups}\n    select:\n        n = count(r.id)\n"
    assert _fanout_check(tmp_path, "nonnull", header + "query result:\n" + body) == []
    if extra_on:
        # One unproved component cannot make a nullable composite key strict.
        incomplete = (
            header.replace(
                "orders.customer_id == customers.id and orders.amount == customers.region_id",
                "orders.customer_id == customers.id",
            )
            if compound
            else header.replace(
                "match_key = unique(customer_id)",
                "match_key = unique(customer_id, region)",
            )
        )
        if not compound:
            incomplete = incomplete.replace(
                "    rush: Bool",
                "    region: Int | None\n    rush: Bool",
            )
            body = body.replace("o2.customer_id\n", "o2.customer_id, o2.region\n")
        assert _fanout_check(
            tmp_path, "incomplete", incomplete + "query result:\n" + body
        ) == [
            (
                "PIE-S2333",
                _UNAVAILABLE
                + "result (an aggregate may read rows repeated by JOIN c; match a unique key of o2 in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)",
            )
        ]


@pytest.mark.parametrize("where_first", (False, True))
def test_composed_where_and_let_depth_does_not_stack(
    tmp_path: Path, where_first: bool
) -> None:
    repeated = " and ".join(["orders.amount > 0"] * 300)
    declarations = [
        f"    let w = (orders.id is not None) and {repeated}\n",
        "    let v = r.id\n",
    ]
    if not where_first:
        declarations.reverse()
    body = _RIGHT_C + _CROSS_R + "".join(declarations)
    body += f"    where w and {repeated}\n" + _BY_ORDER + "        n = count(v)\n"
    assert (
        _fanout_check(tmp_path, "depth", _NULLING_HEADER + "query result:\n" + body)
        == []
    )


def test_null_proof_visits_only_demanded_operands_in_order() -> None:
    source = "query q:\n    from input\n    where (a is None) and (b in ()) and (c or c)\n    select x\n"
    program = parse_source(source)
    assert program.ast is not None and not program.diagnostics
    query = next(item for item in program.ast.definitions if isinstance(item, QueryDef))
    assert query.where_clause is not None
    visits = []

    def leaf(expression):
        visits.append(expression.name)
        return frozenset(("null", "value")), None

    values = aggregation.written_values(query.where_clause.expression, leaf)
    # `a is None` reads whether `a` may be None; an empty list never reads
    # its value, and `in ()` is FALSE, so the whole condition is never TRUE.
    assert aggregation.never_true(values)
    assert visits == ["a", "c", "c"]


@pytest.mark.parametrize("filtered", (False, True))
def test_inverse_relationship_requires_the_same_unfiltered_source_domain(
    tmp_path: Path, filtered: bool
) -> None:
    header = _NULLING_HEADER
    if filtered:
        header += "query other:\n    from payments\n    where payments.id > 0\n    select id, order_id\n"
    else:
        header += 'source other: Payment = postgres.table("payments")\n'
    body = (
        "query result:\n"
        "    from other\n"
        "    let o = orders\n"
        "    right join o on other.order_id == o.id\n"
        "    let p = payments\n    where any(payment_order(p, o) for p in p)\n"
        "    let r = regions\n    cross join r\n"
        "    group by other.id\n"
        "    select:\n"
        "        n = count(r.id)\n"
    )
    assert _fanout_check(tmp_path, "domains", header + body) == [
        (
            "PIE-S2333",
            _UNAVAILABLE
            + "result (an aggregate may read rows repeated by JOIN o; read no row that JOIN o keeps without a match, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)",
        )
    ]


def test_later_outer_join_invalidates_equality_non_null_group_key(
    tmp_path: Path,
) -> None:
    header = _NULLING_HEADER.replace(
        "    order_key = unique(id)\n",
        "    order_key = unique(id)\n    match_key = unique(customer_id)\n",
    )
    body = (
        "query result:\n    from orders\n    let c = customers\n"
        "    right join c on order_customer(orders, c) and c.vip\n"
        "    let o2 = orders\n    inner join o2 on order_customer(o2, c)\n"
        "    let c3 = customers\n    right join c3 on order_customer(o2, c3)\n"
        + _CROSS_R
        + "    group by orders.id, o2.customer_id\n    select:\n        n = count(r.id)\n"
    )
    assert _fanout_check(tmp_path, "outer", header + body) == [
        (
            "PIE-S2333",
            _UNAVAILABLE
            + "result (an aggregate may read rows repeated by JOIN c; read no row that JOIN c3 keeps without a match, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)",
        )
    ]


def test_null_argument_does_not_visit_a_where_let(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    original = aggregation._namespace_leaf
    visits = []

    def namespace(*args, **kwargs):
        answer = original(*args, **kwargs)

        def leaf(expression):
            if getattr(expression, "name", None) == "w":
                visits.append(expression)
            return answer(expression)

        return leaf

    monkeypatch.setattr(aggregation, "_namespace_leaf", namespace)
    repeated = " and ".join(["orders.amount > 0"] * 300)
    source = _NULLING_HEADER + "query result:\n" + _RIGHT_C
    source += f"    let w = {repeated}\n    where w\n"
    source += "    select:\n        n = count(orders.id)\n"
    assert _fanout_check(tmp_path, "skipped", source) == []
    assert visits == []


_COMPOSITE_REVERSE_SOURCE = """shape Payment:
    id: Int
    x: Int
    y: Int
    payment_key = unique(id)
shape Order:
    x: Int
    y: Int
    order_key = unique(x, y)
shape Region:
    id: Int
    region_key = unique(id)
source payments: Payment = postgres.table("payments")
source orders: Order = postgres.table("orders")
source regions: Region = postgres.table("regions")
relationship forward_match(payments: Payment, orders: Order):
    payments.x == orders.x and payments.y == orders.y
relationship reverse_match(orders: Order, payments: Payment):
    orders.y == payments.y and orders.x == payments.x
query reordered_reverse:
    from payments
    let o = orders
    right join o on forward_match(payments, o)
    let p2 = payments
    where any(reverse_match(o, p2) for p2 in p2)
    let r = regions
    cross join r
    group by payments.id
    select:
        n = count(r.id)
"""


@pytest.mark.parametrize(
    "variant", ("reordered", "wrong_pairs", "duplicates", "missing_duplicate")
)
def test_inverse_match_compares_complete_paired_equality_multisets(
    tmp_path: Path, variant: str
) -> None:
    source = _COMPOSITE_REVERSE_SOURCE
    if variant == "wrong_pairs":
        source = source.replace(
            "orders.y == payments.y and orders.x == payments.x",
            "orders.y == payments.x and orders.x == payments.y",
        )
    if variant in {"duplicates", "missing_duplicate"}:
        source = source.replace(
            "payments.x == orders.x and payments.y == orders.y",
            "payments.x == orders.x and payments.y == orders.y and payments.x == orders.x",
        )
    if variant == "duplicates":
        source = source.replace(
            "orders.y == payments.y and orders.x == payments.x",
            "orders.x == payments.x and orders.y == payments.y and orders.x == payments.x",
        )
    assert _fanout_check(tmp_path, variant, source) == (
        []
        if variant in {"reordered", "duplicates"}
        else [
            (
                "PIE-S2333",
                _UNAVAILABLE
                + "reordered_reverse (an aggregate may read rows repeated by JOIN o; read no row that JOIN o keeps without a match, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)",
            )
        ]
    )


_UNBOUNDED_NULLABLE_SOURCE = """shape Order:
    id: Int
    order_key = unique(id)
shape Payment:
    id: Int
    order_id: Int
    customer_id: Int | None
    payment_key = unique(id)
    payment_customer = unique(customer_id)
shape Customer:
    id: Int
    customer_key = unique(id)
shape Region:
    id: Int
    region_key = unique(id)
source orders: Order = postgres.table("orders")
source payments: Payment = postgres.table("payments")
source customers: Customer = postgres.table("customers")
source regions: Region = postgres.table("regions")
relationship payment_order(payments: Payment, orders: Order):
    payments.order_id == orders.id
relationship payment_customer(payments: Payment, customers: Customer):
    payments.customer_id == customers.id
query scope_unbounded_right:
    from orders
    let p = payments
    right join p on payment_order(p, orders)
    let c = customers
    inner join c on payment_customer(p, c)
    let r = regions
    cross join r
    group by orders.id, p.customer_id
    select:
        n = count(r.id)
"""


@pytest.mark.parametrize("unrelated_bounded", (False, True))
def test_nullable_holder_key_never_seeds_an_unrelated_unbounded_join(
    tmp_path: Path, unrelated_bounded: bool
) -> None:
    source = _UNBOUNDED_NULLABLE_SOURCE
    if unrelated_bounded:
        source = source.replace(
            "query scope_unbounded_right:",
            "relationship order_region(orders: Order, regions: Region):\n    orders.id == regions.id\nquery scope_unbounded_right:",
        ).replace(
            "    from orders\n    let p = payments\n",
            "    from orders\n    let bounded = regions\n    right join bounded on order_region(orders, bounded)\n    let p = payments\n",
        )
    assert _fanout_check(tmp_path, "scope", source) == [
        (
            "PIE-S2333",
            _UNAVAILABLE
            + "scope_unbounded_right (an aggregate may read rows repeated by JOIN p; match a unique key of c in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)",
        )
    ]


def test_modern_predicate_reverse_proof_uses_whole_accumulated_left_key(
    tmp_path: Path,
) -> None:
    from _pietto_project_join import _completed
    from pietto._project.project_current_joins import (
        ProjectCurrentBinaryJoin,
        current_forward_at_most_one,
    )

    source = """shape Row:
    id: Int
    tenant: Int
    row_key = unique(id, tenant)
shape Many:
    id: Int
source lhs: Row = postgres.table("lhs")
source rhs: Row = postgres.table("rhs")
source events: Many = postgres.table("events")
relationship SameId(a: Row, b: Row):
    a.id == b.id
relationship SameTenant(a: Row, b: Row):
    a.tenant == b.tenant
query result:
    from lhs
    let e = events
    left join e on lhs.id == e.id
    let r = rhs
    left join r on SameId(lhs, r) and SameTenant(lhs, r)
    select:
        id = lhs.id
        matched = r.id
"""
    completed = _completed(tmp_path, source)
    assert completed.ok, completed.diagnostics
    regions = tuple(
        region
        for region in completed.effective_outputs.current_regions
        if region.ledger.owner.identity.declared_name == "result"
    )
    assert len(regions) == 1
    first, second = regions[0].joins
    assert isinstance(first, ProjectCurrentBinaryJoin)
    assert isinstance(second, ProjectCurrentBinaryJoin)
    assert current_forward_at_most_one(second.condition)
    assert any(
        match.binding is second.condition.ledger.bindings[0]
        for match in second.condition.key_matches
    )
    assert first.properties.relational.keys == ()
    assert second.properties.relational.keys == ()


@pytest.mark.parametrize("prior_join", (False, True))
@pytest.mark.parametrize(
    "join", ("cross join r", "inner join r on True", "inner join r on r.id > 0")
)
def test_disconnected_join_fanout_names_the_factor_introduction(
    tmp_path: Path, prior_join: bool, join: str
) -> None:
    body = _RIGHT_C if prior_join else "    from orders\n"
    body += f"    let r = regions\n    {join}\n"
    if prior_join:
        body += "    group by orders.id\n"
    body += "    select:\n        n = count(r.id)\n"
    repeated, remedy = (
        ("c", "read no row that JOIN c keeps without a match")
        if prior_join
        else ("r", "match a unique key of orders in `on`")
    )
    assert _fanout_check(
        tmp_path, "disconnected", _NULLING_HEADER + "query result:\n" + body
    ) == [
        (
            "PIE-S2333",
            _UNAVAILABLE
            + f"result (an aggregate may read rows repeated by JOIN {repeated}; {remedy}, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)",
        )
    ]


@pytest.mark.parametrize(
    "predicate",
    ("orders.id == r.id or c.id == r.id", "c.id == r.id or orders.id == r.id"),
)
def test_join_fanout_retains_every_prior_predicate_binding(
    tmp_path: Path, predicate: str
) -> None:
    body = _RIGHT_C + f"    let r = regions\n    inner join r on {predicate}\n"
    body += "    group by orders.id\n    select:\n        n = count(r.id)\n"
    assert _fanout_check(
        tmp_path, "all_bindings", _NULLING_HEADER + "query result:\n" + body
    ) == [
        (
            "PIE-S2333",
            _UNAVAILABLE
            + "result (an aggregate may read rows repeated by JOIN c and JOIN r; read no row that JOIN c keeps without a match, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)",
        )
    ]


@pytest.mark.parametrize(
    "predicate,joins",
    (
        pytest.param(
            "any(candidate.id == c.id and candidate.id == r.id for candidate in regions) or orders.id == r.id",
            "JOIN c and JOIN r",
            id="any_then_direct",
        ),
        pytest.param(
            "orders.id == r.id or any(candidate.id == c.id and candidate.id == r.id for candidate in regions)",
            "JOIN c and JOIN r",
            id="direct_then_any",
        ),
        pytest.param(
            "any(candidate.id == c.id and candidate.id == r.id for candidate in regions)",
            "JOIN c and JOIN r",
            id="only_any",
        ),
        pytest.param(
            "any(any(inner.id == c.id and inner.id == r.id and inner.id == candidate.id for inner in regions) for candidate in regions) or orders.id == r.id",
            "JOIN c and JOIN r",
            id="nested_outer_capture",
        ),
        pytest.param(
            "any(candidate.id == c.id and candidate.id == r.id for candidate in regions) or any(candidate.id == c.id and candidate.id == r.id for candidate in regions) or orders.id == r.id",
            "JOIN c and JOIN r",
            id="overlapping_captures",
        ),
        pytest.param(
            "any(candidate.id == r.id for candidate in regions) or orders.id == r.id",
            "JOIN c",
            id="target_capture_only",
        ),
        pytest.param(
            "any(c.id == r.id for c in regions) or orders.id == r.id",
            "JOIN c",
            id="local_shadow",
        ),
        pytest.param(
            "any(any(inner.id == c.id and inner.id == r.id for inner in regions) for c in regions) or orders.id == r.id",
            "JOIN c",
            id="nested_local_capture",
        ),
    ),
)
def test_join_fanout_reads_exact_any_outer_captures(
    tmp_path: Path, predicate: str, joins: str
) -> None:
    body = _RIGHT_C + f"    let r = regions\n    inner join r on {predicate}\n"
    body += "    group by orders.id\n    select:\n        n = count(r.id)\n"
    assert _fanout_check(
        tmp_path, "any_capture", _NULLING_HEADER + "query result:\n" + body
    ) == [
        (
            "PIE-S2333",
            _UNAVAILABLE
            + f"result (an aggregate may read rows repeated by {joins}; read no row that JOIN c keeps without a match, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)",
        )
    ]


_REGION_REVENUE = """shape Customer:
    id: Int
    region: Text
    customer_key = unique(id)
shape Order:
    id: Int
    customer_id: Int
    amount: Int
    order_key = unique(id)
source customers: Customer = postgres.table("customers")
source orders: Order = postgres.table("orders")
relationship OrderCustomer(order: Order, customer: Customer):
    order.customer_id == customer.id
query revenue_by_region:
    from orders
    inner join customers on orders.customer_id == customers.id
    group by customers.region
    select region = customers.region, n = count(orders.id), total = sum(orders.amount)
"""


def _single_file_diagnostics(source: str) -> list[Diagnostic]:
    parsed = parse_source(source)
    assert parsed.ast is not None and parsed.diagnostics == ()
    return list(analyze(parsed.ast).diagnostics)


def _single_file_check(source: str) -> list[tuple[str, str, int, int]]:
    return [
        (d.code, d.message, d.location.line, d.location.column)
        for d in _single_file_diagnostics(source)
    ]


# Every PIE-S2381 message ends in the two-level route, after its remedies; a
# project's PIE-S2333 cause names the remedies alone.
_ROUTE = (
    "; two-level route: group a first query by a unique key of each input the "
    "aggregate reads and by every other field that query selects, select an "
    "aggregate such as `count()` in it too, then aggregate in a second query "
    "that reads `from` it"
)


def test_single_file_fanout_remedy_keeps_the_grouping_the_query_asks_for() -> None:
    """Grouping by a customer key would pass but change the result's grain;
    the remedy matches the key in `on` instead."""

    remedy = (
        "An aggregate may read rows repeated by JOIN customers; match a unique "
        "key of customers in `on`, use `any(...)` for "
        "an input that only filters rows, or aggregate in a separate query first"
        + _ROUTE
    )
    unmatched = _REGION_REVENUE.replace(
        "on orders.customer_id == customers.id", "on orders.customer_id >= customers.id"
    )
    assert _single_file_check(unmatched) == [
        ("PIE-S2381", remedy, 18, 43),
        ("PIE-S2381", remedy, 18, 69),
    ]


def test_handwritten_on_key_equality_earns_the_relationship_fanout_proof(
    tmp_path: Path,
) -> None:
    """A hand-written ON equality to a declared unique key proves what the
    relationship call proves, in a single file and in a project, and both
    spellings emit the same SQL."""
    from pietto.ir import build_ir
    from pietto.sql.postgres import emit_postgres_sql

    called = _REGION_REVENUE.replace(
        "on orders.customer_id == customers.id",
        "on OrderCustomer(orders, customers)",
    )
    sql = []
    for name, source in (("handwritten", _REGION_REVENUE), ("called", called)):
        assert _single_file_check(source) == []
        assert _fanout_check(tmp_path, name, source) == []
        parsed = parse_source(source)
        assert parsed.ast is not None
        result = analyze(parsed.ast)
        assert result.script is not None
        lowered = build_ir(result.script, result.model)
        assert lowered.diagnostics == () and lowered.ir is not None
        emitted = emit_postgres_sql(lowered.ir)
        assert emitted.diagnostics == ()
        sql.append(emitted.artifacts[0].sql)
    assert sql[0] == sql[1]
    assert (
        'INNER JOIN "customers" AS "customers" ON "orders"."customer_id" = '
        '"customers"."id"'
    ) in sql[0]


_ON_PROOF_SOURCE = """shape Customer:
    id: Int
    tenant: Int
    region: Text
    customer_key = unique(id)
    place_key = unique(tenant, region)
shape Order:
    customer_id: Int
    tenant: Int
    region: Text
    amount: Int
source customers: Customer = postgres.table("customers")
source orders: Order = postgres.table("orders")
relationship ByCustomer(order: Order, customer: Customer):
    order.customer_id == customer.id
relationship ByTenant(order: Order, customer: Customer):
    order.tenant == customer.tenant
relationship ByPlace(order: Order, customer: Customer):
    order.tenant == customer.tenant and order.region == customer.region
def same(a: Int, b: Int) -> Bool: return a == b
query result:
    from orders
    {kind} join customers on {on}
    group by customers.region
    select region = customers.region, total = sum(orders.amount)
"""


@pytest.mark.parametrize(
    ("handwritten", "called", "proved"),
    (
        ("orders.customer_id == customers.id", "ByCustomer(orders, customers)", True),
        ("customers.id == orders.customer_id", "ByCustomer(orders, customers)", True),
        ("customer_id == id", "ByCustomer(orders, customers)", True),
        ("customer_id == customers.id", "ByCustomer(orders, customers)", True),
        ("orders.customer_id == id", "ByCustomer(orders, customers)", True),
        (
            "same(orders.customer_id, customers.id)",
            "ByCustomer(orders, customers)",
            True,
        ),
        (
            "orders.tenant == customers.tenant and orders.region == customers.region",
            "ByPlace(orders, customers)",
            True,
        ),
        (
            "ByTenant(orders, customers) and orders.region == customers.region",
            "ByPlace(orders, customers)",
            True,
        ),
        (
            'orders.customer_id == customers.id and customers.region != ""',
            'ByCustomer(orders, customers) and customers.region != ""',
            True,
        ),
        ("orders.tenant == customers.tenant", "ByTenant(orders, customers)", False),
        (
            "orders.customer_id == customers.id or orders.tenant == customers.tenant",
            "ByCustomer(orders, customers) or ByTenant(orders, customers)",
            False,
        ),
        (
            "not (orders.customer_id != customers.id)",
            "not (not ByCustomer(orders, customers))",
            False,
        ),
    ),
    ids=(
        "key",
        "reversed",
        "bare",
        "bare_source",
        "bare_target",
        "def",
        "composite",
        "mixed",
        "filtered",
        "partial",
        "or",
        "not",
    ),
)
def test_handwritten_on_equalities_prove_exactly_what_relationship_calls_prove(
    tmp_path: Path, handwritten: str, called: str, proved: bool
) -> None:
    """Only required positive equalities count, however their field reads are
    spelled (bare, qualified, or through an inlined scalar def), and a declared
    key must be matched in full: both spellings report the same diagnostics in
    both modes, and both modes follow one rule. A single file proves a RIGHT
    JOIN for `sum(orders.amount)`, which is None on the customers it keeps
    without a match, naming those rows where its `on` matches the key, and
    keeps refusing FULL, naming only the other remedies there."""

    for kind in ("inner", "left", "right", "full"):
        observed = []
        for name, on in (("handwritten", handwritten), ("called", called)):
            source = _ON_PROOF_SOURCE.format(kind=kind, on=on)
            observed.append(
                (
                    _single_file_diagnostics(source),
                    _fanout_check(tmp_path, f"{kind}-{name}", source),
                )
            )
        (handwritten_single, handwritten_project), (called_single, called_project) = (
            observed
        )
        assert handwritten_project == called_project, kind
        fanout = (
            "PIE-S2381",
            Severity.ERROR,
            "An aggregate may read rows repeated by JOIN customers; "
            + (
                "match a unique key of customers in `on`, "
                if not proved
                else ""
                if kind == "full"
                else "read no row that JOIN customers keeps without a match, "
            )
            + "use `any(...)` for an input that only filters rows, or aggregate "
            "in a separate query first" + _ROUTE,
            25,
            47,
        )

        def facts(diagnostics: list[Diagnostic]) -> list[tuple[object, ...]]:
            return [
                (
                    diagnostic.code,
                    diagnostic.severity,
                    diagnostic.message,
                    diagnostic.location.line,
                    diagnostic.location.column,
                )
                for diagnostic in diagnostics
            ]

        single_proved = proved and kind in ("inner", "left", "right")
        # PIE-S2385 names the first `on` conjunct PostgreSQL's FULL JOIN cannot
        # take, a relationship call read as its body.
        tokens, detail = (
            (
                ("orders.region", "ByPlace"),
                "equality is not between canonical Int fields",
            )
            if "region ==" in handwritten
            else (("customers.region !=",) * 2, _FULL_FORM)
            if "region !=" in handwritten
            else (("orders.customer_id", "ByCustomer"), _FULL_FORM)
            if " or " in handwritten
            else (("not",) * 2, _FULL_FORM)
            if handwritten.startswith("not")
            else (None, None)
        )
        if kind == "full" and tokens is not None:
            warning = (
                f"Single-file SQL emission is unavailable because this FULL JOIN "
                f"{detail}; this warning does not change check's exit status, but "
                "emit-sql will refuse this relation."
            )
            for name, on, diagnostics in (
                ("handwritten", handwritten, handwritten_single),
                ("called", called, called_single),
            ):
                token = tokens[name == "called"]
                column = (
                    _ON_PROOF_SOURCE.format(kind=kind, on=on)
                    .splitlines()[22]
                    .index(token)
                    + 1
                )
                assert facts(diagnostics) == [
                    ("PIE-S2385", Severity.WARNING, warning, 23, column),
                    fanout,
                ]
        else:
            expected = [] if single_proved else [fanout]
            assert facts(handwritten_single) == expected
            assert facts(called_single) == expected
        assert [item[0] for item in handwritten_project] == (
            [] if proved else ["PIE-S2333"]
        ), kind


_FULL_FORM = "condition is not an equality between Int fields of its two sides"
_KEY_PROOF_SOURCE = """shape Customer:
    id: {customer_id}
    region: Text
{customer_key}shape Order:
    id: Int
    customer_id: Int
    region: Text
    amount: Int
    order_key = unique(id)
source customers: Customer = postgres.table("customers")
source orders: Order = postgres.table("orders")
relationship ByCustomer(order: Order, customer: Customer):
    order.customer_id == customer.id
relationship SameOrder(a: Order, b: Order):
    a.id == b.id
query result:
    from orders
    let other = {joined}
    {kind} join other on {on}
    group by other.region
    select region = other.region, total = sum(orders.amount)
"""


@pytest.mark.parametrize(
    ("customer_id", "customer_key", "joined", "handwritten", "called", "proved"),
    (
        (
            "Int | None",
            "    customer_key = unique(id)\n",
            "customers",
            "orders.customer_id == other.id",
            "ByCustomer(orders, other)",
            True,
        ),
        (
            "Int",
            "",
            "customers",
            "orders.customer_id == other.id",
            "ByCustomer(orders, other)",
            False,
        ),
        (
            "Int",
            "",
            "orders",
            "orders.id == other.id",
            "SameOrder(orders, other)",
            True,
        ),
        (
            "Int",
            "",
            "orders",
            "other.id == orders.id",
            "SameOrder(other, orders)",
            True,
        ),
    ),
    ids=("nullable_key", "no_unique_key", "self_join", "self_join_reversed"),
)
def test_handwritten_on_equality_keeps_the_key_conditions_of_the_call(
    tmp_path: Path,
    customer_id: str,
    customer_key: str,
    joined: str,
    handwritten: str,
    called: str,
    proved: bool,
) -> None:
    """The proof conditions stay those of the call: an equality never matches
    None, so a unique key with a nullable field still bounds the match; no
    declared key proves nothing; a self join on its own key proves its at most
    one row. Single files prove RIGHT for `sum(orders.amount)`, which is None on
    the rows it keeps without a match, and keep refusing FULL."""

    for kind in ("inner", "left", "right", "full"):
        observed = []
        for name, on in (("handwritten", handwritten), ("called", called)):
            source = _KEY_PROOF_SOURCE.format(
                customer_id=customer_id,
                customer_key=customer_key,
                joined=joined,
                kind=kind,
                on=on,
            )
            observed.append(
                (
                    _single_file_check(source),
                    _fanout_check(tmp_path, f"{kind}-{name}", source),
                )
            )
        assert observed[0] == observed[1], kind
        single, project = observed[0]
        single_proved = proved and kind in ("inner", "left", "right")
        assert [item[0] for item in single] == (
            [] if single_proved else ["PIE-S2381"]
        ), kind
        assert [item[0] for item in project] == ([] if proved else ["PIE-S2333"]), kind


def test_handwritten_on_equality_matches_the_keys_each_mode_knows(
    tmp_path: Path,
) -> None:
    """A project also matches a key it carries through a query; a single file
    knows only the keys a source's shape declares."""

    source = (
        _REGION_REVENUE
        + """query named_customers:
    from customers
    where region != ""
    select id, region
query named_revenue:
    from orders
    let named = named_customers
    inner join named on orders.customer_id == named.id
    group by named.region
    select region = named.region, total = sum(orders.amount)
"""
    )
    assert _fanout_check(tmp_path, "project", source) == []
    assert [item[0] for item in _single_file_check(source)] == ["PIE-S2381"]


_PRODUCED_KEY = """shape Customer:
    id: Int
    slot: Int
    customer_key = unique(id)
shape Order:
    id: Int
    customer_id: Int
    order_key = unique(id)
source customers: Customer = postgres.table("customers")
source orders: Order = postgres.table("orders")
query m_source:
{producer}query p:
    from customers
    let m = m_source
    inner join m on m.k == customers.id
    select:
        total = sum(customers.slot)
"""


@pytest.mark.parametrize(
    ("producer", "proved"),
    [
        ("    from orders\n    select:\n        k = id\n", True),
        ("    from orders\n    where id > 0\n    select:\n        k = id\n", True),
        (
            "    from orders\n    group by customer_id\n"
            "    select:\n        k = customer_id\n        n = count()\n",
            True,
        ),
        (
            "    from orders\n    group by id\n"
            "    select:\n        k = id\n        n = count()\n",
            True,
        ),
        (
            "    from customers\n"
            "    where any(o.customer_id == customers.id for o in orders)\n"
            "    select:\n        k = id\n",
            True,
        ),
        ("    from orders\n    let z = id\n    select:\n        k = z\n", True),
        ("    from orders\n    select distinct:\n        k = id\n", True),
        (
            "    from orders\n    select:\n        k = id\n"
            "        n = row_number() window(order by id)\n",
            True,
        ),
        ("    from orders\n    let z = id + 1\n    select:\n        k = z\n", False),
    ],
    ids=[
        "carried",
        "filtered",
        "grouped",
        "grouped_by_source_key",
        "any_filtered",
        "let_alias",
        "distinct",
        "window",
        "computed",
    ],
)
def test_an_on_equality_proves_only_the_keys_a_project_can_match(
    tmp_path: Path, producer: str, proved: bool
) -> None:
    """A key carried through a query without GROUP BY proves the ON match,
    and so do the GROUP BY keys of a grouped query, one row per key, and the
    key of a query that completion materializes (PL.61 (1)): one with an
    any(...) filter, a `let` that renames the key, `select distinct` or a
    window. A computed `let` keeps no key, so the refusal stands, naming no
    input whose key would close it."""

    source = _PRODUCED_KEY.format(producer=producer)
    assert _fanout_check(tmp_path, "project", source) == (
        []
        if proved
        else [
            (
                "PIE-S2333",
                f"{_UNAVAILABLE}p (an aggregate may read rows repeated by JOIN m)",
            )
        ]
    )


def test_an_on_matches_the_key_of_the_materialized_input(tmp_path: Path) -> None:
    """An `on` matches the key of a query that its region materializes, read
    from the very properties the region holds (PL.61 (1)); pre-match inputs
    refuse materialized properties that are not their bindings'."""

    root = tmp_path / "materialized"
    root.mkdir()
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (root / "main.pietto").write_text(
        _PRODUCED_KEY.format(
            producer="    from orders\n    let z = id\n    select:\n        k = z\n"
        ),
        encoding="utf-8",
    )
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(root))
    )
    assert type(completed) is ProjectConcreteCompletedSemanticResult
    (region,) = (
        region
        for region in completed.effective_outputs.current_regions
        if region.ledger.owner.identity.declared_name == "p"
    )
    (condition,) = region.operative
    scope = region.input_scope
    assert scope is not None
    # `m.k == customers.id` matches the key of each input.
    assert [(match.binding, match.properties) for match in condition.key_matches] == [
        (item.binding, properties)
        for item, properties in zip(scope.bindings, region.input_properties)
    ]
    for materialized in (
        tuple(reversed(region.input_properties)),
        region.input_properties[:1],
    ):
        with pytest.raises(ValueError, match="(foreign|every scope binding)"):
            ProjectCurrentPreMatchInputs(
                scope=scope, use=condition.use, materialized=materialized
            )


_FANOUT_PARITY = """shape Order:
    id: Int
    amount: Int
    customer_id: Int | None
    order_key = unique(id)
shape Customer:
    id: Int
    name: Text
    region_id: Int | None
    customer_key = unique(id)
shape Region:
    id: Int
    label: Text
    region_key = unique(id)
shape Line:
    id: Int
    order_id: Int | None
    qty: Int
    line_key = unique(id)
source orders: Order = postgres.table("orders")
source customers: Customer = postgres.table("customers")
source regions: Region = postgres.table("regions")
source lines: Line = postgres.table("lines")
relationship order_customer(o: Order, c: Customer): o.customer_id == c.id
query q:
    from {source}
{joins}    group by:
        {key}
    select:
        k = {key}
        total = sum({aggregate})
"""
_MATCH = (
    " in `on`, use `any(...)` for an input that only filters rows, or aggregate "
    "in a separate query first"
)


@pytest.mark.parametrize(
    ("source", "joins", "key", "aggregate", "clause"),
    (
        (
            "orders",
            "    inner join customers on orders.customer_id == customers.region_id\n",
            "customers.name",
            "orders.amount",
            "rows repeated by JOIN customers; match a unique key of customers",
        ),
        (
            "orders",
            "    let c = customers\n    inner join c on orders.customer_id == c.region_id\n",
            "c.name",
            "orders.amount",
            "rows repeated by JOIN c; match a unique key of c",
        ),
        (
            "lines",
            "    inner join orders on lines.order_id == orders.customer_id\n"
            "    inner join customers on orders.customer_id == customers.region_id\n",
            "customers.name",
            "lines.qty",
            "rows repeated by JOIN orders; match unique keys of orders and customers",
        ),
        (
            "orders",
            "    inner join customers on order_customer(orders, customers)\n"
            "    cross join regions\n",
            "regions.label",
            "customers.id",
            "rows repeated by JOIN customers and JOIN regions; match unique keys of "
            "orders and regions",
        ),
    ),
    ids=("on", "let_input", "chain", "cross"),
)
def test_single_file_fanout_message_is_the_project_clause(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    source: str,
    joins: str,
    key: str,
    aggregate: str,
    clause: str,
) -> None:
    """Unproved ON keys report the same repeated JOINs in each mode,
    a `let` input JOIN included."""

    from pietto import cli

    text = _FANOUT_PARITY.format(
        source=source, joins=joins, key=key, aggregate=aggregate
    )
    parsed = parse_source(text)
    assert parsed.ast is not None and parsed.diagnostics == ()
    message = "An aggregate may read " + clause + _MATCH + _ROUTE
    line = text.splitlines().index(f"        total = sum({aggregate})") + 1
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in analyze(parsed.ast).diagnostics
    ] == [("PIE-S2381", message, line, 17)]
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(text, encoding="utf-8")
    assert cli.main(["check", "--project", str(tmp_path), "--format", "json"]) == 1
    assert [
        (d["code"], d["message"])
        for d in json.loads(capsys.readouterr().out)["diagnostics"]
    ] == [
        (
            "PIE-S2333",
            "Project relation semantic completion is unavailable: q (an aggregate "
            "may read " + clause + _MATCH + ")",
        )
    ]


_MIXED_FANOUT = """shape Item:
    id: Int
    price: Int
    cat: Text
shape Order:
    id: Int
    item_id: Int
source items: Item = postgres.table("items")
source orders: Order = postgres.table("orders")
query q:
    from items
    let o = orders
    {kind} join o on o.item_id == items.id
    let p = items.price
    let c = 2
    select:
{select}
        price = o.item_id
{order}"""


def _mixed_rows(
    tmp_path: Path, text: str
) -> tuple[list[tuple[object, ...]], list[tuple[object, ...]]]:
    """The diagnostics of ``text`` in a single file and in its EXPLICIT_MODULES
    project, as (code, message, line, column, end line, end column) rows."""

    def rows(
        diagnostics: list[Diagnostic] | tuple[Diagnostic, ...],
    ) -> list[tuple[object, ...]]:
        return [
            (
                d.code,
                d.message,
                d.location.line,
                d.location.column,
                d.location.end_line,
                d.location.end_column,
            )
            for d in diagnostics
        ]

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(text, encoding="utf-8")
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(tmp_path))
    )
    return rows(_single_file_diagnostics(text)), rows(completed.diagnostics)


def _mixed_parity_codes(tmp_path: Path, text: str) -> list[str]:
    """The codes a single file reports of ``text``, once its EXPLICIT_MODULES
    project reports the same diagnostics: codes, messages, positions (end
    positions included) and order.

    That parity is the guard. The code lists the tests compare with document
    which single-file rule each case reaches; a change to the single file
    fails the parity first."""

    single, project = _mixed_rows(tmp_path, text)
    assert project == single
    return [str(item[0]) for item in single]


@pytest.mark.parametrize("kind", ("left", "inner"))
@pytest.mark.parametrize(
    ("select", "fanout"),
    (
        ("        k = items.id\n        n = count()", ()),
        ("        k = items.id\n        n = sum(items.price)", ("PIE-S2381",)),
        ("        k = items.id\n        n = sum(o.id)", ("PIE-S2381",)),
        (
            "        k = items.id\n        a = sum(items.price)\n"
            "        b = sum(o.id)\n        n = count()",
            ("PIE-S2381",) * 2,
        ),
        ("        n = sum(items.price)\n        k = o.id", ("PIE-S2381",)),
    ),
)
@pytest.mark.parametrize(
    ("order", "keys", "read_fails"),
    (
        ("", (), False),
        ("    order by k, n, items.price, p\n", ("PIE-S2380",) * 3, False),
        (
            "    order by nosuch, k + 1, items.cat + 1, price\n",
            ("PIE-S2102", "PIE-S2102", "PIE-S2105", "PIE-S2102"),
            False,
        ),
        ("    order by o.nosuch, id\n", ("PIE-S2102", "PIE-S2335"), True),
        (
            '    order by "x", -1, c, True, None, sum(items.price), n + count()\n',
            (*("PIE-S2380",) * 5, "PIE-S2308", "PIE-S2102", "PIE-S2308"),
            False,
        ),
    ),
)
def test_a_mixed_aggregate_join_reports_what_a_single_file_reports(
    tmp_path: Path,
    kind: str,
    select: str,
    fanout: tuple[str, ...],
    order: str,
    keys: tuple[str, ...],
    read_fails: bool,
) -> None:
    """Beside the mixed projection, a project reports each aggregate that may
    read rows a JOIN repeats, in SELECT order, unless a read of a name that
    several inputs have or of a dotted name of no field fails, and the errors
    of each ORDER BY key: a read of an input field outside an aggregate, a
    SELECT output or a `let` name included, an unknown or ambiguous field, a
    type error, a bare constant and an aggregate, with the messages, positions
    and order of a single file."""

    text = _MIXED_FANOUT.format(kind=kind, select=select, order=order)
    assert _mixed_parity_codes(tmp_path, text) == [
        "PIE-S2312",
        *(() if read_fails else fanout),
        *keys,
    ]


@pytest.mark.parametrize("kind", ("left", "inner"))
@pytest.mark.parametrize(
    "select",
    (
        "        fixed = 7\n        n = count()",
        "        n = count()\n        fixed = 7 + 1",
    ),
)
def test_a_joined_literal_output_beside_an_aggregate_is_a_mixed_projection(
    tmp_path: Path, kind: str, select: str
) -> None:
    """Without GROUP BY a literal output, the only one beside the aggregate,
    is a row projection: PIE-S2312 as in a single file."""

    text = _MIXED_FANOUT.replace("        price = o.item_id\n", "").format(
        kind=kind, select=select, order=""
    )
    assert _mixed_parity_codes(tmp_path, text) == ["PIE-S2312"]


@pytest.mark.parametrize("kind", ("left", "inner"))
def test_a_joined_wrapped_aggregate_alone_is_accepted(
    tmp_path: Path, kind: str
) -> None:
    """Without GROUP BY a lone output that wraps an aggregate, such as
    `count() + 7`, is no row projection: a project accepts it as a single
    file does."""

    text = _MIXED_FANOUT.replace("        price = o.item_id\n", "").format(
        kind=kind, select="        n = count() + 7", order=""
    )
    assert _mixed_parity_codes(tmp_path, text) == []


_WINDOW = "row_number() window(order by items.id)"


@pytest.mark.parametrize("kind", ("left", "inner"))
@pytest.mark.parametrize(
    ("select", "order", "expected"),
    (
        (
            "        k = o.nosuch\n        n = sum(items.price)",
            "    order by k\n",
            ("PIE-S2102", "PIE-S2312", "PIE-S2380"),
        ),
        (
            "        k = nosuch\n        n = count()",
            "    order by k\n",
            ("PIE-S2102", "PIE-S2312"),
        ),
        (
            "        k = id\n        n = sum(items.price)",
            "",
            ("PIE-S2335", "PIE-S2312"),
        ),
        (
            "        k = items.cat + 1\n        n = sum(items.price)",
            "    order by k\n",
            ("PIE-S2105", "PIE-S2312", "PIE-S2381", "PIE-S2380"),
        ),
        (
            "        k = nofn(items.id)\n        n = sum(items.price)",
            "",
            ("PIE-S2103", "PIE-S2312", "PIE-S2381"),
        ),
        (
            "        n = sum(items.price)\n        k = o.nosuch",
            "    order by n\n",
            ("PIE-S2312", "PIE-S2102"),
        ),
        (
            "        k = items.id\n        m = k\n        n = count()",
            "    order by m\n",
            ("PIE-S2102", "PIE-S2312"),
        ),
        (
            f"        k = items.id\n        w = {_WINDOW}\n        n = sum(o.id)",
            "    order by w\n",
            ("PIE-S2312", "PIE-S2381", "PIE-S2102"),
        ),
        (
            "        k = items.id\n        k = o.id\n        n = sum(items.price)",
            "    order by k\n",
            ("PIE-S2305", "PIE-S2312", "PIE-S2381"),
        ),
        (
            "        k = o.nosuch + 1\n        n = sum(items.price)",
            "    order by k\n",
            ("PIE-S2102", "PIE-S2312", "PIE-S2380"),
        ),
        (
            "        k = id\n        n = sum(items.price)",
            "    order by k\n",
            ("PIE-S2335", "PIE-S2312", "PIE-S2380"),
        ),
        (
            "        n = count()\n        nosuch\n        nosuch",
            "",
            ("PIE-S2312", "PIE-S2102", "PIE-S2305"),
        ),
        (
            "        o.nosuch\n        o.nosuch\n        n = count()",
            "",
            ("PIE-S2102", "PIE-S2102", "PIE-S2305", "PIE-S2312"),
        ),
    ),
    ids=(
        "dotted_unknown_item_named_by_key",
        "bare_unknown_item_named_by_key",
        "ambiguous_item",
        "type_error_item",
        "unknown_function_item",
        "item_after_aggregate",
        "item_reads_output",
        "window_output_key",
        "duplicate_output_key",
        "dotted_unknown_expression_named_by_key",
        "ambiguous_item_named_by_key",
        "repeated_unknown_bare_item",
        "repeated_unknown_dotted_item",
    ),
)
def test_a_mixed_aggregate_join_reports_its_other_items_as_a_single_file_does(
    tmp_path: Path, kind: str, select: str, order: str, expected: tuple[str, ...]
) -> None:
    """The errors of each SELECT item without an aggregate, such as an unknown,
    ambiguous or output field, a type error or an unknown function, stand
    beside the mixed projection as in a single file, where a dotted unknown or
    ambiguous read leaves no fan-out check. An ORDER BY key that names an
    output alone reads that output: an output that reads a dotted name of no
    field or a name that several inputs have keeps that error at its item,
    and the key reports PIE-S2380, while an output that reads only an unknown
    bare name makes the key read nothing. A key that names a window output is
    an unknown field, and one that names an output that two items share reads
    neither. A `let` name that is also a SELECT output (PIE-S2329), or a
    `let` value or WHERE with an error of its own, reports these beside its
    own error
    (test_a_mixed_aggregate_join_with_a_let_or_where_error_reports_what_a_single_file_reports)."""

    text = _MIXED_FANOUT.format(kind=kind, select=select, order=order)
    assert _mixed_parity_codes(tmp_path, text) == list(expected)


# A window is the only projection beside the aggregates here.
_WINDOW_MIXED = _MIXED_FANOUT.replace("        price = o.item_id\n", "").replace(
    "    select:\n", "{lets}    select:\n"
)


@pytest.mark.parametrize("kind", ("left", "inner"))
@pytest.mark.parametrize(
    ("lets", "select", "order", "expected"),
    (
        ("", f"        w = {_WINDOW}\n        n = count()", "", ("PIE-S2312",)),
        (
            "",
            f"        w = {_WINDOW}\n        n = sum(o.id)",
            "    order by w\n",
            ("PIE-S2312", "PIE-S2381", "PIE-S2102"),
        ),
        (
            "",
            f"        w = {_WINDOW}\n        n = count()",
            "    order by items.id, c\n",
            ("PIE-S2312", "PIE-S2380", "PIE-S2380"),
        ),
        (
            "",
            "        w = row_number() window(order by o.nosuch)\n        n = sum(o.id)",
            "",
            ("PIE-S2102", "PIE-S2312"),
        ),
        (
            "",
            "        w = lag(o.nosuch) window(order by items.id)\n        n = sum(o.id)",
            "",
            ("PIE-S2102", "PIE-S2312"),
        ),
        (
            "",
            "        k = items.id\n        w = row_number() window(order by id)\n"
            "        n = sum(o.id)",
            "",
            ("PIE-S2335", "PIE-S2312"),
        ),
        (
            "",
            "        w = row_number() window(order by nosuch)\n        n = count()",
            "",
            ("PIE-S2312",),
        ),
        (
            "    let win = window(order by o.nosuch)\n",
            "        w = row_number() window win\n        n = sum(o.id)",
            "",
            ("PIE-S2102", "PIE-S2312"),
        ),
        (
            "    let win = window(partition by id)\n",
            "        k = items.id\n        w = row_number() window win\n        n = count()",
            "",
            ("PIE-S2335", "PIE-S2312"),
        ),
        (
            "    let win = window(order by items.id)\n",
            "        w = row_number() window win\n        n = sum(o.id)",
            "",
            ("PIE-S2312", "PIE-S2381"),
        ),
        (
            "",
            "        w = lag(nofn(items.id)) window(order by items.id)\n"
            "        n = sum(o.id)",
            "",
            ("PIE-S2312", "PIE-S2381"),
        ),
        (
            "",
            "        w = lag(items.cat + 1) window(order by items.id)\n"
            "        n = sum(o.id)",
            "",
            ("PIE-S2312", "PIE-S2381"),
        ),
        (
            "",
            "        w = row_number() window(order by nofn(items.id))\n"
            "        n = sum(o.id)",
            "",
            ("PIE-S2312", "PIE-S2381"),
        ),
        (
            "",
            "        k = items.id\n"
            "        w = row_number() window(partition by items.cat + 1 order by items.id)\n"
            "        n = sum(o.id)",
            "",
            ("PIE-S2312", "PIE-S2381"),
        ),
        (
            "",
            "        k = items.id\n        w = sum(items.cat) window(order by items.id)\n"
            "        n = sum(o.id)",
            "",
            ("PIE-S2312", "PIE-S2381"),
        ),
        (
            "    let win = window(order by nofn(items.id))\n",
            "        k = items.id\n        w = row_number() window win\n        n = sum(o.id)",
            "",
            ("PIE-S2312", "PIE-S2381"),
        ),
        (
            "    let win = window(partition by items.cat + 1)\n",
            "        k = items.id\n        w = row_number() window win\n        n = sum(o.id)",
            "",
            ("PIE-S2312", "PIE-S2381"),
        ),
    ),
    ids=(
        "window_and_count",
        "window_and_sum_key",
        "window_and_count_keys",
        "window_reads_dotted_unknown",
        "window_argument_dotted_unknown",
        "window_reads_ambiguous",
        "window_reads_bare_unknown",
        "named_window_reads_dotted_unknown",
        "named_window_reads_ambiguous",
        "named_window",
        "window_argument_unknown_function",
        "window_argument_type_error",
        "window_key_unknown_function",
        "window_partition_type_error",
        "aggregate_window_argument_type_error",
        "named_window_key_unknown_function",
        "named_window_partition_type_error",
    ),
)
def test_a_window_beside_a_join_aggregate_is_a_mixed_projection(
    tmp_path: Path,
    kind: str,
    lets: str,
    select: str,
    order: str,
    expected: tuple[str, ...],
) -> None:
    """A window beside an aggregate without GROUP BY is a row projection
    (PIE-S2312) in a project JOIN relation as in a single file, also as the
    only one, with each aggregate that may read rows a JOIN repeats and the
    errors of each ORDER BY key; a read of a window's arguments or keys, or of
    a named window's keys, of a dotted name of no field or a name that several
    inputs have is its error there and leaves no fan-out check, while a bare
    unknown name, an unknown function or a type error in a window's arguments
    or keys reports nothing beside the mixed projection: a single file refuses
    such a window before it types them."""

    text = _WINDOW_MIXED.format(kind=kind, lets=lets, select=select, order=order)
    assert _mixed_parity_codes(tmp_path, text) == list(expected)


_MIXED_SUM = "        k = items.id\n        n = sum(items.price)"


@pytest.mark.parametrize("kind", ("left", "inner"))
@pytest.mark.parametrize(
    ("select", "tail", "expected"),
    (
        (_MIXED_SUM, "    qualify o.nosuch > 1\n", ("PIE-S2312", "PIE-S2102")),
        (_MIXED_SUM, "    qualify id > 1\n", ("PIE-S2312", "PIE-S2335")),
        (
            _MIXED_SUM,
            "    qualify nosuch > 1\n",
            ("PIE-S2312", "PIE-S2381", "PIE-S2102"),
        ),
        (
            "        k = items.id\n        n = count()",
            "    qualify o.nosuch > 1 and id > 1\n",
            ("PIE-S2312", "PIE-S2102", "PIE-S2335"),
        ),
        (
            _MIXED_SUM,
            "    qualify items.price > 1\n",
            ("PIE-S2312", "PIE-S2381", "PIE-S2102"),
        ),
        (
            _MIXED_SUM,
            '    qualify cat == "a"\n',
            ("PIE-S2312", "PIE-S2381", "PIE-S2102"),
        ),
        (_MIXED_SUM, "    qualify p > 1\n", ("PIE-S2312", "PIE-S2381", "PIE-S2102")),
        (_MIXED_SUM, "    qualify k > 1\n", ("PIE-S2312", "PIE-S2381")),
        (_MIXED_SUM, "    qualify c > 1\n", ("PIE-S2312", "PIE-S2381")),
        (
            "        cat = items.id\n        n = sum(items.price)",
            "    qualify cat > 1\n",
            ("PIE-S2312", "PIE-S2381", "PIE-S2102"),
        ),
        (_MIXED_SUM, "    qualify k\n", ("PIE-S2312", "PIE-S2381", "PIE-S2202")),
        (
            _MIXED_SUM,
            "    qualify count() > 1\n",
            ("PIE-S2312", "PIE-S2381", "PIE-S2308"),
        ),
        (
            _MIXED_SUM,
            "    qualify count() > 1 and nosuch > 1\n",
            ("PIE-S2312", "PIE-S2381", "PIE-S2308", "PIE-S2102"),
        ),
        (
            "        k = items.id\n        n = count()",
            "    qualify count() > 1 and items.price > 1\n",
            ("PIE-S2312", "PIE-S2308"),
        ),
        (
            _MIXED_SUM,
            "    qualify count() > 1 and items.cat + 1 > 0\n",
            ("PIE-S2312", "PIE-S2381", "PIE-S2308", "PIE-S2105"),
        ),
        (
            _MIXED_SUM,
            "    qualify nofn(items.id) > 0\n",
            ("PIE-S2312", "PIE-S2381", "PIE-S2103", "PIE-S2102"),
        ),
        (
            _MIXED_SUM,
            f"    qualify {_WINDOW} <= 3\n",
            ("PIE-S2312", "PIE-S2381", "PIE-S2103"),
        ),
        (
            _MIXED_SUM,
            "    qualify row_number() window(order by o.nosuch) <= 3\n",
            ("PIE-S2312", "PIE-S2103", "PIE-S2102"),
        ),
        (
            _MIXED_SUM,
            "    qualify row_number() window(order by id) <= 3\n",
            ("PIE-S2312", "PIE-S2103", "PIE-S2335"),
        ),
        (
            _MIXED_SUM,
            "    qualify row_number() window(order by nosuch) <= 3\n",
            ("PIE-S2312", "PIE-S2381", "PIE-S2103"),
        ),
        (
            _MIXED_SUM,
            "    qualify lag(o.nosuch) window(order by items.id) > 1\n",
            ("PIE-S2312", "PIE-S2103", "PIE-S2102"),
        ),
        (
            _MIXED_SUM,
            "    qualify sum(items.price) window(order by items.id) > 1\n",
            ("PIE-S2312", "PIE-S2381", "PIE-S2103"),
        ),
        (
            f"        k = items.id\n        w = {_WINDOW}\n        n = sum(items.price)",
            "    qualify w <= 3\n",
            ("PIE-S2312", "PIE-S2381"),
        ),
        (
            _MIXED_SUM,
            "    qualify o.nosuch > 1\n    order by k\n",
            ("PIE-S2312", "PIE-S2102", "PIE-S2380"),
        ),
    ),
    ids=(
        "dotted_unknown",
        "ambiguous",
        "bare_unknown",
        "dotted_unknown_and_ambiguous",
        "input_field",
        "bare_input_field",
        "let_reading_an_input_field",
        "output",
        "let",
        "output_named_like_an_input_field",
        "non_bool_output",
        "aggregate",
        "aggregate_and_bare_unknown",
        "aggregate_and_input_field",
        "aggregate_and_type_error",
        "unknown_function",
        "hidden_window",
        "hidden_window_reads_dotted_unknown",
        "hidden_window_reads_ambiguous",
        "hidden_window_reads_bare_unknown",
        "hidden_window_argument_dotted_unknown",
        "hidden_aggregate_window",
        "selected_window_output",
        "with_order_by",
    ),
)
def test_a_mixed_aggregate_join_checks_qualify_as_a_single_file_does(
    tmp_path: Path, kind: str, select: str, tail: str, expected: tuple[str, ...]
) -> None:
    """QUALIFY of a JOIN relation that mixes an aggregate with another
    projection reads one group without keys, in a project as in a single
    file: a dotted name of no field (PIE-S2102) or a name that several inputs
    have (PIE-S2335), also inside a hidden window, is that read's error and
    leaves no fan-out check; any other input field read, bare, qualified or
    through a `let` name, is an unknown field (PIE-S2102); a SELECT output
    and a `let` name that reads no input field are readable, and an output
    named like an input field is ambiguous (PIE-S2102); a hidden window is
    refused (PIE-S2103), an aggregate is PIE-S2308, after which the predicate
    is typed over the whole joined row (an unknown field is PIE-S2102, a
    type error PIE-S2105, an input field is readable), an unknown function
    PIE-S2103 and a non-Bool predicate PIE-S2202. Both run the single-file
    `append_qualify_diagnostics`."""

    text = _WINDOW_MIXED.format(kind=kind, lets="", select=select, order=tail)
    assert _mixed_parity_codes(tmp_path, text) == list(expected)


@pytest.mark.parametrize("function", ("stddev", "count_distinct"))
def test_a_mixed_aggregate_join_names_no_window_aggregates_it_refuses(
    tmp_path: Path, function: str
) -> None:
    """Where QUALIFY admits no hidden window, a refused aggregate window that
    is no window aggregate names none of them, in a single file as in a
    project."""

    tail = f"    qualify {function}(items.price) window(order by items.id) > 1\n"
    text = _WINDOW_MIXED.format(kind="inner", lets="", select=_MIXED_SUM, order=tail)
    single, project = _mixed_rows(tmp_path, text)
    assert project == single
    assert [(row[0], row[1]) for row in single][2:] == [
        ("PIE-S2103", f"Aggregate window functions are not implemented: {function}")
    ]


@pytest.mark.parametrize("kind", ("left", "inner"))
@pytest.mark.parametrize(
    ("clauses", "select", "order", "single_codes"),
    (
        (
            "",
            "        p = items.price\n        n = count()",
            "    order by p\n",
            ("PIE-S2329", "PIE-S2312"),
        ),
        (
            "",
            "        p = o.item_id\n        n = count()",
            "    order by p\n",
            ("PIE-S2329", "PIE-S2312"),
        ),
        (
            "",
            "        p = o.item_id\n        n = sum(items.price)",
            "",
            ("PIE-S2329", "PIE-S2312", "PIE-S2381"),
        ),
        ("    let z = o.nosuch\n", _MIXED_SUM, "", ("PIE-S2102", "PIE-S2312")),
        ("    let z = id\n", _MIXED_SUM, "", ("PIE-S2335", "PIE-S2312")),
        (
            "    let z = nosuch\n",
            _MIXED_SUM,
            "",
            ("PIE-S2102", "PIE-S2312", "PIE-S2381"),
        ),
        ("    where o.nosuch > 1\n", _MIXED_SUM, "", ("PIE-S2102", "PIE-S2312")),
        ("    where id > 1\n", _MIXED_SUM, "", ("PIE-S2335", "PIE-S2312")),
        (
            "    where nosuch > 1\n",
            _MIXED_SUM,
            "",
            ("PIE-S2102", "PIE-S2312", "PIE-S2381"),
        ),
        (
            "    where items.cat + 1 > 0\n",
            _MIXED_SUM,
            "",
            ("PIE-S2105", "PIE-S2312", "PIE-S2381"),
        ),
    ),
    ids=(
        "let_named_like_output_ordered",
        "let_named_like_other_output_ordered",
        "let_named_like_other_output_sum",
        "let_dotted_unknown",
        "let_ambiguous",
        "let_bare_unknown",
        "where_dotted_unknown",
        "where_ambiguous",
        "where_bare_unknown",
        "where_type_error",
    ),
)
def test_a_mixed_aggregate_join_with_a_let_or_where_error_reports_what_a_single_file_reports(
    tmp_path: Path,
    kind: str,
    clauses: str,
    select: str,
    order: str,
    single_codes: tuple[str, ...],
) -> None:
    """A project JOIN relation that mixes an aggregate with another projection
    keeps analysing its joined aggregation once its `let:` clause (a `let`
    name that is also a SELECT output, PIE-S2329, or a `let` value with an
    error) or its WHERE is refused, as a single file does: PIE-S2312, and
    PIE-S2381 unless a read of the refused clause fails (a name several
    inputs have, a dotted name of no field), with the same messages,
    positions and order."""

    text = _WINDOW_MIXED.format(kind=kind, lets=clauses, select=select, order=order)
    assert _mixed_parity_codes(tmp_path, text) == list(single_codes)


# A JOIN relation whose `let:` clause or WHERE is refused, the clause and its
# later clauses as a single file checks them.
_REFUSED_CLAUSE_PARITY = (
    (
        "    let z = o.nosuch\n",
        "        k = items.id\n        v = o.id",
        "    order by items.id, nosuch\n",
        ("PIE-S2102", "PIE-S2102"),
    ),
    (
        "    where id > 1\n",
        "        k = items.id\n        v = o.id",
        "    order by o.nosuch\n",
        ("PIE-S2335", "PIE-S2102"),
    ),
    (
        "    where items.cat + 1 > 0\n",
        "        k = items.id\n        v = o.id",
        "    order by items.cat + 1\n",
        ("PIE-S2105", "PIE-S2105"),
    ),
    (
        "    let z = o.nosuch\n",
        "        k = items.id\n        w = row_number() window(order by z)",
        "",
        ("PIE-S2102", "PIE-S2102"),
    ),
    (
        "    where nosuch > 1\n",
        "        k = items.id\n        w = lag(nosuch) window(order by id)",
        "",
        ("PIE-S2102", "PIE-S2335"),
    ),
    (
        "    let z = id\n",
        "        n = sum(o.nosuch)",
        "",
        ("PIE-S2335", "PIE-S2102"),
    ),
    ("    where count() > 1\n", "        n = sum(id)", "", ("PIE-S2308", "PIE-S2335")),
    (
        "    let z = o.nosuch\n",
        "        k = items.id\n        v = z + 1",
        "    order by z\n",
        ("PIE-S2102",),
    ),
    (
        "    let z = o.nosuch\n",
        "        k = items.id\n        w = row_number() window(order by items.id)",
        "    qualify z > 1\n",
        ("PIE-S2102",),
    ),
    (
        "    let z = o.nosuch\n",
        "        k = items.id\n        n = count()",
        "    order by z\n",
        ("PIE-S2102", "PIE-S2312", "PIE-S2380"),
    ),
    (
        "    let z = o.nosuch\n",
        "        k = items.id\n        n = sum(z)",
        "",
        ("PIE-S2102",),
    ),
    (
        "    let z = o.nosuch\n",
        "        k = z\n        n = sum(items.price)",
        "    order by k\n",
        ("PIE-S2102", "PIE-S2312", "PIE-S2380"),
    ),
    (
        "    let z = o.nosuch\n    group by items.id\n",
        "        k = items.id\n        n = sum(o.nosuch)",
        "",
        ("PIE-S2102", "PIE-S2102"),
    ),
    (
        "    where nosuch > 1\n    group by items.id\n",
        "        k = items.id\n        n = count()",
        "    order by o.id\n",
        ("PIE-S2102", "PIE-S2321"),
    ),
    (
        "    let z = o.nosuch\n    group by items.id\n",
        "        k = items.id\n        v = z\n        n = count()",
        "",
        ("PIE-S2102", "PIE-S2102"),
    ),
    (
        "    let z = o.nosuch\n    group by items.id\n",
        "        k = items.id\n        x = z + nosuch\n        n = count()",
        "",
        ("PIE-S2102", "PIE-S2319", "PIE-S2102"),
    ),
    (
        "    where nosuch\n    group by items.id\n",
        "        k = items.id + 1\n        n = count()",
        "",
        ("PIE-S2102",),
    ),
    (
        "    group by items.id\n",
        "        k = items.id\n        p = p\n        n = count()",
        "",
        ("PIE-S2329",),
    ),
    (
        "    where id > 1\n",
        "        p = o.id",
        "",
        ("PIE-S2329", "PIE-S2335"),
    ),
    (
        "",
        "        p = o.id\n        w = lag(p) window(order by items.id)",
        "",
        ("PIE-S2329",),
    ),
    (
        "    group by p\n",
        "        p = o.id\n        n = count()",
        "",
        ("PIE-S2329", "PIE-S2318"),
    ),
    (
        "    let z = o.nosuch\n    let y = z + 1\n",
        "        k = items.id\n        w = row_number() window(order by y)",
        "",
        ("PIE-S2102", "PIE-S2103"),
    ),
    (
        "    let z = o.nosuch\n    let y = z\n",
        "        k = items.id\n        w = row_number() window(order by y)",
        "",
        ("PIE-S2102", "PIE-S2102"),
    ),
    (
        "    let z = o.nosuch\n    let y = z + 1\n    group by items.id\n",
        "        k = items.id\n        v = y\n        n = count()",
        "",
        ("PIE-S2102", "PIE-S2102"),
    ),
    (
        "    let z = items.cat + 1\n    group by z\n",
        "        k = z\n        n = count()",
        "",
        ("PIE-S2105", "PIE-S2102"),
    ),
    (
        "    let z = o.nosuch\n",
        "        k = items.id\n        w = sum(z) window(order by o.id)",
        "",
        ("PIE-S2102",),
    ),
    (
        "    let z = o.nosuch\n",
        "        k = items.id\n        w = row_number() window(order by items.id)",
        "    qualify max(z) window(order by items.id) > 1\n",
        ("PIE-S2102",),
    ),
    (
        "    let z = o.nosuch\n",
        "        k = items.id\n        b = any(x.id == z for x in orders)",
        "",
        ("PIE-S2102",),
    ),
    (
        "    let k0 = None\n    let z = o.nosuch\n    group by items.id\n",
        "        k = items.id\n        v = k0\n        n = count()",
        "",
        ("PIE-S2102", "PIE-S2102"),
    ),
    (
        "    let k0 = None\n    let z = o.nosuch\n    group by k0\n",
        "        k = k0\n        n = count()",
        "",
        ("PIE-S2102", "PIE-S2102"),
    ),
    (
        "    let k0 = None\n    where nosuch > 1\n",
        "        k = items.id\n        n = count()",
        "    order by k0\n",
        ("PIE-S2102", "PIE-S2312", "PIE-S2380"),
    ),
    (
        "    let k0 = None\n    let z = o.nosuch\n",
        "        k = items.id\n        n = count(k0)",
        "",
        ("PIE-S2102", "PIE-S2315"),
    ),
    (
        "    let k0 = None\n    let z = o.nosuch\n",
        "        k = items.id\n        n = count()",
        "    qualify k0 > 1\n",
        ("PIE-S2102", "PIE-S2312", "PIE-S2105"),
    ),
    (
        "    let z = nosuch\n",
        "        k = items.id\n        n = count()",
        "    order by z\n",
        ("PIE-S2102", "PIE-S2312"),
    ),
    (
        "    let z = nosuch\n    let y = z\n",
        "        k = y\n        n = count()",
        "    order by k\n",
        ("PIE-S2102", "PIE-S2312"),
    ),
    (
        "    let price = items.price + 1\n",
        "        k = items.id\n        n = count()",
        "    order by price\n",
        ("PIE-S2329", "PIE-S2312", "PIE-S2380"),
    ),
)


@pytest.mark.parametrize("kind", ("left", "inner"))
@pytest.mark.parametrize(
    ("clauses", "select", "order", "single_codes"), _REFUSED_CLAUSE_PARITY
)
def test_a_join_with_a_let_or_where_error_checks_its_later_clauses_as_a_single_file_does(
    tmp_path: Path,
    kind: str,
    clauses: str,
    select: str,
    order: str,
    single_codes: tuple[str, ...],
) -> None:
    """Past a refused `let:` clause or WHERE, a project JOIN relation reports
    the errors of its SELECT items, aggregates, windows, QUALIFY and ORDER BY
    keys that a single file reports, in its order. A binding refused for its
    value reads nothing: its read reports nothing in a SELECT item, WHERE,
    QUALIFY, an `any(...)` predicate or the argument of an aggregate or
    aggregate window, and is an unknown field in a window's keys and as a
    grouped output; as an ORDER BY key beside an aggregate it is its written
    value, an input field (PIE-S2380) only when that value reads one. One
    that PIE-S2329 refuses reads there the field it shadows. One without an
    error of its own, `k = None`, is read as its written value where a
    project reads a `let` value
    (test_a_join_past_a_refused_let_misses_k_none_errors_outside_let_values)."""

    text = _WINDOW_MIXED.format(kind=kind, lets=clauses, select=select, order=order)
    assert _mixed_parity_codes(tmp_path, text) == list(single_codes)


@pytest.mark.parametrize("kind", ("left", "inner"))
@pytest.mark.parametrize(
    ("select", "order", "missing"),
    (
        (
            "        k = items.id\n        w = row_number() window(order by items.id)",
            "    qualify k0 > 1\n",
            ("PIE-S2105",),
        ),
        (
            "        k = items.id\n        w = sum(k0) window(order by items.id)",
            "",
            ("PIE-S2315",),
        ),
        (
            "        k = items.id\n        b = any(x.id == k0 for x in orders)",
            "",
            ("PIE-S2105",),
        ),
    ),
)
def test_a_join_past_a_refused_let_misses_k_none_errors_outside_let_values(
    tmp_path: Path,
    kind: str,
    select: str,
    order: str,
    missing: tuple[str, ...],
) -> None:
    """Pins a known limitation (docs/release-notes.md
    #a-project-join-relation-is-checked-past-a-refused-where-or-let): past a
    refused `let:` clause, a project reads a binding without an error of its
    own that the clause does not admit (`k0 = None`) as written only where it
    reads a `let` value. In QUALIFY, an aggregate window's argument and an
    `any(...)` predicate, which read no such binding in a project, its read
    reports nothing, where a single file types it as written."""

    text = _WINDOW_MIXED.format(
        kind=kind,
        lets="    let k0 = None\n    let z = o.nosuch\n",
        select=select,
        order=order,
    )
    single, project = _mixed_rows(tmp_path, text)
    assert [item[0] for item in single] == ["PIE-S2102", *missing]
    assert project == single[:1]


@pytest.mark.parametrize("kind", ("left", "inner"))
@pytest.mark.parametrize(
    ("select", "expected"),
    (
        (
            "        k = items.id\n        x = abs(o.nosuch, 1)\n        n = count()",
            ("PIE-S2104", "PIE-S2319", "PIE-S2102"),
        ),
        (
            "        k = items.id\n        x = id + 1\n        n = count()",
            ("PIE-S2319", "PIE-S2335"),
        ),
        (
            "        k = items.id\n        x = items.cat + 1\n        n = count()",
            ("PIE-S2105", "PIE-S2319"),
        ),
    ),
)
def test_a_grouped_joined_computed_output_reports_its_own_errors(
    tmp_path: Path, kind: str, select: str, expected: tuple[str, ...]
) -> None:
    """A computed output that GROUP BY refuses (PIE-S2319) reports its own
    errors beside it, in a single file's order."""

    text = _WINDOW_MIXED.format(
        kind=kind, lets="    group by items.id\n", select=select, order=""
    )
    assert _mixed_parity_codes(tmp_path, text) == list(expected)


@pytest.mark.parametrize(("kind", "fanout"), (("left", ()), ("inner", ("PIE-S2381",))))
def test_a_refused_where_still_keeps_only_unmatched_rows_of_a_left_join(
    tmp_path: Path, kind: str, fanout: tuple[str, ...]
) -> None:
    """A refused WHERE's `o.id is None` still keeps only the rows of LEFT
    JOIN `o` without a match, so no aggregate reads rows that JOIN repeats
    (no PIE-S2381), as in a single file; beside an INNER JOIN it keeps none."""

    text = _WINDOW_MIXED.format(
        kind=kind,
        lets="    where o.id is None and nosuch > 1\n",
        select=_MIXED_SUM,
        order="",
    )
    assert _mixed_parity_codes(tmp_path, text) == ["PIE-S2102", "PIE-S2312", *fanout]


@pytest.mark.parametrize(
    ("clauses", "single_codes"),
    (
        ("    let z = id\n", ("PIE-S2335", "PIE-S2312")),
        ("    where nosuch > 1\n", ("PIE-S2102", "PIE-S2312", "PIE-S2381")),
    ),
)
def test_a_join_of_a_query_with_a_let_or_where_error_checks_its_aggregates(
    tmp_path: Path, clauses: str, single_codes: tuple[str, ...]
) -> None:
    """A JOIN of a query, which a project completes from that query's
    output, reports past its refused clause what a single file reports."""

    text = (
        _WINDOW_MIXED.replace(
            'source items: Item = postgres.table("items")',
            'source raw: Item = postgres.table("items")\nquery items:\n'
            "    from raw\n    select:\n        id = raw.id\n"
            "        price = raw.price\n        cat = raw.cat",
        )
    ).format(kind="left", lets=clauses, select=_MIXED_SUM, order="")
    assert _mixed_parity_codes(tmp_path, text) == list(single_codes)


def test_a_join_with_a_where_error_stays_refused_where_its_later_clauses_hold(
    tmp_path: Path,
) -> None:
    """The analysis past a refused WHERE reports the later clauses' errors
    only: the relation stays a terminal and completes no output, so nothing
    plans or emits it."""

    text = _WINDOW_MIXED.format(
        kind="left",
        lets="    where nosuch > 1\n",
        select="        k = items.id\n        v = o.id",
        order="",
    )
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(text, encoding="utf-8")
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(tmp_path))
    )
    assert type(completed) is ProjectConcreteCompletedSemanticResult
    (entry,) = (
        item
        for item in completed.effective_outputs.entries
        if item.owner.identity.declared_name == "q"
    )
    assert type(entry) is ProjectEffectiveOutputCompletionTerminal
    assert type(entry.twin) is ProjectCompletedEffectiveOutput
    assert [d.code for d in completed.diagnostics] == ["PIE-S2102"]


_JOINED_ROWS = """shape Customer:
    id: Int
    region: Int | None
    pk = unique(id)
shape Order:
    id: Int
    customer_id: Int
    amount: Int | None
    note: Int | None
    pk = unique(id)
shape Item:
    id: Int
    order_id: Int
    qty: Int | None
    pk = unique(id)
shape Payment:
    id: Int
    order_id: Int
    channel: Int
    paid: Int | None
    pk = unique(id)
source customers: Customer = postgres.table("customers")
source orders: Order = postgres.table("orders")
source items: Item = postgres.table("items")
source payments: Payment = postgres.table("payments")
"""
_ORDER_LINES = (
    "    from orders\n"
    "    left join items on orders.id == items.order_id\n"
    "    left join payments on orders.id == payments.order_id\n"
)
_CUSTOMER_ORDERS = (
    "    from customers\n    left join orders on orders.customer_id == customers.id\n"
)
_PAID_PER_ORDER = (
    "query paid_per_order:\n    from payments\n    group by:\n        order_id\n"
    "    select:\n        order_id\n        paid_sum = sum(paid)\n"
)
_OTHERS_REMEDY = (
    "use `any(...)` for an input that only filters rows, or aggregate in a "
    "separate query first"
)
# Payments grouped by order and channel, the order key selected twice.
_PER_CHANNEL = (
    "query per_channel:\n    from payments\n    group by:\n        order_id\n"
    "        channel\n    select:\n        oid = order_id\n        o2 = order_id\n"
    "{}        paid_sum = sum(paid)\n"
)
# The same with the order key selected once.
_PER_ORDER_CHANNEL = (
    "query per_order_channel:\n    from payments\n    group by:\n"
    "        order_id\n        channel\n    select:\n        oid = order_id\n"
    "        channel\n        paid_sum = sum(paid)\n"
)
_PER_CHANNEL_LET = (
    "query per_channel:\n    from payments\n    let oid = {}\n    group by:\n"
    "        oid\n        channel\n    select:\n        oid\n        o2 = oid\n"
    "        channel\n        paid_sum = sum(paid)\n"
)


# Payments grouped by order and by a key computed from the order and `paid`,
# which is no GROUP BY key, selected as `channel`.
_PER_COMPUTED = (
    "query per_channel:\n    from payments\n    let c = {}\n    group by:\n"
    "        order_id\n        c\n    select:\n        oid = order_id\n"
    "        o2 = order_id\n        channel = c\n        paid_sum = sum(paid)\n"
)
# Orders grouped by a `Text` label that WHERE tests.
_TAGS = (
    "shape Tag:\n    id: Int\n    order_id: Int\n    label: Text\n"
    '    pk = unique(id)\nsource tags: Tag = postgres.table("tags")\n'
    "query per_label:\n    from tags\n    where {}\n    group by:\n"
    "        order_id\n        label\n    select:\n        oid = order_id\n"
    "        o2 = order_id\n        label\n        n = count()\n"
)
# Seats unique with a nullable code: a LAX key, read where WHERE tests it.
_SLOTS = (
    "shape Slot:\n    code: Int | None\n    seat: Int\n"
    "    slot_key = unique(code, seat)\n"
    'source slots: Slot = postgres.table("slots")\n'
    "query paid_rows:\n    from slots\n    where {}\n    select:\n"
    "        oid = seat\n        o2 = seat\n        code\n"
)


# The first payment by id: at most one row.
_FIRST_PAYMENT = (
    "query first_payment:\n    from payments\n    select:\n        id\n"
    "        order_id\n    order by:\n        id\n    limit 1\n"
)


def _keyed(name: str) -> str:
    return f"match a unique key of {name} in `on`, {_OTHERS_REMEDY}"


# A grouped query and a reader of one, whose keys `on` matches once a
# project materializes them (PL.61 (1)); a single file reads no key of theirs.
_MATERIALIZED = ("paid_rows", "per_channel")


# Each relation `q` with the aggregate calls a single file refuses (PIE-S2381)
# and the clause of its project refusal (PIE-S2333), or () and None where
# both modes admit it.
_JOINED_PROOFS: dict[str, tuple[str, tuple[str, ...], str | None]] = {
    # min, max and count_distinct depend only on the set of values a group
    # holds, which repeated JOIN rows cannot change, at any grouping.
    "set_insensitive_by_key": (
        "query q:\n" + _ORDER_LINES + "    group by:\n        orders.id\n"
        "    select:\n        id = orders.id\n        max_qty = max(items.qty)\n"
        "        n_items = count_distinct(items.id)\n"
        "        n_qty = count_distinct(items.qty)\n"
        "        min_paid = min(payments.paid)\n",
        (),
        None,
    ),
    "set_insensitive_by_non_key": (
        "query q:\n" + _ORDER_LINES + "    group by:\n        orders.customer_id\n"
        "    select:\n        customer_id = orders.customer_id\n"
        "        max_qty = max(items.qty)\n        n_qty = count_distinct(items.qty)\n"
        "        min_paid = min(payments.paid)\n",
        (),
        None,
    ),
    "set_insensitive_over_a_repeating_left": (
        "query q:\n" + _CUSTOMER_ORDERS + "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        n_customers = count_distinct(customers.id)\n",
        (),
        None,
    ),
    # sum and count repeat each item once per payment of its order.
    "sum_and_count_over_two_repeating_joins": (
        "query q:\n" + _ORDER_LINES + "    group by:\n        orders.id\n"
        "    select:\n        id = orders.id\n        total_qty = sum(items.qty)\n"
        "        n_lines = count(items.id)\n",
        ("sum(items.qty)", "count(items.id)"),
        "JOIN payments; " + _keyed("payments"),
    ),
    # A group key that fixes each row's repeat count is no proof yet.
    "avg_by_the_repeating_key": (
        "query q:\n" + _ORDER_LINES + "    group by:\n        orders.id\n"
        "    select:\n        id = orders.id\n        avg_qty = avg(items.qty)\n",
        ("avg(items.qty)",),
        "JOIN payments; " + _keyed("payments"),
    ),
    "avg_by_a_non_key": (
        "query q:\n" + _ORDER_LINES + "    group by:\n        orders.customer_id\n"
        "    select:\n        customer_id = orders.customer_id\n"
        "        avg_qty = avg(items.qty)\n",
        ("avg(items.qty)",),
        "JOIN payments; " + _keyed("payments"),
    ),
    # The two-level route of both: one row per item (its key), then the
    # average per customer reads each item once.
    "avg_in_two_levels": (
        "query per_item:\n" + _ORDER_LINES + "    group by:\n        items.id\n"
        "        items.qty\n        orders.customer_id\n"
        "    select:\n        item_id = items.id\n        qty = items.qty\n"
        "        customer_id = orders.customer_id\n        joined_rows = count()\n"
        "query q:\n    from per_item\n    group by:\n        customer_id\n"
        "    select:\n        customer_id\n        avg_qty = avg(qty)\n",
        (),
        None,
    ),
    "count_of_the_repeated_side": (
        "query q:\n" + _CUSTOMER_ORDERS + "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        n_rows = count(customers.id)\n",
        ("count(customers.id)",),
        "JOIN orders; " + _keyed("orders"),
    ),
    # Each order matches at most one customer by its key; the one row a
    # customer without orders keeps is NULL in every orders field.
    "left_many_side_from_its_matched_key": (
        "query q:\n" + _CUSTOMER_ORDERS + "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        revenue = sum(orders.amount)\n        n_orders = count(orders.id)\n"
        "        avg_amount = avg(orders.amount)\n",
        (),
        None,
    ),
    # `stddev`, `variance`, `pvariance`, `pstdev`, `median` and `quantile`
    # skip the NULL-extended row as `sum` does, and read the repeated rows as
    # `sum` does.
    "stddev_of_the_left_many_side_from_its_matched_key": (
        "query q:\n" + _CUSTOMER_ORDERS + "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        spread = stddev(orders.amount)\n"
        "        v = variance(orders.amount)\n"
        "        pv = pvariance(orders.amount)\n"
        "        ps = pstdev(orders.amount)\n"
        "        middle = median(orders.amount)\n"
        "        high = quantile(orders.amount, 0.9)\n",
        (),
        None,
    ),
    "stddev_of_the_repeated_side": (
        "query q:\n" + _CUSTOMER_ORDERS + "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        spread = stddev(customers.id)\n"
        "        v = variance(customers.id)\n"
        "        pv = pvariance(customers.region)\n"
        "        ps = pstdev(customers.id)\n"
        "        middle = median(customers.id)\n"
        "        high = quantile(customers.id, 0.9)\n",
        (
            "stddev(customers.id)",
            "variance(customers.id)",
            "pvariance(customers.region)",
            "pstdev(customers.id)",
            "median(customers.id)",
            "quantile(customers.id, 0.9)",
        ),
        "JOIN orders; " + _keyed("orders"),
    ),
    # Where an order is NULL-extended, the `on` of items finds no match, so
    # each item's quantity is None there too.
    "left_many_side_of_a_left_chain": (
        "query q:\n"
        + _CUSTOMER_ORDERS
        + "    left join items on items.order_id == orders.id\n"
        "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        total_qty = sum(items.qty)\n",
        (),
        None,
    ),
    "right_many_side_from_its_matched_key": (
        "query q:\n    from orders\n"
        "    right join customers on orders.customer_id == customers.id\n"
        "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        revenue = sum(orders.amount)\n",
        (),
        None,
    ),
    "left_null_group_key": (
        "query q:\n" + _CUSTOMER_ORDERS + "    group by:\n        orders.customer_id\n"
        "    select:\n        customer_id = orders.customer_id\n"
        "        n_customers = count_distinct(customers.id)\n"
        "        revenue = sum(orders.amount)\n",
        (),
        None,
    ),
    # The anti-join: a never-None field tested `is None` at the top of WHERE
    # keeps only the one row each unmatched customer or order keeps.
    "anti_join_by_a_never_none_field": (
        "query q:\n" + _CUSTOMER_ORDERS + "    where orders.id is None\n"
        "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        n_without = count(customers.id)\n",
        (),
        None,
    ),
    "anti_join_beside_another_conjunct": (
        "query q:\n"
        + _CUSTOMER_ORDERS
        + "    where customers.region is not None and orders.id is None\n"
        "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        n_without = count(customers.id)\n",
        (),
        None,
    ),
    "anti_join_of_the_from_side": (
        "query q:\n    from orders\n"
        "    left join payments on payments.order_id == orders.id\n"
        "    where payments.id is None\n"
        "    group by:\n        orders.customer_id\n"
        "    select:\n        customer_id = orders.customer_id\n"
        "        unpaid_total = sum(orders.amount)\n",
        (),
        None,
    ),
    "anti_join_by_a_nullable_field": (
        "query q:\n" + _CUSTOMER_ORDERS + "    where orders.note is None\n"
        "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        n = count(customers.id)\n",
        ("count(customers.id)",),
        "JOIN orders; " + _keyed("orders"),
    ),
    "anti_join_under_or": (
        "query q:\n"
        + _CUSTOMER_ORDERS
        + "    where orders.id is None or orders.amount > 20\n"
        "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        n = count(customers.id)\n",
        ("count(customers.id)",),
        "JOIN orders; " + _keyed("orders"),
    ),
    # The anti-join determines payments, not orders: a customer with two
    # orders that have no payment is counted twice.
    "anti_join_beside_a_repeating_join": (
        "query q:\n"
        + _CUSTOMER_ORDERS
        + "    left join payments on payments.order_id == orders.id\n"
        "    where payments.id is None\n"
        "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        n = count(customers.id)\n",
        ("count(customers.id)",),
        "JOIN orders; " + _keyed("orders"),
    ),
    "matched_rows_only": (
        "query q:\n    from orders\n"
        "    left join payments on payments.order_id == orders.id\n"
        "    where payments.id is not None\n"
        "    group by:\n        orders.customer_id\n"
        "    select:\n        customer_id = orders.customer_id\n"
        "        paid_total = sum(orders.amount)\n",
        ("sum(orders.amount)",),
        "JOIN payments; " + _keyed("payments"),
    ),
    "max_beside_sum": (
        "query q:\n" + _ORDER_LINES + "    group by:\n        orders.id\n"
        "    select:\n        id = orders.id\n        max_qty = max(items.qty)\n"
        "        total_qty = sum(items.qty)\n",
        ("sum(items.qty)",),
        "JOIN payments; " + _keyed("payments"),
    ),
    # A hand-written WHERE equality still proves nothing.
    "cross_join_with_a_where_equality": (
        "query q:\n    from orders\n    cross join customers\n"
        "    where orders.customer_id == customers.id\n"
        "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        revenue = sum(orders.amount)\n",
        ("sum(orders.amount)",),
        "JOIN customers; " + _keyed("customers"),
    ),
    # A grouped query's GROUP BY keys are a unique key of its rows.
    "grouped_query_matched_on_its_keys_left": (
        _PAID_PER_ORDER + "query q:\n    from orders\n"
        "    left join paid_per_order on paid_per_order.order_id == orders.id\n"
        "    group by:\n        orders.customer_id\n"
        "    select:\n        customer_id = orders.customer_id\n"
        "        revenue = sum(orders.amount)\n"
        "        paid = sum(paid_per_order.paid_sum)\n",
        (),
        None,
    ),
    "grouped_query_matched_on_its_keys_inner": (
        _PAID_PER_ORDER + "query q:\n    from orders\n"
        "    inner join paid_per_order on paid_per_order.order_id == orders.id\n"
        "    group by:\n        orders.customer_id\n"
        "    select:\n        customer_id = orders.customer_id\n"
        "        revenue = sum(orders.amount)\n"
        "        paid = sum(paid_per_order.paid_sum)\n",
        (),
        None,
    ),
    "grouped_query_matched_on_part_of_its_keys": (
        "query per_channel:\n    from payments\n    group by:\n        order_id\n"
        "        channel\n    select:\n        order_id\n        channel\n"
        "        paid_sum = sum(paid)\n"
        "query q:\n    from orders\n"
        "    left join per_channel on per_channel.order_id == orders.id\n"
        "    group by:\n        orders.customer_id\n"
        "    select:\n        customer_id = orders.customer_id\n"
        "        revenue = sum(orders.amount)\n",
        ("sum(orders.amount)",),
        "JOIN per_channel; " + _keyed("per_channel"),
    ),
    "grouped_query_key_selected_twice_matched_on_both": (
        "query paid_twice:\n    from payments\n    group by:\n        order_id\n"
        "    select:\n        order_id\n        oid = order_id\n"
        "        paid_sum = sum(paid)\n"
        "query q:\n    from orders\n"
        "    left join paid_twice on paid_twice.oid == orders.id"
        " and paid_twice.order_id == orders.id\n"
        "    group by:\n        orders.customer_id\n"
        "    select:\n        customer_id = orders.customer_id\n"
        "        revenue = sum(orders.amount)\n",
        (),
        None,
    ),
    # A key selected under two names is one GROUP BY key, never the other
    # one: matched by `on`, the two names leave a row per `channel`, so each
    # order is summed once per channel (0.2.2 took the first two outputs as
    # the key and accepted these with VERIFIED SQL that counts so).
    **{
        f"grouped_query_key_twice_{name}": (
            grouped
            + "query paid_rows:\n    from per_channel\n    select:\n        oid\n"
            f"        o2\n{channel}        paid_sum\n"
            "query q:\n    from paid_rows\n    inner join orders on orders.id == "
            "paid_rows.oid and orders.id == paid_rows.o2\n"
            "    group by:\n        paid_rows.oid\n"
            "    select:\n        oid = paid_rows.oid\n"
            "        revenue = sum(orders.amount)\n",
            ("sum(orders.amount)",),
            "JOIN orders" if not channel else "JOIN orders; " + _keyed("paid_rows"),
        )
        for name, grouped, channel in (
            (
                "beside_another",
                _PER_CHANNEL.format("        channel\n"),
                "        channel\n",
            ),
            ("unselected", _PER_CHANNEL.format(""), ""),
            ("constant", _PER_CHANNEL_LET.format("1"), "        channel\n"),
            ("let", _PER_CHANNEL_LET.format("order_id"), "        channel\n"),
        )
    },
    # Only `and` of `==`, `not (... != ...)` and `is None` fixes a GROUP BY
    # item, and only a closed `Int` form is one to one, not `* 0`: each order
    # is still summed per channel.
    **{
        f"grouped_query_key_twice_{name}": (
            grouped
            + "query paid_rows:\n    from per_channel\n    select:\n        oid\n"
            "        o2\n        channel\n        paid_sum\n"
            "query q:\n    from paid_rows\n    inner join orders on orders.id == "
            "paid_rows.oid and orders.id == paid_rows.o2\n"
            "    group by:\n        paid_rows.oid\n"
            "    select:\n        oid = paid_rows.oid\n"
            "        revenue = sum(orders.amount)\n",
            ("sum(orders.amount)",),
            "JOIN orders; " + _keyed("paid_rows"),
        )
        for name, grouped in (
            (
                "or_filter",
                _PER_CHANNEL.format("        channel\n").replace(
                    "    from payments\n",
                    "    from payments\n    where channel == 1 or channel == 2\n",
                ),
            ),
            ("modulo_key", _PER_CHANNEL_LET.format("order_id % 3")),
            ("times_zero", _PER_CHANNEL_LET.format("id * 0")),
            # `is not None` holds many values: it fixes nothing.
            (
                "not_none_filter",
                _PER_CHANNEL.format("        channel\n").replace(
                    "    from payments\n",
                    "    from payments\n    where channel is not None\n",
                ),
            ),
            (
                "filtered_by_another_key",
                _PER_CHANNEL.format("        channel\n").replace(
                    "    from payments\n",
                    "    from payments\n    where channel == id\n",
                ),
            ),
            # A computed key that reads, in any operand, a field that is no
            # GROUP BY key is not fixed by the keys.
            *(
                (f"reads_paid_{form}", _PER_COMPUTED.format(value))
                for form, value in (
                    ("compared", "order_id < paid"),
                    ("summed", "order_id + paid"),
                    ("member", "order_id in (paid, 7)"),
                    ("conditional", "order_id if paid > 0 else 0"),
                )
            ),
            # Nor is one that WHERE makes equal to another key: each key here
            # is equal to the other's computed key, and fixes nothing.
            (
                "computed_cycle",
                "query per_channel:\n    from payments\n"
                "    let g1 = order_id % 3\n    let g2 = channel % 3\n"
                "    where order_id == g2 and channel == g1\n    group by:\n"
                "        order_id\n        channel\n        g1\n        g2\n"
                "    select:\n        oid = order_id\n        o2 = order_id\n"
                "        channel\n        paid_sum = sum(paid)\n",
            ),
            # `not` of `==` keeps every other channel, `not` of `and` is an
            # `or`, and from 2**53 on two `Int` values have one double.
            *(
                (
                    name,
                    _PER_CHANNEL.format("        channel\n").replace(
                        "    from payments\n",
                        f"    from payments\n    where {where}\n",
                    ),
                )
                for name, where in (
                    ("negated_equality", "not (channel == 1)"),
                    ("negated_and", "not (channel != 1 and order_id != 1)"),
                    ("float_beyond_doubles", "Float(channel) == 9007199254740992.0"),
                )
            ),
        )
    },
    # Nor is `+ 1` of a `Float` key one to one: `j` alone keys no row.
    "grouped_query_key_float_image": (
        "shape Fee:\n    id: Int\n    order_id: Int\n    rate: Float\n"
        '    pk = unique(id)\nsource fees: Fee = postgres.table("fees")\n'
        "query per_rate:\n    from fees\n    let g = rate + 1\n    group by:\n"
        "        rate\n        g\n    select:\n        j = g\n        n = count()\n"
        "query q:\n    from fees\n    let r = per_rate\n"
        "    inner join r on r.j == fees.rate\n    group by:\n"
        "        fees.order_id\n    select:\n        oid = fees.order_id\n"
        "        total = sum(fees.id)\n",
        ("sum(fees.id)",),
        "JOIN r",
    ),
    # A window query keeps its source's key only where it selects it: no
    # `on` matches a key of `r`, so the refusal asks to match none.
    "window_query_without_its_key": (
        "query paid_rows:\n    from payments\n    select:\n        oid = order_id\n"
        "        rn = row_number() window(order by id)\n"
        "query q:\n    from orders\n    let r = paid_rows\n"
        "    inner join r on r.oid == orders.id and r.rn == orders.customer_id\n"
        "    group by:\n        orders.customer_id\n"
        "    select:\n        customer_id = orders.customer_id\n"
        "        revenue = sum(orders.amount)\n",
        ("sum(orders.amount)",),
        "JOIN r; " + _OTHERS_REMEDY,
    ),
    # A reader's own WHERE fixes the other key the same way only: `>` and
    # `or` keep several channels.
    **{
        f"grouped_query_key_twice_reader_{name}": (
            _PER_CHANNEL.format("        channel\n")
            + f"query paid_rows:\n    from per_channel\n    where {where}\n"
            "    select:\n        oid\n        o2\n        channel\n"
            "        paid_sum\n"
            "query q:\n    from paid_rows\n    inner join orders on orders.id == "
            "paid_rows.oid and orders.id == paid_rows.o2\n"
            "    group by:\n        paid_rows.oid\n"
            "    select:\n        oid = paid_rows.oid\n"
            "        revenue = sum(orders.amount)\n",
            ("sum(orders.amount)",),
            "JOIN orders; " + _keyed("paid_rows"),
        )
        for name, where in (
            ("range", "channel > 1"),
            ("or_filter", "channel == 1 or oid == 2"),
        )
    },
    # A `Text` key is fixed by `==` only: `!=` keeps every other label.
    "grouped_query_key_twice_text_unequal": (
        _TAGS.format('label != "a"')
        + "query paid_rows:\n    from per_label\n    select:\n        oid\n"
        "        o2\n        label\n        n\n"
        "query q:\n    from paid_rows\n    inner join orders on orders.id == "
        "paid_rows.oid and orders.id == paid_rows.o2\n"
        "    group by:\n        paid_rows.oid\n"
        "    select:\n        oid = paid_rows.oid\n"
        "        revenue = sum(orders.amount)\n",
        ("sum(orders.amount)",),
        "JOIN orders; " + _keyed("paid_rows"),
    ),
    # A nullable unique key says nothing of rows with a NULL: `is None` of
    # its column leaves several rows per seat.
    "lax_key_null_filter": (
        _SLOTS.format("code is None")
        + "query q:\n    from paid_rows\n    inner join orders on orders.id == "
        "paid_rows.oid and orders.id == paid_rows.o2\n"
        "    group by:\n        paid_rows.oid\n"
        "    select:\n        oid = paid_rows.oid\n"
        "        revenue = sum(orders.amount)\n",
        ("sum(orders.amount)",),
        "JOIN orders",
    ),
    # Nor by a reader's WHERE: `rate == 0.0` keeps 0.0 and -0.0.
    "grouped_query_key_twice_reader_float_key": (
        "shape Fee:\n    id: Int\n    order_id: Int\n    rate: Float\n"
        '    pk = unique(id)\nsource fees: Fee = postgres.table("fees")\n'
        "query per_rate:\n    from fees\n    group by:\n        order_id\n"
        "        rate\n    select:\n        oid = order_id\n        o2 = order_id\n"
        "        rate\n        n = count()\n"
        "query paid_rows:\n    from per_rate\n    where rate == 0.0\n"
        "    select:\n        oid\n        o2\n        rate\n        n\n"
        "query q:\n    from paid_rows\n    inner join orders on orders.id == "
        "paid_rows.oid and orders.id == paid_rows.o2\n"
        "    group by:\n        paid_rows.oid\n"
        "    select:\n        oid = paid_rows.oid\n"
        "        revenue = sum(orders.amount)\n",
        ("sum(orders.amount)",),
        "JOIN orders; " + _keyed("paid_rows"),
    ),
    # A `Float` key is not fixed by `==`: `0.0 == -0.0`.
    "grouped_query_key_twice_float_constant": (
        "shape Fee:\n    id: Int\n    order_id: Int\n    rate: Float\n"
        '    pk = unique(id)\nsource fees: Fee = postgres.table("fees")\n'
        "query per_rate:\n    from fees\n    where rate == 1\n    group by:\n"
        "        order_id\n        rate\n    select:\n        oid = order_id\n"
        "        o2 = order_id\n        rate\n        n = count()\n"
        "query paid_rows:\n    from per_rate\n    select:\n        oid\n"
        "        o2\n        rate\n        n\n"
        "query q:\n    from paid_rows\n    inner join orders on orders.id == "
        "paid_rows.oid and orders.id == paid_rows.o2\n"
        "    group by:\n        paid_rows.oid\n"
        "    select:\n        oid = paid_rows.oid\n"
        "        revenue = sum(orders.amount)\n",
        ("sum(orders.amount)",),
        "JOIN orders; " + _keyed("paid_rows"),
    ),
    # A reader that lists the key of `per_order_channel` in another order
    # keeps it, so the refusal names the JOIN (0.2.2 raised a traceback).
    "grouped_query_reader_reorders_its_key": (
        _PER_ORDER_CHANNEL
        + "query paid_rows:\n    from per_order_channel\n    select:\n"
        "        channel\n        oid\n        paid_sum\n"
        "query q:\n    from paid_rows\n"
        "    inner join orders on orders.customer_id == paid_rows.channel\n"
        "    group by:\n        paid_rows.oid\n"
        "    select:\n        oid = paid_rows.oid\n"
        "        revenue = sum(orders.amount)\n",
        ("sum(orders.amount)",),
        "JOIN orders; " + _keyed("paid_rows"),
    ),
    "grouped_query_in_from": (
        _PAID_PER_ORDER + "query q:\n    from paid_per_order\n"
        "    inner join orders on orders.id == paid_per_order.order_id\n"
        "    group by:\n        orders.customer_id\n"
        "    select:\n        customer_id = orders.customer_id\n"
        "        paid = sum(paid_per_order.paid_sum)\n",
        (),
        None,
    ),
}


@pytest.mark.parametrize("name", _JOINED_PROOFS)
def test_joined_aggregates_admit_exactly_their_proved_rows(
    tmp_path: Path, name: str
) -> None:
    """Both modes admit a set-insensitive aggregate over any JOIN, an
    aggregate of the many side of a LEFT or RIGHT JOIN whose `on` matches the
    other side's key (its NULL-extended row is NULL in the argument, also
    through a later `on` that ties the argument's input to it), an anti-join
    through a never-None field tested `is None` at the top of WHERE, and a
    JOIN whose `on` matches every output that selects a GROUP BY key of a
    grouped query, and the two-level route of a refused average; each real
    fan-out neighbour stays refused with the same clause."""

    body, calls, clause = _JOINED_PROOFS[name]
    source = _JOINED_ROWS + body
    lines = source.splitlines()

    def at(call: str) -> tuple[int, int]:
        (line,) = (number for number, text in enumerate(lines, 1) if call in text)
        return line, lines[line - 1].index(call) + 1

    # Where no input's key would close the rule, a single file names no
    # remedy, while a project names the others; nor does it read the key of
    # a query that a project materializes, which a project names.
    single = (
        clause.split("; ")[0]
        if clause is not None
        and (
            clause.endswith(f"; {_OTHERS_REMEDY}")
            or any(_keyed(name) in clause for name in _MATERIALIZED)
        )
        else clause
    )
    assert _single_file_check(source) == [
        (
            "PIE-S2381",
            f"An aggregate may read rows repeated by {single}{_ROUTE}",
            *at(call),
        )
        for call in calls
    ]
    assert _fanout_check(tmp_path, name, source) == (
        []
        if clause is None
        else [
            (
                "PIE-S2333",
                f"{_UNAVAILABLE}q (an aggregate may read rows repeated by {clause})",
            )
        ]
    )


# A grouped query whose GROUP BY key `order_id` is selected under each
# spelling, and the output a LEFT JOIN's `on` matches.
_GROUPED_KEY_SPELLINGS: dict[str, tuple[str, str]] = {
    "field_twice": (
        "    group by:\n        order_id\n"
        "    select:\n        order_id\n        oid = order_id\n",
        "oid",
    ),
    "let_key": (
        "    let oid = order_id\n    group by:\n        oid\n    select:\n        oid\n",
        "oid",
    ),
    "let_beside_field": (
        "    let oid = order_id\n    group by:\n        order_id\n"
        "    select:\n        order_id\n        oid\n",
        "order_id",
    ),
    "let_renamed_beside_field": (
        "    let oid = order_id\n    group by:\n        oid\n"
        "    select:\n        x = oid\n        order_id\n",
        "x",
    ),
    "computed_key": (
        "    let oid = order_id + 0\n    group by:\n        oid\n    select:\n        oid\n",
        "oid",
    ),
}


@pytest.mark.parametrize("name", _GROUPED_KEY_SPELLINGS)
def test_a_grouped_key_is_one_value_class_however_it_is_selected(
    tmp_path: Path, name: str
) -> None:
    """In a project, every output that selects a GROUP BY key, as the field,
    under another name, through a `let` that renames the field or as the
    `let` of a computed key, is one value class of the grouped query, so its
    key stays minimal and an `on` that matches any one of them proves that a
    LEFT JOIN onto it repeats no row (before: no key for a `let` name, and a
    key that needed every name). A single file still asks for every name it
    selects as the key's plain read."""

    grouped, column = _GROUPED_KEY_SPELLINGS[name]
    source = (
        _JOINED_ROWS
        + "query paid:\n    from payments\n"
        + grouped
        + "        paid_sum = sum(paid)\n"
        + "query q:\n    from orders\n"
        f"    left join paid on paid.{column} == orders.id\n"
        "    group by:\n        orders.customer_id\n"
        "    select:\n        customer_id = orders.customer_id\n"
        "        revenue = sum(orders.amount)\n"
    )
    root = tmp_path / name
    root.mkdir()
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (root / "main.pietto").write_text(source, encoding="utf-8")
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(root))
    )
    assert type(completed) is ProjectConcreteCompletedSemanticResult
    assert completed.diagnostics == ()
    ((paid, keys),) = (
        (properties, properties.keys)
        for region in completed.effective_outputs.current_regions
        if region.ledger.owner.identity.declared_name == "q"
        for properties in region.input_properties[1:]
    )
    selected = {"order_id", "oid", "x"}
    ((key,),) = (tuple(key.determinants) for key in keys)
    assert {member.evidence.name for member in key.members} == {
        item.evidence.name for item in paid.fields
    } & selected
    if name == "field_twice":
        line = source.splitlines().index("        revenue = sum(orders.amount)") + 1
        assert _single_file_check(source) == [
            (
                "PIE-S2381",
                "An aggregate may read rows repeated by JOIN paid" + _ROUTE,
                line,
                19,
            )
        ]


# Queries over payments grouped by order and channel whose rows have a key
# that `on` matches, so `q` sums each order once: each checks in a project.
_PER_PAYMENT = (
    "query per_payment:\n    from payments\n    group by:\n        id\n"
    "        channel\n    select:\n        oid = id\n        o2 = id\n"
    "        channel\n        paid_sum = sum(paid)\n"
)
_KEPT_ROWS: dict[str, tuple[str, str]] = {
    # `select distinct` keeps one row per (oid, o2), which is one value:
    # accepted by 0.2.2 through the first two outputs, which happened to be
    # the reader's whole row.
    "distinct_names": (
        _PER_CHANNEL.format("        channel\n")
        + "query paid_rows:\n    from per_channel\n    select distinct:\n"
        "        oid\n        o2\n",
        "sum(orders.amount)",
    ),
    # The same with the key named once: refused by 0.2.2.
    "distinct_one_name": (
        _PER_CHANNEL.format("        channel\n")
        + "query paid_rows:\n    from per_channel\n    select distinct:\n"
        "        oid\n        o2 = oid\n",
        "sum(orders.amount)",
    ),
    # `id` is a key of payments inside the GROUP BY items, so it is a key of
    # the groups, through a reader, `select distinct` or INTERSECT.
    **{
        f"input_key_{name}": (_PER_PAYMENT + reader, "sum(orders.amount)")
        for name, reader in (
            (
                "plain",
                "query paid_rows:\n    from per_payment\n    select:\n        oid\n"
                "        o2\n        channel\n        paid_sum\n",
            ),
            (
                "distinct",
                "query paid_rows:\n    from per_payment\n    select distinct:\n"
                "        oid\n        o2\n        channel\n        paid_sum\n",
            ),
            (
                "intersect",
                "query paid_rows:\n    intersect distinct per_payment, per_payment\n",
            ),
        )
    },
    # An EXCEPT ALL whose left rows have no key is its own row domain, so a
    # set-insensitive aggregate over a JOIN onto it checks: accepted by 0.2.2
    # through the first two outputs.
    "except_all": (
        _PER_CHANNEL.format("")
        + "query paid_rows:\n    except all per_channel, per_channel\n",
        "count_distinct(orders.id)",
    ),
    # A key's columns are a set: a reader that lists them in another order
    # keeps the key (0.2.2 raised a traceback), as does `select distinct`
    # (before: its row key and the imaged key cancelled each other).
    **{
        f"{name}_reordered": (
            _PER_ORDER_CHANNEL
            + f"query paid_rows:\n    from per_order_channel\n    {select}:\n"
            "        o2 = channel\n        oid\n",
            "sum(orders.amount)",
        )
        for name, select in (("names", "select"), ("distinct", "select distinct"))
    },
    # At most one row is keyed by no column: a `limit 1` (accepted by 0.2.2
    # through the first two outputs) and an EXCEPT of a query by itself.
    "limit_one": (
        _PER_CHANNEL.format("        channel\n")
        + "    order by:\n        oid\n        channel\n    limit 1\n"
        + "query paid_rows:\n    from per_channel\n    select:\n        oid\n"
        "        o2\n        channel\n        paid_sum\n",
        "sum(orders.amount)",
    ),
    "except_self": (
        _PER_CHANNEL.format("        channel\n")
        + "query paid_rows:\n    except all per_channel, per_channel\n",
        "sum(orders.amount)",
    ),
    # WHERE or HAVING fixes the other GROUP BY item to a constant, or makes it
    # equal to the key; or it is computed from the key: the key alone keys
    # the groups (all accepted by 0.2.2 through the first two outputs).
    **{
        f"fixed_{name}": (
            _PER_CHANNEL.format("        channel\n").replace(
                "    from payments\n", "    from payments\n" + where
            )
            + having
            + "query paid_rows:\n    from per_channel\n    select:\n"
            "        oid\n        o2\n        channel\n        paid_sum\n",
            "sum(orders.amount)",
        )
        for name, where, having in (
            ("where", "    where channel == 1\n", ""),
            ("where_and", "    where channel == 2 and paid is not None\n", ""),
            ("equal", "    where channel == order_id\n", ""),
            ("having", "", "    having:\n        channel == 1\n"),
        )
    },
    "fixed_null": (
        "query per_paid:\n    from payments\n    where paid is None\n"
        "    group by:\n        order_id\n        paid\n    select:\n"
        "        oid = order_id\n        o2 = order_id\n        paid\n"
        "        n = count()\n"
        "query paid_rows:\n    from per_paid\n    select:\n        oid\n"
        "        o2\n        paid\n        n\n",
        "sum(orders.amount)",
    ),
    **{
        f"computed_from_key{name}": (
            f"query per_next:\n    from payments\n    let next = {value}\n"
            "    group by:\n        order_id\n        next\n    select:\n"
            "        oid = order_id\n        o2 = order_id\n        next\n"
            "        paid_sum = sum(paid)\n"
            "query paid_rows:\n    from per_next\n    select:\n        oid\n"
            "        o2\n        next\n        paid_sum\n",
            "sum(orders.amount)",
        )
        # Any value computed from `Int` keys alone is fixed by them.
        for name, value in (
            ("", "order_id + 1"),
            ("_modulo", "order_id % 3"),
            ("_square", "order_id * order_id"),
            ("_coalesced", "coalesce(order_id, 0)"),
        )
    },
    # A negative literal is an `Int` literal; WHERE names a computed key
    # through a `let` alias of it.
    "fixed_negative": (
        _PER_CHANNEL.format("        channel\n").replace(
            "    from payments\n", "    from payments\n    where channel == -1\n"
        )
        + "query paid_rows:\n    from per_channel\n    select:\n"
        "        oid\n        o2\n        channel\n        paid_sum\n",
        "sum(orders.amount)",
    ),
    "fixed_alias_of_computed": (
        "query per_next:\n    from payments\n    let next = id + 1\n"
        "    let named = next\n    where named == 5\n"
        "    group by:\n        order_id\n        next\n    select:\n"
        "        oid = order_id\n        o2 = order_id\n        next\n"
        "        paid_sum = sum(paid)\n"
        "query paid_rows:\n    from per_next\n    select:\n        oid\n"
        "        o2\n        next\n        paid_sum\n",
        "sum(orders.amount)",
    ),
    # A key computed one to one from `id`, a key of payments, keys the groups
    # as `id` does: `+`, `-` or `*` by a nonzero literal, or `-`.
    **{
        f"injective_{name}": (
            f"query per_payment:\n    from payments\n    let k = {value}\n"
            "    group by:\n        k\n        channel\n    select:\n"
            "        oid = k\n        o2 = k\n        channel\n"
            "        paid_sum = sum(paid)\n"
            "query paid_rows:\n    from per_payment\n    select:\n        oid\n"
            "        o2\n        channel\n        paid_sum\n",
            "sum(orders.amount)",
        )
        for name, value in (
            ("plus", "id + 1"),
            ("zero", "id + 0"),
            ("times", "2 * id"),
            ("minus", "-(id - 3)"),
            ("negative", "id * -1"),
        )
    },
    # WHERE fixes the other GROUP BY item to one value also as a `Text` key
    # equal to a `Text` literal, which every target compares under its binary
    # collation, as `Float(x) == c` of an `Int` key with |c| below 2**53, and
    # as `not (x != c)`; and a reader's own WHERE fixes a column of its
    # input's key, through a `let` alias too (all accepted by 0.2.2 through
    # the first two outputs).
    "fixed_text": (
        _TAGS.format('label == "a"')
        + "query paid_rows:\n    from per_label\n    select:\n        oid\n"
        "        o2\n        label\n        n\n",
        "sum(orders.amount)",
    ),
    # HAVING fixes it the same way, by the key's output name.
    "fixed_text_having": (
        _TAGS.replace("    where {}\n", "")
        + '    having:\n        label == "a"\n'
        + "query paid_rows:\n    from per_label\n    select:\n        oid\n"
        "        o2\n        label\n        n\n",
        "sum(orders.amount)",
    ),
    **{
        f"fixed_{name}": (
            _PER_CHANNEL.format("        channel\n").replace(
                "    from payments\n", f"    from payments\n    where {where}\n"
            )
            + "query paid_rows:\n    from per_channel\n    select:\n"
            "        oid\n        o2\n        channel\n        paid_sum\n",
            "sum(orders.amount)",
        )
        for name, where in (
            ("float_image", "Float(channel) == -2.0"),
            ("not_unequal", "not (channel != 1)"),
        )
    },
    **{
        f"fixed_by_reader{name}": (
            _PER_CHANNEL.format("        channel\n")
            + f"query paid_rows:\n    from per_channel\n{where}"
            "    select:\n        oid\n        o2\n        channel\n"
            "        paid_sum\n",
            "sum(orders.amount)",
        )
        for name, where in (
            ("", "    where channel == 1\n"),
            ("_alias", "    let c = channel\n    where not (c != 1)\n"),
            ("_dotted", "    where per_channel.channel == 1\n"),
            ("_float_image", "    where Float(channel) == 1.0\n"),
        )
    },
    "fixed_by_reader_null": (
        "query per_paid:\n    from payments\n    group by:\n        order_id\n"
        "        paid\n    select:\n        oid = order_id\n        o2 = order_id\n"
        "        paid\n        n = count()\n"
        "query paid_rows:\n    from per_paid\n    where paid is None\n"
        "    select:\n        oid\n        o2\n        paid\n        n\n",
        "sum(orders.amount)",
    ),
    # A nullable unique key holds without a column fixed to a value, as
    # every row then has one.
    "lax_key_fixed": (_SLOTS.format("code == 1"), "sum(orders.amount)"),
    # A nullable unique key inside the GROUP BY items keys the groups whose
    # key is not NULL, which `==` alone matches (0.2.2 took the first two
    # outputs as the key).
    "lax_input_key": (
        "shape Refund:\n    id: Int\n    payment_id: Int | None\n"
        "    channel: Int\n    pk = unique(id)\n"
        "    by_payment = unique(payment_id)\n"
        'source refunds: Refund = postgres.table("refunds")\n'
        "query per_refund:\n    from refunds\n    group by:\n        payment_id\n"
        "        channel\n    select:\n        oid = payment_id\n"
        "        o2 = payment_id\n        channel\n        n = count()\n"
        "query paid_rows:\n    from per_refund\n    select:\n        oid\n"
        "        o2\n        channel\n        n\n",
        "sum(orders.amount)",
    ),
}


@pytest.mark.parametrize("name", _KEPT_ROWS)
def test_a_query_over_a_grouped_query_keeps_the_keys_its_rows_have(
    tmp_path: Path, name: str
) -> None:
    """A query over a grouped query that selects its key twice keeps the keys
    its rows have, by `select distinct`, by an input key inside the GROUP BY
    items or as an EXCEPT ALL's own rows, so `q` checks where `on` matches
    them, while the same readers of every row stay refused (the
    double-counting cases of `_JOINED_PROOFS`)."""

    body, aggregate = _KEPT_ROWS[name]
    source = (
        _JOINED_ROWS
        + body
        + "query q:\n    from paid_rows\n    inner join orders on orders.id == "
        "paid_rows.oid and orders.id == paid_rows.o2\n"
        "    group by:\n        paid_rows.oid\n"
        f"    select:\n        oid = paid_rows.oid\n        revenue = {aggregate}\n"
    )
    assert _fanout_check(tmp_path, name, source) == []
    # A single file keeps its rules: no DISTINCT or set operation (PIE-S2334)
    # and no key of a query over a grouped one (PIE-S2381).
    codes = [d[0] for d in _single_file_check(source)]
    assert codes == (
        ["PIE-S2334"] * 2
        if "intersect" in body or "except" in body
        else ["PIE-S2334", "PIE-S2381"]
        if "distinct" in body
        else ["PIE-S2381"]
    )


@pytest.mark.parametrize(
    "aggregate,clause",
    (("count_distinct(orders.id)", None), ("sum(orders.amount)", "JOIN orders")),
)
def test_a_keyless_except_all_is_its_own_row_domain(
    tmp_path: Path, aggregate: str, clause: str | None
) -> None:
    """Payment rows less those of channel 1 keep no key, so which of two equal
    rows survives is no fact: the EXCEPT ALL's rows are their own domain. An
    aggregate that repeated rows cannot change checks over a JOIN onto them,
    and another names the JOIN that repeats its rows (before: neither had a
    grain, and both were a bare PIE-S2333)."""

    rows = "    select:\n        oid = order_id\n        o2 = order_id\n"
    source = (
        _JOINED_ROWS
        + "query paid_all:\n    from payments\n"
        + rows
        + "query paid_one:\n    from payments\n    where channel == 1\n"
        + rows
        + "query paid_rows:\n    except all paid_all, paid_one\n"
        "query q:\n    from paid_rows\n    inner join orders on orders.id == "
        "paid_rows.oid and orders.id == paid_rows.o2\n"
        "    group by:\n        paid_rows.oid\n"
        f"    select:\n        oid = paid_rows.oid\n        revenue = {aggregate}\n"
    )
    assert _fanout_check(tmp_path, "rows", source) == (
        []
        if clause is None
        else [
            (
                "PIE-S2333",
                f"{_UNAVAILABLE}q (an aggregate may read rows repeated by {clause})",
            )
        ]
    )


_MATCH_MISSED = (
    "read no row that JOIN {} keeps without a match, use `any(...)` for an "
    "input that only filters rows, or aggregate in a separate query first"
)
# Rows that no column keys: a relation of at most one row that a JOIN
# NULL-extends (the LEFT JOIN keeps every order, so the JOIN onto customers
# repeats them; a FULL JOIN of two keeps two rows where neither matches),
# an INTERSECT ALL of a query by itself, which keeps its rows, and an EXCEPT
# of a query by itself that reads a capturing let's `limit`, which MySQL may
# run again in each read and which may then pick other tied rows.
_NO_EMPTY_KEY: dict[str, tuple[str, str]] = {
    "left_one_row": (
        _FIRST_PAYMENT + "query q:\n    from orders\n    let f = first_payment\n"
        "    left join f on f.id == orders.id\n"
        "    inner join customers on customers.id == orders.customer_id\n"
        "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        n = count(customers.id)\n",
        "JOIN customers; " + _MATCH_MISSED.format("f"),
    ),
    "full_two_one_rows": (
        _FIRST_PAYMENT + "query first_item:\n    from items\n    select:\n"
        "        id\n        order_id\n    order by:\n        id desc\n"
        "    limit 1\n"
        "query q:\n    from first_payment\n    let i = first_item\n"
        "    full join i on i.id == first_payment.id\n"
        "    inner join orders on orders.id == first_payment.order_id or "
        "orders.id == i.order_id\n"
        "    group by:\n        orders.customer_id\n"
        "    select:\n        customer_id = orders.customer_id\n"
        "        n = count(orders.id)\n",
        "JOIN orders; " + _MATCH_MISSED.format("i"),
    ),
    "intersect_self": (
        _PER_CHANNEL.format("        channel\n")
        + "query paid_rows:\n    intersect all per_channel, per_channel\n"
        "query q:\n    from paid_rows\n    inner join orders on orders.id == "
        "paid_rows.oid and orders.id == paid_rows.o2\n"
        "    group by:\n        paid_rows.oid\n"
        "    select:\n        oid = paid_rows.oid\n"
        "        revenue = sum(orders.amount)\n",
        "JOIN orders",
    ),
    # The let joined LATERAL in the query itself, or read by `scalar` in a
    # query that another query reads.
    **{
        f"except_self_{name}": (
            "query picked:\n    let pick:\n        capture customers\n"
            "        from orders\n        where orders.customer_id == customers.id\n"
            "        select:\n            amount\n        limit 1\n"
            f"    from customers\n{read}"
            f"query gone:\n    except all {operand}, {operand}\n"
            "query q:\n    from orders\n"
            "    inner join gone on gone.amount == orders.amount\n"
            "    group by:\n        orders.customer_id\n"
            "    select:\n        customer_id = orders.customer_id\n"
            "        n = count(orders.id)\n",
            "JOIN gone",
        )
        for name, read, operand in (
            (
                "lateral_limit",
                "    let o = pick\n    inner join o on True\n"
                "    select:\n        id\n        amount = o.amount\n",
                "picked",
            ),
            (
                "reads_scalar_limit",
                "    select:\n        id\n        amount = scalar pick.amount\n"
                "query wrapped:\n    from picked\n    select:\n        id\n"
                "        amount\n",
                "wrapped",
            ),
        )
    },
}


@pytest.mark.parametrize("name", _NO_EMPTY_KEY)
def test_rows_that_no_column_keys_stay_refused(tmp_path: Path, name: str) -> None:
    """The key with no column holds only where a relation keeps at most one
    row: not on the rows a JOIN NULL-extends, nor on an INTERSECT ALL of a
    query by itself, nor on an EXCEPT of a query by itself that reads a
    capturing let's `limit`, unlike an EXCEPT of another query."""

    body, clause = _NO_EMPTY_KEY[name]
    assert _fanout_check(tmp_path, name, _JOINED_ROWS + body) == [
        (
            "PIE-S2333",
            f"{_UNAVAILABLE}q (an aggregate may read rows repeated by {clause})",
        )
    ]


def _wide_group(tmp_path: Path, n: int, column: str):
    """`q`'s diagnostics, and the key count of `wide` as `q` reads it, where
    `wide` groups by `x1`..`xn` and `ji = xi + 1`, which determine each
    other, and `q`'s `on` matches `xi` or `ji` (`column`) of each pair."""

    fields = "".join(f"    x{i}: Int\n" for i in range(1, n + 1))
    lets = "".join(f"    let j{i} = x{i} + 1\n" for i in range(1, n + 1))
    keys = "".join(f"        x{i}\n        j{i}\n" for i in range(1, n + 1))
    on = " and ".join(f"t.x{i} == w.{column}{i}" for i in range(1, n + 1))
    root = tmp_path / f"{n}_{column}"
    root.mkdir()
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (root / "main.pietto").write_text(
        f"shape Row:\n    id: Int\n{fields}    row_key = unique(id)\n"
        'source t: Row = postgres.table("t")\n'
        f"query wide:\n    from t\n{lets}    group by:\n{keys}"
        f"    select:\n{keys}        n = count()\n"
        f"query q:\n    from t\n    let w = wide\n    inner join w on {on}\n"
        "    group by t.id\n    select:\n        id = t.id\n"
        "        total = sum(t.x1)\n",
        encoding="utf-8",
    )
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(root))
    )
    if completed.diagnostics:
        return [(d.code, d.message) for d in completed.diagnostics], ()
    assert type(completed) is ProjectConcreteCompletedSemanticResult
    return [], tuple(
        len(properties.keys)
        for region in completed.effective_outputs.current_regions
        if region.ledger.owner.identity.declared_name == "q"
        for properties in region.input_properties[1:]
    )


@pytest.mark.parametrize("n", (4, 5, 20))
def test_keys_that_determine_each_other_key_a_wide_group_boundedly(
    tmp_path: Path, n: int
) -> None:
    """Every choice of `xi` or `ji` keys `wide`'s groups while the choices
    number at most 16, so an `on` matching the `ji` checks; with more, only
    the first GROUP BY key of each pair keys them, so `check` stays linear
    in `n` (before: 2**n keys, 87 s at n = 13)."""

    assert _wide_group(tmp_path, n, "x") == ([], (16 if n == 4 else 1,))
    assert _wide_group(tmp_path, n, "j")[0] == (
        []
        if n == 4
        else [
            (
                "PIE-S2333",
                f"{_UNAVAILABLE}q (an aggregate may read rows repeated by JOIN w; "
                + _keyed("w")
                + ")",
            )
        ]
    )


_PAIRED_GROUPS = (
    "".join(
        f"query w{g}:\n    from t\n    let j1 = y1 + 1\n    let j2 = y2 + 1\n"
        "    group by:\n        y1\n        j1\n        y2\n        j2\n"
        "    select:\n        y1\n        j1\n        y2\n        j2\n        n = count()\n"
        for g in range(1, 9)
    )
    + "query q:\n    from t\n"
    + "".join(
        f"    let a{g} = w{g}\n    inner join a{g} on a{g}.n == t.key\n"
        for g in range(1, 9)
    )
)
# `u` keeps `g`'s key `id`, as `main` keys it, or `j`, which `select distinct`
# keys as `main` does; `q` JOINs it and then `t`, with three keys, three times.
_KEPT_KEY = (
    "query u:\n    from g\n    select{}:\n        {}\n        n\n"
    "query q:\n    from t\n    let x = u\n    inner join x on x.n == t.key\n"
    + "".join(
        f"    let {a} = t\n    inner join {a} on {a}.key == t.key\n" for a in "abc"
    )
)


@pytest.mark.parametrize(
    ("body", "counts"),
    (
        (_PAIRED_GROUPS, (12, 48, 3, 12, 48, 3, 12, 48)),
        (
            "query g:\n    from t\n    let j = id + 1\n    group by:\n        j\n"
            "        id\n    select:\n        j\n        id\n        n = count()\n"
            + _KEPT_KEY.format("", "id"),
            (3, 9, 27, 81),
        ),
        (
            "query g:\n    from t\n    let j = x1 + 1\n    group by:\n        x1\n"
            "        j\n    select:\n        x1\n        j\n        n = count()\n"
            + _KEPT_KEY.format(" distinct", "j"),
            (3, 9, 27, 81),
        ),
    ),
    ids=("paired_groups", "input_key_image", "distinct"),
)
def test_keys_that_determine_each_other_never_multiply_over_joins(
    tmp_path: Path, body: str, counts: tuple[int, ...]
) -> None:
    """A JOIN pairs every key of one input with every key of the other while
    the pairs number at most 64, and past that only the keys that `main`
    gave: eight JOINs of `t`, with three keys, onto groups by two pairs `yi`,
    `ji = yi + 1` keep a few keys (before: 3 * 4**8 at the last, no check in
    240 s), while a key that `main` gave, which a projection or DISTINCT
    keeps, pairs with every key of `t` as before."""

    root = tmp_path / "joins"
    root.mkdir()
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (root / "main.pietto").write_text(
        "shape Row:\n    id: Int\n    key: Int | None\n    x1: Int\n    x2: Int\n"
        "    y1: Int\n    y2: Int\n    row_key = unique(id)\n"
        "    x1_key = unique(x1)\n    x2_key = unique(x2)\n"
        'source t: Row = postgres.table("t")\n'
        + body
        + "    select:\n        id = t.id\n",
        encoding="utf-8",
    )
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(root))
    )
    assert type(completed) is ProjectConcreteCompletedSemanticResult
    assert not completed.diagnostics
    assert (
        tuple(
            len(properties.relational.keys)
            for region in completed.effective_outputs.current_regions
            if region.ledger.owner.identity.declared_name == "q"
            for properties in region.join_properties
        )
        == counts
    )


@pytest.mark.parametrize("fields", (1, 3))
def test_an_input_key_keys_wide_groups_by_the_fields_it_names(
    tmp_path: Path, fields: int
) -> None:
    """Where an input key's images number more than 16, the groups are keyed
    by the first of each field's images and also, as `main` keyed them, by
    the GROUP BY keys that compare the fields themselves, though closed forms
    of them come first: `wide` groups by 16 forms of `x1` and then `x1`, or
    by two forms before each of `x1`..`x3`, and `q`'s `on` matching the
    fields checks (before: PIE-S2333)."""

    names = tuple(f"x{i}" for i in range(1, fields + 1))
    forms = tuple(
        (f"{x}_{k}", f"{x} + {k}")
        for x in names
        for k in range(1, 17 if fields == 1 else 3)
    )
    keys = "".join(
        f"        {name}\n"
        for x in names
        for name in (*(n for n, _ in forms if n.startswith(x + "_")), x)
    )
    assert (
        _fanout_check(
            tmp_path,
            "wide",
            "shape Row:\n    id: Int\n    key: Int | None\n    x1: Int\n    x2: Int\n"
            f"    x3: Int\n    row_key = unique(id)\n    x_key = unique({', '.join(names)})\n"
            'source t: Row = postgres.table("t")\n'
            "query wide:\n    from t\n"
            + "".join(f"    let {name} = {form}\n" for name, form in forms)
            + f"    group by:\n{keys}    select:\n{keys}        n = count()\n"
            "query q:\n    from t\n    let w = wide\n    inner join w on "
            + " and ".join(f"w.{x} == t.{x}" for x in names)
            + "\n    group by t.key\n    select:\n        k = t.key\n"
            "        c = count(t.id)\n",
        )
        == []
    )


def test_keys_that_determine_each_other_never_multiply_over_groupings(
    tmp_path: Path,
) -> None:
    """A grouping keys its groups by every choice only while the choices of
    all its keys number at most 64, and past that only by the first choice of
    those that `main` gave: five nested groupings, each by every column `c`
    of the last after `c + 1`, keep a few keys (before: 4**5), and `q`'s
    `on` matching the key `main` gave checks."""

    source = (
        "shape Row:\n    id: Int\n    x1: Int\n    x2: Int\n"
        "    row_key = unique(id)\n    k = unique(x1, x2)\n"
        'source t: Row = postgres.table("t")\n'
    )
    columns, previous = ("x1", "x2"), "t"
    for level in range(1, 6):
        items = tuple(n for c in columns for n in (f"{c}_{level}", c))
        listed = "".join(f"        {n}\n" for n in items)
        source += (
            f"query g{level}:\n    from {previous}\n"
            + "".join(f"    let {c}_{level} = {c} + 1\n" for c in columns)
            + f"    group by:\n{listed}    select:\n{listed}        n{level} = count()\n"
        )
        columns, previous = items, f"g{level}"
    source += (
        "query q:\n    from t\n    let w = g5\n"
        "    inner join w on w.x1 == t.x1 and w.x2 == t.x2\n"
        "    group by t.id\n    select:\n        id = t.id\n        total = sum(t.x1)\n"
    )
    root = tmp_path / "nested"
    root.mkdir()
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (root / "main.pietto").write_text(source, encoding="utf-8")
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(check_project_parse_only(root))
    )
    assert type(completed) is ProjectConcreteCompletedSemanticResult
    assert not completed.diagnostics
    assert tuple(
        len(properties.keys)
        for region in completed.effective_outputs.current_regions
        if region.ledger.owner.identity.declared_name == "q"
        for properties in region.input_properties[1:]
    ) == (20,)


def test_an_outer_match_already_in_on_is_not_asked_for_again(
    tmp_path: Path,
) -> None:
    """Where a LEFT JOIN's `on` already matches the earlier key but the
    aggregate also counts the row a customer without orders keeps, the
    refusal names those rows, not the key; a single file also refuses the
    expression argument (PIE-S2315), where a project reports that alone."""

    source = (
        _JOINED_ROWS
        + "query q:\n"
        + _CUSTOMER_ORDERS
        + "    group by:\n        customers.region\n"
        "    select:\n        region = customers.region\n"
        "        n_rows = count(coalesce(orders.amount, 0))\n"
    )
    line = source.splitlines().index(
        "        n_rows = count(coalesce(orders.amount, 0))"
    )
    unsupported = (
        "PIE-S2315",
        "Aggregate function count requires a direct field argument; expression "
        "arguments are not supported yet",
        line + 1,
        18,
    )
    assert _single_file_check(source) == [
        unsupported,
        (
            "PIE-S2381",
            "An aggregate may read rows repeated by JOIN orders; read no row that "
            f"JOIN orders keeps without a match, {_OTHERS_REMEDY}{_ROUTE}",
            line + 1,
            18,
        ),
    ]
    assert _fanout_check(tmp_path, "outer", source) == [unsupported[:2]]


@pytest.mark.parametrize(
    ("joins", "aggregate", "repeating"),
    (
        (
            "    full join orders on orders.customer_id == customers.id\n",
            "revenue = sum(orders.amount)",
            "orders",
        ),
        (
            "    left join orders on orders.customer_id == customers.id\n"
            "    full join items on items.order_id == orders.id\n",
            "total_qty = sum(items.qty)",
            "items",
        ),
    ),
)
def test_a_full_join_match_already_in_on_names_only_the_other_remedies(
    tmp_path: Path, joins: str, aggregate: str, repeating: str
) -> None:
    """Nothing proves a FULL JOIN's match of an earlier input's key, so where
    its `on` already matches the key of customers, or of orders after a LEFT
    JOIN whose match of customers' key holds on every row the aggregate reads
    (items is None on each row that JOIN keeps without a match), neither mode
    asks for a key again or names rows to skip: both name only the other
    remedies."""

    source = (
        _JOINED_ROWS + "query q:\n    from customers\n" + joins + "    group by:\n"
        "        customers.region\n"
        "    select:\n        region = customers.region\n"
        f"        {aggregate}\n"
    )
    clause = f"JOIN {repeating}; {_OTHERS_REMEDY}"
    line = source.splitlines().index(f"        {aggregate}") + 1
    column = aggregate.index("sum(") + 9
    assert _single_file_check(source) == [
        (
            "PIE-S2381",
            f"An aggregate may read rows repeated by {clause}{_ROUTE}",
            line,
            column,
        )
    ]
    assert _fanout_check(tmp_path, "full", source) == [
        (
            "PIE-S2333",
            f"{_UNAVAILABLE}q (an aggregate may read rows repeated by {clause})",
        )
    ]


@pytest.mark.parametrize("kind", ("inner", "left", "right", "full"))
@pytest.mark.parametrize("empty", (False, True))
def test_joined_composition_preserves_every_real_leaf_and_outer_type(
    tmp_path: Path,
    kind: str,
    empty: bool,
) -> None:
    where = "    where False\n" if empty else ""
    source = (
        PROJECT_SOURCE.split("query absent_stage:")[0]
        + f"""query composed:
    from accounts
    let event = events
    {kind} join event on account_events(accounts, event)
    let bucket = abs(accounts.id)
{where}    group by:
        accounts.id
        event.id
        bucket
    select:
        shifted = bucket + 1
        total = coalesce(sum(event.metric), 0)
        repeated = coalesce(sum(event.metric), 0) + coalesce(sum(event.metric), 0)
        ratio = sum(event.metric) * 100 / count()
        literal = 7
        direct = count()
        both = coalesce(sum(accounts.metric), 0) + coalesce(sum(event.metric), 0)
    having:
        total >= 0
    order by total
"""
    )
    semantic = slice7._semantic_project(
        tmp_path / "project", {"main.pietto": source}, reverse_creation=False
    )
    completed = build_project_completed_semantic_result(semantic)
    assert type(completed) is ProjectConcreteCompletedSemanticResult
    result = next(
        result
        for tail in completed.effective_outputs.current_tails
        for result in tail.window_set.aggregation_set.results
    )
    assert type(result) is aggregation.ProjectConcreteJoinedAggregation, (
        result.diagnostics
    )
    assert len(result.aggregates) == 8
    assert len(result.grain_linkages) == 8
    assert len(result.pair_linkages) == 28
    assert tuple(link.aggregate for link in result.grain_linkages) == result.aggregates
    assert (
        tuple(
            leaf
            for output in result.stage_outputs
            for leaf in (
                (output.aggregate,)
                if output.aggregate is not None
                else output.composition_aggregates
            )
        )
        == result.aggregates
    )
    total = result.stage_outputs[1]
    assert total.value_type.nullability is EffectiveNullability.NON_NULL
    assert (
        total.composition_aggregates[0].result_value_type.nullability
        is EffectiveNullability.NULLABLE
    )
    repeated = result.stage_outputs[2]
    assert len(repeated.composition_aggregates) == 2
    left, right = repeated.composition_aggregates
    assert left.call is not right.call and left.item is right.item
    assert (
        left.field_dependencies[0].field_semantics
        is right.field_dependencies[0].field_semantics
    )
    assert len(result.stage_outputs[0].composition_group_keys) == 1
    assert result.stage_outputs[4].composition_aggregates == ()
    assert result.satisfying is not None
    reference = result.satisfying.references[0]
    assert type(reference) is aggregation.ProjectJoinedSatisfyingOutputReference
    assert reference.output is total
    with pytest.raises(ValueError, match="complete exact"):
        replace(repeated, composition_aggregates=repeated.composition_aggregates[:1])
    with pytest.raises(ValueError, match="exact source order"):
        replace(result, aggregates=result.aggregates[:-1])
    with pytest.raises(ValueError, match="exact source order"):
        replace(result, stage_outputs=result.stage_outputs[:-2])

    for omitted in (0, 4):
        outputs = tuple(
            output
            for index, output in enumerate(result.stage_outputs)
            if index != omitted
        )
        with pytest.raises(ValueError, match="exact source order"):
            replace(
                result,
                stage_outputs=outputs,
                post_aggregate=replace(result.post_aggregate, outputs=outputs),
            )
    assert total.composition is not None
    leaf = total.composition.leaves[0]
    original_arguments = dict(leaf.argument_value_types)
    argument = leaf.call.arguments[0]
    forged_argument_maps = (
        {**original_arguments, argument: replace(original_arguments[argument])},
        {**original_arguments, total.item.expression: total.value_type},
    )
    for arguments in forged_argument_maps:
        forged_leaf = replace(leaf, argument_value_types=arguments)
        with pytest.raises(ValueError, match="complete exact"):
            replace(
                total, composition=replace(total.composition, leaves=(forged_leaf,))
            )
    for output in (total, result.stage_outputs[0], result.stage_outputs[4]):
        assert output.composition is not None
        values = dict(output.composition.expression_value_types)
        false_type = replace(
            output.value_type, nullability=EffectiveNullability.NULLABLE
        )
        with pytest.raises(ValueError, match="independently inferred"):
            replace(
                output,
                value_type=false_type,
                composition=replace(
                    output.composition,
                    expression_value_types={
                        **values,
                        output.item.expression: false_type,
                    },
                ),
            )
        with pytest.raises(ValueError, match="independently inferred"):
            replace(
                output,
                composition=replace(
                    output.composition,
                    expression_value_types={
                        **values,
                        leaf.call.arguments[0]: leaf.result_value_type,
                    },
                ),
            )
    both = result.stage_outputs[6].composition_aggregates
    assert (
        both[0].field_dependencies[0].field_semantics
        is not both[1].field_dependencies[0].field_semantics
    )


@pytest.mark.parametrize(
    "expression",
    (
        "coalesce(sum(event.metric), 0) + accounts.metric",
        "coalesce(sum(event.metric), 0) + total",
        "coalesce(sum(event.metric), 0) + later",
        "sum(sum(event.metric)) + 1",
        "sum(event.metric) > 0",
        "sum(event.metric) if accounts.id > 0 else 0",
    ),
)
def test_joined_composition_keeps_row_alias_nested_and_wrapper_refusals(
    tmp_path: Path,
    expression: str,
) -> None:
    source = (
        PROJECT_SOURCE.split("query absent_stage:")[0]
        + f"""query rejected:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        accounts.id
    select:
        total = {expression}
        later = count()
"""
    )
    semantic = slice7._semantic_project(
        tmp_path / "project", {"main.pietto": source}, reverse_creation=False
    )
    completed = build_project_completed_semantic_result(semantic)
    assert type(completed) is ProjectConcreteCompletedSemanticResult
    result = next(
        result
        for tail in completed.effective_outputs.current_tails
        for result in tail.window_set.aggregation_set.results
    )
    assert type(result) is aggregation.ProjectNonConcreteJoinedAggregation
    assert result.post_aggregate is None


@pytest.mark.parametrize(
    "group", ("", "    let bucket = abs(event.metric)\n    group by:\n        bucket\n")
)
def test_joined_composition_retains_all_fanout_requirements(
    tmp_path: Path, group: str
) -> None:
    source = (
        PROJECT_SOURCE.split("query absent_stage:")[0]
        + f"""query fanout:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
{group}    select:
        total = coalesce(sum(accounts.metric), 0) + coalesce(sum(accounts.metric), 0)
"""
    )
    semantic = slice7._semantic_project(
        tmp_path / "project", {"main.pietto": source}, reverse_creation=False
    )
    completed = build_project_completed_semantic_result(semantic)
    assert type(completed) is ProjectConcreteCompletedSemanticResult
    result = next(
        result
        for tail in completed.effective_outputs.current_tails
        for result in tail.window_set.aggregation_set.results
    )
    assert type(result) is aggregation.ProjectNonConcreteJoinedAggregation
    assert (
        result.reason
        is aggregation.ProjectJoinedAggregationNonConcreteReason.AGGREGATE_ALGEBRA_REQUIRED
    )
    assert len(result.grain_linkages) == 2
    assert all(link.requirements for link in result.grain_linkages)
    assert len(result.pair_linkages) == 1


@pytest.mark.parametrize("select", ("key = accounts.id + 1", "key = 1"))
def test_joined_composition_without_a_real_aggregate_keeps_pure_grouping_refusal(
    tmp_path: Path,
    select: str,
) -> None:
    source = (
        PROJECT_SOURCE.split("query absent_stage:")[0]
        + f"""query pure:
    from accounts
    let event = events
    inner join event on account_events(accounts, event)
    group by:
        accounts.id
    select:
        {select}
"""
    )
    semantic = slice7._semantic_project(
        tmp_path / "project", {"main.pietto": source}, reverse_creation=False
    )
    completed = build_project_completed_semantic_result(semantic)
    assert type(completed) is ProjectConcreteCompletedSemanticResult
    result = next(
        result
        for tail in completed.effective_outputs.current_tails
        for result in tail.window_set.aggregation_set.results
    )
    assert type(result) is aggregation.ProjectNonConcreteJoinedAggregation
    assert _error_codes(result) == ("PIE-S2320",)
