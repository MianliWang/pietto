"""Closed installed probe and independent data-only public artifact consumer."""

from __future__ import annotations

from copy import deepcopy
from datetime import date, datetime
from decimal import Decimal
import hashlib
import json
from pathlib import Path
import re
import sys
from tempfile import TemporaryDirectory
from uuid import UUID


CONFIG = 'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
# How a hint names the single file as a way past what a project refuses.
SINGLE_FILE = (
    "emit from a single file, unless the source uses a form that it refuses, such as"
    " an imported name, a header parameter or a set operation"
)
# What a hint adds for a query with header parameters and something that no `let` block holds.
BESIDE_BLOCKS = (
    " No `let` block holds `any(...)`, an asof JOIN, an Unnest or a `let` with `capture`"
    " lines: first write these, with the JOINs before them, in an earlier query. Where these"
    " or those JOINs read a header parameter,"
    " docs/project-package.md#what-no-let-block-holds shows the way."
)
COLLECT_VARIANTS = (
    "closed",
    "captured",
    "topk",
    "ties",
    "hidden_nullable_key",
    "siblings",
    "distinct_let",
    "grouped_let",
    "parent_order_limit",
    "text_quoting",
    "int4_child",
    "decimal_child",
)
VARIANTS = {
    "G_emission_table_bag": ("bag",),
    # Pre-Slice16 corrective closure: C06 physical row domains (inheritance,
    # view, partition root), carrying the G6 bind-safe LIMIT and the G3
    # narrow-key wide-offset witnesses.
    "G_scan_row_domains": ("inherited_parent", "view_rows", "partitioned_root"),
    "H_emission_query_bag": ("bag",),
    "I_emission_table_empty": ("empty",),
    "J_emission_query_empty": ("empty",),
    "K_emission_rejected": ("duplicate_selector", "ordinal_bool", "stale_selector"),
    "L_emission_blocked": (
        "missing_source",
        "bool_domain",
        "decimal_mismatch",
        "timestamp_meaning",
        "uuid_meaning",
        "where_later",
    ),
    "M_named_chain": ("table_bag", "query_bag", "empty", "long_intermediate"),
    "N_imported_chain": ("bag", "empty"),
    # Phase70 S03: closed relation lets, each emitted as its own named block.
    # S05: `diamond_limit` reads one let from two lets declared before it.
    "L_let_relations": ("chain", "imported", "hidden_join", "diamond_limit"),
    # Typed VALUES run on both targets, alone or joined with a physical
    # source. A rejected VALUES body never reaches SQL.
    # S16: `reads` feeds forward and reused VALUES lets to every
    # closed read kind beside that JOIN.
    "Q_values_rows": ("top", "rejected", "let_join", "zero_left_join", "reads"),
    # Phase70 S08: closed EXISTS / NOT EXISTS reads in WHERE; S10: lets with
    # capture lines read by them.
    "L_relation_exists": ("kept", "correlated"),
    # Phase70 S07: closed scalar reads in WHERE.
    "L_relation_scalar": ("kept",),
    # Phase70 S09: closed `[not] in` reads; one three-valued SELECT table over
    # empty, duplicated, NULL-only and full candidates, and one WHERE filter
    # over a closed LIMIT let emitted as a top-level CTE; S14: a correlated
    # `in` and a correlated `scalar` read in WHERE.
    "L_relation_membership": ("select_truth", "where_limit", "correlated"),
    # Phase70 S15: PostgreSQL generate_series alone and joined with the
    # published relation; MySQL has no table function in this phase.
    "Q_table_function_series": ("ascending", "joined"),
    # Phase71 S08 (AC-F7, delivered by S12): PostgreSQL Collect reads of the
    # selected query, each one LEFT JOIN LATERAL count-and-arrays carrier;
    # MySQL refuses every Collect read (PIE-B1003).
    "L_relation_collect": COLLECT_VARIANTS,
    "L_retained_collection": ("unnest", "outer"),
    "O_named_later": (
        "self_join",
        "union_dag",
        "two_facades",
        "order_ordinary",
        "order_rebound",
        "order_completed",
        "producer_filter",
    ),
    "P_native_identifiers": (
        "preserve",
        "bind",
        "plain_preserve",
        "plain_bind",
        "named_preserve",
        "named_bind",
        "empty_preserve",
        "empty_bind",
    ),
    # Phase70 S04: one v2 template per literal policy, then the S04r result and
    # post-aggregation positions (PARAMETER_POSITION_VARIANTS) and the S11
    # relation-let reads (`let_bind`); PARAMETER_BINDINGS gives each variant's
    # caller values.
    "Q_query_parameters": (
        "preserve",
        "bind",
        "grouped_null_high",
        "grouped_value_high",
        "grouped_zero_collapse",
        "result_contains_a",
        "result_null_label",
        "let_bind",
        # Decimal, Date and Timestamp, then UUID, header
        # parameters over the Q1 meaning sources (PostgreSQL; MySQL refuses
        # them: `date_of(ratio) == day` and `unset is None` sit outside the
        # MySQL typed cells).
        "typed_timestamp",
        "typed_uuid",
    ),
    "R_fixed_direct": (
        "table_preserve",
        "table_bind",
        "query_preserve",
        "query_bind",
        "empty_preserve",
        "empty_bind",
    ),
    "S_fixed_named": (
        "named_preserve",
        "named_bind",
        "imported_preserve",
        "imported_bind",
        "empty_preserve",
        "empty_bind",
    ),
    "T_row_direct": (
        "table_preserve",
        "query_bind",
        "empty_preserve",
        "truth_table",
    ),
    "U_row_named": ("named_preserve", "imported_bind", "empty_preserve"),
    "W_join_shapes": ("cross", "inner", "semi", "anti"),
    "W_join_values": (
        "left_marker",
        "right_accumulated",
        "via_refined",
        "left_scalar_projections",
    ),
    "V_join_full": ("restricted", "null_keys"),
    # Phase77 S06 (D77.52 O9): `same_value` in a JOIN `on`, unit C on both targets.
    "V_join_nullsafe": ("inner_nulls", "left_nulls", "right_nulls"),
    "V_row_blocked": (
        "float_arithmetic",
        "float_comparison",
        "bool_comparison",
        "int_overflow",
        "unary_overflow",
        "modulo",
        "between",
        "match_join",
    ),
    "X_aggregate_global": ("bag", "empty", "all_null", "where_false"),
    "X_aggregate_grouped": ("hidden", "visible", "empty"),
    "Y_aggregate_constant": ("grouped", "empty"),
    # S05g: an explicit-module computed LET determinant and MAX over a LET value;
    # the bound variant carries every literal as one CTE-stage native parameter.
    # S05j: a determinant computed from both sides of a fanning-out JOIN.
    "Y_aggregate_computed": ("let_key", "bind", "join_key"),
    "Y_aggregate_satisfying": ("retained", "let_reference", "bind", "before_input"),
    "Y_aggregate_domains": ("bool_key", "text_key", "decimal_key"),
    "Z_aggregate_composition": (
        "named",
        "imported",
        "let_where",
        "downstream_filter",
        "source_keys",
        "computed",
    ),
    "Z_aggregate_joined": (
        "inner_fanout",
        "left_nullable",
        "right_accumulated",
        "full_restricted",
    ),
    "Z_aggregate_membership": (
        "semi_global",
        "anti_global",
        "semi_grouped",
        "anti_grouped",
        "filtered_global",
        "satisfying_right",
    ),
    "Z_aggregate_transport": ("outer_null",),
    "A_window_ranking": ("peers",),
    "A_window_distribution": ("spread",),
    "A_window_navigation": ("offsets",),
    "A_window_frame": ("rows", "range"),
    "A_window_groups": ("exclude",),
    "A_window_named": ("shared", "use_local"),
    "A_window_qualify": ("selected", "hidden"),
    "V_window_blocked": ("ignore_nulls", "from_last", "offset_range_keys"),
    "V_aggregate_blocked": (
        "sum_direct",
        "avg_direct",
        "stddev_direct",
        "stddev_float",
        "spread_direct",
        "spread_float",
        "sum_float",
        "avg_float",
        "postgres_carriers",
        "inline_arguments",
        "count_distinct_tuple",
        "sum_hidden_right",
        "float_key",
        "bool_domain_key",
        "decimal_parameter_key",
    ),
    "O_result_distinct": ("visible_int", "null_duplicates", "hidden_group"),
    "O_result_order": (
        "ordinary_desc",
        "nullable_key",
        "constant_key",
        "helper_hidden",
    ),
    "O_result_limit": ("positive", "zero", "inner_then_filter", "filter_then_limit"),
    "O_result_sharing": ("order_limit_self_join",),
    "O_result_membership": ("semi_limit1", "anti_limit1", "semi_limit0", "anti_limit0"),
    "O_result_window": ("qualify_distinct", "selected_order", "qualify_order_limit"),
    "V_result_blocked": ("hidden_strict_fd", "float_distinct", "order_expression"),
    "S_set_forms": (
        "union_all",
        "union_distinct",
        "intersect_all",
        "intersect_distinct",
        "except_all",
        "except_distinct",
    ),
    "S_set_multiplicity": (
        "intersect_all",
        "intersect_distinct",
        "empty_left",
        "empty_right",
    ),
    "S_set_positions": (
        "two_column_intersect_distinct",
        "two_column_except_all",
        "renamed_labels_union_all",
    ),
    "S_set_domains": (
        "text_union_distinct",
        "decimal_intersect_all",
        "big_int_except_all",
        "bool_union_distinct",
        "float_union_all",
        "timestamp_union_all",
        "timestamp_union_distinct",
        "nullable_intersect",
        "nullable_except",
    ),
    "S_set_nesting": ("left_fold_except", "right_nested_except", "mixed_union_except"),
    "S_set_boundaries": (
        "ordered_operands",
        "limit_zero_operand",
        "distinct_operand",
        "outer_consumer",
        "except_read_twice",
        "one_row_left_join",
    ),
    "S_set_producers": (
        "grouped_union",
        "global_empty_union",
        "satisfying_union",
        "window_union_distinct",
        "set_to_window",
    ),
    "S_set_membership": (
        "semi_except",
        "anti_except",
        "semi_intersect",
        "anti_intersect",
    ),
    "S_set_literals": ("preserve", "bind"),
    "V_set_blocked": (
        "physical_mismatch",
        "float_intersect_all",
        "arity_mismatch",
        "type_mismatch",
    ),
    # Slice15: executed premises of target-side metamorphic laws.
    "M_metamorphic_composition": (
        "join_chain_accumulated",
        "union_filter_outer",
        "union_filter_operands",
    ),
    # Phase72 Lane E: the Float value contract (F2-F5) over the published ±0
    # seeds; `fp_*` bind a header parameter. See FLOAT_BODIES.
    "F_float_values": (
        "fc_where",
        "fc_rows",
        "fp_zeros",
        "fw_windows",
        "fh_average",
        "fh_key",
        "fj_inner",
        "fj_left",
        "fx_any",
        "fx_not_any",
        "fo_ascending",
        "fo_descending",
        "fo_limit",
        "fd_rows",
        "fd_negative",
        "fd_positive",
        "fu_left_right",
        "fu_negative",
        "fi_distinct",
        "fi_all",
        "fi_negative",
        "fe_distinct",
        "fe_all",
        "fe_rows_all",
        "fv_distinct",
        "fv_union",
        "fg_ratio",
        "fg_signed_let",
        "fg_widened",
    ),
}
FLOAT_CASE = "F_float_values"
# Comparisons with a constant operand, membership, nullif, window ratios and
# avg(Int): MySQL emits these in Branch B as well.
FLOAT_ON_BOTH_TARGETS = frozenset(
    {
        "fc_where",
        "fc_rows",
        "fj_inner",
        "fj_left",
        "fx_any",
        "fx_not_any",
        "fp_zeros",
        "fw_windows",
        "fh_average",
        # MySQL orders a Float by real value too (-0.0 and 0.0 tie).
        "fo_ascending",
        "fo_descending",
        "fo_limit",
        # Single-column DISTINCT has no wider key beside the DOUBLE.
        "fd_rows",
        "fd_negative",
        "fd_positive",
        "fv_distinct",
        # MySQL groups the rows of a set by the one key of both zeros.
        "fu_left_right",
        "fu_negative",
        "fi_distinct",
        "fi_all",
        "fi_negative",
        "fe_distinct",
        "fe_all",
        "fe_rows_all",
        "fv_union",
        # Phase77 S07: the GROUP BY of one Float field is a cell.
        "fg_ratio",
    }
)
SET_CASES = frozenset(
    {
        "S_set_forms",
        "S_set_multiplicity",
        "S_set_positions",
        "S_set_domains",
        "S_set_nesting",
        "S_set_boundaries",
        "S_set_producers",
        "S_set_membership",
        "S_set_literals",
        "V_set_blocked",
    }
)
RESULT_CASES = frozenset(
    {
        "O_result_distinct",
        "O_result_order",
        "O_result_limit",
        "O_result_sharing",
        "O_result_membership",
        "O_result_window",
        "V_result_blocked",
    }
)
AGGREGATE_CASES = (
    "X_aggregate_global",
    "X_aggregate_grouped",
    "Y_aggregate_constant",
    "Y_aggregate_computed",
    "Y_aggregate_satisfying",
    "Y_aggregate_domains",
    "Z_aggregate_composition",
    "Z_aggregate_joined",
    "Z_aggregate_membership",
    "Z_aggregate_transport",
    "V_aggregate_blocked",
)
LABELS = ("display_text", "record_id", "active", "amount", "ratio")
LOGICAL = ("Text", "Int", "Bool", "Decimal", "Float")
CHAIN_LABELS = (*LABELS, "repeated")
CHAIN_LOGICAL = (*LOGICAL, "Int")
ROW_LABELS = (
    "record_id",
    "next_id",
    "twice",
    "positive",
    "both",
    "missing",
    "same_text",
    "ranged_text",
)
ROW_LOGICAL = ("Int", "Int", "Int", "Bool", "Bool", "Bool", "Bool", "Bool")
# Every ordered (left, right) pair of TRUE/FALSE/NULL appears once for AND and once
# for OR across these ten outputs and the authored flag column's three values.
TRUTH_LABELS = (
    "and_true",
    "and_false",
    "and_self",
    "true_and",
    "false_and",
    "or_true",
    "or_false",
    "or_self",
    "true_or",
    "false_or",
)
# One reusable scope/qualifier/column grammar per carried column role.
CARRIER_ROLES = {
    "carry_scope": ("carry", "carry_scope", "carry_qualifier", "carry_column"),
    "group_key_scope": (
        "group_key",
        "group_key_scope",
        "group_key_qualifier",
        "group_key_column",
    ),
    "result_scope": ("result", "result_scope", "result_qualifier", "result_column"),
    "window_result_scope": (
        "window_result",
        "window_result_scope",
        "window_result_qualifier",
        "window_result_column",
    ),
}
CARRIED_KINDS = frozenset({"carry", "group_key", "result", "window_result"})
WINDOW_RANK_FUNCTIONS = frozenset({"row_number", "rank", "dense_rank", "ntile"})
WINDOW_DISTRIBUTION_FUNCTIONS = frozenset({"percent_rank", "cume_dist"})
AGGREGATE_SPELLINGS = {
    "COUNT(": "count",
    "SUM(": "sum",
    "AVG(": "avg",
    "MIN(": "min",
    "MAX(": "max",
    "string_agg(": "string_agg",
    "VAR_SAMP(": "stddev",
    "VAR_POP(": "pstdev",
    # `median` writes the fraction 0.5; a `quantile` its literal fraction.
    "PERCENTILE_CONT(": "quantile",
    # `(ARRAY_AGG(x ORDER BY ...))[1]`: `first`, or `last` when its directions
    # are reversed (`aggregate_order_reversed_direction`).
    "ARRAY_AGG(": "first",
}
# The variance aggregates by spelling and square root: a deviation is the
# SQRT of the float8 variance.
SPREAD_FUNCTIONS = {
    ("VAR_SAMP(", True): "stddev",
    ("VAR_SAMP(", False): "variance",
    ("VAR_POP(", True): "pstdev",
    ("VAR_POP(", False): "pvariance",
}
# Phase77 S05: MySQL spells each of the four as its own primitive, uncast and
# never under SQRT, only in the one cell whose primitive was qualified: the
# public token roles below (a relation's namespace and its dot aside), that is
# one global aggregate of one direct source column, selected once. A relation
# `let` (`let x = t`, read through `from x` or not) publishes the same SQL and
# token roles, so this decoder cannot refuse one.
MYSQL_SPREAD_FUNCTIONS = {
    "STDDEV_SAMP(": "stddev",
    "VAR_SAMP(": "variance",
    "VAR_POP(": "pvariance",
    "STDDEV_POP(": "pstdev",
}
MYSQL_GLOBAL_CELL_ROLES = (
    "with",
    "cte_name",
    "cte_columns_open",
    "terminal_column",
    "cte_body_open",
    "select",
    "aggregate_open",
    "value_scope",
    "value_qualifier",
    "value_column",
    "aggregate_close",
    "alias",
    "label",
    "from",
    "relation",
    "alias",
    "relation_scope",
    "cte_body_close",
    "with_body",
    "select",
    "result_scope",
    "result_qualifier",
    "result_column",
    "alias",
    "label",
    "from",
    "stage_reference",
    "alias",
    "stage_scope",
    "reference",
    "aggregate",
)
WINDOW_NUMERIC_AGGREGATES = frozenset({"sum", "avg", "min", "max", "count"})
WINDOW_SPELLINGS = {
    **{name.upper() + "(": name for name in WINDOW_NUMERIC_AGGREGATES},
    "ROW_NUMBER(": "row_number",
    "RANK(": "rank",
    "DENSE_RANK(": "dense_rank",
    "PERCENT_RANK(": "percent_rank",
    "CUME_DIST(": "cume_dist",
    "NTILE(": "ntile",
    "LAG(": "lag",
    "LEAD(": "lead",
    "FIRST_VALUE(": "first_value",
    "LAST_VALUE(": "last_value",
    "NTH_VALUE(": "nth_value",
}
WINDOW_FRAME_UNITS = ("ROWS BETWEEN ", "RANGE BETWEEN ", "GROUPS BETWEEN ")
I64_MIN, I64_MAX = -(1 << 63), (1 << 63) - 1
SIGNED_BITS = {
    "pg_int2": 16,
    "pg_int4": 32,
    "pg_int8": 64,
    "my_smallint": 16,
    "my_int": 32,
    "my_bigint": 64,
    "my_signed_int": 64,
}


def range_thresholds_exact(realization, direction, offsets):
    """R15-INT-OFFSET-V1 from the decoded key alone, independent of production.

    The key's documented domain sits inside its signed storage, and each finite
    endpoint's translation of that whole domain (below the key for ASC PRECEDING
    and DESC FOLLOWING, above it otherwise) stays inside signed64.
    """
    bits = SIGNED_BITS.get(realization["storage"].get("kind"))
    domain = realization["domain"]
    if bits is None or domain.get("kind") != "int_range":
        return False
    low, high = int(domain["min"]), int(domain["max"])
    if not -(1 << (bits - 1)) <= low <= high <= (1 << (bits - 1)) - 1:
        return False
    for suffix, offset in offsets:
        below = (suffix == "PRECEDING") == (direction == "asc")
        lower, upper = (
            (low - offset, high - offset) if below else (low + offset, high + offset)
        )
        if lower < I64_MIN or upper > I64_MAX:
            return False
    return True


GROUPING_TAGS = frozenset(
    {"Int", "Bool", "Text", "Decimal", "Timestamp", "Date", "UUID", "Float"}
)
FINITE_FLOAT = {"kind": "finite_float", "format": "binary64"}


def _pg_finite_float(realization) -> bool:
    """A Float groups, deduplicates, orders and sets by equality only on
    PostgreSQL, over its finite binary64 carrier (MySQL stays refused)."""
    return (
        realization["tag"] == "Float"
        and realization["storage"] == {"kind": "pg_float8"}
        and realization["domain"] == FINITE_FLOAT
    )


def _pg_float_key(realization) -> bool:
    """E6: a PostgreSQL key also takes a window percent_rank/cume_dist
    result, a finite float8 in [0, 1] (domain float64)."""
    return _pg_finite_float(realization) or (
        realization["tag"] == "Float"
        and realization["storage"] == {"kind": "pg_float8"}
        and realization["domain"] == {"kind": "float64"}
    )


def _float_set_key(realization) -> bool:
    """A Float that a set operation compares: PostgreSQL's (_pg_float_key) or
    MySQL's DOUBLE of either domain, which MySQL groups by `x + 0e0`."""
    return _pg_float_key(realization) or (
        realization["tag"] == "Float"
        and realization["storage"] == {"kind": "my_double"}
        and realization["domain"] in (FINITE_FLOAT, {"kind": "float64"})
    )


def _float_key(realization) -> bool:
    """A GROUP BY key carrier: PostgreSQL's (_pg_float_key) or, since Phase77
    S07, MySQL's finite binary64 DOUBLE, which the product readers admit only
    in their S07 cells."""
    return _pg_float_key(realization) or (
        realization["tag"] == "Float"
        and realization["storage"] == {"kind": "my_double"}
        and realization["domain"] == FINITE_FLOAT
    )


COUNT_STORAGE = {"postgres": "pg_int8", "mysql": "my_bigint"}
FLOAT_STORAGE = {"postgres": "pg_float8", "mysql": "my_double"}
COUNT_MAX = (1 << 63) - 1
# Q1/Q2 evidence: a bigint result the target's checked operation bounds.
TARGET_CHECKED = "target_checked_signed64_narrowing"
TARGET_CHECKED_BINARY64 = "target_checked_binary64_overflow"
# The evidence of each way a Float operator can fail its statement on both targets.
_OVERFLOW = {"overflow": TARGET_CHECKED_BINARY64}
_UNDERFLOW = {"underflow": "target_checked_binary64_underflow"}
FLOAT_FAILURES = {
    " + ": (_OVERFLOW,),
    " - ": (_OVERFLOW,),
    " * ": (_OVERFLOW, _UNDERFLOW),
    " / ": (
        _OVERFLOW,
        _UNDERFLOW,
        {"division_by_zero": "target_checked_binary64_division"},
    ),
}
AGGREGATE_DEMAND_RULES = {
    "aggregation": "R12",
    "group_key": "R12",
    "aggregate": "R13",
    "aggregate_projection": "R12",
    "aggregate_risk": "R12",
}
# R14 owns the occurrence, its input uses and its arguments, R15 the realized
# frame, modifiers and named components, R17 the visible result projection.
WINDOW_DEMAND_RULES = {
    "window": "R14",
    "window_use": "R14",
    "window_argument": "R14",
    "window_policy": "R15",
    "window_projection": "R17",
}
WINDOW_NAVIGATION_FUNCTIONS = frozenset({"lag", "lead"})
# Slice10 result demands: R18 owns the quotient, R19 relation ORDER, R20 the
# pending hidden requirement and R21 the static LIMIT; a boundary is a generated
# scope (R03) and every other result witness keeps the prior generic rule.
# Slice11: every retained SET demand belongs to R22.
SET_DEMAND_RULE = "R22"
RESULT_DEMAND_RULES = {
    "result_boundary": "R03",
    "distinct": "R18",
    "quotient_field": "R18",
    "relation_order": "R19",
    "order_item": "R19",
    "order_expression": "R19",
    "order_use": "R19",
    "hidden_order_requirement": "R20",
    "result_limit": "R21",
}
CODES = {
    "PIE-B1001": "SOURCE_REALIZATION",
    "PIE-B1002": "REPRESENTATION",
    "PIE-B1003": "UNSUPPORTED_RULE",
    "PIE-B1004": "MISSING_EVIDENCE",
    "PIE-B1005": "PREMISE_CONFLICT",
    "PIE-B1006": "UNFULFILLED_REQUIREMENT",
    "PIE-B1007": "TARGET_RESOURCE",
    "PIE-B1008": "ARTIFACT_INTEGRITY",
}


def encoded(value):
    return (
        json.dumps(
            value,
            ensure_ascii=False,
            sort_keys=True,
            separators=(",", ":"),
            allow_nan=False,
        )
        + "\n"
    ).encode()


def fixture(target, case="G_emission_table_bag", variant="bag"):
    if (
        target not in {"postgres", "mysql"}
        or case not in VARIANTS
        or variant not in VARIANTS[case]
    ):
        raise ValueError("unknown emission fixture")
    if (case, variant) in CORRECTIVE_BODIES:
        return corrective_fixture(target, case, variant)
    if case == FLOAT_CASE:
        return float_fixture(target, variant)
    if case == "P_native_identifiers":
        return native_fixture(target, variant)
    if case == "Q_query_parameters":
        return parameter_fixture(target, variant)
    if case == "M_metamorphic_composition":
        return metamorphic_fixture(target, variant)
    if case in {"R_fixed_direct", "S_fixed_named"}:
        return fixed_fixture(target, case, variant)
    if case in {"M_named_chain", "N_imported_chain", "O_named_later"}:
        return chain_fixture(target, case, variant)
    if case == "L_let_relations":
        return let_fixture(target, variant)
    if case == "Q_values_rows":
        return values_fixture(target, variant)
    if case == "L_relation_exists":
        return exists_fixture(target, variant)
    if case == "L_relation_scalar":
        return scalar_fixture(target, variant)
    if case == "L_relation_membership":
        return membership_fixture(target, variant)
    if case == "L_relation_collect":
        return collect_fixture(target, variant)
    if case == "L_retained_collection":
        return retained_collection_fixture(target, variant)
    if case == "Q_table_function_series":
        return series_fixture(target, variant)
    if case in {"T_row_direct", "U_row_named", "V_row_blocked"}:
        return row_fixture(target, case, variant)
    if case in WINDOW_CASES:
        return window_fixture(target, case, variant)
    if case in RESULT_CASES:
        return result_fixture(target, case, variant)
    if case in SET_CASES:
        return set_fixture(target, case, variant)
    if case in {"W_join_shapes", "W_join_values", "V_join_full"}:
        return join_fixture(target, case, variant)
    if case in AGGREGATE_CASES:
        return aggregate_fixture(target, case, variant)
    kind = (
        "table"
        if case in {"G_emission_table_bag", "I_emission_table_empty"}
        else "query"
    )
    source = f"""shape Row:
    id: Int
    flag: Bool | None
    text: Text
    money: Decimal(9, 2)
    ratio: Float
source rows: Row = {target}.table("opaque.locator.not.sql")
{kind} result:
    from rows
    select:
        display_text = text
        record_id = id
        active = flag
        amount = money
        ratio
"""
    representations = (
        {
            "storage": {"kind": "pg_int8" if target == "postgres" else "my_bigint"},
            "nullable": False,
            "domain": {
                "kind": "int_range",
                "min": "-9007199254740993",
                "max": "9007199254740993",
            },
        },
        {
            "storage": {"kind": "pg_bool" if target == "postgres" else "my_bool01"},
            "nullable": True,
            "domain": {"kind": "bool01"},
        },
        {
            "storage": {"kind": "pg_text"}
            if target == "postgres"
            else {"kind": "my_varchar", "length": 64},
            "nullable": False,
            "domain": {
                "kind": "text",
                "max_characters": 64,
                "encoding": "UTF8" if target == "postgres" else "utf8mb4",
                "collation": "C" if target == "postgres" else "utf8mb4_0900_bin",
                "padding": "NO PAD",
            },
        },
        {
            "storage": {
                "kind": "pg_numeric" if target == "postgres" else "my_decimal",
                "precision": 9,
                "scale": 2,
            },
            "nullable": False,
            "domain": {"kind": "decimal", "precision": 9, "scale": 2},
        },
        {
            "storage": {"kind": "pg_float8" if target == "postgres" else "my_double"},
            "nullable": False,
            "domain": {"kind": "finite_float", "format": "binary64"},
        },
    )
    contract = {
        "format": "pietto.emission-contract.v1",
        "target": {
            "family": target,
            "release": "18.6" if target == "postgres" else "8.4.12",
        },
        "sources": [
            {
                "selector": {"module": "main.pietto", "kind": "source", "name": "rows"},
                "relation": {
                    "namespace": "public" if target == "postgres" else "phase66",
                    "name": "phase66 empty é"
                    if variant == "empty"
                    else "phase66 source é",
                },
                "scan": "relation_rows",
                "fields": [
                    {
                        "ordinal": i,
                        "name": name,
                        "column": column,
                        "representation": representation,
                    }
                    for i, (name, column, representation) in enumerate(
                        zip(
                            ("id", "flag", "text", "money", "ratio"),
                            (
                                "order.id",
                                "flag value",
                                'text `"é',
                                "amount value",
                                "ratio value",
                            ),
                            representations,
                            strict=True,
                        )
                    )
                ],
                "premises": [
                    {"key": key, "scope": "source", "value": True}
                    for key in ("row_domain_matches", "read_only_object")
                ],
            }
        ],
        "environment": [
            {
                "key": "client_encoding",
                "scope": "statement",
                "value": "UTF8" if target == "postgres" else "utf8mb4",
            },
            {
                "key": "operator_environment",
                "scope": "statement",
                "value": "builtin_only",
            },
        ],
    }
    description = contract["sources"][0]
    if variant == "duplicate_selector":
        contract["sources"].append(deepcopy(description))
    elif variant == "ordinal_bool":
        description["fields"][0]["ordinal"] = True
    elif variant == "stale_selector":
        description["selector"]["name"] = "absent"
    elif variant == "missing_source":
        contract["sources"] = []
    elif variant == "bool_domain":
        description["fields"][1]["representation"]["domain"] = {
            "kind": "int_range",
            "min": "0",
            "max": "2",
        }
    elif variant == "decimal_mismatch":
        description["fields"][3]["representation"]["storage"]["scale"] = 1
    elif variant in {"timestamp_meaning", "uuid_meaning"}:
        temporal = variant == "timestamp_meaning"
        source = source.replace(
            "ratio: Float", "ratio: " + ("Timestamp" if temporal else "UUID")
        )
        description["relation"]["name"] = (
            "phase66 timestamp source" if temporal else "phase66 uuid source"
        )
        description["fields"][4]["representation"] = {
            "storage": {
                "kind": ("pg_timestamp" if target == "postgres" else "my_datetime"),
                "fractional_seconds": 6,
            }
            if temporal
            else {"kind": "pg_uuid" if target == "postgres" else "my_uuid_bytes"},
            "nullable": False,
            "domain": {"kind": "timestamp"}
            if temporal
            else {"kind": "uuid", "encoding": "standard_bytes"},
        }
    elif variant == "where_later":
        # The retained filter now realizes a real generated stage scope, so this
        # input must declare the identifier-case premise that scope already
        # required in Slice4. Changed input identity; same source purpose.
        source = source.replace("    select:", "    where id > 0\n    select:")
        contract["environment"].append(
            {
                "key": "identifier_case",
                "scope": "statement",
                "value": "quoted_exact"
                if target == "postgres"
                else "lower_case_table_names=0",
            }
        )
    return {
        "source": source,
        "contract": encoded(contract).decode(),
        "policy": "bind_safe_literals"
        if case in {"H_emission_query_bag", "I_emission_table_empty"}
        else "preserve_literals",
    }


def native_fixture(target, variant):
    base = fixture(target)
    contract = json.loads(base["contract"])
    description = contract["sources"][0]
    description["relation"]["name"] = (
        "phase66 native empty" if variant.startswith("empty") else "phase66 native"
    )
    original = description["fields"][0]["representation"]
    description["fields"] = [
        {
            "ordinal": i,
            "name": name,
            "column": column,
            "representation": {
                "storage": deepcopy(original["storage"]),
                "nullable": i == 3,
                "domain": {"kind": "int_range", "min": "0", "max": "99"},
            },
        }
        for i, (name, column) in enumerate(
            zip(
                ("id", "decoy", "plain", "neighbor"),
                ('%s"', '?"', "%s", "neighbor"),
                strict=True,
            )
        )
    ]
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        }
    )
    source = f"""shape Row:
    id: Int
    decoy: Int
    plain: Int
    neighbor: Int | None
source rows: Row = {target}.table("opaque")
"""
    if variant.startswith("named"):
        source += """table first:
    from rows
    select:
        kept = id
query result:
    from first
    select:
        id = kept
"""
    else:
        source += "query result:\n    from rows\n    select:\n        id = "
        source += "plain\n" if variant.startswith("plain") else "id\n"
    return {
        "source": source,
        "contract": encoded(contract).decode(),
        "policy": "bind_safe_literals"
        if variant.endswith("bind")
        else "preserve_literals",
    }


PARAMETER_BODY = """query result(low: Int, label: Text | None):
    from rows
    where id > low and plain != 3
    select:
        id
        echo = label
        above = low + 1
"""
# Phase70 S04r: header parameters in post-aggregation and result positions over
# the published emission rows. `id` proves over its whole int8 carrier, so on
# MySQL `id * low` binds only low 0 or 1 and `id + high` only high 0 or NULL;
# the product binder refuses any other value before execution (D70.01). On
# PostgreSQL a bound range that meets signed 64 bits binds under the checked
# bigint rule (Q2).
PARAMETER_POSITION_BODIES = {
    # Computed key, LET aggregates, SATISFYING and grouped ORDER over parameters.
    "grouped": """query result(low: Int, high: Int | None):
    from rows
    let k = id * low
    let s = id + high
    group by:
        k
    select:
        k
        c = count()
        n = count(s)
        a = avg(s)
        m = max(s)
    having:
        c > low
    order by:
        n desc
""",
    # A closed builtin value argument, QUALIFY arithmetic and a matched ORDER key.
    "result": """query result(low: Int, label: Text | None):
    from rows
    where contains(text, label)
    select:
        id
        s = id * low
        u = lower(label)
        r = row_number() window(order by id)
    qualify:
        r <= low + 1
    order by:
        id * low
""",
}
# Each S04r variant binds one position body.
PARAMETER_POSITION_VARIANTS = {
    "grouped_null_high": "grouped",
    "grouped_value_high": "grouped",
    "grouped_zero_collapse": "grouped",
    "result_contains_a": "result",
    "result_null_label": "result",
}
# The same result through a relation let that reads both parameters; the
# entry body reads `low` again in a later CTE stage.
PARAMETER_LET_BODY = """query result(low: Int, label: Text | None):
    let kept:
        from rows
        where id > low and plain != 3
        select:
            id
            echo = label
            above = low + 1
    from kept
    where id > low
    select:
        id
        echo
        above
"""
# The caller values of each Q_query_parameters variant, by parameter name.
PARAMETER_BINDINGS = {
    ("Q_query_parameters", "preserve"): {"low": 10, "label": "雪?%s $1"},
    ("Q_query_parameters", "bind"): {"low": -5, "label": None},
    ("Q_query_parameters", "grouped_null_high"): {"low": 1, "high": None},
    ("Q_query_parameters", "grouped_value_high"): {"low": 1, "high": 0},
    ("Q_query_parameters", "grouped_zero_collapse"): {"low": 0, "high": None},
    ("Q_query_parameters", "result_contains_a"): {"low": 1, "label": "a"},
    ("Q_query_parameters", "result_null_label"): {"low": 1, "label": None},
    ("Q_query_parameters", "let_bind"): {"low": 4, "label": "x"},
    ("Q_query_parameters", "typed_timestamp"): {
        "since": datetime(1970, 1, 1),
        "day": date(1970, 1, 1),
        "floor": Decimal("0"),
    },
    ("Q_query_parameters", "typed_uuid"): {
        "key": UUID("00112233-4455-6677-8899-aabbccddeeff"),
        "unset": None,
    },
    (FLOAT_CASE, "fp_zeros"): {"p": -0.0, "q": 0.0},
}


def bindings(case, variant):
    """The caller's header values for one emission variant (None: no header)."""
    return PARAMETER_BINDINGS.get((case, variant))


def parameterized_fixture(
    target,
    body,
    policy="preserve_literals",
    *,
    protocol=True,
    limits=None,
    case="G_emission_table_bag",
    variant="bag",
):
    """The published one-source fixture with ``body`` as its query ``result``.

    The contract adds exact identifier case, ``limits`` as its resource limits
    and, unless ``protocol`` is false, the native parameter protocol every
    parameter read requires. ``case`` and ``variant`` pick the published
    fixture whose header and contract the body reuses.
    """
    base = fixture(target, case, variant)
    contract = json.loads(base["contract"])
    if limits is not None:
        contract["environment"].append(
            {"key": "resource_limits", "scope": "statement", "value": limits}
        )
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        }
    )
    if protocol:
        contract["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "postgres_extended"
                if target == "postgres"
                else "mysql_prepared",
            }
        )
    return {
        "source": base["source"].split("table result:", 1)[0] + body,
        "contract": encoded(contract).decode(),
        "policy": policy,
    }


def fractional_decimal(target, precision, scale):
    """Exact fractional source, non-null binding and typed SQL NULL."""
    source = f"""shape Row:
    amount: Decimal({precision}, {scale}) | None
source rows: Row = {target}.table("fractions")
query result(x: Decimal({precision}, {scale}), y: Decimal({precision}, {scale}) | None):
    from rows
    select stored = amount, echoed = x, absent = y
"""
    contract = json.loads(parameterized_fixture(target, "")["contract"])
    pair = dict(precision=precision, scale=scale)
    storage = dict(kind="pg_numeric" if target == "postgres" else "my_decimal", **pair)
    domain = dict(kind="decimal", **pair)
    field = dict(
        name="amount",
        column="amount",
        representation=dict(storage=storage, domain=domain, nullable=True),
    )
    contract["sources"] = [_declared_source(target, "rows", "fractions", [field])]
    return source, contract


def scalar_words_world(target, body, policy="preserve_literals"):
    """The qualification world `s12_words` of the MySQL project `lpad` and
    `now()` pairs: source `words` with the published one-source fixture's
    `id` and 64-character `text` fields and `ntext`, a nullable `text`, and
    ``body`` beside it. Returns the source and the contract."""
    contract = json.loads(
        parameterized_fixture(
            target, "", policy, protocol=policy == "bind_safe_literals"
        )["contract"]
    )
    source = contract["sources"][0]
    fields = {field["name"]: field for field in source["fields"]}
    ntext = deepcopy(fields["text"])
    ntext["name"] = ntext["column"] = "ntext"
    ntext["representation"]["nullable"] = True
    source["fields"] = [fields["id"], fields["text"], ntext]
    for ordinal, field in enumerate(source["fields"]):
        field["ordinal"] = ordinal
    source["selector"]["name"] = "words"
    header = (
        "shape Word:\n    id: Int\n    text: Text\n    ntext: Text | None\n"
        f'source words: Word = {target}.table("opaque.locator.not.sql")\n'
    )
    return header + body, encoded(contract).decode()


def scalar_pair_world(target, body, policy="preserve_literals"):
    """The qualification world `s12_pair` of the same pairs: sources `lhs` and
    `rhs` of one keyed shape over the published fixture's `id` field, a
    nullable Int `key` and a nullable `label` Text, and ``body`` beside
    them. Returns the source and the contract."""
    contract = json.loads(
        parameterized_fixture(
            target, "", policy, protocol=policy == "bind_safe_literals"
        )["contract"]
    )
    fields = {field["name"]: field for field in contract["sources"][0]["fields"]}
    key, label = deepcopy(fields["id"]), deepcopy(fields["text"])
    key["name"] = key["column"] = "key"
    label["name"] = label["column"] = "label"
    for field in (key, label):
        field["representation"]["nullable"] = True
    sources = []
    for name in ("lhs", "rhs"):
        source = deepcopy(contract["sources"][0])
        source["fields"] = deepcopy([fields["id"], key, label])
        for ordinal, field in enumerate(source["fields"]):
            field["ordinal"] = ordinal
        source["selector"]["name"] = name
        source["relation"]["name"] = f"phase66 {name} rel"
        sources.append(source)
    contract["sources"] = sources
    header = (
        "shape Row:\n    id: Int\n    key: Int | None\n    label: Text | None\n"
        "    row_key = unique(id)\n"
        f'source lhs: Row = {target}.table("lhs.locator.not.sql")\n'
        f'source rhs: Row = {target}.table("rhs.locator.not.sql")\n'
    )
    return header + body, encoded(contract).decode()


# The bodies of the preregistered native qualification pairs of MySQL project
# `lpad` and `now()` (D74.09), keyed by form id: P-S12-1..6 in the world
# `s12_words` (scalar_words_world), P-S12-7 in `s12_pair` (scalar_pair_world).
# Each is its definition block with `{name}` written `result`.
LPAD_NOW_PAIRS = {
    "s12_lpad_field": """table result:
    from words
    select:
        id
        p5 = lpad(text, 5, "0")
        p7 = lpad(text, 7, "雪")
        p0 = lpad(text, 0, "x")
""",
    "s12_lpad_nullable": """table result:
    from words
    select:
        id
        n5 = lpad(ntext, 5, "0")
        n9 = lpad(ntext, 9, " ")
""",
    "s12_lpad_literal": """table result:
    from words
    select:
        id
        a = lpad("ab", 5, "雪")
        b = lpad("abcdef", 3, "0")
        c = lpad("", 2, "𝄞")
""",
    "s12_lpad_256": """table result:
    from words
    select:
        id
        w = lpad(text, 256, "𝄞")
        z = lpad(ntext, 256, "0")
""",
    "s12_now": """table result:
    from words
    select:
        id
        t1 = now()
        t2 = now()
        t3 = now()
        d = date_of(now())
""",
    "s12_context": """table result:
    from words
    let t = text
    let u = t
    let g = ntext
    where id > 2
    select:
        id
        r = row_number() window(order by id)
        p = lpad(t, 6, "-")
        p2 = lpad(u, 7, "-")
        q = g
        t0 = now()
        d = date_of(now())
""",
    "s12_capture_context": """table result:
    let matched:
        capture lhs
        from rhs
        where rhs.id == lhs.id and rhs.label == "x"
        select:
            id
            label
    from lhs
    select:
        id
        m = scalar matched.label
        a = lpad(label, 5, "0")
        t0 = now()
        d = date_of(now())
""",
}


def lpad_now_world(directory, world, target, body, policy="preserve_literals"):
    """Build one body in a named world: `rows` (the published one-source
    fixture, with the native parameter protocol), `nullable` (the same with a
    nullable `text`), `labelled` (the labelled two-source witness), `temporal`
    (TEMPORAL_FIELDS over `rows`), `words` or `pair` (the pairs' worlds)."""
    if world in ("words", "pair"):
        build = scalar_words_world if world == "words" else scalar_pair_world
        source, contract = build(target, body, policy)
        return compile_case(directory, source, contract, policy)
    if world == "temporal":
        entry, block = body.split("\n", 1)
        return temporal_case(directory, target, block, policy, entry=entry)
    if world == "labelled":
        item = labelled_join_witness(target, body, policy=policy)
        return compile_case(directory, item["source"], item["contract"], policy)
    item = parameterized_fixture(target, body, policy)
    source, contract = item["source"], item["contract"]
    if world == "nullable":
        source = source.replace("    text: Text\n", "    text: Text | None\n", 1)
        document = json.loads(contract)
        document["sources"][0]["fields"][2]["representation"]["nullable"] = True
        contract = encoded(document).decode()
    return compile_case(directory, source, contract, policy)


_L = 'lpad(text, 5, "0")'
_LL = 'lpad(label, 5, "0")'
_PADW = 'def padw(x: Text, w: Int) -> Text: return lpad(x, w, "0")\n'
_CAPTURE = (
    "    let matched:\n        capture lhs\n        from rhs\n"
    '        where rhs.id == lhs.id and rhs.label == "x"\n'
    "        select:\n            id\n            label\n"
)
_RECENT = (
    "    let recent:\n        capture lhs\n        from rhs\n"
    "        where rhs.id == lhs.id\n        select:\n            id\n"
)
_IDS = "    let ids:\n        from rhs\n        select:\n            id\n"
_ONE = (
    "    let one:\n        from rhs\n        where rhs.id == 1\n"
    "        select:\n            label\n"
)
_QUALIFY = "    qualify row_number() window(order by id) <= 3\n"
_UPSTREAM = "table base:\n    from rhs\n    select:\n        id\n        label\n"


def _rows(*items, head="", tail="", before="", entry="table result:"):
    lines = "".join(f"        {item}\n" for item in items)
    return f"{before}{entry}\n    from rows\n{head}    select:\n{lines}{tail}"


def _beside(let, *items, before="", head=""):
    """A body of `lhs` beside the relation let(s) ``let``."""
    lines = "".join(f"        {item}\n" for item in items)
    return f"{before}table result:\n{let}    from lhs\n{head}    select:\n{lines}"


def _capturing(*lines):
    """The capturing let `matched` of `lhs` with these body lines."""
    body = "".join(f"        {line}\n" for line in lines)
    return f"    let matched:\n        capture lhs\n{body}"


_READS_BASE = ("from base", "where base.id == lhs.id", "select:", "    label")
_CAPTURE_READS = ("id", "m = scalar matched.label", "a = " + _LL)
_PRESERVE, _BIND_SAFE = "preserve_literals", "bind_safe_literals"
# MySQL project lpad and now() outside their cells, by the rows of the cell
# matrix: the width (B), the text (C), a let (D), a grouped query (E), a
# WHERE (F), result stages (G, H), JOINs (I), other queries (J, K), nested
# calls (L), several refused forms (M), QUALIFY (N), block reads and what a
# capturing let reads (O), header and server parameters (P) and aggregates
# (Q). Each is (world, policy, body). The positions where checking refuses
# now() (PIE-S2387) are the semantic owner's.
LPAD_NOW_CASES = {
    "width_257": ("rows", _PRESERVE, _rows("id", 'p = lpad(text, 257, "0")')),
    "width_16384": ("rows", _PRESERVE, _rows("id", 'p = lpad(text, 16384, "0")')),
    "width_negative": ("rows", _PRESERVE, _rows("id", 'p = lpad(text, -3, "0")')),
    "width_unary_plus": ("rows", _PRESERVE, _rows("id", 'p = lpad(text, +5, "0")')),
    "width_field": ("rows", _PRESERVE, _rows("id", 'p = lpad(text, id, "0")')),
    "width_conditional": (
        "rows",
        _PRESERVE,
        _rows("id", 'p = lpad(text, 5 if id > 1 else 3, "0")'),
    ),
    "width_let": (
        "rows",
        _PRESERVE,
        _rows("id", 'p = lpad(text, w, "0")', head="    let w = 5\n"),
    ),
    "width_def_300": (
        "rows",
        _PRESERVE,
        _rows("id", "p = padw(text, 300)", before=_PADW),
    ),
    "text_let_computed": (
        "rows",
        _PRESERVE,
        _rows("id", 'p = lpad(t, 5, "0")', head="    let t = lower(text)\n"),
    ),
    "text_let_literal": (
        "rows",
        _PRESERVE,
        _rows("id", 'p = lpad(t, 5, "0")', head='    let t = "ab"\n'),
    ),
    "text_alias_of_computed": (
        "rows",
        _PRESERVE,
        _rows(
            "id", 'p = lpad(u, 5, "0")', head="    let t = lower(text)\n    let u = t\n"
        ),
    ),
    "text_conditional": (
        "nullable",
        _PRESERVE,
        _rows("id", 'p = lpad(text if id > 1 else "z", 5, "0")'),
    ),
    "text_coalesce": (
        "nullable",
        _PRESERVE,
        _rows("id", 'p = lpad(coalesce(text, "z"), 5, "0")'),
    ),
    "text_capture_read": (
        "labelled",
        _PRESERVE,
        _beside(_CAPTURE, 'a = lpad(scalar matched.label, 5, "0")'),
    ),
    "lpad_in_let": ("rows", _PRESERVE, _rows("id", "p", head=f"    let p = {_L}\n")),
    "grouped_lpad": (
        "rows",
        _PRESERVE,
        'table result:\n    from rows\n    group by text\n    select:\n        text\n        p = lpad(text, 5, "0")\n        n = count(id)\n',
    ),
    "grouped_now": (
        "rows",
        _PRESERVE,
        "table result:\n    from rows\n    group by text\n    select:\n        text\n        t = now()\n        n = count(id)\n",
    ),
    "grouped_having": (
        "rows",
        _PRESERVE,
        'table result:\n    from rows\n    group by text\n    select:\n        text\n        p = lpad(text, 5, "0")\n        n = count(id)\n    having:\n        n > 0\n',
    ),
    "grouped_without_aggregate": (
        "rows",
        _PRESERVE,
        'table result:\n    from rows\n    group by text\n    select:\n        text\n        p = lpad(text, 5, "0")\n',
    ),
    "lpad_where": ("rows", _PRESERVE, _rows("id", head=f'    where {_L} == "00abc"\n')),
    "now_where": (
        "rows",
        _PRESERVE,
        _rows("id", head="    where date_of(now()) > date_of(now())\n"),
    ),
    "order_other": (
        "rows",
        _PRESERVE,
        _rows("id", f"p = {_L}", tail="    order by id\n"),
    ),
    "order_names_the_item": (
        "rows",
        _PRESERVE,
        _rows("id", f"p = {_L}", tail="    order by p\n"),
    ),
    "limit_only": ("rows", _PRESERVE, _rows("id", f"p = {_L}", tail="    limit 2\n")),
    "limit_only_now": (
        "rows",
        _PRESERVE,
        _rows("id", "t = now()", tail="    limit 2\n"),
    ),
    "distinct": (
        "rows",
        _PRESERVE,
        'table result:\n    from rows\n    select distinct:\n        id\n        p = lpad(text, 5, "0")\n        t = now()\n',
    ),
    "join_inner": (
        "labelled",
        _PRESERVE,
        'table result:\n    from lhs\n    inner join rhs on rhs.id == lhs.id\n    select:\n        id = lhs.id\n        a = lpad(lhs.label, 5, "0")\n        t = now()\n',
    ),
    "join_left": (
        "labelled",
        _PRESERVE,
        'table result:\n    from lhs\n    left join rhs on rhs.id == lhs.id\n    select:\n        id = lhs.id\n        a = lpad(lhs.label, 5, "0")\n',
    ),
    "upstream_cell": (
        "rows",
        _PRESERVE,
        'table a:\n    from rows\n    select:\n        id\n        p = lpad(text, 5, "0")\n\ntable result:\n    from a\n    select:\n        id\n        p\n',
    ),
    "union_operands": (
        "rows",
        _PRESERVE,
        'table a:\n    from rows\n    select:\n        id\n        p = lpad(text, 5, "0")\n\ntable b:\n    from rows\n    select:\n        id\n        p = lpad(text, 5, "1")\n\ntable result:\n    union all a, b\n',
    ),
    "capture_body_lpad": (
        "labelled",
        _PRESERVE,
        _beside(
            _capturing(
                "from rhs",
                "where rhs.id == lhs.id",
                "select:",
                "    id",
                '    p = lpad(label, 5, "0")',
            ),
            "m = scalar matched.p",
        ),
    ),
    "upstream_named": (
        "rows",
        _PRESERVE,
        'table a:\n    from rows\n    select:\n        id\n        text\n\ntable result:\n    from a\n    select:\n        id\n        p = lpad(text, 5, "0")\n        t = now()\n',
    ),
    "relation_let_from": (
        "rows",
        _PRESERVE,
        'table result:\n    let r:\n        from rows\n        select:\n            id\n            text\n    from r\n    select:\n        id\n        p = lpad(text, 5, "0")\n',
    ),
    "union_input": (
        "rows",
        _PRESERVE,
        'table a:\n    from rows\n    select:\n        id\n        text\n\ntable b:\n    from rows\n    select:\n        id\n        text\n\ntable u:\n    union all a, b\n\ntable result:\n    from u\n    select:\n        id\n        p = lpad(text, 5, "0")\n',
    ),
    "nested_lpad": (
        "rows",
        _PRESERVE,
        _rows("id", 'p = lpad(lpad(text, 3, "0"), 5, "1")'),
    ),
    "lower_of_lpad": ("rows", _PRESERVE, _rows("id", f"p = lower({_L})")),
    "concat_of_lpad": ("rows", _PRESERVE, _rows("id", f'p = concat({_L}, "x")')),
    "len_of_lpad": ("rows", _PRESERVE, _rows("id", f"n = len({_L})")),
    "compare_in_select": ("rows", _PRESERVE, _rows("id", f'b = {_L} == "x"')),
    "now_compare": ("rows", _PRESERVE, _rows("id", "b = now() > now()")),
    "hour_of_now": ("temporal", _PRESERVE, _rows("id", "h = hour(now())")),
    "minute_of_now": ("temporal", _PRESERVE, _rows("id", "m = minute(now())")),
    "date_of_conditional_now": (
        "temporal",
        _PRESERVE,
        _rows("id", "d = date_of(now() if id > 1 else ts)"),
    ),
    "date_of_coalesce_now": (
        "temporal",
        _PRESERVE,
        _rows("id", "d = date_of(coalesce(ts2, now()))"),
    ),
    "cells_beside_concat": (
        "rows",
        _PRESERVE,
        _rows("id", f"p = {_L}", "t = now()", 'c = concat(text, "x")'),
    ),
    "mixed_multi": (
        "labelled",
        _BIND_SAFE,
        'table result:\n    let matched:\n        capture lhs\n        from rhs\n        where rhs.id == lhs.id and rhs.label == "x" and rhs.id > 7\n        select:\n            id\n            label\n    from lhs\n    select:\n        a = lpad(lhs.label, 300, "0")\n        b = lpad(scalar matched.label, 4, "雪")\n        c = now()\n        d = concat(lhs.label, lhs.label)\n',
    ),
    "qualify_lpad_field": ("rows", _PRESERVE, _rows("id", f"p = {_L}", tail=_QUALIFY)),
    "qualify_lpad_literal_bind_safe": (
        "rows",
        _BIND_SAFE,
        _rows("id", 'p = lpad("ab", 5, "0")', tail=_QUALIFY),
    ),
    "qualify_now": ("rows", _PRESERVE, _rows("id", "t = now()", tail=_QUALIFY)),
    "qualify_date_of_now": (
        "rows",
        _PRESERVE,
        _rows("id", "d = date_of(now())", tail=_QUALIFY),
    ),
    "qualify_where_nullable": (
        "nullable",
        _PRESERVE,
        _rows("id", f"p = {_L}", head="    where id > 1\n", tail=_QUALIFY),
    ),
    "qualify_selected_window": (
        "rows",
        _PRESERVE,
        _rows(
            "id",
            "r = row_number() window(order by id)",
            "t = now()",
            tail="    qualify r <= 2\n",
        ),
    ),
    "exists_where": (
        "labelled",
        _PRESERVE,
        _beside(
            _RECENT, "id", "a = " + _LL, "t = now()", head="    where exists recent\n"
        ),
    ),
    "scalar_where": (
        "labelled",
        _PRESERVE,
        _beside(
            _CAPTURE, "id", "a = " + _LL, head='    where scalar matched.label == "x"\n'
        ),
    ),
    "in_where": (
        "labelled",
        _PRESERVE,
        _beside(_IDS, "id", "a = " + _LL, head="    where id in ids\n"),
    ),
    "any_where": (
        "labelled",
        _PRESERVE,
        _beside(
            "", "id", "a = " + _LL, head="    where any(r.id == lhs.id for r in rhs)\n"
        ),
    ),
    "exists_select": (
        "labelled",
        _PRESERVE,
        _beside(_RECENT, "id", "e = exists recent", "a = " + _LL),
    ),
    "in_select": (
        "labelled",
        _PRESERVE,
        _beside(_IDS, "id", "i = id in ids", "a = " + _LL),
    ),
    "any_select": (
        "labelled",
        _PRESERVE,
        _beside("", "id", "y = any(r.id == lhs.id for r in rhs)", "a = " + _LL),
    ),
    "scalar_read_without_capture": (
        "labelled",
        _PRESERVE,
        _beside(_ONE, "id", "m = scalar one.label", "a = " + _LL),
    ),
    "capture_beside_where": (
        "labelled",
        _PRESERVE,
        _beside(_CAPTURE, *_CAPTURE_READS, head="    where id > 1\n"),
    ),
    "capture_beside_row_let": (
        "labelled",
        _PRESERVE,
        _beside(
            _CAPTURE,
            "id",
            "m = scalar matched.label",
            'a = lpad(t, 5, "0")',
            head="    let t = label\n",
        ),
    ),
    "capture_read_inside_an_item": (
        "labelled",
        _PRESERVE,
        _beside(
            _CAPTURE, "id", 'm = coalesce(scalar matched.label, "z")', "a = " + _LL
        ),
    ),
    "capture_reads_no_captured_field": (
        "labelled",
        _PRESERVE,
        _beside(
            _capturing("from rhs", "select:", "    id", "    label"),
            *_CAPTURE_READS,
            "t0 = now()",
        ),
    ),
    "capture_reads_an_upstream": (
        "labelled",
        _PRESERVE,
        _beside(
            _capturing(
                "from base", "where base.id == lhs.id", "select:", "    id", "    label"
            ),
            *_CAPTURE_READS,
            "t0 = now()",
            before=_UPSTREAM + "\n",
        ),
    ),
    "capture_reads_a_relation_let": (
        "labelled",
        _PRESERVE,
        _beside(
            "    let base:\n        from rhs\n        select:\n            id\n            label\n"
            + _capturing(
                "from base", "where base.id == lhs.id", "select:", "    id", "    label"
            ),
            *_CAPTURE_READS,
        ),
    ),
    "capture_reads_an_upstream_window": (
        "labelled",
        _PRESERVE,
        _beside(
            _capturing(*_READS_BASE),
            *_CAPTURE_READS,
            before=_UPSTREAM + "        r = row_number() window(order by id)\n\n",
        ),
    ),
    "capture_reads_an_upstream_qualify": (
        "labelled",
        _PRESERVE,
        _beside(
            _capturing(*_READS_BASE),
            *_CAPTURE_READS,
            "t0 = now()",
            before=_UPSTREAM + "    qualify row_number() window(order by id) <= 3\n\n",
        ),
    ),
    "capture_reads_an_upstream_distinct": (
        "labelled",
        _PRESERVE,
        _beside(
            _capturing(*_READS_BASE),
            *_CAPTURE_READS,
            before="table base:\n    from rhs\n    select distinct:\n        id\n        label\n\n",
        ),
    ),
    "capture_reads_an_upstream_limit": (
        "labelled",
        _PRESERVE,
        _beside(
            _capturing(*_READS_BASE),
            *_CAPTURE_READS,
            before=_UPSTREAM + "    order by id\n    limit 2\n\n",
        ),
    ),
    "capture_body_order_limit": (
        "labelled",
        _PRESERVE,
        _beside(
            _capturing(
                "from rhs",
                "where rhs.id == lhs.id",
                "select:",
                "    label",
                "order by id",
                "limit 1",
            ),
            *_CAPTURE_READS,
        ),
    ),
    "capture_body_limit_only": (
        "labelled",
        _PRESERVE,
        _beside(
            _capturing(
                "from rhs", "where rhs.id == lhs.id", "select:", "    label", "limit 1"
            ),
            *_CAPTURE_READS,
        ),
    ),
    "header_parameter_in_where": (
        "rows",
        _PRESERVE,
        _rows(
            "id",
            f"p = {_L}",
            head="    where id > low\n",
            entry="query result(low: Int):",
        ),
    ),
    "header_parameter_in_where_now": (
        "rows",
        _PRESERVE,
        _rows(
            "id",
            "t = now()",
            head="    where id > low\n",
            entry="query result(low: Int):",
        ),
    ),
    "header_parameter_unread": (
        "rows",
        _PRESERVE,
        _rows("id", f"p = {_L}", entry="query result(low: Int):"),
    ),
    "bind_safe_where": (
        "rows",
        _BIND_SAFE,
        _rows("id", f"p = {_L}", head="    where id > 2\n"),
    ),
    "bind_safe_select_literal": (
        "rows",
        _BIND_SAFE,
        _rows("id", f"p = {_L}", 'q = "x"'),
    ),
    "bind_safe_context": ("words", _BIND_SAFE, LPAD_NOW_PAIRS["s12_context"]),
    "bind_safe_capture_context": (
        "pair",
        _BIND_SAFE,
        LPAD_NOW_PAIRS["s12_capture_context"],
    ),
    "having_ungrouped": (
        "rows",
        _PRESERVE,
        _rows("id", f"p = {_L}", tail="    having:\n        id > 0\n"),
    ),
    "global_aggregate": (
        "rows",
        _PRESERVE,
        _rows("n = count(id)", 'p = lpad("ab", 5, "0")', "t = now()"),
    ),
    "global_aggregate_window": (
        "rows",
        _PRESERVE,
        _rows(
            "n = count(id)",
            "r = row_number() window(order by n)",
            'p = lpad("ab", 5, "0")',
        ),
    ),
    "grouped_window": (
        "rows",
        _PRESERVE,
        'table result:\n    from rows\n    group by text\n    select:\n        text\n        r = row_number() window(order by text)\n        p = lpad("ab", 5, "0")\n',
    ),
}


# Each typed variant reads its header over one Q1 meaning source
# (`ratio` is that source's Timestamp or UUID column).
TYPED_PARAMETER_BODIES = {
    "typed_timestamp": (
        "timestamp_meaning",
        """query result(since: Timestamp, day: Date, floor: Decimal(9, 2)):
    from rows
    where ratio >= since and date_of(ratio) == day and money >= floor
    select:
        id
""",
    ),
    "typed_uuid": (
        "uuid_meaning",
        """query result(key: UUID, unset: UUID | None):
    from rows
    where ratio == key and unset is None
    select:
        id
""",
    ),
}


def typed_parameter_fixture(target, variant):
    """A typed v2 template over the Q1 meaning source of ``variant``."""
    meaning, body = TYPED_PARAMETER_BODIES[variant]
    base = fixture(target, "L_emission_blocked", meaning)
    item = parameterized_fixture(target, body)
    contract = json.loads(item["contract"])
    contract["sources"] = json.loads(base["contract"])["sources"]
    return {
        "source": base["source"].split("query result:", 1)[0] + body,
        "contract": encoded(contract).decode(),
        "policy": item["policy"],
    }


def parameter_fixture(target, variant):
    """A v2 template over the native rows: two header parameters, read in WHERE
    and SELECT, and a deferred Int range check (`low + 1`); an S04r variant
    binds one position body over the published emission rows instead, and the
    `let_bind` variant reads them in a relation let and in the entry body."""
    if variant in TYPED_PARAMETER_BODIES:
        return typed_parameter_fixture(target, variant)
    if variant in PARAMETER_POSITION_VARIANTS:
        return parameterized_fixture(
            target, PARAMETER_POSITION_BODIES[PARAMETER_POSITION_VARIANTS[variant]]
        )
    base = native_fixture(target, variant)
    contract = json.loads(base["contract"])
    contract["environment"].append(
        {
            "key": "parameter_protocol",
            "scope": "statement",
            "value": "postgres_extended" if target == "postgres" else "mysql_prepared",
        }
    )
    header = base["source"].split("query result:", 1)[0]
    return {
        "source": header
        + (PARAMETER_LET_BODY if variant.startswith("let") else PARAMETER_BODY),
        "contract": encoded(contract).decode(),
        "policy": base["policy"],
    }


# Slice15. The chain's second JOIN reads the first JOIN unit as its left input, so
# the LEFT nulling must survive into the RIGHT match. The two UNION ALL forms place
# the same NULL-dropping filter over the union or inside each operand.
METAMORPHIC_BODIES = {
    "join_chain_accumulated": """query result:
    from rows
    let r = rows
    left join r on rows.id > r.id
    let last = rows
    right join last on r.id == last.id
    select:
        a = rows.id
        b = last.id
""",
    "union_filter_outer": """table a:
    from rows
    select:
        k = neighbor
table b:
    from rows
    select:
        k = id
table u:
    union all:
        from a
        from b
query result:
    from u
    where k > 10
    select:
        k
""",
    "union_filter_operands": """table a:
    from rows
    where neighbor > 10
    select:
        k = neighbor
table b:
    from rows
    where id > 10
    select:
        k = id
query result:
    union all:
        from a
        from b
""",
}


def metamorphic_fixture(target, variant):
    """The native table, or its one-column `phase66_rows` relative for the chain."""
    base = native_fixture(target, "preserve")
    contract = json.loads(base["contract"])
    header = base["source"].split("query result:", 1)[0]
    if variant == "join_chain_accumulated":
        source = contract["sources"][0]
        source["relation"]["name"] = "phase66_rows"
        source["fields"] = source["fields"][:1]
        source["fields"][0]["column"] = "id"
        header = (
            f'shape One:\n    id: Int\nsource rows: One = {target}.table("opaque")\n'
        )
    return {
        "source": header + METAMORPHIC_BODIES[variant],
        "contract": encoded(contract).decode(),
        "policy": "preserve_literals",
    }


FIXED_LABELS = (
    "id",
    "neighbor",
    "truth",
    "lie",
    "one",
    "real_one",
    "zero",
    "positive",
    "negative",
    "positive_zero",
    "negative_zero",
    "fraction",
    "big",
    "equal_a",
    "equal_b",
    "empty_text",
    "trailing_text",
    "unicode_text",
    "markers",
    "escaped",
)
FIXED_TAGS = (
    "Int",
    "Int",
    "Bool",
    "Bool",
    "Int",
    "Float",
    "Int",
    "Int",
    "Int",
    "Float",
    "Float",
    "Float",
    "Int",
    "Int",
    "Int",
    "Text",
    "Text",
    "Text",
    "Text",
    "Text",
)
FIXED_NAMED_LABELS = ("id", "neighbor", "literal", "again", "ratio", "zero", "added")
FIXED_NAMED_TAGS = ("Int", "Int", "Int", "Int", "Float", "Float", "Text")


def fixed_fixture(target, case, variant):
    base = native_fixture(
        target, "empty_preserve" if variant.startswith("empty") else "preserve"
    )
    contract = json.loads(base["contract"])
    bound = variant.endswith("bind")
    if bound:
        contract["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "postgres_extended"
                if target == "postgres"
                else "mysql_prepared",
            }
        )
    header = base["source"].split("query result:", 1)[0]
    if case == "R_fixed_direct":
        expressions = (
            "id",
            "neighbor",
            "True",
            "False",
            "1",
            "1.0",
            "0",
            "+2",
            "-2",
            "+0.0",
            "-0.0",
            "-1.5",
            "9007199254740993",
            "17",
            "17",
            json.dumps("", ensure_ascii=False),
            json.dumps("a  ", ensure_ascii=False),
            json.dumps("雪e\u0301😀", ensure_ascii=False),
            json.dumps("? %s $1", ensure_ascii=False),
            json.dumps("\"'\\\n", ensure_ascii=False),
        )
        kind = "table" if variant.startswith("table") else "query"
        source = header + f"{kind} result:\n    from rows\n    select:\n"
        source += "".join(
            f"        {label} = {expression}\n"
            for label, expression in zip(FIXED_LABELS, expressions, strict=True)
        )
    else:
        first = """table first:
    from rows
    select:
        id
        neighbor
        base = 17
        unused = True
        zero = -0.0
"""
        second = """table second:
    from first
    select:
        record_id = id
        neighbor
        renamed = base
        repeated = base
        ratio = 1.5
        zero
"""
        final = """query result:
    from second
    select:
        id = record_id
        neighbor
        literal = renamed
        again = repeated
        ratio
        zero
        added = "雪?%s $1"
"""
        source = header + first + second + final
        if variant.startswith("imported"):
            source = {
                "a.pietto": header + first + "export table first\n",
                "b.pietto": 'from "a.pietto" import table first as Public\nexport table Public\n',
                "main.pietto": 'from "b.pietto" import table Public as Alias\n'
                + second.replace("from first", "from Alias")
                + final,
            }
            contract["sources"][0]["selector"]["module"] = "a.pietto"
    return {
        "source": source,
        "contract": encoded(contract).decode(),
        "policy": "bind_safe_literals" if bound else "preserve_literals",
    }


# One shape over five modest fixed aggregation inputs. Every case below names the
# exact relation it reads, so one authored surface covers empty, all-null, fanout
# and membership inputs without multiplying declarations.
AGGREGATE_HEADER = """shape Agg:
    key: Int | None
    value: Int | None
    flag: Bool | None
    label: Text
    amount: Decimal(9, 2)
    ratio: Float
    rid: Int
    agg_row = unique(rid)
source agg: Agg = {target}.table("aggregate.locator.not.sql")
"""
AGGREGATE_KEYS_SOURCE = 'source keys: Agg = {target}.table("keys.locator.not.sql")\n'
AGGREGATE_COLUMNS = (
    ("key", "group key"),
    ("value", "value é"),
    ("flag", "flag value"),
    ("label", 'text `"é'),
    ("amount", "amount value"),
    ("ratio", "ratio value"),
    ("rid", "row id"),
)
AGGREGATE_RELATIONS = {
    "grouped": "phase66 agg é",
    "empty": "phase66 agg empty é",
    "trio": "phase66 agg trio é",
    "nulls": "phase66 agg nulls é",
    "keys": "phase66 agg keys é",
    "dupes": "phase66 agg dupes é",
    # Slice11 SET witnesses: C17 operands, a common-class multiplicity partner
    # and the membership left side.
    "sa": "phase66 set left é",
    "sb": "phase66 set right é",
    "sc": "phase66 set sextet é",
    "sl": "phase66 set outer é",
}
# Which fixed relation each variant's `agg` source reads. `keys` is always the
# four-occurrence left input when a case declares it.
AGGREGATE_INPUTS = {
    ("X_aggregate_global", "bag"): "trio",
    ("X_aggregate_global", "empty"): "empty",
    ("X_aggregate_global", "all_null"): "nulls",
    ("X_aggregate_global", "where_false"): "trio",
    ("X_aggregate_grouped", "empty"): "empty",
    ("Y_aggregate_constant", "empty"): "empty",
    ("Z_aggregate_membership", "semi_global"): "empty",
    ("Z_aggregate_membership", "anti_global"): "empty",
    ("Z_aggregate_membership", "semi_grouped"): "empty",
    ("Z_aggregate_membership", "anti_grouped"): "empty",
    ("Z_aggregate_membership", "filtered_global"): "empty",
}
GLOBAL_BODY = """query result:
    from agg
{filter}    select:
        c = count()
        cf = count(value)
        cd = count_distinct(value)
        lo = min(value)
        hi = max(value)
"""
# The determinant is the established LET column and only that column is grouped;
# MAX reads another LET column and keeps that value's own proven range.
AGGREGATE_COMPUTED = """query result:
    from agg
    let bucket = 1 if key > 1 else 0
    let weight = 2 if value > 15 else 1
    group by:
        bucket
    select:
        b = bucket
        total = count()
        top = max(weight)
"""
# S05j: the determinant reads both JOIN sides (and a literal); only the LET
# column it establishes is grouped, and COUNT(*) counts joined occurrences.
# MIN/MAX read the joined LET value `level`, which is the right side's rid.
AGGREGATE_COMPUTED_JOIN = """query result:
    from agg
    let r = agg
    inner join r on agg.key == r.key
    let later = agg.rid > r.rid or r.rid > 12
    let level = r.rid + agg.rid * 0
    group by:
        later
    select:
        b = later
        total = count()
        low = min(level)
        top = max(level)
"""
GROUPED_HIDDEN = """query result:
    from agg
    group by:
        key
    select:
        total = count()
        cf = count(value)
"""
AGGREGATE_BODIES = {
    ("X_aggregate_global", "bag"): GLOBAL_BODY.format(filter=""),
    ("X_aggregate_global", "empty"): GLOBAL_BODY.format(filter=""),
    ("X_aggregate_global", "all_null"): GLOBAL_BODY.format(filter=""),
    # A pre-input filter that keeps no row must not erase the one GLOBAL row.
    ("X_aggregate_global", "where_false"): GLOBAL_BODY.format(
        filter="    where key > 100\n"
    ),
    ("X_aggregate_grouped", "hidden"): GROUPED_HIDDEN,
    ("X_aggregate_grouped", "empty"): GROUPED_HIDDEN,
    ("X_aggregate_grouped", "visible"): """query result:
    from agg
    group by:
        key
        flag
    select:
        f = flag
        renamed = key
        again = key
        total = count()
""",
    ("Y_aggregate_constant", "empty"): """table marked:
    from agg
    select:
        pid = key
        marker = 1
query result:
    from marked
    group by:
        marker
    select:
        c0 = marker
        total = count()
""",
    ("Y_aggregate_constant", "grouped"): """table marked:
    from agg
    select:
        pid = key
        marker = 1
query result:
    from marked
    group by:
        marker
    select:
        c0 = marker
        total = count()
""",
    ("Y_aggregate_satisfying", "retained"): """query result:
    from agg
    group by:
        key
    select:
        k = key
        total = count()
        lo = min(value)
    having:
        total < 2 and lo > 5 and total >= 1
""",
    ("Y_aggregate_satisfying", "let_reference"): """query result:
    from agg
    let taken = value
    group by:
        key
    select:
        k = key
        total = count(taken)
    having:
        total > 0 and count(taken) < 2
""",
    ("Y_aggregate_satisfying", "before_input"): """query result:
    from agg
    where value > 5
    group by:
        key
    select:
        k = key
        total = count()
        lo = min(value)
""",
    ("Y_aggregate_domains", "bool_key"): """query result:
    from agg
    group by:
        flag
    select:
        f = flag
        total = count()
""",
    ("Y_aggregate_domains", "text_key"): """query result:
    from agg
    group by:
        label
    select:
        t = label
        total = count()
""",
    ("Y_aggregate_domains", "decimal_key"): """query result:
    from agg
    group by:
        amount
    select:
        m = amount
        total = count()
""",
    ("Y_aggregate_computed", "let_key"): AGGREGATE_COMPUTED,
    ("Y_aggregate_computed", "bind"): AGGREGATE_COMPUTED,
    ("Y_aggregate_computed", "join_key"): AGGREGATE_COMPUTED_JOIN,
    ("Z_aggregate_composition", "let_where"): """query result:
    from agg
    let taken = value
    where key > 0
    group by:
        key
    select:
        k = key
        total = count()
        cf = count(taken)
""",
    ("Z_aggregate_composition", "downstream_filter"): """table grouped:
    from agg
    group by:
        key
    select:
        k = key
        total = count()
query result:
    from grouped
    where total > 1
    select:
        a = k
        b = total
""",
    # D77.29 R09: constants and arithmetic over the aggregates of one query.
    ("Z_aggregate_composition", "computed"): """query result:
    from agg
    group by:
        key
    select:
        k = key
        level = 1
        missing = count() - count(value)
        spread = max(value) - min(value)
        largest = coalesce(max(value), 0)
        raised = max(value) + -(-3)
""",
    # A non-unique join key multiplies occurrences, so this count is the joined
    # occurrence count, never a unique base-entity count.
    ("Z_aggregate_joined", "inner_fanout"): """query result:
    from agg
    let r = agg
    inner join r on agg.key == r.key
    group by:
        agg.key
    select:
        k = agg.key
        total = count()
""",
    # A right-side field aggregate needs the retained unique-row grain, so this
    # LEFT joins on that unique key: an unmatched left occurrence still counts.
    ("Z_aggregate_joined", "left_nullable"): """query result:
    from keys
    let r = agg
    left join r on keys.rid == r.rid
    group by:
        keys.rid
    select:
        k = keys.rid
        total = count()
        cf = count(r.value)
""",
    ("Z_aggregate_transport", "outer_null"): """table grouped:
    from agg
    group by:
        key
    select:
        k = key
        total = count()
query result:
    from keys
    let r = grouped
    left join r on keys.key == r.k
    select:
        a = keys.key
        b = r.total
""",
    ("V_aggregate_blocked", "sum_direct"): """query result:
    from agg
    select:
        s = sum(value)
""",
    ("V_aggregate_blocked", "avg_direct"): """query result:
    from agg
    select:
        a = avg(value)
""",
    ("V_aggregate_blocked", "stddev_direct"): """query result:
    from agg
    select:
        d = stddev(value)
""",
    ("V_aggregate_blocked", "stddev_float"): """query result:
    from agg
    select:
        d = stddev(ratio)
""",
    ("V_aggregate_blocked", "spread_direct"): """query result:
    from agg
    select:
        v = variance(rid)
        pv = pvariance(rid)
        ps = pstdev(rid)
""",
    ("V_aggregate_blocked", "spread_float"): """query result:
    from agg
    select:
        v = variance(ratio)
        pv = pvariance(ratio)
        ps = pstdev(ratio)
""",
    ("V_aggregate_blocked", "sum_float"): """query result:
    from agg
    select:
        s = sum(ratio)
""",
    ("V_aggregate_blocked", "avg_float"): """query result:
    from agg
    select:
        a = avg(ratio)
""",
    ("V_aggregate_blocked", "postgres_carriers"): """query result:
    from agg
    select:
        n = count(label)
        d = count_distinct(label)
        f = count_distinct(flag)
        lo = min(amount)
        hi = max(ratio)
""",
    ("V_aggregate_blocked", "inline_arguments"): """query result:
    from agg
    select:
        s = sum(value * 2)
        c = count(value + 1)
        a = avg(value + 1)
""",
    ("V_aggregate_blocked", "count_distinct_tuple"): """query result:
    from agg
    select:
        lf = count_distinct(label, flag)
        ar = count_distinct(amount, ratio)
        kv = count_distinct(key, value)
        lr = count_distinct(label, amount, rid)
""",
    ("V_aggregate_blocked", "sum_hidden_right"): """table g:
    from agg
    select:
        total = sum(value)
query result:
    from keys
    let r = g
    where any(keys.key == r.total for r in r)
    select:
        a = keys.key
""",
    ("V_aggregate_blocked", "float_key"): """query result:
    from agg
    group by:
        ratio
    select:
        r = ratio
        total = count()
""",
    ("V_aggregate_blocked", "bool_domain_key"): """query result:
    from agg
    group by:
        flag
    select:
        f = flag
        total = count()
""",
    ("V_aggregate_blocked", "decimal_parameter_key"): """query result:
    from agg
    group by:
        amount
    select:
        m = amount
        total = count()
""",
}
AGGREGATE_NAMED = """table grouped:
    from agg
    group by:
        key
    select:
        k = key
        total = count()
"""
AGGREGATE_LEFTISH = """table leftish:
    from agg
    where key > 1
    select:
        lid = rid
"""
AGGREGATE_MEMBERSHIP = """query result:
    from keys
    let r = g
    where {negation}any(keys.key == r.{port} for r in r)
    select:
        a = keys.key
"""
AGGREGATE_LABELS = {
    ("X_aggregate_global", None): ("c", "cf", "cd", "lo", "hi"),
    ("X_aggregate_grouped", "hidden"): ("total", "cf"),
    ("X_aggregate_grouped", "empty"): ("total", "cf"),
    ("X_aggregate_grouped", "visible"): ("f", "renamed", "again", "total"),
    ("Y_aggregate_constant", None): ("c0", "total"),
    ("Y_aggregate_computed", None): ("b", "total", "top"),
    ("Y_aggregate_computed", "join_key"): ("b", "total", "low", "top"),
    ("Y_aggregate_satisfying", "retained"): ("k", "total", "lo"),
    ("Y_aggregate_satisfying", "bind"): ("k", "total", "lo"),
    ("Y_aggregate_satisfying", "before_input"): ("k", "total", "lo"),
    ("Y_aggregate_satisfying", "let_reference"): ("k", "total"),
    ("Y_aggregate_domains", "bool_key"): ("f", "total"),
    ("Y_aggregate_domains", "text_key"): ("t", "total"),
    ("Y_aggregate_domains", "decimal_key"): ("m", "total"),
    ("Z_aggregate_composition", "named"): ("a", "b"),
    ("Z_aggregate_composition", "imported"): ("a", "b"),
    ("Z_aggregate_composition", "let_where"): ("k", "total", "cf"),
    ("Z_aggregate_composition", "downstream_filter"): ("a", "b"),
    ("Z_aggregate_composition", "source_keys"): ("i", "t", "total"),
    ("Z_aggregate_composition", "computed"): (
        "k",
        "level",
        "missing",
        "spread",
        "largest",
        "raised",
    ),
    ("Z_aggregate_joined", "inner_fanout"): ("k", "total"),
    ("Z_aggregate_joined", "left_nullable"): ("k", "total", "cf"),
    ("Z_aggregate_joined", "right_accumulated"): ("k", "total"),
    ("Z_aggregate_joined", "full_restricted"): ("k", "total"),
    ("Z_aggregate_membership", None): ("a",),
    ("Z_aggregate_transport", None): ("a", "b"),
    ("V_aggregate_blocked", "avg_direct"): ("a",),
    ("V_aggregate_blocked", "stddev_direct"): ("d",),
    ("V_aggregate_blocked", "stddev_float"): ("d",),
    ("V_aggregate_blocked", "spread_direct"): ("v", "pv", "ps"),
    ("V_aggregate_blocked", "spread_float"): ("v", "pv", "ps"),
    ("V_aggregate_blocked", "sum_float"): ("s",),
    ("V_aggregate_blocked", "avg_float"): ("a",),
    ("V_aggregate_blocked", "postgres_carriers"): ("n", "d", "f", "lo", "hi"),
    ("V_aggregate_blocked", "inline_arguments"): ("s", "c", "a"),
    ("V_aggregate_blocked", "count_distinct_tuple"): ("lf", "ar", "kv", "lr"),
    ("V_aggregate_blocked", "sum_direct"): ("s",),
    ("V_aggregate_blocked", "sum_hidden_right"): ("a",),
}
AGGREGATE_LOGICAL = {
    ("X_aggregate_global", None): ("Int",) * 5,
    ("X_aggregate_grouped", "hidden"): ("Int", "Int"),
    ("X_aggregate_grouped", "empty"): ("Int", "Int"),
    ("X_aggregate_grouped", "visible"): ("Bool", "Int", "Int", "Int"),
    ("Y_aggregate_constant", None): ("Int", "Int"),
    ("Y_aggregate_computed", None): ("Int", "Int", "Int"),
    ("Y_aggregate_computed", "join_key"): ("Bool", "Int", "Int", "Int"),
    ("Y_aggregate_satisfying", "retained"): ("Int", "Int", "Int"),
    ("Y_aggregate_satisfying", "bind"): ("Int", "Int", "Int"),
    ("Y_aggregate_satisfying", "before_input"): ("Int", "Int", "Int"),
    ("Y_aggregate_satisfying", "let_reference"): ("Int", "Int"),
    ("Y_aggregate_domains", "bool_key"): ("Bool", "Int"),
    ("Y_aggregate_domains", "text_key"): ("Text", "Int"),
    ("Y_aggregate_domains", "decimal_key"): ("Decimal", "Int"),
    ("Z_aggregate_composition", "named"): ("Int", "Int"),
    ("Z_aggregate_composition", "imported"): ("Int", "Int"),
    ("Z_aggregate_composition", "let_where"): ("Int", "Int", "Int"),
    ("Z_aggregate_composition", "downstream_filter"): ("Int", "Int"),
    ("Z_aggregate_composition", "source_keys"): ("Int", "Text", "Int"),
    ("Z_aggregate_composition", "computed"): ("Int",) * 6,
    ("Z_aggregate_joined", "inner_fanout"): ("Int", "Int"),
    ("Z_aggregate_joined", "left_nullable"): ("Int", "Int", "Int"),
    ("Z_aggregate_joined", "right_accumulated"): ("Int", "Int"),
    ("Z_aggregate_joined", "full_restricted"): ("Int", "Int"),
    ("Z_aggregate_membership", None): ("Int",),
    ("Z_aggregate_transport", None): ("Int", "Int"),
    ("V_aggregate_blocked", "avg_direct"): ("Float",),
    ("V_aggregate_blocked", "stddev_direct"): ("Float",),
    ("V_aggregate_blocked", "stddev_float"): ("Float",),
    ("V_aggregate_blocked", "spread_direct"): ("Float",) * 3,
    ("V_aggregate_blocked", "spread_float"): ("Float",) * 3,
    ("V_aggregate_blocked", "sum_float"): ("Float",),
    ("V_aggregate_blocked", "avg_float"): ("Float",),
    ("V_aggregate_blocked", "postgres_carriers"): (
        "Int",
        "Int",
        "Int",
        "Decimal",
        "Float",
    ),
    ("V_aggregate_blocked", "inline_arguments"): ("Int", "Int", "Float"),
    ("V_aggregate_blocked", "count_distinct_tuple"): ("Int",) * 4,
    ("V_aggregate_blocked", "sum_direct"): ("Int",),
    ("V_aggregate_blocked", "sum_hidden_right"): ("Int",),
}


def aggregate_labels(table, case, variant):
    return table.get((case, variant)) or table[case, None]


def aggregate_source(target, case, variant):
    """The authored module text of one aggregate case, as one string or module map."""
    if case == "Y_aggregate_satisfying" and variant == "bind":
        return AGGREGATE_BODIES["Y_aggregate_satisfying", "retained"]
    if case == "Z_aggregate_membership":
        if variant == "satisfying_right":
            producer = (
                AGGREGATE_NAMED.replace("table grouped:", "table g:")
                + "    having:\n        total < 2\n"
            )
            return producer + AGGREGATE_MEMBERSHIP.format(negation="", port="k")
        if variant == "filtered_global":
            return (
                "table g:\n    from agg\n    select:\n        total = count()\n"
                "table f:\n    from g\n    where total > 0\n"
                "    select:\n        t = total\n"
                + AGGREGATE_MEMBERSHIP.format(negation="", port="t").replace(
                    "let r = g", "let r = f"
                )
            )
        if variant.endswith("global"):
            producer = "table g:\n    from agg\n    select:\n        total = count()\n"
            port = "total"
        else:
            producer = AGGREGATE_NAMED.replace("table grouped:", "table g:")
            port = "k"
        negation = "" if variant.startswith("semi") else "not "
        return producer + AGGREGATE_MEMBERSHIP.format(negation=negation, port=port)
    if case == "Z_aggregate_joined" and variant in {
        "right_accumulated",
        "full_restricted",
    }:
        kind = "right" if variant == "right_accumulated" else "full"
        return (
            AGGREGATE_LEFTISH
            + f"""query result:
    from leftish
    let r = agg
    {kind} join r on leftish.lid == r.key
    group by:
        r.key
    select:
        k = r.key
        total = count()
"""
        )
    if case == "Z_aggregate_composition" and variant in {"named", "imported"}:
        consumer = """query result:
    from grouped
    select:
        a = k
        b = total
"""
        if variant == "named":
            return AGGREGATE_NAMED + consumer
        return {
            "a.pietto": "{header}" + AGGREGATE_NAMED + "export table grouped\n",
            "b.pietto": 'from "a.pietto" import table grouped as Public\n'
            "export table Public\n",
            "main.pietto": 'from "b.pietto" import table Public as Alias\n'
            + consumer.replace("from grouped", "from Alias"),
        }
    return AGGREGATE_BODIES[case, variant]


def mysql_analytics(variant):
    """Source, contract and projected results for one MySQL aggregate test."""
    contract = json.loads(fixture("mysql")["contract"])
    contract["environment"].append(
        dict(key="identifier_case", scope="statement", value="lower_case_table_names=0")
    )
    flag, text = contract["sources"][0]["fields"][1:3]
    flag["column"], text["column"] = "flag", "text"
    del flag["ordinal"], text["ordinal"]
    fields = [
        _int_field(
            "mysql",
            "id",
            "id",
            nullable=False,
            low=-(1 << 31),
            high=(1 << 31) - 1,
            width=32,
        ),
        _int_field(
            "mysql", "qty", "qty", nullable=True, low=-32768, high=32767, width=16
        ),
        flag,
        text,
    ]
    contract["sources"] = [_declared_source("mysql", "rows", "analytics", fields)]
    header = """shape Row:
    id: Int
    qty: Int | None
    flag: Bool | None
    text: Text
source rows: Row = mysql.table("phase66.analytics")
query result:
    from rows
"""
    if variant.endswith("_bound") or variant.startswith(("wide_", "spread_")):
        contract["environment"].append(
            dict(key="parameter_protocol", scope="statement", value="mysql_prepared")
        )
    if variant == "full_bound":
        header = header.removesuffix("    from rows\n")
        body = """    let other:
        from rows
        where id > 1 and id < 6
        select id, qty
    from rows
    full join other on other.qty == rows.qty
    select a = rows.id, b = other.id
"""
    elif variant == "frame_bound":
        body = """    let prior = window(order by id rows between 1 preceding and 1 preceding)
    where id > 0 and id < 6
    select:
        id
        total = sum(qty) window prior
        mean = avg(qty) window prior
        running = sum(id) window(order by id)
    order by id
"""
    elif variant.startswith(("wide_", "spread_", "numeric_")):
        ratio = json.loads(fixture("mysql")["contract"])["sources"][0]["fields"][4]
        ratio.update(ordinal=3, column="ratio")
        ratio["representation"]["nullable"] = True
        fields = [
            fields[0],
            _int_field(
                "mysql",
                "g",
                "g",
                nullable=False,
                low=-(1 << 31),
                high=(1 << 31) - 1,
                width=32,
            ),
            _int_field(
                "mysql",
                "amount",
                "amount",
                nullable=True,
                low=-(1 << 63),
                high=(1 << 63) - 1,
            ),
            ratio,
        ]
        contract["sources"] = [_declared_source("mysql", "rows", "measures", fields)]
        header = """shape Row:
    id: Int
    g: Int
    amount: Int | None
    ratio: Float | None
source rows: Row = mysql.table("phase66.measures")
query result:
    from rows
"""
        condition = {
            "wide_limits": "g < 3",
            "wide_high": "g == 3",
            "wide_low": "g == 4",
            "spread_grouped": "g < 3",
            "spread_overflow": "g == 3",
            "numeric_distinct": "g == 5",
            "numeric_count": "g == 5",
            "numeric_frame_bound": "g < 3",
            "numeric_signed": "g == 1 or g == 2",
            "numeric_signed_bound": "g == 1 or g == 2",
            "numeric_sums_bound": "g == 1 or g == 2",
            "numeric_abs_overflow": "id == 1",
            "numeric_key_overflow": "id == 2",
            "numeric_sum_overflow": "g == 3",
            "numeric_negated_overflow": "g == 3",
        }[variant]
        body = f"    where {condition}\n"
        if variant == "numeric_distinct":
            body += "    select distinct ratio\n"
        elif variant == "numeric_count":
            body += "    select n = count_distinct(ratio)\n"
        elif variant == "numeric_frame_bound":
            body += """    select:
        id
        n = count(ratio) window(partition by g)
        least = min(ratio) window(partition by g)
        greatest = max(ratio) window(partition by g)
    order by id
"""
        elif variant in {"numeric_signed", "numeric_signed_bound"}:
            body += """    select:
        id
        plus = amount + 1
        minus = amount - 1
        product = amount * 2
        residue = amount % 3
        magnitude = abs(amount)
        negative = -amount
        position = row_number() window(partition by id order by amount + 1)
    order by id
"""
        elif variant == "numeric_sums_bound":
            body += """    group by g
    select g, shifted = sum(amount - g), combined = sum(id + g)
    order by g
"""
        elif variant == "numeric_abs_overflow":
            body += "    select bad = abs(amount)\n"
        elif variant == "numeric_key_overflow":
            body += "    select bad = row_number() window(order by amount + 1)\n"
        elif variant == "numeric_sum_overflow":
            body += "    select bad = sum(amount + id)\n"
        elif variant == "numeric_negated_overflow":
            # MySQL would type `-(-2)` as DECIMAL, which does not overflow at 2**63 - 1.
            body += "    select bad = amount * -(-2) - amount\n"
        elif variant.startswith("wide_"):
            body += """    select:
        id
        total = sum(amount) window(partition by g)
        mean = avg(amount) window(partition by g)
        per_id = sum(amount) window(partition by id)
    order by id
"""
        else:
            body += """    group by g
    select:
        g
        sample = variance(ratio)
        population = pvariance(ratio)
        deviation = stddev(ratio)
        pop_deviation = pstdev(ratio)
    order by g
"""
    elif variant in ("strings", "strings_bound"):
        body = """    select:
        id
        joined = concat(text, "雪é", text)
        padded = lpad(text, 2, "雪")
        missing = concat(text, None)
        ordered = flag < True
        same = same_value(flag, flag)
    order by id
"""
    elif variant == "navigation":
        fallback = "\u96ea" * 22
        body = f"""    select:
        id
        prev = lag(text, 1, "{fallback}") window(order by id)
        following = lead(text, 1, "a'b") window(order by id)
    order by id
"""
    elif variant == "computed":
        body = """    select:
        id
        number = coalesce(qty, qty)
        truth = coalesce(flag, flag)
        either = flag if id > 2 else None
    order by id
"""
    elif variant == "computed_bound":
        # A bound text has no width, so MySQL holds the DISTINCT rows as TEXT.
        body = """    let label = text if id > 2 else "\u96ea"
    where not (id > 5)
    select distinct:
        label
        number = nullif(qty, 4)
        truth = nullif(flag, False)
"""
    elif variant == "narrow_remainder":
        body = """    select distinct:
        direct = qty % qty
        nested = (qty + qty - qty) % (qty + qty)
        missing = qty % (qty - qty)
"""
    elif variant == "window":
        body = """    let prior = window(order by id rows between 1 preceding and 1 preceding)
    select:
        id
        n = count() window prior
        present = count(qty) window prior
        least_qty = min(qty) window prior
        last_id = max(id) window prior
    order by id
"""
    else:
        body = (
            ("    where id < 0\n" if variant == "empty" else "")
            + """    select:
        n = sum(1 for r in group if r.flag)
        passed = any(r.flag for r in group)
        unanimous = all(r.flag for r in group)
        pairs = count_distinct(text, flag)
"""
        )
    return header + body, contract


def mysql_decimal_sum(precision, scale, *, nullable=True, relation="amounts"):
    contract = json.loads(fixture("mysql")["contract"])
    contract["environment"].append(
        dict(key="identifier_case", scope="statement", value="lower_case_table_names=0")
    )
    source = contract["sources"][0]
    source["relation"]["name"] = relation
    key, amount = source["fields"][0], source["fields"][3]
    key["column"] = "id"
    key["representation"]["domain"].update(min=str(-(1 << 63)), max=str((1 << 63) - 1))
    amount.update(ordinal=1, column="money")
    amount["representation"]["nullable"] = nullable
    for part in ("storage", "domain"):
        amount["representation"][part].update(precision=precision, scale=scale)
    source["fields"] = [key, amount]
    return (
        f"""shape Row:
    id: Int
    money: Decimal({precision}, {scale}){" | None" if nullable else ""}
    pk = unique(id)
source rows: Row = mysql.table("amounts")
query result:
    from rows
    select total = sum(money)
""",
        contract,
    )


def mysql_arithmetic(policy: str):
    source, contract = mysql_decimal_sum(9, 2, relation="arithmetic")
    fields = contract["sources"][0]["fields"]
    rate = deepcopy(fields[1])
    rate.update(ordinal=2, name="rate", column="rate")
    for part in ("storage", "domain"):
        rate["representation"][part].update(precision=7, scale=3)
    fields.append(rate)
    if policy == "bind_safe_literals":
        contract["environment"].append(
            dict(key="parameter_protocol", scope="statement", value="mysql_prepared")
        )
    source = source.replace("    pk =", "    rate: Decimal(7, 3) | None\n    pk =")
    body = """    select:
        id
        plus = money + rate
        minus = rate - money
        extended = money * id
        adjusted = id + money
        credit = -money
        debit = +money
        twice = money * 2
        more = 1 + money
    order by id
"""
    return source.replace("    select total = sum(money)\n", body), contract


def mysql_equality(variant: str):
    """An equality of a Decimal(12, 0) and a Decimal(12, 2) that MySQL reads by a hash join."""
    form, _, stored = variant.partition("_")
    source, contract = mysql_decimal_sum(12, 2, relation="equality_" + stored)
    fields = contract["sources"][0]["fields"]
    whole = deepcopy(fields[1])
    whole.update(ordinal=2, name="whole", column="whole")
    for part in ("storage", "domain"):
        whole["representation"][part].update(scale=0)
    fields.append(whole)
    source = source.replace("    pk =", "    whole: Decimal(12, 0) | None\n    pk =")
    body = {
        "join": """    from rows
    let other = rows
    inner join other on rows.whole == other.money
    select:
        id = rows.id
        partner = other.id
    order by rows.id
""",
        "in": """    let other:
        from rows
        select money
    from rows
    where whole in other
    select:
        id
        partner = id
    order by id
""",
    }[form]
    head = source.partition("    from rows\n")[0]
    return head + body, contract


def mysql_rounding(policy: str):
    source, contract = mysql_decimal_sum(9, 2, relation="rounding")
    ratio = json.loads(fixture("mysql")["contract"])["sources"][0]["fields"][4]
    ratio.update(ordinal=2, column="ratio")
    ratio["representation"]["nullable"] = True
    contract["sources"][0]["fields"].append(ratio)
    if policy == "bind_safe_literals":
        contract["environment"].append(
            dict(key="parameter_protocol", scope="statement", value="mysql_prepared")
        )
    source = source.replace("    pk =", "    ratio: Float | None\n    pk =")
    body = """    select:
        id
        units = round(money)
        tenths = round(money, 1)
        tens = round(money, -1)
        cents = round(money, 30)
        nearest = round(ratio)
        lower_tie = round(-2.5)
        upper_tie = round(+3.5)
    order by id
"""
    return source.replace("    select total = sum(money)\n", body), contract


def _aggregate_representations(target):
    integer = {
        "storage": {"kind": "pg_int8" if target == "postgres" else "my_bigint"},
        "nullable": True,
        "domain": {
            "kind": "int_range",
            "min": "-9007199254740993",
            "max": "9007199254740993",
        },
    }
    return (
        deepcopy(integer),
        deepcopy(integer),
        {
            "storage": {"kind": "pg_bool" if target == "postgres" else "my_bool01"},
            "nullable": True,
            "domain": {"kind": "bool01"},
        },
        {
            "storage": {"kind": "pg_text"}
            if target == "postgres"
            else {"kind": "my_varchar", "length": 64},
            "nullable": False,
            "domain": {
                "kind": "text",
                "max_characters": 64,
                "encoding": "UTF8" if target == "postgres" else "utf8mb4",
                "collation": "C" if target == "postgres" else "utf8mb4_0900_bin",
                "padding": "NO PAD",
            },
        },
        {
            "storage": {
                "kind": "pg_numeric" if target == "postgres" else "my_decimal",
                "precision": 9,
                "scale": 2,
            },
            "nullable": False,
            "domain": {"kind": "decimal", "precision": 9, "scale": 2},
        },
        {
            "storage": {"kind": "pg_float8" if target == "postgres" else "my_double"},
            "nullable": False,
            "domain": {"kind": "finite_float", "format": "binary64"},
        },
        {
            "storage": {"kind": "pg_int8" if target == "postgres" else "my_bigint"},
            "nullable": False,
            "domain": {
                "kind": "int_range",
                "min": "-9007199254740993",
                "max": "9007199254740993",
            },
        },
    )


def _aggregate_descriptor(target, name, relation):
    return {
        "selector": {"module": "main.pietto", "kind": "source", "name": name},
        "relation": {
            "namespace": "public" if target == "postgres" else "phase66",
            "name": relation,
        },
        "scan": "relation_rows",
        "fields": [
            {
                "ordinal": i,
                "name": field,
                "column": column,
                "representation": representation,
            }
            for i, ((field, column), representation) in enumerate(
                zip(
                    AGGREGATE_COLUMNS,
                    _aggregate_representations(target),
                    strict=True,
                )
            )
        ],
        "premises": [
            {"key": key, "scope": "source", "value": True}
            for key in ("row_domain_matches", "read_only_object")
        ],
    }


def aggregate_fixture(target, case, variant):
    """One aggregation case over the fixed inputs, with its own exact contract."""
    if (case, variant) == ("Z_aggregate_composition", "source_keys"):
        base = fixture(target)
        base_source = base["source"]
        assert type(base_source) is str
        contract = json.loads(base["contract"])
        contract["environment"].append(
            {
                "key": "identifier_case",
                "scope": "statement",
                "value": "quoted_exact"
                if target == "postgres"
                else "lower_case_table_names=0",
            }
        )
        source = base_source.split("query result:", 1)[0].split("table result:", 1)[0]
        source += """query result:
    from rows
    group by:
        id
        text
    select:
        i = id
        t = text
        total = count()
"""
        return {
            "source": source,
            "contract": encoded(contract).decode(),
            "policy": "preserve_literals",
        }
    keyed = (
        case in {"Z_aggregate_membership", "Z_aggregate_transport"}
        or (
            case,
            variant,
        )
        == ("Z_aggregate_joined", "left_nullable")
        or (
            case,
            variant,
        )
        == ("V_aggregate_blocked", "sum_hidden_right")
    )
    relation = AGGREGATE_RELATIONS[AGGREGATE_INPUTS.get((case, variant), "grouped")]
    header = AGGREGATE_HEADER.format(target=target)
    if keyed:
        header += AGGREGATE_KEYS_SOURCE.format(target=target)
    body = aggregate_source(target, case, variant)
    source: str | dict[str, str]
    if type(body) is dict:
        modules = {
            name: content.replace("{header}", header) for name, content in body.items()
        }
        modules["main.pietto"] = header + modules["main.pietto"]
        source = modules
    else:
        assert type(body) is str
        source = header + body
    contract = {
        "format": "pietto.emission-contract.v1",
        "target": {
            "family": target,
            "release": "18.6" if target == "postgres" else "8.4.12",
        },
        "sources": [_aggregate_descriptor(target, "agg", relation)],
        "environment": [
            {
                "key": "client_encoding",
                "scope": "statement",
                "value": "UTF8" if target == "postgres" else "utf8mb4",
            },
            {
                "key": "operator_environment",
                "scope": "statement",
                "value": "builtin_only",
            },
            {
                "key": "identifier_case",
                "scope": "statement",
                "value": "quoted_exact"
                if target == "postgres"
                else "lower_case_table_names=0",
            },
        ],
    }
    if keyed:
        contract["sources"].append(
            _aggregate_descriptor(target, "keys", AGGREGATE_RELATIONS["keys"])
        )
    if type(source) is dict:
        contract["sources"][0]["selector"]["module"] = "a.pietto"
    if variant == "bind":
        contract["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "postgres_extended"
                if target == "postgres"
                else "mysql_prepared",
            }
        )
    if variant == "bool_domain_key":
        contract["sources"][0]["fields"][2]["representation"]["domain"] = {
            "kind": "int_range",
            "min": "0",
            "max": "2",
        }
    elif variant == "decimal_parameter_key":
        contract["sources"][0]["fields"][4]["representation"]["storage"]["scale"] = 1
    return {
        "source": source,
        "contract": encoded(contract).decode(),
        "policy": "bind_safe_literals" if variant == "bind" else "preserve_literals",
    }


def chain_fixture(target, case, variant):
    base = fixture(target)
    base_source = base["source"]
    assert type(base_source) is str
    header = base_source.split("table result:", 1)[0]
    contract = json.loads(base["contract"])
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        }
    )
    text_label = (
        "intermediate_" + "x" * 280 if variant == "long_intermediate" else "TextValue"
    )
    first_kind = "query" if variant == "query_bag" else "table"
    first = f"""{first_kind} first:
    from rows
    select:
        {text_label} = text
        Key = id
        key = money
        FlagValue = flag
        AmountValue = money
        RatioValue = ratio
        omitted = text
"""
    second = f"""table second:
    from first
    select:
        amount2 = key
        txt2 = {text_label}
        id2 = Key
        flag2 = FlagValue
        ratio2 = RatioValue
        again = Key
"""
    final_kind = "table" if variant == "table_bag" else "query"
    final = f"""{final_kind} result:
    from second
    select:
        display_text = txt2
        record_id = id2
        active = flag2
        amount = amount2
        ratio = ratio2
        repeated = again
"""
    source: str | dict[str, str] = header + first + second + final
    description = contract["sources"][0]
    if variant == "empty":
        description["relation"]["name"] = "phase66 empty é"
    if case == "N_imported_chain" or variant == "two_facades":
        source = {
            "a.pietto": header + first + "export table first\n",
            "b.pietto": 'from "a.pietto" import table first as Public\nexport table Public\n',
            "main.pietto": 'from "b.pietto" import table Public as Alias\n'
            + second.replace("from first", "from Alias")
            + final,
        }
        description["selector"]["module"] = "a.pietto"
        if variant != "empty":
            description["relation"]["name"] = "p0"
        if variant == "two_facades":
            source["c.pietto"] = source["b.pietto"]
            source["main.pietto"] = """from "b.pietto" import table Public as Left
from "c.pietto" import table Public as Right
query result:
    union all:
        from Left
        from Right
"""
    elif case == "O_named_later":
        if variant == "self_join":
            source = (
                header
                + first
                + """query result:
    from first
    let r = first
    inner join r on first.Key == r.Key
    select:
        id = first.Key
"""
            )
        elif variant == "union_dag":
            chain_text = header + first
            previous = "first"
            for i in range(3):
                chain_text += f"table shared{i}:\n    union all:\n        from {previous}\n        from {previous}\n"
                previous = f"shared{i}"
            source = (
                chain_text
                + f"query result:\n    from {previous}\n    select:\n        Key\n"
            )
        elif variant == "order_ordinary":
            source = (
                header
                + first
                + """query result:
    from first
    select:
        Key
    order by:
        Key
"""
            )
        elif variant == "order_rebound":
            source = (
                header
                + """table upstream:
    from rows
    select:
        id
        w = row_number() window(order by id)
    qualify:
        row_number() window(order by id) <= 3 and w <= 2
query result:
    from upstream
    select:
        id
    order by:
        id
    limit 1
"""
            )
        elif variant == "order_completed":
            source = (
                header
                + f'source other: Row = {target}.table("other")\n'
                + """table upstream:
    from rows
    let r = other
    cross join r
    select:
        id = rows.id
query result:
    from upstream
    select:
        id
    order by:
        id
"""
            )
            other = deepcopy(description)
            other["selector"]["name"] = "other"
            contract["sources"].append(other)
        elif variant == "producer_filter":
            source = (
                header
                + first.replace("    select:", "    where id > 0\n    select:")
                + second
                + final
            )
    return {
        "source": source,
        "contract": encoded(contract).decode(),
        "policy": "bind_safe_literals"
        if variant == "query_bag"
        else "preserve_literals",
    }


def _as_let(name, declaration):
    """One `table`/`query` body, re-indented as a relation let of that name."""
    body = declaration.split(":\n", 1)[1]
    return f"    let {name}:\n" + "".join(
        "    " + line + "\n" for line in body.splitlines()
    )


def let_fixture(target, variant):
    """Relation lets over published sources and data, with independent oracles.

    `chain` is M_named_chain/query_bag with both producers as lets of `result`;
    `imported` is N_imported_chain/bag whose imported table reads its source
    only inside a let; `hidden_join` joins the published source with a let that
    alone reads a second source (the `p0` relation, which holds the same rows);
    `diamond_limit` reads one LIMIT let, declared last, from two filtering lets
    whose WHERE must stay outside that LIMIT.
    """
    if variant == "diamond_limit":
        item = join_fixture(target, "W_join_shapes", "inner")
        item["source"] = (
            item["source"].split("query result:", 1)[0]
            + """query result:
    let low:
        from top
        where id < 2
        select:
            a = id
    let high:
        from top
        where id > 0
        select:
            a = id
    let top:
        from rows
        select:
            id
        order by:
            id
        limit 3
    union all:
        from low
        from high
"""
        )
        return item
    if variant == "hidden_join":
        item = join_fixture(target, "W_join_shapes", "inner")
        contract = json.loads(item["contract"])
        other = deepcopy(contract["sources"][0])
        other["selector"]["name"] = "other"
        other["relation"]["name"] = "p0"
        contract["sources"].append(other)
        header = item["source"].split("query result:", 1)[0]
        source = (
            header
            + f'source other: Row = {target}.table("other")\n'
            + """query result:
    let picked:
        from other
        select:
            id
    from rows
    let r = picked
    inner join r on rows.id == r.id
    select:
        a = rows.id
"""
        )
        return {
            "source": source,
            "contract": encoded(contract).decode(),
            "policy": item["policy"],
        }
    if variant == "chain":
        item = chain_fixture(target, "M_named_chain", "query_bag")
        source = item["source"]
        head, rest = source.split("query first:", 1)
        first, rest = rest.split("table second:", 1)
        second, final = rest.split("query result:\n", 1)
        item["source"] = (
            head
            + "query result:\n"
            + _as_let("first", "first:" + first)
            + _as_let("second", "second:" + second)
            + final
        )
        return item
    item = chain_fixture(target, "N_imported_chain", "bag")
    modules = dict(item["source"])
    head, rest = modules["a.pietto"].split("table first:", 1)
    first, exported = rest.split("export ", 1)
    names = [
        line.strip().split(" = ")[0]
        for line in first.split("select:\n", 1)[1].splitlines()
    ]
    modules["a.pietto"] = (
        head
        + "table first:\n"
        + _as_let("staged", "staged:" + first)
        + "    from staged\n    select:\n"
        + "".join(f"        {name}\n" for name in names)
        + "export "
        + exported
    )
    item["source"] = modules
    return item


VALUES_BODIES = {
    "top": """query result:
    values(id: Int, label: Text | None, ratio: Float | None, flag: Bool | None):
        1, "a", 0.5, True
        1, "a", 0.5, True
        2, None, None, None
""",
    "rejected": """query result:
    values(id: Int):
        1 + 1
""",
    "let_join": """query result:
    let seed:
        values(rid: Int, label: Text | None):
            0, "z"
            1, None
            1, "y"
    from rows
    let s = seed
    inner join s on rows.id == s.rid
    select:
        a = rows.id
        b = s.label
""",
    "zero_left_join": """query result:
    let seed:
        values(rid: Int, n: Int | None)
    from rows
    let s = seed
    left join s on rows.id == s.rid
    select:
        a = rows.id
        b = s.n
""",
    # `seed` is read before it is written, by `picked`, and again as the JOIN
    # target; `spare` (the published empty table) is read only through `not
    # exists gone`; `hit` is true, false and NULL across the three rows, and
    # `kept` tests a 64-character Text against a zero-row Text column.
    "reads": """query result:
    let picked:
        from seed
        where label == "y"
        select:
            rid
    let gone:
        from spare
        select:
            id
    let seed:
        values(rid: Int, label: Text | None):
            0, "z"
            1, None
            1, "y"
    let labels:
        values(t: Text):
            "y"
    let nulls:
        values(k: Int | None):
            1
            None
    let none:
        values(t: Text | None)
    let top:
        values(n: Int):
            0
    from rows
    let s = seed
    inner join s on rows.id == s.rid
    where exists picked and not exists gone
    select:
        a = rows.id
        b = s.label
        hit = s.label in labels
        miss = rows.id not in nulls
        kept = rows.text not in none
        low = scalar top.n
""",
}
VALUES_LABELS = {
    "top": ("id", "label", "ratio", "flag"),
    "let_join": ("a", "b"),
    "zero_left_join": ("a", "b"),
    "reads": ("a", "b", "hit", "miss", "kept", "low"),
}


def mysql_values_only(variant):
    """A closed typed relation with no source declarations or bindings."""
    bodies = {
        "top": VALUES_BODIES["top"],
        "empty": """query result:
    values(id: Int, label: Text | None, ratio: Float | None, flag: Bool | None)
""",
        "nulls": """query result:
    values(id: Int | None, label: Text | None, ratio: Float | None, flag: Bool | None):
        None, None, None, None
""",
        "derived": """query result:
    let seed:
        values(id: Int, label: Text):
            -9223372036854775808, "左"
            0, "skip"
            9223372036854775807, "右"
    from seed
    where id != 0
    select id, label
    order by id
""",
    }
    contract = json.loads(parameterized_fixture("mysql", bodies[variant])["contract"])
    contract["sources"] = []
    return bodies[variant], contract


def values_fixture(target, variant):
    """Typed VALUES beside the published source, unused in `top`.

    `reads` also declares `spare` over the published empty table.
    """
    item = join_fixture(target, "W_join_shapes", "inner")
    header = item["source"].split("query result:", 1)[0]
    if variant != "reads":
        return {**item, "source": header + VALUES_BODIES[variant]}
    contract = json.loads(item["contract"])
    spare = deepcopy(contract["sources"][0])
    spare["selector"]["name"] = "spare"
    spare["relation"]["name"] = "phase66 empty é"
    contract["sources"].append(spare)
    spare_source = f'source spare: Row = {target}.table("opaque.spare.locator")\n'
    return {
        **item,
        "source": header + spare_source + VALUES_BODIES[variant],
        "contract": encoded(contract).decode(),
    }


def exists_fixture(target, variant):
    """M_named_chain/query_bag kept by `exists first and not exists none`.

    `first` is read again only through EXISTS and `none` keeps no row, so both
    reads are true, no new physical scan is added and the chain oracle states
    the kept rows independently.
    """
    _need(variant in ("kept", "correlated"), "unknown existence variant")
    item = chain_fixture(target, "M_named_chain", "query_bag")
    head, final = item["source"].split("query result:\n    from second\n", 1)
    if variant == "correlated":
        # Each `second` row has its own `first` row (same Key) and none with a
        # smaller Key equal to it, so both correlated reads keep every row.
        item["source"] = (
            head
            + "query result:\n    let same:\n        capture second\n"
            + "        from first\n        where first.Key == second.id2\n"
            + "        select:\n            Key\n"
            + "    let smaller:\n        capture second\n        from first\n"
            + "        where first.Key == second.id2 and first.Key < second.again\n"
            + "        select:\n            Key\n"
            + "    from second\n    where exists same and not exists smaller\n"
            + final
        )
        return item
    item["source"] = (
        head
        + "query none:\n    from first\n    where Key < Key\n"
        + "    select:\n        Key\n"
        + "query result:\n    from second\n"
        + "    where exists first and not exists none\n"
        + final
    )
    return item


def scalar_fixture(target, variant):
    """M_named_chain/query_bag kept by three scalar reads in WHERE.

    `low` is the one-row MIN of every id (0), `none` keeps no row so its read
    is NULL, and `counted` is the one-row COUNT of that empty input (0, not
    NULL, so it equals `low.k`); every chain row satisfies all four reads, no
    literal or new physical scan is added and the chain oracle states the kept
    rows independently.
    """
    _need(variant == "kept", "unknown scalar variant")
    item = chain_fixture(target, "M_named_chain", "query_bag")
    head, final = item["source"].split("query result:\n    from second\n", 1)
    item["source"] = (
        head
        + "query low:\n    from first\n    select:\n        k = min(Key)\n"
        + "query none:\n    from first\n    where Key < Key\n"
        + "    select:\n        Key\n"
        + "query counted:\n    from none\n    select:\n        n = count()\n"
        + "query result:\n    from second\n"
        + "    where id2 >= scalar low.k and scalar none.Key is None"
        + " and scalar counted.n == scalar low.k\n"
        + final
    )
    return item


# Single-column candidate relations over the flags of `first` (true, true,
# false, NULL): none, the two duplicated true flags, the NULL flag and all four.
MEMBERSHIP_CANDIDATES = """query flags:
    from first
    select:
        FlagValue
query none_flags:
    from flags
    where FlagValue and not FlagValue
    select:
        FlagValue
query true_flags:
    from flags
    where FlagValue
    select:
        FlagValue
query null_flags:
    from flags
    where FlagValue is None
    select:
        FlagValue
"""
MEMBERSHIP_RELATIONS = {
    "none": "none_flags",
    "true": "true_flags",
    "null": "null_flags",
    "all": "flags",
}
MEMBERSHIP_TRUTH_LABELS = tuple(
    f"{prefix}_{candidates}"
    for candidates in ("none", "true", "null", "all")
    for prefix in ("in", "out")
)


def membership_fixture(target, variant):
    """M_named_chain/query_bag read through closed `[not] in` relation reads.

    Every candidate relation reads `first`, so no physical scan is added.
    `select_truth` tests each flag against no, duplicated, NULL-only and all
    candidates; `where_limit` keeps the rows whose id is not the smallest id,
    held by a closed LIMIT 1 let that only a top-level CTE carries.
    """
    _need(variant in VARIANTS["L_relation_membership"], "unknown membership variant")
    item = chain_fixture(target, "M_named_chain", "query_bag")
    head, final = item["source"].split("query result:\n    from second\n", 1)
    if variant == "correlated":
        # Each `second` row has its own `first` rows (same Key, duplicates
        # included) and none with a smaller Key equal to it: `in` is true over
        # duplicated candidates and the scalar read of no row is NULL; every
        # row stays.
        item["source"] = (
            head
            + "query result:\n    let same:\n        capture second\n"
            + "        from first\n        where first.Key == second.id2\n"
            + "        select:\n            Key\n"
            + "    let smaller:\n        capture second\n        from first\n"
            + "        where first.Key == second.id2 and first.Key < second.again\n"
            + "        select:\n            Key\n"
            + "    from second\n    where id2 in same and scalar smaller.Key is None\n"
            + final
        )
        return item
    if variant == "select_truth":
        body = "query result:\n    from second\n    select:\n" + "".join(
            f"        {label} = flag2 {'in' if label.startswith('in_') else 'not in'}"
            f" {MEMBERSHIP_RELATIONS[label.split('_', 1)[1]]}\n"
            for label in MEMBERSHIP_TRUTH_LABELS
        )
        item["source"] = head + MEMBERSHIP_CANDIDATES + body
        return item
    item["source"] = (
        head
        + "query result:\n    let firsts:\n        from first\n"
        + "        select:\n            Key\n        order by:\n            Key\n"
        + "        limit 1\n    from second\n    where id2 not in firsts\n"
        + final
    )
    return item


COLLECT_HEADER = """shape Customer:
    id: Int
    name: Text
shape Order:
    id: Int
    customer_id: Int | None
    v: Int | None
    k: Int | None
    note: Text | None
    price: Decimal(9, 2) | None
    small: Int | None
shape Payment:
    id: Int
    customer_id: Int | None
source customers: Customer = {target}.table("customers")
source orders: Order = {target}.table("orders")
source payments: Payment = {target}.table("payments")
"""


def _captured_let(name, table, select, order, limit=None):
    """One let of `table` rows whose customer is the parent row."""
    lines = [
        f"    let {name}:",
        "        capture customers",
        f"        from {table}",
        f"        where {table}.customer_id == customers.id",
        "        select:",
        *(f"            {item}" for item in select),
        "        order by:",
        *(f"            {item}" for item in order),
    ]
    return "\n".join([*lines, *([f"        limit {limit}"] if limit else [])]) + "\n"


def _closed_let(name, select, order, *, limit=None, distinct=False, group=None):
    lines = [f"    let {name}:", "        from orders"]
    if group:
        lines += ["        group by:", f"            {group}"]
    lines += [
        "        select distinct:" if distinct else "        select:",
        *(f"            {item}" for item in select),
        "        order by:",
        *(f"            {item}" for item in order),
    ]
    return "\n".join([*lines, *([f"        limit {limit}"] if limit else [])]) + "\n"


def _collect_query(lets, fields, tail=""):
    return (
        "query result:\n"
        + "".join(lets)
        + "    from customers\n    select:\n        id\n"
        + "".join(f"        {field} = collect {field}\n" for field in fields)
        + tail
    )


COLLECT_BODIES = {
    "closed": _collect_query([_closed_let("bag", ["v"], ["v"])], ["bag"]),
    "captured": _collect_query(
        [_captured_let("kids", "orders", ["v"], ["v desc"])], ["kids"]
    ),
    "topk": _collect_query(
        [_captured_let("top", "orders", ["v"], ["v desc"], limit=2)], ["top"]
    ),
    "ties": _collect_query(
        [_closed_let("tied", ["id", "k"], ["k"], limit=3)], ["tied"]
    ),
    "hidden_nullable_key": _collect_query(
        [
            _closed_let("up", ["id"], ["k", "id"], limit=3),
            _closed_let("down", ["id"], ["k desc", "id"], limit=3),
        ],
        ["up", "down"],
    ),
    "siblings": _collect_query(
        [
            _captured_let("items", "orders", ["id"], ["id"]),
            _captured_let("paid", "payments", ["id"], ["id"]),
        ],
        ["items", "paid"],
    ),
    "distinct_let": _collect_query(
        [_closed_let("values", ["v"], ["v desc"], distinct=True)], ["values"]
    ),
    "grouped_let": _collect_query(
        [
            _closed_let(
                "totals",
                ["customer_id", "n = count()"],
                ["n desc", "customer_id"],
                group="customer_id",
            )
        ],
        ["totals"],
    ),
    "parent_order_limit": _collect_query(
        [_captured_let("kids", "orders", ["v"], ["v desc"])],
        ["kids"],
        "    order by:\n        customers.id desc\n    limit 2\n",
    ),
    "text_quoting": _collect_query(
        [_captured_let("notes", "orders", ["note"], ["id"])], ["notes"]
    ),
    "int4_child": _collect_query(
        [_captured_let("smalls", "orders", ["small"], ["id"])], ["smalls"]
    ),
    "decimal_child": _collect_query(
        [_captured_let("prices", "orders", ["price"], ["id"])], ["prices"]
    ),
}
# (name, column, logical) of every declared field, in declaration order.
COLLECT_SOURCES = {
    "customers": (("id", "Int", False), ("name", "Text", False)),
    "orders": (
        ("id", "Int", False),
        ("customer_id", "Int", True),
        ("v", "Int", True),
        ("k", "Int", True),
        ("note", "Text", True),
        ("price", "Decimal", True),
        ("small", "Int4", True),
    ),
    "payments": (("id", "Int", False), ("customer_id", "Int", True)),
}


def collect_relation(name):
    """The physical relation name of one Collect source."""
    return f"phase71 collect {name}"


def retained_collection_fixture(target, variant):
    """Self-contained input for the copied, isolated installed generator."""
    _need(variant in ("unnest", "outer"), "unknown retained collection variant")
    parent = f"""shape Row:
    id: Int
    other: Int | None
shape Order:
    id: Int
    customer_id: Int
    total: Int
    created_at: Int
source rows: Row = {target}.table("rows")
source orders: Order = {target}.table("orders")
query parent:
    let recent:
        from orders
        select:
            id
            total
        order by id
    let held:
        from rows
        select:
            id
        order by id
    from rows
    select:
        id
        nested = collect recent
        sibling = collect held
export (
    query parent,
)
"""
    header = (
        'from "parent.pietto" import (\n    query parent,\n)\nshape Tag:\n    id: Int\n    other: Int | None\n'
        + f'source tags: Tag = {target}.table("tags")\n'
    )
    body = (
        """query result:
    let p = parent
    from p
    let child = unnest(p.nested)
    cross join child
    inner join tags on child.id == tags.id
    select:
        parent_id = p.id
        child_id = child.id
        tag_id = tags.id
        retained = p.sibling
"""
        if variant == "unnest"
        else """query result:
    let p = parent
    from tags
    left join p on tags.id == p.id
    select:
        id = tags.id
        retained = p.sibling
"""
    )
    contract = json.loads(fixture(target)["contract"])
    contract["sources"] = [
        {
            "scan": "relation_rows",
            "selector": {"module": module, "kind": "source", "name": name},
            "relation": {
                "namespace": "public" if target == "postgres" else "phase66",
                "name": "phase71 retained " + name,
            },
            "fields": [
                {
                    "ordinal": i,
                    "name": field,
                    "column": field,
                    "representation": {
                        "storage": {
                            "kind": "pg_int8" if target == "postgres" else "my_bigint"
                        },
                        "nullable": nullable,
                        "domain": {
                            "kind": "int_range",
                            "min": str(-(2**63)),
                            "max": str(2**63 - 1),
                        },
                    },
                }
                for i, (field, nullable) in enumerate(fields)
            ],
            "premises": [
                {"key": key, "scope": "source", "value": True}
                for key in ("row_domain_matches", "read_only_object")
            ],
        }
        for module, name, fields in (
            ("parent.pietto", "rows", (("id", False), ("other", True))),
            (
                "parent.pietto",
                "orders",
                (
                    ("id", False),
                    ("customer_id", False),
                    ("total", False),
                    ("created_at", False),
                ),
            ),
            ("main.pietto", "tags", (("id", False), ("other", True))),
        )
    ]
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        }
    )
    return {
        "source": {"parent.pietto": parent, "main.pietto": header + body},
        "contract": encoded(contract).decode(),
        "policy": "preserve_literals",
    }


def collect_fixture(target, variant):
    """A parent `customers` row per output row and Collect reads of `orders`
    and `payments` rows. Every relation and column is declared exactly; only
    PostgreSQL admits a Collect read, so MySQL reports one refusal per read."""
    _need(variant in COLLECT_VARIANTS, "unknown collect variant")
    postgres = target == "postgres"
    text = {
        "storage": {"kind": "pg_text"}
        if postgres
        else {"kind": "my_varchar", "length": 64},
        "domain": {
            "kind": "text",
            "max_characters": 64,
            "encoding": "UTF8" if postgres else "utf8mb4",
            "collation": "C" if postgres else "utf8mb4_0900_bin",
            "padding": "NO PAD",
        },
    }

    def integer(bits):
        kinds = {64: ("pg_int8", "my_bigint"), 32: ("pg_int4", "my_int")}[bits]
        return {
            "storage": {"kind": kinds[0] if postgres else kinds[1]},
            "domain": {
                "kind": "int_range",
                "min": str(-(2 ** (bits - 1))),
                "max": str(2 ** (bits - 1) - 1),
            },
        }

    leaves = {
        "Int": integer(64),
        "Int4": integer(32),
        "Text": text,
        "Decimal": {
            "storage": {
                "kind": "pg_numeric" if postgres else "my_decimal",
                "precision": 9,
                "scale": 2,
            },
            "domain": {"kind": "decimal", "precision": 9, "scale": 2},
        },
    }
    contract = json.loads(fixture(target)["contract"])
    contract["sources"] = [
        {
            "selector": {"module": "main.pietto", "kind": "source", "name": name},
            "relation": {
                "namespace": "public" if postgres else "phase66",
                "name": collect_relation(name),
            },
            "scan": "relation_rows",
            "fields": [
                {
                    "ordinal": i,
                    "name": column,
                    "column": column,
                    "representation": {
                        "storage": leaves[leaf]["storage"],
                        "nullable": nullable,
                        "domain": leaves[leaf]["domain"],
                    },
                }
                for i, (column, leaf, nullable) in enumerate(fields)
            ],
            "premises": [
                {"key": key, "scope": "source", "value": True}
                for key in ("row_domain_matches", "read_only_object")
            ],
        }
        for name, fields in COLLECT_SOURCES.items()
    ]
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact" if postgres else "lower_case_table_names=0",
        }
    )
    return {
        "source": COLLECT_HEADER.format(target=target) + COLLECT_BODIES[variant],
        "contract": encoded(contract).decode(),
        "policy": "preserve_literals",
    }


SERIES_BODIES = {
    "ascending": """query result:
    from generate_series(1, 3, 1) as n
    select:
        n
""",
    "joined": """query result:
    from generate_series(0, 2, 1) as n
    let r = rows
    inner join r on n.n == r.id
    select:
        n = n.n
        id = r.id
""",
}


def series_fixture(target, variant):
    """A bounded series alone, or joined with the published relation."""
    item = join_fixture(target, "W_join_shapes", "inner")
    header = item["source"].split("query result:", 1)[0]
    return {**item, "source": header + SERIES_BODIES[variant]}


ROW_DIRECT_BODY = """    from rows
    let bumped = id + 1
    let doubled = bumped * 2
    where id > 0
    select:
        record_id = id
        next_id = bumped
        twice = doubled
        positive = id > 0
        both = id > 0 and flag
        missing = flag is None
        same_text = text == text
        ranged_text = "a" <= text <= "b"
"""
ROW_PRODUCER = """table first:
    from rows
    let bumped = id + 1
    where id > 0
    select:
        kept = id
        stepped = bumped
        flagged = flag
        label = text
"""
ROW_CONSUMER = """query result:
    from {producer}
    let doubled = stepped * 2
    select:
        record_id = kept
        next_id = stepped
        twice = doubled
        positive = kept > 0
        both = kept > 0 and flagged
        missing = flagged is None
        same_text = label == label
        ranged_text = "a" <= label <= "b"
"""
ROW_BLOCKED_BODY = {
    "float_arithmetic": "        total = ratio + ratio\n",
    "float_comparison": "        same = ratio == ratio\n",
    "bool_comparison": "        same = flag == flag\n",
    "int_overflow": "        big = id + 1\n",
    "unary_overflow": "        negated = -id\n",
    "modulo": "        rest = id % 2\n",
    "between": "        inside = 0 <= id <= 1\n",
}


WINDOW_CASES = frozenset(
    {
        "A_window_ranking",
        "A_window_distribution",
        "A_window_navigation",
        "A_window_frame",
        "A_window_groups",
        "A_window_named",
        "A_window_qualify",
        "V_window_blocked",
    }
)
# One authored body per admitted law. Peers are what separate row_number, rank
# and dense_rank, so the ranking witness orders by a duplicated key.
WINDOW_BODIES = {
    ("A_window_ranking", "peers"): """query result:
    from rows
    select:
        record_id = id
        numbered = row_number() window(order by id)
        ranked = rank() window(order by id)
        densely = dense_rank() window(order by id)
""",
    ("A_window_distribution", "spread"): """query result:
    from rows
    select:
        record_id = id
        fraction = percent_rank() window(partition by id order by id)
        cumulative = cume_dist() window(partition by id order by id)
        bucket = ntile(2) window(order by id)
""",
    ("A_window_navigation", "offsets"): """query result:
    from rows
    select:
        record_id = id
        previous = lag(id, 1, 0) window(order by id)
        upcoming = lead(id, 1) window(order by id)
""",
    ("A_window_frame", "rows"): """query result:
    from rows
    select:
        record_id = id
        earliest = first_value(id) window(order by id rows between 1 preceding and current row)
        latest = last_value(id) window(order by id rows between 1 preceding and current row)
""",
    ("A_window_frame", "range"): """query result:
    from rows
    select:
        record_id = id
        earliest = first_value(id) window(order by id range between 1 preceding and current row)
""",
    ("A_window_groups", "exclude"): """query result:
    from rows
    select:
        record_id = id
        peers = first_value(id) window(order by id groups between 1 preceding and current row exclude current row)
""",
    ("A_window_named", "shared"): """query result:
    from rows
    let ordered = window(order by id)
    select:
        record_id = id
        ranked = rank() window ordered
        densely = dense_rank() window ordered
""",
    ("A_window_qualify", "selected"): """query result:
    from rows
    select:
        record_id = id
        numbered = row_number() window(order by id)
    qualify:
        numbered <= 2
""",
    ("A_window_qualify", "hidden"): """query result:
    from rows
    select:
        record_id = id
    qualify:
        row_number() window(order by id) <= 2
""",
    ("V_window_blocked", "ignore_nulls"): """query result:
    from rows
    select:
        record_id = id
        earliest = first_value(id) ignore nulls window(order by id rows between unbounded preceding and current row)
""",
    ("V_window_blocked", "from_last"): """query result:
    from rows
    select:
        record_id = id
        second = nth_value(id, 2) from last window(order by id rows between unbounded preceding and current row)
""",
    ("V_window_blocked", "offset_range_keys"): """query result:
    from rows
    select:
        record_id = id
        earliest = first_value(id) window(order by id, flag range between 1 preceding and current row)
""",
}


def window_fixture(target, case, variant):
    """One admitted window body over the published emission source shape."""
    base = fixture(target)
    base_source = base["source"]
    assert type(base_source) is str
    header = base_source.split("table result:", 1)[0]
    contract = json.loads(base["contract"])
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        }
    )
    body = WINDOW_BODIES[case, variant]
    if case == "A_window_qualify":
        # G8: the same selected/hidden QUALIFY decides outer membership.
        # Both sources read only id from the unchanged four physical rows.
        contract["sources"][0]["fields"] = contract["sources"][0]["fields"][:1]
        header = (
            f'shape One:\n    id: Int\nsource rows: One = {target}.table("opaque")\n'
        )
        negation = "" if variant == "selected" else "not "
        body = body.replace("query result:", "table ranked:", 1) + (
            "query result:\n    from rows\n"
            "    let r = ranked\n"
            f"    where {negation}any(rows.id == r.record_id for r in r)\n"
            "    select:\n        record_id = rows.id\n"
        )
    if (case, variant) == ("A_window_frame", "range"):
        # Every old RANGE row/column remains; the extra column realizes an
        # anchored literal through a named producer and a window.
        contract["sources"][0]["fields"] = contract["sources"][0]["fields"][:1]
        contract["sources"][0]["relation"]["name"] = "phase66 safe int source"
        contract["sources"][0]["fields"][0]["representation"] = {
            "storage": {"kind": "pg_int4" if target == "postgres" else "my_int"},
            "nullable": False,
            "domain": {"kind": "int_range", "min": "0", "max": "5"},
        }
        header = (
            "shape One:\n    id: Int\n"
            f'source rows: One = {target}.table("opaque")\n'
            "table input:\n    from rows\n    select:\n        id\n        one = 1\n"
        )
        body = body.replace("from rows", "from input", 1) + (
            "        w = first_value(one) window(order by id)\n"
        )
    return {
        "source": header + body,
        "contract": encoded(contract).decode(),
        "policy": "preserve_literals",
    }


# Slice10 result boundaries over the published emission source. Every ORDER key
# is an input-scope value, a constant key is first established through LET, and
# the C13 witnesses author the same filter on both sides of a LIMIT boundary.
RESULT_BODIES = {
    ("O_result_distinct", "visible_int"): """query result:
    from rows
    select distinct:
        record_id = id
""",
    ("O_result_distinct", "null_duplicates"): """query result:
    from agg
    select distinct:
        v = value
""",
    ("O_result_distinct", "hidden_group"): """query result:
    from rows
    group by:
        id
    select distinct:
        total = count()
""",
    ("O_result_order", "ordinary_desc"): """query result:
    from rows
    select:
        record_id = id
    order by:
        id desc
""",
    ("O_result_order", "nullable_key"): """query result:
    from rows
    select:
        record_id = id
        active = flag
    order by:
        flag
        id
""",
    ("O_result_order", "constant_key"): """query result:
    from rows
    let one = 1
    select:
        record_id = id
    order by:
        one
        id desc
""",
    ("O_result_order", "helper_hidden"): """query result:
    from rows
    select:
        record_id = id
    order by:
        text
        id desc
""",
    ("O_result_limit", "positive"): """query result:
    from rows
    select:
        record_id = id
    order by:
        id
    limit 2
""",
    ("O_result_limit", "zero"): """query result:
    from rows
    select:
        record_id = id
    limit 0
""",
    ("O_result_limit", "inner_then_filter"): """table top:
    from rows
    select:
        rid = id
    order by:
        id
    limit 1
query result:
    from top
    where rid > 0
    select:
        rid
""",
    ("O_result_limit", "filter_then_limit"): """query result:
    from rows
    where id > 0
    select:
        rid = id
    order by:
        id
    limit 1
""",
    ("O_result_sharing", "order_limit_self_join"): """table top:
    from rows
    select:
        rid = id
    order by:
        id
    limit 2
query result:
    from top
    let r = top
    inner join r on top.rid == r.rid
    select:
        a = top.rid
        b = r.rid
""",
    ("O_result_window", "qualify_distinct"): """query result:
    from rows
    select distinct:
        record_id = id
    qualify:
        row_number() window(order by id) <= 4
""",
    ("O_result_window", "selected_order"): """query result:
    from rows
    select:
        record_id = id
        n = row_number() window(order by id)
    order by:
        n desc
    limit 2
""",
    ("O_result_window", "qualify_order_limit"): """query result:
    from rows
    select distinct:
        record_id = id
    qualify:
        row_number() window(order by id) <= 3
    order by:
        id desc
    limit 2
""",
    ("V_result_blocked", "hidden_strict_fd"): """query result:
    from rows
    select distinct:
        record_id = id
    order by:
        text
""",
    ("V_result_blocked", "float_distinct"): """query result:
    from rows
    select distinct:
        r = ratio
""",
    ("V_result_blocked", "order_expression"): """query result:
    from rows
    select:
        record_id = id
    order by:
        id + 1
""",
}
MEMBERSHIP_RIGHT = {
    "limit1": "table ranked:\n    from rows\n    select:\n        rid = id\n"
    "    order by:\n        id\n    limit 1\n",
    "limit0": "table ranked:\n    from rows\n    select:\n        rid = id\n"
    "    limit 0\n",
}


def membership_body(variant):
    kind, right = variant.split("_", 1)
    negation = "" if kind == "semi" else "not "
    return MEMBERSHIP_RIGHT[right] + (
        "query result:\n    from rows\n    let r = ranked\n"
        f"    where {negation}any(rows.id == r.rid for r in r)\n    select:\n"
        "        a = rows.id\n"
    )


def result_fixture(target, case, variant):
    """One Slice10 result-boundary body over the published sources."""
    if (case, variant) == ("O_result_distinct", "null_duplicates"):
        # The exact R18 witness: value = [1, 1, NULL, NULL] collapses to [1, NULL].
        contract = json.loads(
            aggregate_fixture(target, "X_aggregate_global", "bag")["contract"]
        )
        contract["sources"] = [
            _aggregate_descriptor(target, "agg", AGGREGATE_RELATIONS["dupes"])
        ]
        return {
            "source": AGGREGATE_HEADER.format(target=target)
            + RESULT_BODIES[case, variant],
            "contract": encoded(contract).decode(),
            "policy": "preserve_literals",
        }
    base = fixture(target)
    base_source = base["source"]
    assert type(base_source) is str
    header = base_source.split("table result:", 1)[0]
    if (case, variant) == ("V_result_blocked", "hidden_strict_fd"):
        # The visible key is unique, so the hidden Text key is STRICT-FD
        # determined: exactly the R20 pending requirement.
        header = header.replace(
            "shape Row:\n    id: Int\n",
            "shape Row:\n    id: Int\n    by_id = unique(id)\n",
        )
    contract = json.loads(base["contract"])
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        }
    )
    body = (
        membership_body(variant)
        if case == "O_result_membership"
        else RESULT_BODIES[case, variant]
    )
    return {
        "source": header + body,
        "contract": encoded(contract).decode(),
        "policy": "preserve_literals",
    }


# Slice11 SET witnesses. `agg` bodies read the fixed SET relations through the
# Agg shape; `rows` bodies read the published emission source. Every operand is
# a named producer, every SET owner is `query result`, and the C17 base pair is
# SA.key = [1, 1, NULL] against SB.key = [1, NULL, NULL].
SET_ONE = (
    "table {name}:\n    from sb\n    where key == 1\n    select:\n        k = key\n"
)
SET_KEYS = (
    "table a:\n    from sa\n    select:\n        k = key\n"
    "table b:\n    from sb\n    select:\n        k = key\n"
)
SET_ROWS_AB = (
    "table a:\n    from rows\n    select:\n        k = id\n"
    "table b:\n    from rows\n    where id > 0\n    select:\n        k = id\n"
)
# A NULL that MySQL reads as the 0 of the emission source's NOT NULL id, a table
# column, in a set that a query reads; MySQL does so when the nullable operand's
# first row is NULL, as both rows of nulls.key are.
SET_NULLABLE = (
    "table a:\n    from nulls\n    select:\n        k = key\n"
    "table b:\n    from rows\n    select:\n        k = id\n"
    "table s:\n    {operator} distinct:\n        from {left}\n        from {right}\n"
    "query result:\n    from s\n    select:\n        k\n"
)
SET_BODIES = {
    ("S_set_domains", "nullable_intersect"): (
        ("nulls", "rows"),
        SET_NULLABLE.format(operator="intersect", left="a", right="b"),
    ),
    ("S_set_domains", "nullable_except"): (
        ("nulls", "rows"),
        SET_NULLABLE.format(operator="except", left="b", right="a"),
    ),
    ("S_set_multiplicity", "intersect_all"): (
        ("dupes", "sc"),
        "table a:\n    from dupes\n    select:\n        v = value\n"
        "table b:\n    from sc\n    select:\n        v = key\n"
        "query result:\n    intersect all:\n        from a\n        from b\n",
    ),
    ("S_set_multiplicity", "intersect_distinct"): (
        ("dupes", "sc"),
        "table a:\n    from dupes\n    select:\n        v = value\n"
        "table b:\n    from sc\n    select:\n        v = key\n"
        "query result:\n    intersect distinct:\n        from a\n        from b\n",
    ),
    ("S_set_multiplicity", "empty_left"): (
        ("empty", "sa"),
        "table a:\n    from empty\n    select:\n        k = key\n"
        "table b:\n    from sa\n    select:\n        k = key\n"
        "query result:\n    except all:\n        from a\n        from b\n",
    ),
    ("S_set_multiplicity", "empty_right"): (
        ("empty", "sa"),
        "table a:\n    from empty\n    select:\n        k = key\n"
        "table b:\n    from sa\n    select:\n        k = key\n"
        "query result:\n    except all:\n        from b\n        from a\n",
    ),
    ("S_set_positions", "two_column_intersect_distinct"): (
        ("sa", "sb"),
        "table a:\n    from sa\n    select:\n        v = value\n        t = label\n"
        "table b:\n    from sb\n    select:\n        v = value\n        t = label\n"
        "query result:\n    intersect distinct:\n        from a\n        from b\n",
    ),
    ("S_set_positions", "two_column_except_all"): (
        ("sa", "sb"),
        "table a:\n    from sa\n    select:\n        v = value\n        t = label\n"
        "table b:\n    from sb\n    select:\n        v = value\n        t = label\n"
        "query result:\n    except all:\n        from a\n        from b\n",
    ),
    ("S_set_positions", "renamed_labels_union_all"): (
        ("sa", "sb"),
        "table a:\n    from sa\n    select:\n        k = key\n        t = label\n"
        "table b:\n    from sb\n    select:\n        n = key\n        s = label\n"
        "query result:\n    union all:\n        from a\n        from b\n",
    ),
    ("S_set_domains", "text_union_distinct"): (
        (),
        "table a:\n    from rows\n    select:\n        t = text\n"
        "query result:\n    union distinct:\n        from a\n        from a\n",
    ),
    ("S_set_domains", "decimal_intersect_all"): (
        (),
        "table a:\n    from rows\n    select:\n        m = money\n"
        "table b:\n    from rows\n    where id > 0\n    select:\n        m = money\n"
        "query result:\n    intersect all:\n        from a\n        from b\n",
    ),
    ("S_set_domains", "big_int_except_all"): (
        (),
        "table a:\n    from rows\n    select:\n        k = id\n"
        "table b:\n    from rows\n    where id > 1\n    select:\n        k = id\n"
        "query result:\n    except all:\n        from a\n        from b\n",
    ),
    ("S_set_domains", "bool_union_distinct"): (
        (),
        "table a:\n    from rows\n    select:\n        f = flag\n"
        "query result:\n    union distinct:\n        from a\n        from a\n",
    ),
    ("S_set_domains", "float_union_all"): (
        (),
        "table a:\n    from rows\n    select:\n        r = ratio\n"
        "query result:\n    union all:\n        from a\n        from a\n",
    ),
    ("S_set_nesting", "left_fold_except"): (
        ("sb",),
        SET_ONE.format(name="a")
        + SET_ONE.format(name="b")
        + SET_ONE.format(name="c")
        + "query result:\n    except distinct:\n        from a\n        from b\n        from c\n",
    ),
    ("S_set_nesting", "right_nested_except"): (
        ("sb",),
        SET_ONE.format(name="a")
        + SET_ONE.format(name="b")
        + SET_ONE.format(name="c")
        + "table bc:\n    except distinct:\n        from b\n        from c\n"
        "query result:\n    except distinct:\n        from a\n        from bc\n",
    ),
    ("S_set_nesting", "mixed_union_except"): (
        ("sb",),
        SET_ONE.format(name="a")
        + SET_ONE.format(name="b")
        + "table u:\n    union all:\n        from a\n        from a\n"
        "query result:\n    except all:\n        from u\n        from b\n",
    ),
    ("S_set_boundaries", "ordered_operands"): (
        (),
        "table top:\n    from rows\n    select:\n        k = id\n    order by:\n        id\n    limit 2\n"
        "query result:\n    union all:\n        from top\n        from top\n",
    ),
    ("S_set_boundaries", "limit_zero_operand"): (
        (),
        "table a:\n    from rows\n    select:\n        k = id\n"
        "table none:\n    from rows\n    select:\n        k = id\n    limit 0\n"
        "query result:\n    union all:\n        from a\n        from none\n",
    ),
    ("S_set_boundaries", "distinct_operand"): (
        (),
        "table d:\n    from rows\n    select distinct:\n        k = id\n"
        "query result:\n    union all:\n        from d\n        from d\n",
    ),
    ("S_set_boundaries", "outer_consumer"): (
        (),
        SET_ROWS_AB + "table u:\n    union all:\n        from a\n        from b\n"
        "query result:\n    from u\n    where k > 0\n    select:\n        k\n"
        "    order by:\n        k\n    limit 1\n",
    ),
    ("S_set_boundaries", "except_read_twice"): (
        (),
        SET_ROWS_AB + "table e:\n    except all:\n        from a\n        from b\n"
        "query result:\n    union all:\n        from e\n        from e\n",
    ),
    ("S_set_boundaries", "one_row_left_join"): (
        (),
        "table one:\n    values(k: Int | None):\n        1\n"
        "table b:\n    from rows\n    where id > 1\n    select:\n        k = id\n"
        "table e:\n    except all:\n        from one\n        from b\n"
        "query result:\n    from rows\n    let f = e\n    left join f on f.k == rows.id\n"
        "    select:\n        a = rows.id\n        k = f.k\n",
    ),
    ("S_set_producers", "grouped_union"): (
        (),
        "table g:\n    from rows\n    group by:\n        id\n    select:\n        k = id\n        total = count()\n"
        "query result:\n    union all:\n        from g\n        from g\n",
    ),
    ("S_set_producers", "global_empty_union"): (
        ("empty",),
        "table ge:\n    from empty\n    select:\n        c = count()\n"
        "query result:\n    union all:\n        from ge\n        from ge\n",
    ),
    ("S_set_producers", "satisfying_union"): (
        (),
        "table s:\n    from rows\n    group by:\n        id\n    select:\n        k = id\n        total = count()\n"
        "    having:\n        total > 1\n"
        "query result:\n    union all:\n        from s\n        from s\n",
    ),
    ("S_set_producers", "window_union_distinct"): (
        (),
        "table w:\n    from rows\n    select:\n        k = id\n    qualify:\n"
        "        row_number() window(order by id) <= 2\n"
        "table top:\n    from rows\n    select:\n        k = id\n    order by:\n        id\n    limit 2\n"
        "query result:\n    union distinct:\n        from w\n        from top\n",
    ),
    ("S_set_producers", "set_to_window"): (
        (),
        SET_ROWS_AB + "table u:\n    union all:\n        from a\n        from b\n"
        "query result:\n    from u\n    select:\n        k\n"
        "        n = row_number() window(order by k)\n",
    ),
    ("S_set_literals", "preserve"): (
        (),
        "table lit:\n    from rows\n    select:\n        k = id\n        m = 1\n"
        "query result:\n    union all:\n        from lit\n        from lit\n",
    ),
    ("S_set_literals", "bind"): (
        (),
        "table lit:\n    from rows\n    select:\n        k = id\n        m = 1\n"
        "query result:\n    union all:\n        from lit\n        from lit\n",
    ),
    ("V_set_blocked", "physical_mismatch"): (
        ("second",),
        "table a:\n    from rows\n    select:\n        k = id\n"
        "table b:\n    from second\n    select:\n        k = id\n"
        "query result:\n    union all:\n        from a\n        from b\n",
    ),
    ("V_set_blocked", "float_intersect_all"): (
        (),
        "table a:\n    from rows\n    select:\n        r = ratio\n"
        "query result:\n    intersect all:\n        from a\n        from a\n",
    ),
    ("V_set_blocked", "arity_mismatch"): (
        (),
        "table a:\n    from rows\n    select:\n        k = id\n"
        "table two:\n    from rows\n    select:\n        k = id\n        t = text\n"
        "query result:\n    union all:\n        from a\n        from two\n",
    ),
    ("V_set_blocked", "type_mismatch"): (
        (),
        "table a:\n    from rows\n    select:\n        k = id\n"
        "table txt:\n    from rows\n    select:\n        t = text\n"
        "query result:\n    union all:\n        from a\n        from txt\n",
    ),
}
SET_AGG_SOURCES = frozenset({"sa", "sb", "sc", "sl", "dupes", "empty", "nulls"})


def set_body(case, variant):
    if case == "S_set_forms":
        kind, quantifier = variant.split("_", 1)
        return ("sa", "sb"), SET_KEYS + (
            f"query result:\n    {kind} {quantifier}:\n        from a\n        from b\n"
        )
    if case == "S_set_membership":
        join, kind = variant.split("_", 1)
        negation = "" if join == "semi" else "not "
        return ("sl", "sa", "sb"), (
            "table a:\n    from sa\n    select:\n        v = value\n"
            "table b:\n    from sb\n    select:\n        v = key\n"
            f"table r:\n    {kind} distinct:\n        from a\n        from b\n"
            "query result:\n    from sl\n    let x = r\n"
            f"    where {negation}any(sl.key == x.v for x in x)\n"
            "    select:\n        a = sl.key\n"
        )
    return SET_BODIES[case, variant]


def set_fixture(target, case, variant):
    """One Slice11 SET witness over the fixed relations or the emission source."""
    if case == "S_set_domains" and variant in {
        "timestamp_union_all",
        "timestamp_union_distinct",
    }:
        contract = json.loads(fixture(target)["contract"])
        source = contract["sources"][0]
        source["relation"]["name"] = "phase66 timestamp set source"
        source["fields"] = [
            {
                "ordinal": 0,
                "name": "stamp",
                "column": "stamp",
                "representation": {
                    "storage": {
                        "kind": "pg_timestamp"
                        if target == "postgres"
                        else "my_datetime",
                        "fractional_seconds": 6,
                    },
                    "nullable": True,
                    "domain": {"kind": "timestamp"},
                },
            }
        ]
        contract["environment"].append(
            {
                "key": "identifier_case",
                "scope": "statement",
                "value": "quoted_exact"
                if target == "postgres"
                else "lower_case_table_names=0",
            }
        )
        quantifier = variant.removeprefix("timestamp_union_")
        header = f'shape Stamp:\n    stamp: Timestamp | None\nsource rows: Stamp = {target}.table("timestamp.set")\n'
        body = (
            "table a:\n    from rows\n    select:\n        t = stamp\n"
            + f"query result:\n    union {quantifier}:\n        from a\n        from a\n"
        )
        return {
            "source": header + body,
            "contract": encoded(contract).decode(),
            "policy": "preserve_literals",
        }
    sources, body = set_body(case, variant)
    if sources and set(sources) <= SET_AGG_SOURCES | {"rows"}:
        fixed = [name for name in sources if name != "rows"]
        header = AGGREGATE_HEADER.format(target=target).split("source agg:", 1)[0]
        header += "".join(
            f'source {name}: Agg = {target}.table("{name}.locator.not.sql")\n'
            for name in fixed
        )
        contract = json.loads(
            aggregate_fixture(target, "X_aggregate_global", "bag")["contract"]
        )
        contract["sources"] = [
            _aggregate_descriptor(target, name, AGGREGATE_RELATIONS[name])
            for name in fixed
        ]
        if "rows" in sources:
            base = fixture(target)
            assert type(base["source"]) is str
            header += base["source"].split("table result:", 1)[0]
            contract["sources"] += json.loads(base["contract"])["sources"]
        return {
            "source": header + body,
            "contract": encoded(contract).decode(),
            "policy": "preserve_literals",
        }
    base = fixture(target)
    base_source = base["source"]
    assert type(base_source) is str
    header = base_source.split("table result:", 1)[0]
    contract = json.loads(base["contract"])
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        }
    )
    if sources == ("second",):
        # A second physical relation whose Int field is a narrower valid
        # representation: each operand is admitted alone, the pair is not.
        second = deepcopy(contract["sources"][0])
        second["selector"]["name"] = "second"
        second["relation"]["name"] = "p0"
        second["fields"][0]["representation"] = {
            "storage": {"kind": "pg_int4" if target == "postgres" else "my_int"},
            "nullable": False,
            "domain": {"kind": "int_range", "min": "-2147483648", "max": "2147483647"},
        }
        contract["sources"].append(second)
        header += f'source second: Row = {target}.table("second.locator.not.sql")\n'
    if variant == "bind":
        contract["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "postgres_extended"
                if target == "postgres"
                else "mysql_prepared",
            }
        )
    return {
        "source": header + body,
        "contract": encoded(contract).decode(),
        "policy": "bind_safe_literals" if variant == "bind" else "preserve_literals",
    }


# Phase72 Lane E (B10): Pietto-emitted Float programs over the published seeds.
# `rows` holds ratio -0, -0, 1.5, +0 at ids BIG, BIG, 0, 1; `sa` holds 1.5, -0,
# +0 and `sb` 1.5, +0, +0. Each body names the sources it reads beside `rows`
# (empty: `rows` only); the oracle is _pietto_target_conformance_cases.
# FLOAT_EXPECTED.
FLOAT_SELECT = "    select:\n        record_id = id\n        r = ratio\n"
FLOAT_ZEROS = (
    "    let zeros:\n        from sb\n        where ratio < 1.0\n"
    "        select:\n            z = ratio\n"
)
FLOAT_NEGATIVES = "table negatives:\n    from rows\n    where id > 1\n    select:\n        r = ratio\n"
FLOAT_SET_TABLES = (
    "table a:\n    from sa\n    select:\n        r = ratio\n"
    "table b:\n    from sb\n    select:\n        r = ratio\n"
)
FLOAT_VALUES = (
    "table zero:\n    values(r: Float):\n        0.0\n"
    "table negative:\n    values(r: Float):\n        -0.0\n"
)


def _float_set(operator, left, right, tables=FLOAT_SET_TABLES):
    return tables + (
        f"query result:\n    {operator}:\n        from {left}\n        from {right}\n"
    )


FLOAT_BODIES = {
    # Cells are merged into few programs: each public document is about 73 KB
    # (PostgreSQL), and the receipt reader has a fixed byte reserve.
    "fc_where": (
        (),
        "query result:\n    from rows\n"
        "    where ratio == 0.0 and ratio == -0.0 and 0.0 <= ratio <= 0.0\n"
        + FLOAT_SELECT,
    ),
    # One truth table per row: every comparison, `in`, relation membership,
    # `nullif` and Float(Int). Both reads go through `seeded`, so no physical
    # scan is added (as in L_relation_membership).
    "fc_rows": (
        (),
        "table seeded:\n    from rows\n    select:\n        record_id = id\n"
        "        r = ratio\n"
        "table seeded_negatives:\n    from seeded\n    where record_id > 1\n"
        "    select:\n        n = r\n"
        "query result:\n    from seeded\n    select:\n        record_id\n        r\n"
        "        eq = r == 0.0\n        eq_negative = r == -0.0\n"
        "        ne = r != 0.0\n        lt = r < 0.0\n"
        "        le = r <= -0.0\n        gt = r > -0.0\n        ge = r >= 0.0\n"
        "        listed = r in (-0.0)\n        unlisted = r not in (-0.0)\n"
        "        member = r in seeded_negatives\n"
        "        outsider = r not in seeded_negatives\n"
        "        unless_zero = nullif(r, 0.0)\n"
        "        unless_negative_zero = nullif(r, -0.0)\n"
        "        widened = Float(record_id)\n"
        "        widened_big = Float(record_id) == 9007199254740992.0\n",
    ),
    "fp_zeros": (
        (),
        "query result(p: Float, q: Float):\n    from rows\n"
        "    where ratio == p and ratio == q\n" + FLOAT_SELECT,
    ),
    "fw_windows": (
        (),
        "query result:\n    from rows\n    select:\n        record_id = id\n"
        "        p = percent_rank() window(order by id)\n"
        "        c = cume_dist() window(order by id)\n"
        "    qualify:\n        p > 0.5 or c <= 0.25\n",
    ),
    "fh_average": (
        (),
        "query result:\n    from rows\n    group by:\n        id\n"
        "    select:\n        record_id = id\n        a = avg(id)\n"
        "    having:\n        a < 2.0\n",
    ),
    "fh_key": (
        (),
        "query result:\n    from rows\n    group by:\n        ratio\n"
        "    select:\n        ratio\n        n = count()\n"
        "    having:\n        ratio == 0.0\n",
    ),
    "fj_inner": (
        ("sa", "sb"),
        "query result:\n    from sa\n    let o = sb\n"
        "    inner join o on sa.ratio == o.ratio\n"
        "    select:\n        left_ratio = sa.ratio\n        right_ratio = o.ratio\n",
    ),
    "fj_left": (
        ("sa", "sb"),
        "query result:\n"
        + FLOAT_ZEROS
        + "    from sa\n    let o = zeros\n    left join o on sa.ratio == o.z\n"
        "    select:\n        left_ratio = sa.ratio\n        right_ratio = o.z\n",
    ),
    **{
        name: (
            ("sa", "sb"),
            # ANY reads a named producer, so the zeros are a table here.
            "table zeros:\n    from sb\n    where ratio < 1.0\n"
            "    select:\n        z = ratio\n"
            "query result:\n    from sa\n    let x = zeros\n"
            f"    where {negation}any(x.z == sa.ratio for x in x)\n"
            "    select:\n        r = sa.ratio\n",
        )
        for name, negation in (("fx_any", ""), ("fx_not_any", "not "))
    },
    **{
        name: (
            (),
            "query result:\n    from rows\n    select:\n        record_id = id\n"
            f"        ratio\n    order by:\n        ratio{direction}\n{limit}",
        )
        for name, direction, limit in (
            ("fo_ascending", "", ""),
            ("fo_descending", " desc", ""),
            ("fo_limit", "", "    limit 2\n"),
        )
    },
    "fd_rows": (
        (),
        "query result:\n    from rows\n    select distinct:\n        r = ratio\n",
    ),
    "fd_negative": (
        (),
        "query result:\n    from rows\n    where id > 1\n"
        "    select distinct:\n        r = ratio\n",
    ),
    "fd_positive": (
        ("sb",),
        "query result:\n    from sb\n    where ratio < 1.0\n"
        "    select distinct:\n        r = ratio\n",
    ),
    "fu_left_right": (("sa", "sb"), _float_set("union distinct", "a", "b")),
    "fu_negative": (
        (),
        _float_set("union distinct", "negatives", "negatives", FLOAT_NEGATIVES),
    ),
    "fi_distinct": (("sa", "sb"), _float_set("intersect distinct", "a", "b")),
    "fi_all": (("sa", "sb"), _float_set("intersect all", "a", "b")),
    "fi_negative": (
        (),
        _float_set("intersect distinct", "negatives", "negatives", FLOAT_NEGATIVES),
    ),
    "fe_distinct": (("sa", "sb"), _float_set("except distinct", "a", "b")),
    "fe_all": (("sa", "sb"), _float_set("except all", "a", "b")),
    "fe_rows_all": (
        ("rows", "sa"),
        _float_set(
            "except all",
            "every",
            "a",
            "table every:\n    from rows\n    select:\n        r = ratio\n"
            "table a:\n    from sa\n    select:\n        r = ratio\n",
        ),
    ),
    "fv_distinct": (
        (),
        "query result:\n    let pair:\n        values(r: Float):\n"
        "            0.0\n            -0.0\n"
        "    from pair\n    select distinct:\n        r\n",
    ),
    "fv_union": (
        (),
        _float_set("union distinct", "negative", "zero", FLOAT_VALUES),
    ),
    "fg_ratio": (
        (),
        "query result:\n    from rows\n    group by:\n        ratio\n"
        "    select:\n        ratio\n        n = count()\n",
    ),
    "fg_signed_let": (
        (),
        "query result:\n    from rows\n    let k = -0.0 if id > 1 else 0.0\n"
        "    group by:\n        k\n    select:\n        k\n        n = count()\n",
    ),
    "fg_widened": (
        (),
        "query result:\n    from rows\n    let k = Float(id)\n"
        "    group by:\n        k\n    select:\n        k\n        n = count()\n",
    ),
}


def float_fixture(target, variant):
    return float_program(
        target, *FLOAT_BODIES[variant], protocol=variant.startswith("fp_")
    )


def float_program(target, sources, body, protocol=False):
    """One Lane E Float program over `rows` and the Agg seeds it names."""
    item = parameterized_fixture(target, body, protocol=protocol)
    header = item["source"].removesuffix(body)
    contract = json.loads(item["contract"])
    agg = tuple(name for name in sources if name != "rows")
    if agg:
        if "rows" not in sources:
            # Only read sources are declared, as a compiled export binds each.
            header = header.split("source rows:", 1)[0]
            contract["sources"] = []
        header += AGGREGATE_HEADER.format(target=target).split("source agg:", 1)[0]
        header += "".join(
            f'source {name}: Agg = {target}.table("{name}.locator.not.sql")\n'
            for name in agg
        )
        contract["sources"].extend(
            _aggregate_descriptor(target, name, AGGREGATE_RELATIONS[name])
            for name in agg
        )
    return {
        "source": header + body,
        "contract": encoded(contract).decode(),
        "policy": "preserve_literals",
    }


def row_fixture(target, case, variant):
    """Ordered LET stages, a retained filter and admitted scalar projections."""
    base = fixture(target)
    base_source = base["source"]
    assert type(base_source) is str
    header = base_source.split("table result:", 1)[0]
    contract = json.loads(base["contract"])
    description = contract["sources"][0]
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        }
    )
    if variant.endswith("bind"):
        contract["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "postgres_extended"
                if target == "postgres"
                else "mysql_prepared",
            }
        )
    if case in {"T_row_direct", "U_row_named"}:
        description["relation"]["name"] = "phase66 safe int source"
        description["fields"][0]["representation"] = {
            "storage": {"kind": "pg_int4" if target == "postgres" else "my_int"},
            "nullable": False,
            "domain": {"kind": "int_range", "min": "0", "max": "5"},
        }
    if variant.startswith("empty"):
        description["relation"]["name"] = (
            "phase66 safe int empty"
            if case in {"T_row_direct", "U_row_named"}
            else "phase66 empty é"
        )
    source: str | dict[str, str]
    if variant == "truth_table":
        source = (
            header
            + "table result:\n    from rows\n    select:\n"
            + "".join(
                f"        {label} = {expression}\n"
                for label, expression in zip(
                    TRUTH_LABELS,
                    (
                        "flag and True",
                        "flag and False",
                        "flag and flag",
                        "True and flag",
                        "False and flag",
                        "flag or True",
                        "flag or False",
                        "flag or flag",
                        "True or flag",
                        "False or flag",
                    ),
                    strict=True,
                )
            )
        )
    elif case == "T_row_direct":
        kind = "query" if variant.startswith("query") else "table"
        source = header + kind + " result:\n" + ROW_DIRECT_BODY
    elif case == "U_row_named":
        if variant.startswith("imported"):
            source = {
                "a.pietto": header + ROW_PRODUCER + "export table first\n",
                "main.pietto": 'from "a.pietto" import table first as Public\n'
                + ROW_CONSUMER.format(producer="Public"),
            }
            description["selector"]["module"] = "a.pietto"
        else:
            source = header + ROW_PRODUCER + ROW_CONSUMER.format(producer="first")
    elif variant == "match_join":
        # A retained MATCH exercises the same scalar domain; whole JOIN emission
        # stays with Slice7, so this input has no usable partial SQL.
        source = (
            header
            + """query result:
    from rows
    let r = rows
    inner join r on rows.id == r.id
    select:
        record_id = rows.id
"""
        )
    else:
        if variant in {"int_overflow", "unary_overflow"}:
            # The declared source domain is the whole signed 64-bit range, so the
            # result overflows on BOTH targets, not only the narrower one.
            description["fields"][0]["representation"]["domain"] = {
                "kind": "int_range",
                "min": "-9223372036854775808",
                "max": "9223372036854775807",
            }
        source = (
            header + "table result:\n    from rows\n    select:\n"
        ) + ROW_BLOCKED_BODY[variant]
    return {
        "source": source,
        "contract": encoded(contract).decode(),
        "policy": "bind_safe_literals"
        if variant.endswith("bind")
        else "preserve_literals",
    }


JOIN_LABELS = {
    "left_scalar_projections": (
        "a",
        "raw",
        "coalesced",
        "conditional",
        "membership",
        "floating",
        "bounded",
    ),
    "cross": ("a",),
    "inner": ("a",),
    "semi": ("a",),
    "anti": ("a",),
    "left_marker": ("a", "p", "m", "c", "t"),
    "right_accumulated": ("a", "b"),
    "via_refined": ("a", "k"),
    "restricted": ("a", "b"),
    "null_keys": ("a", "b"),
    **dict.fromkeys(
        ("inner_nulls", "left_nulls", "right_nulls"), ("l_id", "l_v", "r_id", "r_v")
    ),
}
# One filtered producer carrying, in one row, a retained source value, an authored
# literal, a computed value and an ordered LET result. A LEFT row with no match
# must null-extend every one of them.
JOIN_ENRICHED = """table enriched:
    from rows
    let step = id + 1
    where id > 0
    select:
        pid = id
        marker = 1
        computed = id + 1
        stepped = step
"""
# Two rows of the same source, so a RIGHT/FULL input has unmatched partners.
JOIN_LEFTISH = """table leftish:
    from rows
    where id > 1
    select:
        lid = id
"""
JOIN_BODIES = {
    "left_scalar_projections": JOIN_ENRICHED
    + """query result:
    from rows
    let r = enriched
    left join r on rows.id == r.pid
    select:
        a = rows.id
        raw = r.pid
        coalesced = coalesce(r.pid, rows.id)
        conditional = rows.id if r.pid is None else r.pid
        membership = rows.id in (1, 2)
        floating = Float(rows.id)
        bounded = 1 <= rows.id <= 9
""",
    "cross": """query result:
    from rows
    let r = rows
    cross join r
    select:
        a = rows.id
""",
    "inner": """query result:
    from rows
    let r = rows
    inner join r on rows.id == r.id
    select:
        a = rows.id
""",
    "semi": """query result:
    from rows
    let r = rows
    where any(rows.id == r.id for r in r)
    select:
        a = rows.id
""",
    "anti": """query result:
    from rows
    let r = rows
    where not any(rows.id == r.id for r in r)
    select:
        a = rows.id
""",
    "left_marker": JOIN_ENRICHED
    + """query result:
    from rows
    let r = enriched
    left join r on rows.id == r.pid
    select:
        a = rows.id
        p = r.pid
        m = r.marker
        c = r.computed
        t = r.stepped
""",
    "right_accumulated": JOIN_LEFTISH
    + """query result:
    from leftish
    let r = rows
    right join r on leftish.lid == r.id
    select:
        a = leftish.lid
        b = r.id
""",
    "via_refined": """relationship link(l: Row, r: Row):
    l.id == r.id
query result:
    from rows
    let r = rows
    inner join r on link(rows, r) and rows.money == r.money
    select:
        a = rows.id
        k = r.id
""",
    "restricted": JOIN_LEFTISH
    + """query result:
    from leftish
    let r = rows
    full join r on leftish.lid == r.id
    select:
        a = leftish.lid
        b = r.id
""",
}


# Pre-Slice16 corrective closure witnesses. Each one declares only the fields it
# reads of an existing relation, or of one of the finite row-domain relations the
# facility creates, so every document stays small inside the receipt ceiling.
CORRECTIVE_BODIES = {
    # G1 + G4: `base` is used plainly first and extended by a frame second, so
    # each occurrence keeps its own complete window (a first-use collapse would
    # give `earliest` the default frame); the nullable value distinguishes the
    # NULL-respecting results. The other encounter order, a PARTITION extension
    # and equal-content declarations are offline witnesses.
    ("A_window_named", "use_local"): """query result:
    from agg
    let base = window(order by rid)
    select:
        record_id = rid
        previous = lag(value) window base
        earliest = first_value(value) window base(rows between 1 preceding and current row)
""",
    # G2 / R09: left keys [1,2,NULL] against a filtered producer's [2,NULL,3].
    ("V_join_full", "null_keys"): """table rr:
    from agg
    where rid > 11
    select:
        rk = key
query result:
    from sa
    let r = rr
    full join r on sa.value == r.rk
    select:
        a = sa.value
        b = r.rk
""",
    # D77.52 O9: the unit-C statement (two sources over different tables, no
    # key, exactly `id` and a nullable Int `v`, every field selected in order)
    # over left keys [1,1,2,NULL,3] and right keys [0,1,1,NULL]; for RIGHT the
    # same text is the cell S1r.
    **{
        ("V_join_nullsafe", kind + "_nulls"): f"""query result:
    from lhs
    {kind} join rhs on same_value(lhs.v, rhs.v)
    select:
        l_id = lhs.id
        l_v = lhs.v
        r_id = rhs.id
        r_v = rhs.v
"""
        for kind in ("inner", "left", "right")
    },
    # G5 / C06 + G6: the declared relation's whole exposed domain, including a
    # duplicate key across parent and child, under BIND_SAFE with a bound data
    # literal and a structural LIMIT larger than the domain.
    ("G_scan_row_domains", "inherited_parent"): """query result:
    from rows
    where id > 0
    select:
        id
    order by:
        id
    limit 5
""",
    ("G_scan_row_domains", "view_rows"): """query result:
    from rows
    select:
        id
""",
    # G5 + G3: a SMALLINT partition root under an offset RANGE whose threshold is
    # wider than the key's own storage.
    ("G_scan_row_domains", "partitioned_root"): """query result:
    from rows
    select:
        id
        low = first_value(id) window(order by id range between 40000 preceding and current row)
        high = lag(id, 1, 999999999) window(order by id)
""",
}
ROW_DOMAIN_RELATIONS = {
    ("postgres", "inherited_parent"): "phase66 parent",
    ("mysql", "inherited_parent"): "phase66 family",
    ("postgres", "view_rows"): "phase66 parent only",
    ("mysql", "view_rows"): "phase66 parent only",
    ("postgres", "partitioned_root"): "phase66 part",
    ("mysql", "partitioned_root"): "phase66 part",
}


def _int_field(target, name, column, *, nullable, low, high, width=64):
    storage = {
        ("postgres", 16): "pg_int2",
        ("postgres", 32): "pg_int4",
        ("postgres", 64): "pg_int8",
        ("mysql", 16): "my_smallint",
        ("mysql", 32): "my_int",
        ("mysql", 64): "my_bigint",
    }[target, width]
    return {
        "name": name,
        "column": column,
        "representation": {
            "storage": {"kind": storage},
            "nullable": nullable,
            "domain": {"kind": "int_range", "min": str(low), "max": str(high)},
        },
    }


def _declared_source(target, name, relation, fields):
    return {
        "selector": {"module": "main.pietto", "kind": "source", "name": name},
        "relation": {
            "namespace": "public" if target == "postgres" else "phase66",
            "name": relation,
        },
        "scan": "relation_rows",
        "fields": [{"ordinal": i, **field} for i, field in enumerate(fields)],
        "premises": [
            {"key": key, "scope": "source", "value": True}
            for key in ("row_domain_matches", "read_only_object")
        ],
    }


def corrective_fixture(target, case, variant):
    """One corrective witness over its exactly declared fields and relations."""
    wide = {"low": -9007199254740993, "high": 9007199254740993}
    policy = "preserve_literals"
    if case == "A_window_named":
        header = (
            "shape Keyed:\n    key: Int | None\n    value: Int | None\n"
            "    rid: Int\n"
            f'source agg: Keyed = {target}.table("aggregate.locator.not.sql")\n'
        )
        sources = [
            _declared_source(
                target,
                "agg",
                AGGREGATE_RELATIONS["grouped"],
                [
                    _int_field(target, "key", "group key", nullable=True, **wide),
                    _int_field(target, "value", "value é", nullable=True, **wide),
                    _int_field(target, "rid", "row id", nullable=False, **wide),
                ],
            )
        ]
    elif case == "V_join_full":
        header = (
            "shape Left:\n    value: Int | None\n"
            "shape Keyed:\n    key: Int | None\n    rid: Int\n"
            f'source sa: Left = {target}.table("sa.locator.not.sql")\n'
            f'source agg: Keyed = {target}.table("aggregate.locator.not.sql")\n'
        )
        sources = [
            _declared_source(
                target,
                "sa",
                AGGREGATE_RELATIONS["sa"],
                [_int_field(target, "value", "value é", nullable=True, **wide)],
            ),
            _declared_source(
                target,
                "agg",
                AGGREGATE_RELATIONS["grouped"],
                [
                    _int_field(target, "key", "group key", nullable=True, **wide),
                    _int_field(target, "rid", "row id", nullable=False, **wide),
                ],
            ),
        ]
    elif case == "V_join_nullsafe":
        header = (
            "shape Side:\n    id: Int\n    v: Int | None\n"
            f'source lhs: Side = {target}.table("lhs.locator.not.sql")\n'
            f'source rhs: Side = {target}.table("rhs.locator.not.sql")\n'
        )
        sources = [
            _declared_source(
                target,
                name,
                AGGREGATE_RELATIONS[relation],
                [
                    _int_field(target, "id", "row id", nullable=False, **wide),
                    _int_field(target, "v", "group key", nullable=True, **wide),
                ],
            )
            for name, relation in (("lhs", "grouped"), ("rhs", "keys"))
        ]
    else:
        header = (
            "shape One:\n    id: Int\n"
            f'source rows: One = {target}.table("row.domain.locator.not.sql")\n'
        )
        width = 16 if variant == "partitioned_root" else 64
        sources = [
            _declared_source(
                target,
                "rows",
                ROW_DOMAIN_RELATIONS[target, variant],
                [
                    _int_field(
                        target, "id", "id", nullable=False, low=0, high=99, width=width
                    )
                ],
            )
        ]
        if variant == "inherited_parent":
            policy = "bind_safe_literals"
    contract = json.loads(
        aggregate_fixture(target, "X_aggregate_global", "bag")["contract"]
    )
    contract["sources"] = sources
    if policy == "bind_safe_literals":
        contract["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "postgres_extended"
                if target == "postgres"
                else "mysql_prepared",
            }
        )
    return {
        "source": header + CORRECTIVE_BODIES[case, variant],
        "contract": encoded(contract).decode(),
        "policy": policy,
    }


def join_fixture(target, case, variant):
    """Authored JOIN shapes over the published source, for both pinned targets."""
    base = fixture(target)
    base_source = base["source"]
    assert type(base_source) is str
    header = base_source.split("table result:", 1)[0]
    contract = json.loads(base["contract"])
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        }
    )
    if case == "W_join_values" and variant in {
        "left_marker",
        "left_scalar_projections",
    }:
        contract["sources"][0]["relation"]["name"] = "phase66 safe int source"
        contract["sources"][0]["fields"][0]["representation"] = {
            "storage": {"kind": "pg_int4" if target == "postgres" else "my_int"},
            "nullable": False,
            "domain": {"kind": "int_range", "min": "0", "max": "5"},
        }
    return {
        "source": header + JOIN_BODIES[variant],
        "contract": encoded(contract).decode(),
        "policy": "preserve_literals",
    }


JOIN_WITNESS_HEADER = """shape Row:
    id: Int
    key: Int | None
source lhs: Row = {target}.table("lhs")
source rhs: Row = {target}.table("rhs")
"""
JOIN_WITNESS_LINK = """relationship link(l: Row, r: Row):
    l.id == r.id
"""


def join_witness(target, body, *, link=False, policy="preserve_literals", module=None):
    """One authored two-source JOIN witness and its own emission contract.

    The second declared field is a NULLABLE Int, which the single published source
    does not offer, so an ON-induced narrowing and an outer null extension can be
    observed on the same column.
    """
    base = json.loads(fixture(target)["contract"])
    left = base["sources"][0]
    left["selector"]["module"] = module or "main.pietto"
    left["selector"]["name"] = "lhs"
    left["relation"]["name"] = "phase66 lhs é"
    identity = deepcopy(left["fields"][0])
    key = deepcopy(identity)
    key["ordinal"] = 1
    key["name"] = "key"
    key["column"] = "key value"
    key["representation"]["nullable"] = True
    left["fields"] = [identity, key]
    right = deepcopy(left)
    right["selector"]["name"] = "rhs"
    right["relation"]["name"] = "phase66 rhs é"
    base["sources"] = [left, right]
    base["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        }
    )
    if policy == "bind_safe_literals":
        base["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "postgres_extended"
                if target == "postgres"
                else "mysql_prepared",
            }
        )
    header = JOIN_WITNESS_HEADER.format(target=target) + (
        JOIN_WITNESS_LINK if link else ""
    )
    return {
        "source": header + body if type(body) is str else body,
        "contract": encoded(base).decode(),
        "policy": policy,
    }


LABELLED_HEADER = """shape Row:
    id: Int
    key: Int | None
    label: Text | None
    row_key = unique(id)
source lhs: Row = {target}.table("lhs")
source rhs: Row = {target}.table("rhs")
def band(x: Int) -> Int: return 1 if x <= 3 else 2
"""


def labelled_join_witness(target, body, *, policy="preserve_literals"):
    """`join_witness` whose sources also carry a nullable Text `label`, keyed
    by a unique `id`, with a def `band` that inlines to a conditional."""
    item = join_witness(
        target,
        {"main.pietto": LABELLED_HEADER.format(target=target) + body},
        policy=policy,
    )
    contract = json.loads(item["contract"])
    text = json.loads(fixture(target)["contract"])["sources"][0]["fields"][2]
    for source in contract["sources"]:
        label = deepcopy(text) | {"ordinal": 2, "name": "label", "column": "label"}
        label["representation"]["nullable"] = True
        source["fields"].append(label)
    return item | {"contract": encoded(contract).decode()}


def source_bytes(source):
    return source.encode("utf-8") if type(source) is str else encoded(source)


def source_files(source):
    return {"main.pietto": source} if type(source) is str else source


# These retained inputs now emit independently checked queries. Their
# historical names describe the original fixture, not the expected outcome.
MIGRATED_TO_SUCCESS = (
    # Phase77 S07: the GROUP BY of one Float field is a cell.
    ("V_aggregate_blocked", "float_key"),
    ("V_set_blocked", "float_intersect_all"),
    ("V_result_blocked", "float_distinct"),
    ("V_result_blocked", "order_expression"),
    ("L_emission_blocked", "where_later"),
    # Q1 admits the exact qualified Timestamp and UUID source carriers.
    ("L_emission_blocked", "timestamp_meaning"),
    ("L_emission_blocked", "uuid_meaning"),
    ("O_named_later", "producer_filter"),
    # Slice7 implements the JOIN family that was these two inputs' only remaining
    # restriction. Their retained source purpose is unchanged history; a variant name
    # containing blocked or later is not outcome authority.
    ("O_named_later", "self_join"),
    ("V_row_blocked", "match_join"),
    ("V_row_blocked", "bool_comparison"),
    # Slice10 realizes the three relation ORDER carriers these inputs retained
    # for structural inspection only; their source purpose is unchanged history.
    ("O_named_later", "order_ordinary"),
    ("O_named_later", "order_rebound"),
    ("O_named_later", "order_completed"),
    # Slice11 realizes the repeated UNION ALL graph and the two import facades
    # these inputs retained for structural inspection only.
    ("O_named_later", "union_dag"),
    ("O_named_later", "two_facades"),
    # Q2/Q3 admit checked Int BETWEEN and AVG(Int)'s target Float result.
    ("V_row_blocked", "between"),
    ("V_row_blocked", "int_overflow"),
    ("V_row_blocked", "unary_overflow"),
    ("V_row_blocked", "modulo"),
    ("V_aggregate_blocked", "inline_arguments"),
    ("V_aggregate_blocked", "stddev_float"),
    ("V_aggregate_blocked", "spread_float"),
    ("V_aggregate_blocked", "avg_direct"),
    ("V_aggregate_blocked", "sum_float"),
    ("V_aggregate_blocked", "avg_float"),
)
# Window functions whose values depend on the order of tied rows.
MYSQL_TIED_WINDOWS = {
    "ROW_NUMBER(",
    "NTILE(",
    "LAG(",
    "LEAD(",
    "FIRST_VALUE(",
    "LAST_VALUE(",
    "NTH_VALUE(",
}
PER_TARGET_STATUS = {
    # MySQL keeps a relation that the statement reads twice in one temporary table and
    # loses rows of a second read once that table leaves memory; each of two reads reads
    # a copy of it, but no copy of a relation that picks among tied rows: refused there.
    **{
        key: {"postgres": "VERIFIED", "mysql": "BLOCKED"}
        for key in (
            ("L_let_relations", "diamond_limit"),
            ("O_named_later", "union_dag"),
            ("O_result_sharing", "order_limit_self_join"),
            ("S_set_boundaries", "ordered_operands"),
            # An EXCEPT read twice: no copy of an INTERSECT or EXCEPT either.
            ("S_set_boundaries", "except_read_twice"),
        )
    },
    # R15 admits GROUPS and its exclusion on PostgreSQL only; MySQL keeps a
    # typed blocker and is never given an emulation.
    ("A_window_groups", "exclude"): {"postgres": "VERIFIED", "mysql": "BLOCKED"},
    # S02: a direct sum of a nullable BIGINT field is a MySQL cell.
    ("V_aggregate_blocked", "sum_direct"): {
        "postgres": "VERIFIED",
        "mysql": "VERIFIED",
    },
    # Lane F: stddev is SQRT(CAST(VAR_SAMP(x) AS float8)) on PostgreSQL; MySQL
    # uses native DOUBLE for Float and refuses its lossy BIGINT conversion.
    ("V_aggregate_blocked", "stddev_direct"): {
        "postgres": "VERIFIED",
        "mysql": "BLOCKED",
    },
    # The sample and population variances and the population deviation are
    # CAST(VAR_SAMP(x) ...), CAST(VAR_POP(x) ...) and SQRT(CAST(VAR_POP(x)
    # ...)) on PostgreSQL; MySQL admits Float arguments only.
    ("V_aggregate_blocked", "spread_direct"): {
        "postgres": "VERIFIED",
        "mysql": "BLOCKED",
    },
    # A Float in a composite key lacks a comparison proof.
    ("V_aggregate_blocked", "count_distinct_tuple"): {
        "postgres": "VERIFIED",
        "mysql": "BLOCKED",
    },
    # Both targets count, deduplicate and compare Text, Bool, Float and
    # Decimal carriers by the group-key law (MySQL too).
    ("V_aggregate_blocked", "postgres_carriers"): {
        "postgres": "VERIFIED",
        "mysql": "VERIFIED",
    },
    ("V_aggregate_blocked", "sum_hidden_right"): {
        "postgres": "VERIFIED",
        "mysql": "BLOCKED",
    },
    # D70.05: generate_series is PostgreSQL only, alone or joined.
    ("Q_table_function_series", "ascending"): {
        "postgres": "VERIFIED",
        "mysql": "BLOCKED",
    },
    ("Q_table_function_series", "joined"): {
        "postgres": "VERIFIED",
        "mysql": "BLOCKED",
    },
    **{
        ("L_retained_collection", variant): {"postgres": "VERIFIED", "mysql": "BLOCKED"}
        for variant in ("unnest", "outer")
    },
    # D-S08-4: Collect is PostgreSQL only; MySQL refuses every Collect read.
    **{
        ("L_relation_collect", variant): {"postgres": "VERIFIED", "mysql": "BLOCKED"}
        for variant in COLLECT_VARIANTS
    },
    # Phase72 Lane E (Branch B): MySQL keeps Float GROUP BY refused (it kept
    # -0.0 and 0.0 apart beside a wide key) outside the Phase77 S07 cells.
    # PostgreSQL emits each of these programs (relation ORDER is open on
    # both, FLOAT_ON_BOTH_TARGETS).
    **{
        key: {"postgres": "VERIFIED", "mysql": "BLOCKED"}
        for key in (
            *(
                (FLOAT_CASE, variant)
                for variant in VARIANTS[FLOAT_CASE]
                if variant not in FLOAT_ON_BOTH_TARGETS
            ),
        )
    },
}


# E4: both targets emit Float field arithmetic (`ratio + ratio`).
PER_TARGET_STATUS["V_row_blocked", "float_arithmetic"] = {
    "postgres": "VERIFIED",
    "mysql": "VERIFIED",
}
# Both targets compare two Float reads.
PER_TARGET_STATUS["V_row_blocked", "float_comparison"] = {
    "postgres": "VERIFIED",
    "mysql": "VERIFIED",
}


def expected_status(case, variant, target=None):
    if target is not None and (case, variant) in PER_TARGET_STATUS:
        return PER_TARGET_STATUS[case, variant][target]
    if (case, variant) in MIGRATED_TO_SUCCESS:
        return "VERIFIED"
    if (case, variant) == ("Q_values_rows", "rejected"):
        return "BLOCKED"
    if case in {
        "V_row_blocked",
        "V_aggregate_blocked",
        "V_window_blocked",
        "V_result_blocked",
        "V_set_blocked",
    }:
        return "BLOCKED"
    return (
        "INPUT_REJECTED"
        if case == "K_emission_rejected"
        else "BLOCKED"
        if case in {"L_emission_blocked", "O_named_later"}
        else "VERIFIED"
    )


def generation_inputs(target):
    return [
        {"id": case, "variant": variant, **fixture(target, case, variant)}
        for case, variants in VARIANTS.items()
        for variant in variants
    ]


# Slice13: the finite installed-console witnesses. Each one drives the real
# installed `pietto emit-sql --project ...` command over an already-published
# fixture, so every console document must be byte-identical to the API record
# of the same (id, variant). Six public documents, four VERIFIED submissions.
CONSOLE_WITNESSES = (
    ("W1_table_text_output", "G_emission_table_bag", "bag", "table", "text", True),
    (
        "W2_fixed_bind_json_output",
        "R_fixed_direct",
        "table_bind",
        "table",
        "json",
        True,
    ),
    ("W3_imported_json", "N_imported_chain", "bag", "query", "json", False),
    ("W4_set_json", "S_set_forms", "union_all", "query", "json", False),
    (
        "W5_rejected_json",
        "K_emission_rejected",
        "duplicate_selector",
        "query",
        "json",
        False,
    ),
    ("W6_blocked_json", "L_emission_blocked", "missing_source", "query", "json", False),
)
CONSOLE_CASE = "CLI_console_emission"


def console_inputs(target):
    result = []
    for witness, case, variant, kind, presentation, output in CONSOLE_WITNESSES:
        item = fixture(target, case, variant)
        result.append(
            {
                "witness": witness,
                "id": case,
                "variant": variant,
                "kind": kind,
                "format": presentation,
                "output": output,
                "policy": item["policy"],
                "source_sha256": hashlib.sha256(
                    source_bytes(item["source"])
                ).hexdigest(),
                "contract_sha256": hashlib.sha256(
                    item["contract"].encode()
                ).hexdigest(),
            }
        )
    return result


# The closed CLI error vocabulary of the public emission family (Slice13).
CLI_ERROR_KINDS = frozenset(
    {
        "usage",
        "unsupported_dialect",
        "project_root",
        "config_read",
        "config_parse",
        "config_schema",
        "project_path",
        "project_glob",
        "project_resource",
        "source_read",
        "output_path",
        "output_write",
        "batch_output_limit",
        "batch_output_platform",
        "emission_contract_read",
        "emission_contract_schema",
        "emission_selector",
    }
)


def _need(value, message="invalid public artifact"):
    if not value:
        raise ValueError(message)


# One source of exact Q3/Date carriers beside a signed int4, for both targets.
TEMPORAL_FIELDS = (
    ("id", "Int", False),
    ("ts", "Timestamp", False),
    ("ts2", "Timestamp", True),
    ("d", "Date", False),
    ("d2", "Date", True),
    ("u", "UUID", False),
)


def text_column(kind, *, nullable=False, most=8, **storage):
    """The contract representation of a Text field over a column of ``kind``."""
    pg = kind.startswith("pg_")
    return {
        "storage": {"kind": kind, **storage},
        "nullable": nullable,
        "domain": {
            "kind": "text",
            "max_characters": most,
            "encoding": "UTF8" if pg else "utf8mb4",
            "collation": "C" if pg else "utf8mb4_0900_bin",
            "padding": "NO PAD",
        },
    }


def temporal_project(
    directory,
    target,
    body,
    *,
    representations=None,
    fields=TEMPORAL_FIELDS,
    entry="table result:",
    environment=(),
    modules=None,
):
    """Write ``entry`` (``body`` is its indented block) over ``fields``
    (default ``TEMPORAL_FIELDS``) with the base fixture's premises and
    ``environment`` after them, its contract beside it; ``representations``
    replaces named fields' contract representations and ``modules`` adds
    other modules beside main.pietto. Returns the modules and the contract."""
    contract = json.loads(fixture(target, "T_row_direct", "table_preserve")["contract"])
    pg = target == "postgres"
    physical = {
        "Int": (
            {"kind": "pg_int4" if pg else "my_int"},
            {"kind": "int_range", "min": "-2147483648", "max": "2147483647"},
        ),
        "Timestamp": (
            {"kind": "pg_timestamp" if pg else "my_datetime", "fractional_seconds": 6},
            {"kind": "timestamp"},
        ),
        "Date": ({"kind": "pg_date" if pg else "my_date"}, {"kind": "date"}),
        "UUID": (
            {"kind": "pg_uuid" if pg else "my_uuid_bytes"},
            {"kind": "uuid", "encoding": "standard_bytes"},
        ),
        "Decimal(9, 2)": (
            {"kind": "pg_numeric" if pg else "my_decimal", "precision": 9, "scale": 2},
            {"kind": "decimal", "precision": 9, "scale": 2},
        ),
        "Bool": ({"kind": "pg_bool" if pg else "my_bool01"}, {"kind": "bool01"}),
        "Float": (
            {"kind": "pg_float8" if pg else "my_double"},
            {"kind": "finite_float", "format": "binary64"},
        ),
        "Text": (
            {"kind": "pg_text"} if pg else {"kind": "my_varchar", "length": 40},
            {
                "kind": "text",
                "max_characters": 40,
                "encoding": "UTF8" if pg else "utf8mb4",
                "collation": "C" if pg else "utf8mb4_0900_bin",
                "padding": "NO PAD",
            },
        ),
    }
    given = representations or {}
    contract["sources"][0]["fields"] = [
        {
            "ordinal": i,
            "name": name,
            "column": name,
            "representation": given[name]
            if name in given
            else {
                "storage": physical[kind][0],
                "nullable": nullable,
                "domain": physical[kind][1],
            },
        }
        for i, (name, kind, nullable) in enumerate(fields)
    ]
    contract["environment"].extend(environment)
    source = (
        "shape Row:\n"
        + "".join(
            f"    {name}: {kind}{' | None' if nullable else ''}\n"
            for name, kind, nullable in fields
        )
        + f'source rows: Row = {target}.table("opaque.locator.not.sql")\n'
        + entry
        + "\n"
        + body
    )
    files = {"main.pietto": source, **(modules or {})}
    write_case(directory, files)
    (directory / "contract.json").write_bytes(encoded(contract))
    return files, encoded(contract)


def temporal_case(directory, target, body, policy="preserve_literals", **project):
    """`temporal_project`'s project compiled by `compile_case`."""
    files, contract = temporal_project(directory, target, body, **project)
    return compile_case(directory, files, contract, policy)


def write_case(directory, source):
    """Write the project configuration and the modules of ``source``."""
    directory.mkdir(parents=True, exist_ok=True)
    (directory / "pietto.toml").write_text(CONFIG)
    for name, content in sorted(source_files(source).items()):
        if Path(name).name != name or not name.endswith(".pietto"):
            raise ValueError("closed fixture module path required")
        (directory / name).write_text(content, encoding="utf-8", newline="\n")


def compile_case(directory, source, contract, policy="preserve_literals"):
    """The project files of ``source`` and the contract beside them, compiled
    by `pietto.compiler.compile_sql` for the definition named `result`;
    returns (None, the emission document's bytes)."""
    from pietto.compiler import compile_sql

    text = contract if type(contract) is str else contract.decode()
    write_case(directory, source)
    (directory / "contract.json").write_text(text, encoding="utf-8", newline="\n")
    main = source_files(source)["main.pietto"]
    (kind,) = re.findall(r"^(table|query) result\b", main, re.M)
    emission = compile_sql(
        directory,
        module="main.pietto",
        kind=kind,
        name="result",
        dialect=json.loads(text)["target"]["family"],
        emission_contract="contract.json",
        literal_policy={
            "preserve_literals": "preserve",
            "bind_safe_literals": "bind-safe",
        }[policy],
    )
    return None, emission.document


def file_emits(source, target):
    """Whether `emit-sql` emits the definition named `result` of one module as a
    single file, whose source string must name a table."""
    from _pietto_semantic_public import run

    source = source.replace(".locator.not.sql", ".rows")
    _, document = run("emit-sql", source, "--dialect", target)
    return "result" in {artifact["name"] for artifact in document["artifacts"]}


def installed_origins():
    """Wheel-relative origins of every pietto module this child actually loaded."""
    origins = {}
    prefix = Path(sys.prefix).resolve()
    for name, module in tuple(sys.modules.items()):
        if name == "pietto" or name.startswith("pietto."):
            filename = getattr(module, "__file__", None)
            if filename:
                path = Path(filename).resolve()
                if not path.is_relative_to(prefix) or "site-packages" not in path.parts:
                    raise ValueError("checkout production import")
                index = path.parts.index("site-packages")
                origins[name] = {
                    "member": "/".join(path.parts[index + 1 :]),
                    "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
                }
    return origins


def console_main(target, console):
    """Run the installed console entrypoint with real argv over real project files."""
    import contextlib
    import io
    import runpy

    console_path = Path(console).resolve()
    if not console_path.is_relative_to(Path(sys.prefix).resolve()):
        raise ValueError("foreign console")
    records = []
    for item, (_, case, variant, kind, presentation, output) in zip(
        console_inputs(target), CONSOLE_WITNESSES, strict=True
    ):
        fixture_item = fixture(target, case, variant)
        with TemporaryDirectory(prefix="console-", dir=Path.cwd()) as scratch:
            root = Path(scratch)
            (root / "pietto.toml").write_text(CONFIG)
            for name, content in sorted(source_files(fixture_item["source"]).items()):
                (root / name).write_text(content, encoding="utf-8")
            (root / "contract.json").write_text(
                fixture_item["contract"], encoding="utf-8"
            )
            artifact = root / "artifact.json"
            argv = [
                str(console_path),
                "emit-sql",
                "--project",
                root.name,
                "--module",
                "main.pietto",
                "--kind",
                kind,
                "--name",
                "result",
                "--dialect",
                target,
                "--emission-contract",
                "contract.json",
                "--format",
                presentation,
            ]
            if fixture_item["policy"] == "bind_safe_literals":
                argv += ["--literal-policy", "bind-safe"]
            if output:
                argv += ["--output", str(Path(root.name) / "artifact.json")]
            out = io.TextIOWrapper(io.BytesIO(), encoding="utf-8", newline="")
            err = io.StringIO()
            saved = sys.argv
            sys.argv = argv
            try:
                with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                    try:
                        runpy.run_path(str(console_path), run_name="__main__")
                    except SystemExit as exit_request:
                        code = exit_request.code
                        status = code if type(code) is int else 0 if code is None else 1
                    else:
                        status = 0
            finally:
                sys.argv = saved
            out.flush()
            stdout = out.buffer.getvalue().decode("utf-8")
            artifact_text = (
                artifact.read_text(encoding="utf-8") if artifact.exists() else None
            )
        # The receipt keeps the console document by SHA-256 against the API record
        # of the same input (whose full bytes the receipt already carries); only
        # the text presentation is retained verbatim.
        public = artifact_text if output else stdout
        records.append(
            {
                **item,
                "exit_code": status,
                "stderr": err.getvalue(),
                "stdout": stdout if presentation == "text" else None,
                "stdout_sha256": hashlib.sha256(stdout.encode()).hexdigest(),
                "artifact_sha256": None
                if artifact_text is None
                else hashlib.sha256(artifact_text.encode()).hexdigest(),
                "public_sha256": hashlib.sha256((public or "").encode()).hexdigest(),
            }
        )
    print(
        encoded(
            {
                "records": records,
                "origins": installed_origins(),
                "isolated": sys.flags.isolated,
                "probe_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                "config_sha256": hashlib.sha256(CONFIG.encode()).hexdigest(),
                "console_sha256": hashlib.sha256(console_path.read_bytes()).hexdigest(),
            }
        ).decode(),
        end="",
    )


def main():
    if sys.flags.isolated != 1 or sys.argv[1:2] not in (["postgres"], ["mysql"]):
        raise ValueError("closed isolated emission probe required")
    if len(sys.argv) == 4 and sys.argv[2] == "console":
        console_main(sys.argv[1], sys.argv[3])
        return
    if len(sys.argv) != 2:
        raise ValueError("closed isolated emission probe required")
    target = sys.argv[1]
    records = []
    for item in generation_inputs(target):
        with TemporaryDirectory(prefix="emission-", dir=Path.cwd()) as scratch:
            # The installed package's public compile API (R-L5-6).
            _, data = compile_case(
                Path(scratch), item["source"], item["contract"], item["policy"]
            )
            records.append(
                {
                    "id": item["id"],
                    "variant": item["variant"],
                    "source_sha256": hashlib.sha256(
                        source_bytes(item["source"])
                    ).hexdigest(),
                    "contract_sha256": hashlib.sha256(
                        item["contract"].encode()
                    ).hexdigest(),
                    "public": data.decode(),
                    "public_sha256": hashlib.sha256(data).hexdigest(),
                }
            )
    print(
        encoded(
            {
                "records": records,
                "origins": installed_origins(),
                "isolated": sys.flags.isolated,
                "probe_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                "config_sha256": hashlib.sha256(CONFIG.encode()).hexdigest(),
            }
        ).decode(),
        end="",
    )


if __name__ == "__main__":
    main()
