"""S05 named admitted domain; fixture/oracle owners remain independently authored."""

from typing import Any

import _pietto_sql_emission as emission

# A mechanism denominator, not a Cartesian promise about operator scalar domains.
CASES = (
    ("G_emission_table_bag", "bag"),
    ("G_scan_row_domains", "partitioned_root"),
    ("I_emission_table_empty", "empty"),
    ("N_imported_chain", "bag"),
    ("N_imported_chain", "empty"),
    ("O_named_later", "self_join"),
    ("R_fixed_direct", "table_preserve"),
    ("S_fixed_named", "imported_bind"),
    ("T_row_direct", "query_bind"),
    ("T_row_direct", "empty_preserve"),
    ("U_row_named", "imported_bind"),
    ("W_join_shapes", "cross"),
    ("W_join_shapes", "inner"),
    ("W_join_shapes", "semi"),
    ("W_join_shapes", "anti"),
    ("W_join_values", "left_marker"),
    ("W_join_values", "right_accumulated"),
    ("V_join_full", "null_keys"),
    ("X_aggregate_global", "bag"),
    ("X_aggregate_global", "empty"),
    ("X_aggregate_global", "all_null"),
    ("X_aggregate_grouped", "hidden"),
    ("X_aggregate_grouped", "empty"),
    ("Z_aggregate_composition", "imported"),
    ("A_window_ranking", "peers"),
    ("A_window_distribution", "spread"),
    ("A_window_navigation", "offsets"),
    ("A_window_frame", "rows"),
    ("A_window_frame", "range"),
    ("A_window_groups", "exclude"),
    ("A_window_qualify", "hidden"),
    ("O_result_distinct", "hidden_group"),
    ("O_result_order", "ordinary_desc"),
    ("O_result_limit", "zero"),
    ("O_result_limit", "inner_then_filter"),
    ("O_result_window", "qualify_order_limit"),
    *(("S_set_forms", form) for form in emission.VARIANTS["S_set_forms"]),
    ("S_set_multiplicity", "empty_left"),
    ("S_set_boundaries", "ordered_operands"),
    ("S_set_producers", "grouped_union"),
    ("O_named_later", "two_facades"),
)


def expected(target, case, variant):
    """Read independent fixture semantics, never proposed output facts or PASS."""
    import _pietto_target_conformance_cases as oracle

    ordered = False
    if case == "G_scan_row_domains":
        rows, _, _, ordered = oracle.row_domain_expectation(target, variant)
    elif case in {"R_fixed_direct", "S_fixed_named"}:
        rows = oracle.fixed_rows(
            target, named=case == "S_fixed_named", empty=variant.startswith("empty")
        )
    elif case in {"T_row_direct", "U_row_named"}:
        rows = (
            oracle.truth_rows(target)
            if (case, variant) == ("T_row_direct", "truth_table")
            else oracle.row_result_rows(target, empty=variant.startswith("empty"))
        )
    elif case in {"W_join_shapes", "W_join_values", "V_join_full"}:
        rows = oracle.join_rows(variant, target)
    elif (case, variant) in oracle.MIGRATED_JOIN_ROWS:
        rows = oracle.MIGRATED_JOIN_ROWS[case, variant]
    elif case in emission.AGGREGATE_CASES:
        rows = oracle.aggregate_rows(target, case, variant)
    elif case in emission.WINDOW_CASES:
        rows = oracle.WINDOW_EXPECTATIONS[oracle.window_key(case, variant)]
    elif case in emission.SET_CASES or (case, variant) in oracle.SET_MIGRATED:
        rows, _, _, _, ordered = oracle.set_expectation(target, case, variant)
    elif case in emission.RESULT_CASES or (case, variant) in oracle.RESULT_MIGRATED:
        rows, _, _, _, ordered = oracle.result_expectation(target, case, variant)
    else:
        rows = (
            oracle.chain_rows
            if case in {"N_imported_chain", "M_named_chain", "O_named_later"}
            else oracle.emission_rows
        )(target, empty=variant == "empty")
    return rows, ordered


def seven_rows(target, precision=39) -> tuple[tuple[Any, ...], ...]:
    import _pietto_results_product as product

    rows = product.temporal_rows(target, mixed=True)
    if precision == 65:
        for row in rows:
            row[8] = product.decimal_literal(10**65 - 1, 30)
    return (*map(tuple, rows), tuple(rows[0]), (None,) * 9)


# -- S10 nested rows (D71.11): pg_column_arrays_v1 from a real PostgreSQL Collect

IBT = (("i", "Int8", False), ("b", "Bool", True), ("t", "Text", True))
WIDTHS = (("w4", "Int4", False), ("w2", "Int2", True))
# name: (children, collected options, physical description, Arrow fields).
NESTED_SHAPES: dict[str, Any] = {
    "captured": (IBT, {}),
    "closed": (IBT, {"closed": True}),
    "ordered": (IBT, {"ordered": True}),
    "widths": (WIDTHS, {}),
}
IBT_DESCRIPTION = [["renamed", 20], ["c", 20], ["i", 1016], ["b", 1000], ["t", 1009]]
IBT_FIELDS = [
    ["renamed", "int64", False],
    ["c", "list<item: struct<i: int64 not null, b: bool, t: string> not null>", False],
]
NESTED_DESCRIPTIONS = {
    "captured": IBT_DESCRIPTION,
    "closed": IBT_DESCRIPTION,
    "ordered": IBT_DESCRIPTION,
    "widths": [["renamed", 20], ["c", 20], ["w4", 1007], ["w2", 1005]],
}
NESTED_FIELDS = {
    "captured": IBT_FIELDS,
    "closed": IBT_FIELDS,
    "ordered": IBT_FIELDS,
    "widths": [
        ["renamed", "int64", False],
        ["c", "list<item: struct<w4: int32 not null, w2: int16> not null>", False],
    ],
}


# -- S11 (D71.11): real zero parent rows and an all-[] result; the S11 steps
# run on the C exports of each nested result (`_pietto_results_nested_interop`).

NESTED_SHAPES["no_parents"] = (IBT, {"where": "rows.id > 100"})
NESTED_SHAPES["all_empty"] = (IBT, {"kid_where": "kids.seq > 9"})
for _name in ("no_parents", "all_empty"):
    NESTED_DESCRIPTIONS[_name] = IBT_DESCRIPTION
    NESTED_FIELDS[_name] = IBT_FIELDS
