"""Admitted row scalars, ordered LET stages, TRUE-only filters and ON context."""

from copy import copy
from dataclasses import replace
import json
from types import SimpleNamespace

import pytest

import _pietto_sql_emission as probe
import _pietto_sql_float_cells as cells
import _pietto_sql_nullsafe_cells as nullsafe
import _pietto_sql_emission_portable as portable
import _pietto_sql_emission_pure_boundary as pure
from pietto._project import project_sql_emission_aggregation as grouping
from pietto._project import project_sql_emission_rows as rows
from pietto._project.project_sql_emission import (
    serialize_project_sql_emission,
)
from pietto._project.project_sql_emission_ast import (
    RowCarryColumn,
    RowValueColumn,
    SQLRowQuery,
)
from pietto._project.project_sql_emission_verification import (
    resolved_row_realization,
    verify_project_sql_emission,
)
from pietto._project.project_sql_plan import (
    ProjectSQLBoundaryReason,
    ProjectSQLPlan,
)
from pietto._project.project_sql_plan_expressions import ProjectSQLExpressionRole

# The only truth tables this file uses. Never Python `and`/`or` or truthiness.
AND = {
    ("T", "T"): "T",
    ("T", "F"): "F",
    ("T", "N"): "N",
    ("F", "T"): "F",
    ("F", "F"): "F",
    ("F", "N"): "F",
    ("N", "T"): "N",
    ("N", "F"): "F",
    ("N", "N"): "N",
}
OR = {
    ("T", "T"): "T",
    ("T", "F"): "T",
    ("T", "N"): "T",
    ("F", "T"): "T",
    ("F", "F"): "F",
    ("F", "N"): "N",
    ("N", "T"): "T",
    ("N", "F"): "N",
    ("N", "N"): "N",
}


def graft(value, **changes):
    result = copy(value)
    for name, changed in changes.items():
        object.__setattr__(result, name, changed)
    return result


@pytest.fixture(scope="module")
def built(tmp_path_factory):
    cache = {}

    def build(target="postgres", case="T_row_direct", variant="table_preserve"):
        key = target, case, variant
        if key not in cache:
            item = probe.fixture(*key)
            checked, outcome = probe.build_case(
                tmp_path_factory.mktemp("row-emission"),
                item["source"],
                item["contract"],
                item["policy"],
            )
            cache[key] = item, checked, outcome
        return cache[key]

    return build


# --------------------------------------------------------------------------
# R05/R06 public vertical
# --------------------------------------------------------------------------


# --------------------------------------------------------------------------
# Three-valued Bool and TRUE-only filtering
# --------------------------------------------------------------------------


def test_nine_pair_truth_tables_are_explicit_and_complete():
    assert set(AND) == set(OR)
    assert len(AND) == 9
    assert sorted(AND.values()) == sorted(["T", "F", "N", "F", "F", "F", "N", "F", "N"])
    assert sorted(OR.values()) == sorted(["T", "T", "T", "T", "F", "N", "T", "N", "N"])
    # The published manifest oracle must be exactly these tables.
    import _pietto_target_conformance_cases as cases

    short = {"true": "T", "false": "F", "null": "N"}
    assert {
        (short[left], short[right]): short[value]
        for (left, right), value in cases.AND_TABLE.items()
    } == AND
    assert {
        (short[left], short[right]): short[value]
        for (left, right), value in cases.OR_TABLE.items()
    } == OR


# --------------------------------------------------------------------------
# Finite range checking
# --------------------------------------------------------------------------


@pytest.mark.parametrize(
    "name",
    (
        *("same_field", "float_item", "key_first", "same_table", "upstream_query"),
        *("same_value_same_field", "same_value_float_item"),
        *("join_same_side", "key_same_side", "mixed_key_widths"),
        # Carriers outside the cell: an operand, a key, a source's fields.
        *("non_null_operand", "nullable_key", "int_key", "key_width_255"),
        *("unselected_key_same_row", "unselected_wide_text"),
        *("unselected_nullable_float", "reordered_fields", "same_row_table_joined"),
        # Forms outside the cell table the pure boundary restates.
        *("not_equal", "inner_not_equal"),
        # A Float read inside `any(...)` reads a row too.
        *("semi_exists", "semi_exists_ne", "semi_exists_not_ne"),
    ),
)
def test_a_mysql_float_row_comparison_forged_past_its_cell_is_refused(
    tmp_path, monkeypatch, name
):
    """Emission forced to admit a program outside every cell. The live
    verifier refuses it from its plan, by the emission blockers it derives
    again and, with those bypassed, by its own comparison law; both call
    mysql_float_cell, as emission does. The pure boundary refuses it from the
    document's own structure, by the cell table it restates."""
    from pietto._project import project_sql_emission_verification as verification

    with monkeypatch.context() as patch:
        patch.setattr(
            rows,
            "mysql_float_cell",
            lambda request, expression: ("same_row", "select", "=="),
        )
        outcome = cells.build(tmp_path, "mysql", cells.REFUSED[name][0])
        artifact = outcome.artifact
        assert outcome.status == "VERIFIED" and artifact is not None
        observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.canonical_bytes is not None
    assert verify_project_sql_emission(artifact, artifact.request).issues == (
        "plan_ast_correspondence",
    )
    with monkeypatch.context() as patch:
        patch.setattr(verification, "emission_blockers", lambda request: ())
        assert verify_project_sql_emission(artifact, artifact.request).issues == (
            "plan_ast_correspondence",
        )
    refused = pure.parse_emission_observation(observed.canonical_bytes)
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "MySQL Float row comparison cell",
    )
    assert pure._MYSQL_FLOAT_ROW_CELLS == rows.MYSQL_FLOAT_ROW_CELLS
    assert pure._MYSQL_FLOAT_CELL_TABLES == rows.MYSQL_FLOAT_CELL_TABLES


def _forged_anti(directory, monkeypatch, body):
    """A MySQL artifact emitted while the cell law admits every comparison as
    an ANTI cell, and its exported document."""
    with monkeypatch.context() as patch:
        patch.setattr(
            rows,
            "mysql_float_cell",
            lambda request, expression: ("anti", "none", "=="),
        )
        outcome = cells.r02_build(directory, "mysql", body, controls=True)
        artifact = outcome.artifact
        assert outcome.status == "VERIFIED" and artifact is not None
        observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.canonical_bytes is not None
    return artifact, observed.canonical_bytes


@pytest.mark.parametrize(
    "name",
    (
        *("semi_exists", "semi_exists_kw", "semi_exists_not_ne", "semi_exists_ne"),
        *("anti_ne", "anti_not_ne", "anti_same_value", "anti_key_first"),
        *("anti_two_keys", "anti_key_mixed_width", "anti_outer_extra_field"),
        *("anti_key_255", "anti_nullable_key", "anti_int_key", "anti_nonnull_float"),
        *("anti_mixed_float", "anti_same_table", "anti_extra_conjunct"),
        *("anti_inner_extra_test", "anti_as_value", "anti_beside_join"),
        *("anti_upstream", "inner_on_outer_table", "anti_inner_floats"),
        *("anti_inner_key_both_sides", "anti_outer_key_both_sides"),
        "anti_upstream_binder",
    ),
)
def test_a_mysql_anti_comparison_forged_past_its_cell_is_refused(
    tmp_path, monkeypatch, name
):
    """Emission forced to admit an R02 control. The live verifier refuses it
    from its plan, by the emission blockers it derives again and, with those
    bypassed, by its own comparison law; the pure boundary refuses it from
    the document's own structure."""
    from pietto._project import project_sql_emission_verification as verification

    artifact, document = _forged_anti(
        tmp_path, monkeypatch, {**cells.R02_REFUSED, **cells.R02_ALSO_REFUSED}[name]
    )
    assert verify_project_sql_emission(artifact, artifact.request).issues == (
        "plan_ast_correspondence",
    )
    with monkeypatch.context() as patch:
        patch.setattr(verification, "emission_blockers", lambda request: ())
        assert verify_project_sql_emission(artifact, artifact.request).issues == (
            "plan_ast_correspondence",
        )
    refused = pure.parse_emission_observation(document)
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "MySQL Float row comparison cell",
    )


@pytest.mark.parametrize(
    "name",
    (
        *("source_only_unread_let", "source_only_unused_window"),
        *("source_only_def_call", "unread_alias_beside_binder", "outer_alias"),
    ),
)
def test_a_forged_anti_source_only_difference_is_refused_live(
    tmp_path, monkeypatch, name
):
    """An unread relation `let`, an unused named window or a def call changes
    the document only in source positions and bytes; emission and the live
    verifier, which read the declaration as written, refuse it."""
    artifact, _ = _forged_anti(
        tmp_path, monkeypatch, {**cells.R02_REFUSED, **cells.R02_ALSO_REFUSED}[name]
    )
    assert verify_project_sql_emission(artifact, artifact.request).issues == (
        "plan_ast_correspondence",
    )


# Programs outside every null-safe JOIN cell that emission, forced past the
# cell law, emits: the pure boundary sees each in the document, except a
# relation alias `let`, an inlined `def` and a source key, which change the
# document only in source positions or not at all.
NULLSAFE_FORGED = (
    *("same_table", "literal_operand", "same_side_operands", "non_null_operand"),
    *("int4_carrier", "text_width_1000", "text_domains_differ"),
    *("unselected_wide_text", "unselected_float"),
    *("select_subset", "select_reordered", "select_repeated"),
    *("relation_alias_let_where", "left_where_is_none", "left_where_other"),
    *("chain_after_left", "chain_before_equality"),
    *("semi_before_join", "anti_before_join", "inner_order_by", "mixed"),
)


def _forged_nullsafe(directory, monkeypatch, source, contract):
    """The artifact and its document when emission admits every `same_value`
    call of a JOIN `on`, as if its cell law were bypassed."""
    from pietto._project import project_sql_plan_expressions as plan_rows

    with monkeypatch.context() as patch:
        patch.setattr(
            rows,
            "nullsafe_join_calls",
            lambda request: frozenset(
                e.ref
                for e in request.plan.expressions
                if type(e) is plan_rows.ProjectSQLScalarCall
                and e.callee_symbol.name == "same_value"
            ),
        )
        outcome = nullsafe.build(directory, source, contract)
        artifact = outcome.artifact
        assert outcome.status == "VERIFIED" and artifact is not None
        observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.canonical_bytes is not None
    return artifact, observed.canonical_bytes


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("name", NULLSAFE_FORGED)
def test_a_null_safe_join_condition_forged_past_its_cell_is_refused(
    tmp_path, monkeypatch, target, name
):
    """Emission forced to admit a JOIN `on` `same_value` outside every cell.
    The live verifier refuses it by the emission blockers it derives again
    (nullsafe_join_cell, as emission calls it); the pure boundary refuses it
    from the document's own structure, by the cell table it restates."""
    artifact, document = _forged_nullsafe(
        tmp_path, monkeypatch, *nullsafe.refused(target)[name]
    )
    assert verify_project_sql_emission(artifact, artifact.request).issues == (
        "plan_ast_correspondence",
    )
    refused = pure.parse_emission_observation(document)
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "null-safe JOIN condition cell",
    )


# --------------------------------------------------------------------------
# Repeated reads, omitted-but-required values and comparison premises
# --------------------------------------------------------------------------


# --------------------------------------------------------------------------
# ON/MATCH context, now carried by whole JOIN emission
# --------------------------------------------------------------------------


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_foreign_match_port_is_rejected_by_the_applicability_check(tmp_path, target):
    item = probe.fixture(target, "V_row_blocked", "match_join")
    checked, _ = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    from pietto._project import project_sql_plan_expressions as nodes

    plan = checked.plan
    assert type(plan) is ProjectSQLPlan
    sites = {
        site.ref
        for site in plan.expression_sites
        if type(site) is nodes.ProjectSQLMatchSite
    }
    references = [
        expression
        for expression in plan.expressions
        if type(expression) is nodes.ProjectSQLMatchReference
        and expression.site.ref in sites
    ]
    assert references, "the fixture must retain a real pre-match reference"
    # The retained ON condition is applicable as authored.
    assert rows.match_applicability(checked) == ()
    # A foreign port keeps the same reference spelling, symbol and logical type,
    # and is still rejected because it is not this site's own pre-match port.
    original = references[0]
    foreign = graft(original, port=plan.sources[0].ref)
    assert foreign.expression is original.expression
    assert foreign.symbol is original.symbol
    changed = graft(
        plan,
        expressions=tuple(foreign if e is original else e for e in plan.expressions),
    )
    problems = rows.match_applicability(graft(checked, plan=changed))
    assert [(code, detail) for code, detail, _, _ in problems] == [
        ("PIE-B1001", "match_reference_outside_pre_match_scope")
    ]
    assert problems[0][2] is foreign.ref


# --------------------------------------------------------------------------
# Corruption witnesses against the independent verifier and consumer
# --------------------------------------------------------------------------


def row_artifact(built, target="postgres"):
    _, _, outcome = built(target)
    artifact = outcome.artifact
    assert artifact is not None
    assert type(artifact.ast) is SQLRowQuery
    return outcome, artifact


@pytest.mark.parametrize(
    "mutation",
    (
        "operator",
        "operand_order",
        "stage_binding",
        "carry_column",
        "predicate_root",
        "generated_requirement",
        "original_requirement",
        "both_requirements",
        "parameter",
        "range",
    ),
)
def test_row_correspondence_corruptions_are_rejected(built, mutation):
    outcome, artifact = row_artifact(built)
    query = artifact.ast
    assert type(query) is SQLRowQuery
    final = query.bodies[-1]
    if mutation == "operator":
        column = next(
            c for c in final.columns if type(c) is RowValueColumn and c.label == "both"
        )
        changed_value = graft(column.value, kind="comparison")
        changed = replace(
            artifact,
            ast=replace(
                query,
                bodies=(
                    *query.bodies[:-1],
                    replace(
                        final,
                        columns=tuple(
                            replace(c, value=changed_value) if c is column else c
                            for c in final.columns
                        ),
                    ),
                ),
            ),
        )
    elif mutation == "operand_order":
        column = next(
            c
            for c in final.columns
            if type(c) is RowValueColumn and c.label == "positive"
        )
        swapped = graft(column.value, operands=tuple(reversed(column.value.operands)))
        changed = replace(
            artifact,
            ast=replace(
                query,
                bodies=(
                    *query.bodies[:-1],
                    replace(
                        final,
                        columns=tuple(
                            replace(c, value=swapped) if c is column else c
                            for c in final.columns
                        ),
                    ),
                ),
            ),
        )
    elif mutation == "stage_binding":
        # A superficially consistent rebinding: same name, same type, other port.
        column = next(
            c
            for c in final.columns
            if type(c) is RowValueColumn and c.label == "record_id"
        )
        reference = column.value
        assert type(reference) is rows.SQLStageReference
        other = next(
            c
            for c in query.bodies[-2].columns
            if c.export.ref is not reference.port
            and c.column.realization.tag == reference.realization.tag
        )
        moved = graft(reference, port=other.export.ref)
        changed = replace(
            artifact,
            ast=replace(
                query,
                bodies=(
                    *query.bodies[:-1],
                    replace(
                        final,
                        columns=tuple(
                            replace(c, value=moved) if c is column else c
                            for c in final.columns
                        ),
                    ),
                ),
            ),
        )
    elif mutation == "carry_column":
        body = query.bodies[1]
        carried = [c for c in body.columns if type(c) is RowCarryColumn]
        swapped = (carried[1], carried[0], *carried[2:])
        changed = replace(
            artifact,
            ast=replace(
                query,
                bodies=(
                    query.bodies[0],
                    replace(
                        body,
                        columns=(*swapped, *body.columns[len(carried) :]),
                    ),
                    *query.bodies[2:],
                ),
            ),
        )
    elif mutation == "predicate_root":
        body = next(b for b in query.bodies if b.predicate is not None)
        changed = replace(
            artifact,
            ast=replace(
                query,
                bodies=tuple(
                    replace(b, predicate=None) if b is body else b for b in query.bodies
                ),
            ),
        )
    elif mutation == "generated_requirement":
        changed = replace(
            artifact, generated_requirements=artifact.generated_requirements[1:]
        )
    elif mutation == "original_requirement":
        changed = replace(
            artifact, original_requirements=artifact.original_requirements[1:]
        )
    elif mutation == "both_requirements":
        changed = replace(artifact, original_requirements=(), generated_requirements=())
    elif mutation == "parameter":
        changed = replace(artifact, fixed_values=(1,))
    else:
        column = next(
            c for c in final.columns if type(c) is RowValueColumn and c.label == "twice"
        )
        widened = graft(
            column.value,
            realization=replace(
                column.value.realization,
                domain={"kind": "int_range", "min": "0", "max": "1"},
            ),
        )
        changed = replace(
            artifact,
            ast=replace(
                query,
                bodies=(
                    *query.bodies[:-1],
                    replace(
                        final,
                        columns=tuple(
                            replace(c, value=widened) if c is column else c
                            for c in final.columns
                        ),
                    ),
                ),
            ),
        )
    assert not verify_project_sql_emission(changed, artifact.request).verified
    public = probe.decode_public(
        serialize_project_sql_emission(replace(outcome, artifact=changed))
    )
    assert public["status"] == "BLOCKED"
    assert public["blockers"][0]["code"] == "PIE-B1008"


# --------------------------------------------------------------------------
# Phase77 S01: MySQL checked Int in its cells
# --------------------------------------------------------------------------


def numeric_blockers(outcome):
    """The public blockers as (code, detail, line, column)."""
    return [
        (
            blocker["code"],
            blocker["subject"]["detail"],
            blocker["location"]["line"],
            blocker["location"]["column"],
        )
        for blocker in json.loads(serialize_project_sql_emission(outcome))["blockers"]
    ]


def test_a_refused_mysql_cell_query_reports_main_blockers_from_any_check(
    tmp_path, monkeypatch
):
    """A refused statement reports main's blockers whichever check refuses
    it: emission_blockers, which plain verification and guarded preparation
    also read, and a later check of the emission (here plan correspondence),
    each derive them again with every cell shut."""
    from pietto._project import project_sql_emission as emission

    seen = []
    blockers = emission.emission_blockers
    monkeypatch.setattr(
        emission,
        "emission_blockers",
        lambda request: seen.append(blockers(request)) or seen[-1],
    )
    probe.numeric_world(
        tmp_path / "beside", "mysql", probe.NUMERIC_REFUSALS["beside_literal_operand"]
    )
    assert [(b.code, b.location.line) for b in seen[0]] == [
        ("PIE-B1002", 12),
        ("PIE-B1002", 13),
    ]
    monkeypatch.setattr(emission, "verify_row_query", lambda request, query: False)
    _, outcome = probe.numeric_world(
        tmp_path / "late", "mysql", probe.NUMERIC_SPELLINGS["s01_parenthesized"]
    )
    assert numeric_blockers(outcome) == [
        ("PIE-B1002", "arithmetic_outside_physical_range", 12, 9)
    ]


# 1e-195, spelled without an exponent; its square rounds to zero.
TINY = "0." + "0" * 194 + "1"


def _folding(law):
    """``law`` folding every pair of Float literals as 1.0 * 1.0."""
    return lambda *args, float_values=None, **kwargs: law(
        *args, float_values=float_values and (1.0, 1.0), **kwargs
    )


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("value", (f"{TINY} * {TINY}", f"-{TINY} * {TINY}"))
def test_a_float_literal_product_that_rounds_to_zero_is_refused(
    tmp_path, monkeypatch, value, target, policy
):
    """PostgreSQL's float8 `*` fails a product of two non-zero values that
    rounds to zero (SQLSTATE 22003), bound parameters included, where MySQL
    returns 0.0: the static Float fold refuses it as it refuses an overflow.
    With emission and live verification forced past their folds, plain
    verification's own law, the pure boundary, the independent public decoder
    and both laws of compiled replay still refuse it."""
    from pietto._project import project_sql_emission_verification as verification
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled
    from pietto._project.project_compiled_lowering import emit_compiled

    body = (
        f"query result:\n    from rows\n    select:\n        id\n        r = {value}\n"
    )
    _, outcome = probe.numeric_world(tmp_path / "refused", target, body, policy)
    assert numeric_blockers(outcome) == [
        ("PIE-B1002", "float_result_not_finite", 13, 9)
    ]
    with monkeypatch.context() as patch:
        patch.setattr(
            rows,
            "resolved_binary_realization",
            _folding(rows.resolved_binary_realization),
        )
        patch.setattr(
            verification,
            "resolved_row_realization",
            _folding(verification.resolved_row_realization),
        )
        _, outcome = probe.numeric_world(tmp_path / "forged", target, body, policy)
        artifact = outcome.artifact
        assert outcome.status == "VERIFIED" and artifact is not None
        observed = portable.export_emission_observation(artifact, artifact.request)
        public = serialize_project_sql_emission(outcome)
        built = build_compiled(artifact)
    with monkeypatch.context() as patch:
        patch.setattr(verification, "emission_blockers", lambda request: ())
        assert verify_project_sql_emission(artifact, artifact.request).issues == (
            "plan_ast_correspondence",
        )
    assert observed.canonical_bytes is not None
    refused = pure.parse_emission_observation(observed.canonical_bytes)
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "Float literal fold",
    )
    with pytest.raises(ValueError, match="^finite Float result$"):
        probe.decode_public(public)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    fixed = tuple(item.value for item in artifact.fixed_values)
    with pytest.raises(ValueError, match="COMPILED_PHYSICAL_DOMAIN"):
        emit_compiled(loaded, fixed)
    with monkeypatch.context() as patch:
        patch.setattr(
            rows,
            "resolved_binary_realization",
            _folding(rows.resolved_binary_realization),
        )
        with pytest.raises(ValueError, match="float result outside finite range"):
            emit_compiled(loaded, fixed)


def _plan_with(plan, **tables):
    """A copy of a closed plan with some tables replaced."""
    edited = copy(plan)
    for name, value in tables.items():
        object.__setattr__(edited, name, value)
    return edited


def _column_edit(**changes):
    """An edit of the S01 cell's first operand column."""

    def edit(plan, expression, values):
        column = replace(values[0].column, **changes)
        return plan, expression, (replace(values[0], column=column), *values[1:])

    return edit


def _boundary_edit(boundary):
    def edit(plan, expression, values):
        block = replace(plan.blocks[0], boundary=boundary(plan.blocks[0].boundary))
        return _plan_with(plan, blocks=(block, *plan.blocks[1:])), expression, values

    return edit


def _site_edit(site):
    def edit(plan, expression, values):
        return plan, replace(expression, site=site(expression.site)), values

    return edit


# D77.24: each edit of a native S01 cell's input that only one check of the
# emission law refuses, whatever other rule also refuses the shape it stands
# for; the operand edits reach mysql_checked_operands, which compiled
# semantics shares.
S01_LAW_EDITS = {
    "plan_table": lambda plan, expression, values: (
        _plan_with(plan, windows=(None,)),
        expression,
        values,
    ),
    "boundary_type": _boundary_edit(lambda boundary: None),
    "boundary_reason": _boundary_edit(
        lambda boundary: replace(boundary, reason=ProjectSQLBoundaryReason.NAMED_INPUT)
    ),
    "site_type": _site_edit(
        lambda site: SimpleNamespace(role=site.role, occurrence=site.occurrence)
    ),
    "site_role": _site_edit(
        lambda site: replace(site, role=ProjectSQLExpressionRole.WHERE)
    ),
    "no_operand": lambda plan, expression, values: (plan, expression, ()),
    "computed_operand": lambda plan, expression, values: (
        plan,
        expression,
        (expression, *values[1:]),
    ),
    "column_not_field": _column_edit(field=None),
    "column_not_source": _column_edit(source_port=None),
    "column_literal": _column_edit(literal=object()),
    "column_aggregate": _column_edit(aggregate=object()),
    "column_window": _column_edit(window=object()),
}
S01_OPERAND_EDITS = {
    "operand_tag": {"tag": "Decimal"},
    "operand_binding": {"binding": True},
}


@pytest.mark.parametrize("edit", sorted(S01_LAW_EDITS))
def test_the_mysql_checked_int_cell_law_refuses_each_edited_input(tmp_path, edit):
    """The S01 law emission asks of each MySQL Int operation holds the
    native `s = a + b` cell and refuses the cell once one of its inputs
    changes: a plan table no cell holds, an input that is not the source, a
    site that is not a SELECT item's, no or a computed operand, or an
    operand column that is no source field."""
    plan, expression, values = probe.numeric_law_inputs(
        tmp_path, probe.NUMERIC_CELLS["s01_where"]
    )["mysql_checked_cell"]
    assert rows.mysql_checked_cell(plan, expression, values) is True
    assert rows.mysql_checked_cell(*S01_LAW_EDITS[edit](plan, expression, values)) is (
        False
    )


@pytest.mark.parametrize("edit", sorted(S01_OPERAND_EDITS))
def test_the_mysql_checked_operand_law_refuses_each_edited_carrier(tmp_path, edit):
    """A cell's operands are nullable BIGINT Int values that no binding
    proves: another tag, a binding or no operand at all leaves the cell, and
    MySQL's target-checked operation is then refused."""
    _, _, values = probe.numeric_law_inputs(tmp_path, probe.NUMERIC_CELLS["s01_where"])[
        "mysql_checked_cell"
    ]
    carriers = tuple(value.realization for value in values)
    assert rows.mysql_checked_operands(carriers) is True
    edited = (replace(carriers[0], **S01_OPERAND_EDITS[edit]), *carriers[1:])
    assert rows.mysql_checked_operands(edited) is False
    assert rows.mysql_checked_operands(()) is False
    full = rows.SIGNED64[0] * 2, rows.SIGNED64[1] * 2
    storage = {"kind": "my_signed_int"}
    assert rows._target_checked_int("mysql", storage, *full, True, carriers)
    assert rows._target_checked_int("mysql", storage, *full, True) is None
    # Plain and compiled verification's own law: only a cell's operation
    # (its caller marks it) relies on MySQL's checked BIGINT operator.
    checked = resolved_row_realization(
        "mysql", "binary", "+", "Int", "unknown", carriers, mysql_checked=True
    )
    assert checked.storage == storage and checked.proven_int_range == rows.SIGNED64
    with pytest.raises(ValueError, match="outside its physical range"):
        resolved_row_realization("mysql", "binary", "+", "Int", "unknown", carriers)


def _key_edit(**changes):
    def edit(plan, stage, keys, columns):
        return plan, stage, (replace(keys[0], **changes), *keys[1:]), columns

    return edit


def _source_edit(**changes):
    def edit(aggregate, argument):
        source = replace(aggregate.source, **changes)
        return replace(aggregate, source=source), argument

    return edit


# D77.24: each edit of a native S02 cell's input that only one check of the
# emission law refuses, whatever other rule also refuses the shape it stands
# for.
S02_QUERY_EDITS = {
    "key_not_field": _key_edit(field=None),
    "key_storage": lambda plan, stage, keys, columns: (
        plan,
        stage,
        (
            replace(
                keys[0],
                realization=replace(
                    keys[0].realization, storage={"kind": "my_smallint"}, nullable=True
                ),
            ),
        ),
        columns,
    ),
    "select_expression": lambda plan, stage, keys, columns: (
        _plan_with(
            plan,
            expressions=(
                *plan.expressions,
                SimpleNamespace(
                    site=SimpleNamespace(
                        role=ProjectSQLExpressionRole.SELECT, block=stage.block
                    )
                ),
            ),
        ),
        stage,
        keys,
        columns,
    ),
}
S02_CELL_EDITS = {
    "fact": _source_edit(fact=None),
    "computed_argument": lambda aggregate, argument: (aggregate, aggregate),
}


@pytest.mark.parametrize(
    "edit",
    [
        *sorted(S02_QUERY_EDITS),
        *sorted(S02_CELL_EDITS),
        "argument_carrier",
        "result_carrier",
    ],
)
def test_the_mysql_sum_cell_law_refuses_each_edited_input(tmp_path, edit):
    """The S02 laws emission asks of a MySQL aggregation and of each of its
    sums hold the native `group by k` cell and refuse it once one input
    changes: a key that is no source field or a nullable SMALLINT one (S02
    takes a non-null Int key of any storage, a SMALLINT one included, and
    MC G2 a BIGINT, INT or VARCHAR one, nullable or not), a SELECT item that
    computes, a sum whose fact is no result fact, or a computed argument;
    the cell's argument law takes a nullable or non-null BIGINT or INT
    field (MC G1) and refuses a SMALLINT one; and the sum result law refuses
    a SMALLINT argument too (S03 sums a non-null BIGINT count and MC G1 an
    INT field, so the cell laws, not the result law, pin the carrier), as
    plain verification's own result law does alone for a sum and S03's
    conditional sum, taking a BIGINT or INT one."""
    seen = probe.numeric_law_inputs(tmp_path, probe.NUMERIC_CELLS["s02_grouped"])
    plan, stage, keys, columns = seen["mysql_sum_query"]
    aggregate, argument = seen["mysql_sum_cell"]
    assert keys and rows.mysql_sum_query(plan, stage, keys, columns) is True
    small = replace(keys[0].realization, storage={"kind": "my_smallint"})
    small_key = (replace(keys[0], realization=small),)
    assert rows.mysql_sum_query(plan, stage, small_key, columns) is True
    assert rows.mysql_sum_cell(aggregate, argument) is True
    if edit in S02_QUERY_EDITS:
        assert (
            rows.mysql_sum_query(*S02_QUERY_EDITS[edit](plan, stage, keys, columns))
            is False
        )
    elif edit in S02_CELL_EDITS:
        assert rows.mysql_sum_cell(*S02_CELL_EDITS[edit](aggregate, argument)) is (
            False
        )
    elif edit == "argument_carrier":
        for kind, nullable, problem in (
            ("my_bigint", False, None),
            ("my_int", True, None),
            ("my_int", False, None),
            (
                "my_smallint",
                True,
                ("PIE-B1004", "sum_int_aggregate_range_proof_missing"),
            ),
        ):
            realization = replace(
                argument.realization, storage={"kind": kind}, nullable=nullable
            )
            assert (
                grouping.resolved_argument_problem(
                    "sum", True, realization, "mysql", True
                )
                == problem
            )
    else:
        assert grouping.result_realization("mysql", "sum", argument, ("Int", True))[0]
        narrow = SimpleNamespace(
            realization=replace(argument.realization, storage={"kind": "my_smallint"})
        )
        assert grouping.result_realization("mysql", "sum", narrow, ("Int", True)) == (
            None,
            ("PIE-B1002", "sum_result_logical_type_or_argument_drift"),
        )
        from pietto._project import project_sql_emission_verification as verification

        for function, retained, refusal in (
            ("sum", ("Int", True), "sum result domain"),
            ("filtered_sum", ("Int", False), "conditional aggregate result domain"),
        ):
            for kind in ("my_bigint", "my_int", "my_signed_int"):
                carried = SimpleNamespace(
                    realization=replace(argument.realization, storage={"kind": kind})
                )
                assert verification._aggregate_result_realization(
                    "mysql", function, carried, retained
                ).storage == {"kind": "my_signed_int"}
            with pytest.raises(ValueError, match=refusal):
                verification._aggregate_result_realization(
                    "mysql", function, narrow, retained
                )


def _with_storage(columns, port, **changes):
    column = columns[port]
    realization = replace(column.realization, **changes)
    return {**columns, port: replace(column, realization=realization)}


_SMALLINT_LAW_BODIES = {
    "cell": "query result:\n    from rows\n    group by k\n    select:\n"
    "        k\n        x = sum(a)\n        m = count(b)\n        lo = min(c)\n",
    "let": probe.G1_CELLS["sum_let_argument"],
    "beside": "query result:\n    from rows\n    group by k\n    select:\n"
    "        k\n        x = sum(a)\n        m = count(b)\n        lo = min(c)\n"
    "        hi = max(n)\n",
    "keys": "query result:\n    from rows\n    group by k, n\n    select:\n"
    "        k\n        n\n        x = sum(a)\n        m = count(b)\n"
    "        lo = min(c)\n",
    "having": "query result:\n    from rows\n    group by k\n    select:\n"
    "        k\n        x = sum(a)\n        m = count(b)\n        lo = min(c)\n"
    "    having:\n        m > 1\n",
}


@pytest.mark.parametrize(
    ("body", "read"),
    (
        ("cell", None),
        ("cell", "count"),
        ("cell", "min"),
        ("let", None),
        ("beside", "count"),
        ("beside", "min"),
        ("keys", "min"),
        ("having", None),
        ("having", "min"),
    ),
)
def test_the_mysql_sum_smallint_law_keeps_s02_own_cell(tmp_path, body, read):
    """MC G1-G3 (lead ruling of 2026-11-21, S02-SMALLINT): emission's S02
    law takes a SMALLINT GROUP BY key, or a `count` or `min` of a SMALLINT
    field, in S02's own cell alone, every sum over a nullable BIGINT field
    and no `let`; beside a sum of a non-null BIGINT or an INT field (MC
    G1), a `let` sum, another aggregate or a second key (MC G2) or under a
    HAVING line (MC G3) it refuses the stage, which it takes without the
    SMALLINT read."""
    seen = probe.numeric_law_inputs(tmp_path, _SMALLINT_LAW_BODIES[body])
    plan, stage, keys, columns = seen["mysql_sum_query"]
    assert rows.mysql_sum_query(plan, stage, keys, columns) is True
    ports = {}
    for value in plan.aggregates:
        argument = rows._planned(plan, value.arguments[0])
        assert argument is not None
        ports[grouping.function_name(value.source)] = argument.port
    small_keys, small_columns = keys, columns
    if read is None:
        small = replace(keys[0].realization, storage={"kind": "my_smallint"})
        small_keys = (replace(keys[0], realization=small),)
    else:
        small_columns = _with_storage(
            columns, ports[read], storage={"kind": "my_smallint"}
        )
    assert rows.mysql_sum_query(plan, stage, small_keys, small_columns) is (
        body == "cell"
    )
    for changes in ({"storage": {"kind": "my_int"}}, {"nullable": False}):
        widened = _with_storage(columns, ports["sum"], **changes)
        assert rows.mysql_sum_query(plan, stage, keys, widened) is True
        small_widened = _with_storage(small_columns, ports["sum"], **changes)
        assert rows.mysql_sum_query(plan, stage, small_keys, small_widened) is False


@pytest.mark.parametrize("function", ("max", "avg", "count_distinct"))
def test_the_mysql_g2_beside_law_takes_its_storages_only(tmp_path, function):
    """MC G2: emission's S02 law takes a `max`, `avg` or `count_distinct`
    beside a sum when it reads one BIGINT or INT source field (a
    `count_distinct` a VARCHAR one too), and refuses the stage once that
    column is of another storage, per binding or no source field, or once
    its key is a non-null SMALLINT field, which only S02's own law takes,
    beside sums, counts and mins alone."""
    seen = probe.numeric_law_inputs(
        tmp_path,
        "query result:\n    from rows\n    group by k\n    select:\n"
        "        k\n        x = sum(a)\n        y = %s(c)\n" % function,
    )
    plan, stage, keys, columns = seen["mysql_sum_query"]
    assert rows.mysql_sum_query(plan, stage, keys, columns) is True
    ((port, column),) = (
        (expression.port, columns[expression.port])
        for value in plan.aggregates
        if value.arguments and value is not plan.aggregates[0]
        for expression in (rows._planned(plan, value.arguments[0]),)
        if expression is not None
    )
    text = {"kind": "my_varchar", "length": 64}
    for edited, law in (
        (replace(column.realization, storage={"kind": "my_bigint"}), True),
        (replace(column.realization, storage=text), function == "count_distinct"),
        (replace(column.realization, storage={"kind": "my_smallint"}), False),
        (replace(column.realization, storage={"kind": "my_double"}), False),
        (replace(column.realization, binding=True), False),
    ):
        changed = {**columns, port: replace(column, realization=edited)}
        assert rows.mysql_sum_query(plan, stage, keys, changed) is law
    unread = {**columns, port: replace(column, field=None)}
    assert rows.mysql_sum_query(plan, stage, keys, unread) is False
    small = replace(keys[0].realization, storage={"kind": "my_smallint"})
    small_key = (replace(keys[0], realization=small),)
    assert rows.mysql_sum_query(plan, stage, small_key, columns) is False


def test_the_mysql_g3_clause_law_refuses_each_edited_input(tmp_path):
    """MC G3: emission's clause law takes a HAVING line on a BIGINT or INT
    key and on a count, an ORDER BY whose first key is a sum and a LIMIT of
    at least 1, and refuses once one input changes: the key's storage
    another (a VARCHAR or SMALLINT one, which no HAVING line reads, also in
    a body with HAVING alone), a LIMIT of 0, an ORDER BY whose first key is
    the key, or no GROUP BY key. An ORDER BY key that no HAVING line reads
    takes a VARCHAR storage, but not a SMALLINT one, which S02's own key
    law admits."""
    seen = probe.numeric_law_inputs(
        tmp_path,
        "query result:\n    from rows\n    group by k\n    select:\n        k\n"
        "        x = sum(a)\n        r = count()\n    having:\n        k > 1\n"
        "        r >= 1\n    order by:\n        x desc\n        k\n    limit 2\n",
    )
    plan, _, _, columns = seen["mysql_sum_query"]
    assert rows.mysql_sum_clauses(plan, columns) is True
    (key,) = plan.group_keys
    column = columns[key.input]
    for storage, law in (
        ({"kind": "my_bigint"}, True),
        ({"kind": "my_varchar", "length": 64}, False),
        ({"kind": "my_smallint"}, False),
    ):
        realization = replace(column.realization, storage=storage)
        changed = {**columns, key.input: replace(column, realization=realization)}
        assert rows.mysql_sum_clauses(plan, changed) is law
    (limit,) = plan.result_limits
    zero = _plan_with(plan, result_limits=(replace(limit, value=0),))
    assert rows.mysql_sum_clauses(zero, columns) is False
    first, second = sorted(plan.order_items, key=lambda item: item.position)
    swapped = _plan_with(
        plan,
        order_items=(replace(first, position=1), replace(second, position=0)),
    )
    assert rows.mysql_sum_clauses(swapped, columns) is False
    assert rows.mysql_sum_clauses(_plan_with(plan, group_keys=()), columns) is False
    seen = probe.numeric_law_inputs(tmp_path / "having", probe.G3_CELLS["key_having"])
    plan, _, _, columns = seen["mysql_sum_query"]
    (key,) = plan.group_keys
    column = columns[key.input]
    for storage, law in (
        ({"kind": "my_bigint"}, True),
        ({"kind": "my_varchar", "length": 64}, False),
        ({"kind": "my_smallint"}, False),
    ):
        realization = replace(column.realization, storage=storage)
        changed = {**columns, key.input: replace(column, realization=realization)}
        assert rows.mysql_sum_clauses(plan, changed) is law
    seen = probe.numeric_law_inputs(
        tmp_path / "ordered",
        "query result:\n    from rows\n    group by k\n    select:\n        k\n"
        "        x = sum(a)\n    order by:\n        k\n",
    )
    plan, _, _, columns = seen["mysql_sum_query"]
    (key,) = plan.group_keys
    column = columns[key.input]
    for storage, law in (
        ({"kind": "my_varchar", "length": 64}, True),
        ({"kind": "my_smallint"}, False),
    ):
        realization = replace(column.realization, storage=storage)
        changed = {**columns, key.input: replace(column, realization=realization)}
        assert rows.mysql_sum_clauses(plan, changed) is law


def test_the_mysql_g4_upstream_law_refuses_each_edited_input(tmp_path, monkeypatch):
    """MC G4: emission asks the S02 law at both aggregations of A1, an
    upstream by `k, n` with a sum and a count read by the query's sums, and
    holds it; the query's aggregation refuses once one input changes: an
    input column that is a literal, the upstream sum as its key, or an
    upstream sum that none of its aggregates reads; the upstream's refuses
    with no key."""
    calls = []
    law = rows.mysql_sum_query
    monkeypatch.setattr(
        rows,
        "mysql_sum_query",
        lambda *args: calls.append(args) or law(*args),
    )
    _, outcome = probe.grouping_world(tmp_path, "mysql", probe.G4_FORMS["A1"])
    assert outcome.status == "VERIFIED", outcome.blockers
    monkeypatch.undo()
    upstream = calls[0]
    query = next(call for call in calls if call[1] is not upstream[1])
    plan, stage, keys, columns = query
    assert rows.mysql_sum_query(*upstream) is True
    assert rows.mysql_sum_query(plan, stage, keys, columns) is True
    total = next(
        column
        for column in columns.values()
        if getattr(column.aggregate, "function", None) == "sum"
    )
    port, column = next(iter(columns.items()))
    literal = {**columns, port: replace(column, literal=object())}
    assert rows.mysql_sum_query(plan, stage, keys, literal) is False
    assert rows.mysql_sum_query(plan, stage, (total,), columns) is False
    unread = {**columns, object(): total}
    assert rows.mysql_sum_query(plan, stage, keys, unread) is False
    assert rows.mysql_sum_query(upstream[0], upstream[1], (), upstream[3]) is False


def test_the_mysql_g5_placeholder_law_refuses_each_edited_input(tmp_path, monkeypatch):
    """MC G5: emission's placeholder law takes P1's Int parameter read in its
    WHERE and S2's bind-safe literal in a plain upstream's WHERE, and
    refuses once one input changes: the read of a Float parameter, a Date
    parameter declared, the read in a `let` or under an Int value, a slot
    that no use binds, or one in an upstream that aggregates."""
    from pietto._project.project_sql_plan_expressions import (
        ProjectSQLParameterRead,
        ProjectSQLStageKind,
    )

    calls = []
    law = rows.mysql_sum_placeholders
    monkeypatch.setattr(
        rows,
        "mysql_sum_placeholders",
        lambda *args: calls.append(args) or law(*args),
    )
    for name in ("P1", "S2"):
        _, outcome = probe.grouping_world(
            tmp_path / name,
            "mysql",
            probe.G5_FORMS[name],
            probe.G5_FORM_POLICY[name],
        )
        assert outcome.status == "VERIFIED", outcome.blockers
    monkeypatch.undo()
    (plan, levels), (upstream, organized) = calls[0], calls[-1]
    assert law(plan, levels) is True and law(upstream, organized) is True
    (read,) = (e for e in plan.expressions if type(e) is ProjectSQLParameterRead)

    def reading(edited):
        return _plan_with(
            plan,
            expressions=tuple(
                edited if item is read else item for item in plan.expressions
            ),
        )

    floated = replace(read.parameter, tag="Float")
    assert law(reading(replace(read, parameter=floated)), levels) is False
    dated = (replace(plan.parameters[0], tag="Date"),)
    assert law(_plan_with(plan, parameters=dated), levels) is False
    in_let = replace(read.site, role=ProjectSQLExpressionRole.LET)
    assert law(reading(replace(read, site=in_let)), levels) is False
    field = next(
        item
        for item in plan.expressions
        if rows.value_tag(item) == "Int" and item is not read
    )
    under = tuple(
        replace(item, parent=field.ref) if item.child is read.ref else item
        for item in plan.operands
    )
    assert law(_plan_with(plan, operands=under), levels) is False
    assert law(_plan_with(upstream, bind_uses=()), organized) is False
    ref, owner, blocks = organized[0]
    aggregating = (
        (ref, owner, (*blocks, SimpleNamespace(kind=ProjectSQLStageKind.AGGREGATE))),
        *organized[1:],
    )
    assert law(upstream, aggregating) is False


# --------------------------------------------------------------------------
# Phase77 S15: MySQL Int % and Float % in their cell (template T15-1)
# --------------------------------------------------------------------------


def test_a_refused_mysql_remainder_query_reports_main_blockers_from_a_later_check(
    tmp_path, monkeypatch
):
    """A statement of S15 cells that a check after the emission blockers
    refuses (here plan correspondence) reports main's blockers at its Int
    and its Float `%`, derived again with every cell shut (D77.37)."""
    from pietto._project import project_sql_emission as emission

    monkeypatch.setattr(emission, "verify_row_query", lambda request, query: False)
    _, outcome = probe.remainder_world(
        tmp_path, "mysql", probe.REMAINDER_CELLS["s15_mod_cells"]
    )
    assert numeric_blockers(outcome) == [
        ("PIE-B1003", "binary_operator_not_admitted", 18, 9),
        ("PIE-B1003", "float_remainder_exact_binary64_not_realized", 19, 9),
    ]


def test_mysql_remainder_cells_are_derived_once_per_projection(tmp_path, monkeypatch):
    """Emission and its verification ask for a projection's S15 cells a fixed
    number of times however many cells it holds, and the per-item check runs
    exactly twice as often for twice the items (P76-PERF-2)."""
    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
    )

    counts = {}
    for count in (1, 20, 40):
        cells, reads = [], []
        with monkeypatch.context() as patch:
            for name, calls in (
                ("mysql_remainder_cells", cells),
                ("_mysql_remainder_read", reads),
            ):
                patch.setattr(
                    rows,
                    name,
                    lambda *args, _law=getattr(rows, name), _calls=calls: (
                        _calls.append(args) or _law(*args)
                    ),
                )
            body = "table result:\n    from nums\n    select:\n" + "".join(
                f"        r{index} = a % b\n" for index in range(count)
            )
            _, outcome = probe.remainder_world(tmp_path / str(count), "mysql", body)
            emitted = len(cells), len(reads)
            assert outcome.artifact is not None, outcome.blockers
            assert verify_project_sql_emission(
                outcome.artifact, outcome.artifact.request
            ).verified
        counts[count] = (emitted, (len(cells) - emitted[0], len(reads) - emitted[1]))
    assert counts[1][0][0] == counts[40][0][0] > 0
    assert counts[1][1][0] == counts[40][1][0] > 0
    assert counts[40][0][1] == 2 * counts[20][0][1] > 0
    assert counts[40][1][1] == 2 * counts[20][1][1] > 0


# --------------------------------------------------------------------------
# Phase77 R08: MySQL Int / in its cell (template T08-1)
# --------------------------------------------------------------------------


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_a_refused_mysql_division_query_reports_main_blockers_from_a_later_check(
    tmp_path, monkeypatch, policy
):
    """A statement of R08 cells that a check after the emission blockers
    refuses (here plan correspondence) reports main's blocker at each `/`,
    derived again with every cell shut (D77.37, rows.AS_MAIN)."""
    from pietto._project import project_sql_emission as emission

    monkeypatch.setattr(emission, "verify_row_query", lambda request, query: False)
    _, outcome = probe.division_world(
        tmp_path, "mysql", probe.DIVISION_CELLS["r08_literal_cells"], policy
    )
    assert numeric_blockers(outcome) == [
        ("PIE-B1003", "binary_operator_not_admitted", line, 9)
        for line in (15, 16, 17, 18)
    ]


def test_mysql_division_cells_are_derived_once_per_projection(tmp_path, monkeypatch):
    """Emission and its verification ask for a projection's R08 cells a fixed
    number of times however many cells it holds, and the per-item check runs
    exactly twice as often for twice the items (P76-PERF-2)."""
    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
    )

    counts = {}
    for count in (1, 20, 40):
        cells, reads = [], []
        with monkeypatch.context() as patch:
            for name, calls in (
                ("mysql_division_cells", cells),
                ("_mysql_division_read", reads),
            ):
                patch.setattr(
                    rows,
                    name,
                    lambda *args, _law=getattr(rows, name), _calls=calls: (
                        _calls.append(args) or _law(*args)
                    ),
                )
            body = probe.DIVISION_SELECT + "".join(
                f"        q{index} = b / 2\n" for index in range(count)
            )
            _, outcome = probe.division_world(tmp_path / str(count), "mysql", body)
            emitted = len(cells), len(reads)
            assert outcome.artifact is not None, outcome.blockers
            assert verify_project_sql_emission(
                outcome.artifact, outcome.artifact.request
            ).verified
        counts[count] = (emitted, (len(cells) - emitted[0], len(reads) - emitted[1]))
    assert counts[1][0][0] == counts[40][0][0] > 0
    assert counts[1][1][0] == counts[40][1][0] > 0
    assert counts[40][0][1] == 2 * counts[20][0][1] > 0
    assert counts[40][1][1] == 2 * counts[20][1][1] > 0


# --------------------------------------------------------------------------
# MC E4: MySQL Float +, -, * and unary - in their cell (MC.04, MC.05)
# --------------------------------------------------------------------------


def test_the_mysql_float_arithmetic_laws_refuse_each_edited_carrier():
    """E4's operands are finite MySQL DOUBLE values no binding proves: another
    storage, domain, tag or a binding leaves the law, and plain
    verification's own carrier law refuses each alone but the tag, which
    leaves its Float branch first. The shared realization law and plain
    and compiled verification's own admit a MySQL Float `+`, `-`, `*` or
    `-` sign only when the caller marks its cell, and never a unary `+`;
    the guard is the emitter's, restated by the public decoder."""
    double = rows.Realization("Float", {"kind": "my_double"}, True, rows.FINITE_FLOAT)
    assert rows.mysql_float_operands((double, replace(double, nullable=False)))
    assert not rows.mysql_float_operands(())
    for edit in (
        {"storage": {"kind": "pg_float8"}},
        {"domain": {"kind": "float64"}},
        {"tag": "Int"},
        {"binding": True},
    ):
        edited = replace(double, **edit)
        assert not rows.mysql_float_operands((edited,))
        assert rows.float_sign("mysql", edited, True, True) is None
        if "tag" in edit:
            continue
        # Plain verification's own carrier law refuses it alone, in a marked
        # cell, as either operand of `+`, `-` or `*` and under unary `-`.
        for operator in "+-*":
            for operands in ((edited, double), (double, edited)):
                with pytest.raises(ValueError, match="^float literal operands$"):
                    resolved_row_realization(
                        "mysql",
                        "binary",
                        operator,
                        "Float",
                        "unknown",
                        operands,
                        mysql_float=True,
                    )
        with pytest.raises(ValueError, match="^float literal operands$"):
            resolved_row_realization(
                "mysql", "unary", "-", "Float", True, (edited,), mysql_float=True
            )
    for operator in "+-*":
        assert rows.resolved_binary_realization(
            "mysql", operator, "Float", "unknown", double, double
        ) == (None, ("PIE-B1003", "float_literal_operands_required"))
        realized, problem = rows.resolved_binary_realization(
            "mysql", operator, "Float", "unknown", double, double, mysql_float=True
        )
        assert problem is None and realized is not None
        assert realized.storage == {"kind": "my_double"}
        assert (
            resolved_row_realization(
                "mysql",
                "binary",
                operator,
                "Float",
                "unknown",
                (double, double),
                mysql_float=True,
            ).domain
            == rows.FINITE_FLOAT
        )
        with pytest.raises(ValueError, match="^float literal operands$"):
            resolved_row_realization(
                "mysql", "binary", operator, "Float", "unknown", (double, double)
            )
    assert rows.float_sign("mysql", double, True) is None
    signed = rows.float_sign("mysql", double, True, True)
    assert signed is not None and signed.storage == {"kind": "my_double"}
    assert resolved_row_realization(
        "mysql", "unary", "-", "Float", True, (double,), mysql_float=True
    ).storage == {"kind": "my_double"}
    with pytest.raises(ValueError, match="^float literal operands$"):
        resolved_row_realization(
            "mysql", "unary", "+", "Float", True, (double,), mysql_float=True
        )
    assert probe.MYSQL_PRODUCT_GUARD == rows.MYSQL_PRODUCT_GUARD


# --------------------------------------------------------------------------
# MC E4B: E4's wider positions on MySQL, chain B (P1-P3)
# --------------------------------------------------------------------------


# --------------------------------------------------------------------------
# MC E4B: chain C's two fields, nesting and `count` argument (P4-P6)
# --------------------------------------------------------------------------


# --------------------------------------------------------------------------
# MC E4B: chain J, an operation as a whole item on a JOIN row (P9)
# --------------------------------------------------------------------------
