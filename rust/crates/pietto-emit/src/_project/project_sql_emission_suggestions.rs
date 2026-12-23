//! Mirror of `pietto._project.project_sql_emission_suggestions` (`src/pietto/_project/project_sql_emission_suggestions.py`, 560 lines; Pietto 191f0eed).

use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

use crate::_project::project_sql_emission_ast::PREMISE_VALUES;
use crate::_project::project_sql_emission_contract::{CODES, RELEASES};
use crate::_project::project_sql_emission_windows as windowing;
use pietto_project_core::_project::project_completed_semantics::SINGLE_FILE;

fn lookup<'a>(table: &[(&str, &'a str)], key: &str) -> Option<&'a str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// py: `_project/project_sql_emission_suggestions.py:11` (`canonical(value).decode("utf-8")`)
pub fn canonical_text(value: &Value) -> String {
    let bytes = pyvalue::json::dumps_canonical(value).expect("a premise document is JSON");
    String::from_utf8(bytes).expect("canonical() writes UTF-8")
}

fn premise_text(key: &str, scope: &str, value: Value) -> String {
    let s = |t: &str| Key::Str(PyStr::from(t));
    canonical_text(&Value::Object(vec![
        (s("key"), Value::Str(PyStr::from(key))),
        (s("scope"), Value::Str(PyStr::from(scope))),
        (s("value"), value),
    ]))
}

/// py: `_project/project_sql_emission_suggestions.py:15`
pub fn _specific_hint(detail: &str, family: &str) -> Option<String> {
    for (key, values) in PREMISE_VALUES {
        let value = lookup(values, family).expect("PREMISE_VALUES[key][family]");
        let premise = premise_text(key, "statement", Value::Str(PyStr::from(value)));
        if detail == format!("{key}_declaration_missing") {
            return Some(format!("add {premise} to \"environment\""));
        }
        if detail == format!("{key}_declaration_mismatch") || detail == format!("{key}_mismatch") {
            return Some(format!("the reviewed {family} value is {premise}"));
        }
    }
    if matches!(
        detail,
        "row_domain_matches_declaration_required" | "read_only_object_declaration_required"
    ) {
        let key = detail
            .strip_suffix("_declaration_required")
            .unwrap_or(detail);
        let premise = premise_text(key, "source", Value::Bool(true));
        return Some(format!("add {premise} to the source's \"premises\""));
    }
    if detail == "complete_ordered_source_schema_required" {
        return Some(
            "map every field of the source's shape once in \"fields\", in shape order; related lists the fields left out or out of order".to_owned(),
        );
    }
    if detail == "target_release_not_reviewed" {
        let release = lookup(RELEASES, family).expect("RELEASES[family]");
        return Some(format!("the reviewed {family} release is \"{release}\""));
    }
    if detail == "order" {
        return Some(
            "without GROUP BY, a key must be an input field, a restated selected expression or a selected let name, of a type that orders".to_owned(),
        );
    }
    if matches!(
        detail,
        "arithmetic_outside_physical_range"
            | "unary_result_outside_physical_range"
            | "abs_result_outside_physical_range"
    ) {
        if family == "postgres" {
            return Some(
                "every value of this result lies outside a signed 64-bit integer, so PostgreSQL's checked bigint operation could only fail".to_owned(),
            );
        }
        return Some(
            "an Int field ranges over its whole storage type; its declared int_range does not narrow that, so the result must fit a signed 64-bit integer".to_owned(),
        );
    }
    None
}

/// `_ACTIONS[detail]` after the module body merged `_GROUPS` into it (the module asserts the two are disjoint).
fn action(detail: &str) -> Option<&'static str> {
    lookup(_ACTIONS, detail).or_else(|| {
        _GROUPS
            .iter()
            .find(|(details, _)| details.contains(&detail))
            .map(|(_, action)| *action)
    })
}

/// py: `_project/project_sql_emission_suggestions.py:64` (frozensets as sorted slices: only membership is read)
pub const _GROUPS: &[(&[&str], &str)] = &[
    (
        &[
            "aggregate_projection_denominator",
            "aggregate_projection_drift",
            "capture_outside_read_scope",
            "captured_field_outside_scope",
            "collect_children_drift",
            "collect_order_key_not_visible",
            "collect_ordinal_inside_distinct",
            "collect_read_drift",
            "collect_terminal_without_order",
            "collect_terminal_without_ordinal",
            "distinct_boundary_evidence_missing",
            "distinct_over_nested_group",
            "distinct_tuple_includes_hidden_value",
            "element_read_outside_list_scope",
            "expression_block_producer_not_realized",
            "expression_block_use_outside_scope",
            "inline_let_without_body",
            "inline_read_without_capture",
            "let_export_expression_drift",
            "list_read_outside_stage_scope",
            "match_reference_outside_pre_match_scope",
            "named_producer_not_realized",
            "order_boundary_evidence_missing",
            "order_expression_inventory_drift",
            "order_item_inventory_drift",
            "order_over_nested_group",
            "order_use_inventory_drift",
            "order_value_port_missing",
            "projection_export_conflict",
            "reference_outside_its_admitted_scope",
            "reference_outside_stage_scope",
            "result_boundary_input_drift",
            "result_boundary_output_drift",
            "result_helper_port_not_bound",
            "result_projection_not_a_closed_stage",
            "result_projection_port_drift",
            "result_terminal_denominator",
            "result_terminal_drift",
            "result_visible_tuple_drift",
            "scalar_read_column_not_realized",
            "selected_body_not_last",
            "set_column_inventory_drift",
            "set_inventory_drift",
            "set_operand_inventory_drift",
            "set_operand_terminal_not_bound",
            "set_operand_use_not_bound",
            "set_terminal_denominator",
            "stage_carry_port_drift",
            "stage_export_denominator",
            "stage_export_not_bound",
            "stage_input_not_bound",
            "stage_terminal_denominator",
            "values_column_inventory_drift",
            "values_inventory_drift",
        ],
        "Re-emit from the original checked project and emission contract. If this correspondence error persists, report its code and detail; do not edit generated SQL or metadata.",
    ),
    (
        &[
            "generated_structure_limit",
            "parameter_occurrence_limit",
            "public_artifact_byte_limit",
            "sql_byte_limit",
        ],
        "Reduce the selected query structure, parameter occurrences or output size to fit the reviewed emission limits; do not bypass the limit.",
    ),
    (
        &[
            "any_reference_logical_type_or_null_drift",
            "avg_result_logical_type_or_argument_drift",
            "captured_field_logical_type_drift",
            "captured_field_null_drift",
            "comparison_result_not_bool",
            "count_result_not_non_null_int",
            "decimal_result_outside_physical_range",
            "distinct_field_temporal_physical_representation_mismatch",
            "distinct_field_uuid_physical_representation_mismatch",
            "element_read_logical_type_drift",
            "element_read_null_drift",
            "empty_membership_not_non_null_bool",
            "existence_result_not_non_null_bool",
            "extrema_result_logical_type_drift",
            "extrema_result_must_admit_empty_input_null",
            "filtered_count_result_not_non_null_int",
            "filtered_sum_result_not_non_null_int",
            "first_last_result_logical_type_drift",
            "float_result_not_finite",
            "group_key_logical_type_or_null_drift",
            "group_key_outside_bool_domain",
            "group_key_temporal_physical_representation_mismatch",
            "group_key_uuid_physical_representation_mismatch",
            "group_test_result_not_non_null_bool",
            "join_output_nullability_drift",
            "join_port_logical_type_drift",
            "list_operation_type_drift",
            "literal_leaf_representation",
            "logical_operand_outside_bool_domain",
            "lpad_width_outside_physical_range",
            "null_test_result_not_non_null_bool",
            "nullability_mismatch",
            "physical_storage_or_domain_mismatch",
            "pre_match_port_nullability_drift",
            "predicate_root_not_bool",
            "pstdev_result_logical_type_or_argument_drift",
            "pvariance_result_logical_type_or_argument_drift",
            "quantile_result_logical_type_or_argument_drift",
            "reference_logical_type_or_null_drift",
            "relation_membership_result_not_nullable_bool",
            "round_result_outside_physical_range",
            "scalar_read_type_mismatch",
            "set_column_logical_type_drift",
            "set_column_nullability_drift",
            "set_column_physical_representation_mismatch",
            "stddev_result_logical_type_or_argument_drift",
            "string_agg_result_logical_type_drift",
            "substring_index_outside_physical_range",
            "sum_result_logical_type_or_argument_drift",
            "text_length_outside_physical_range",
            "unary_logical_type_mismatch",
            "unary_result_representation",
            "values_cell_representation",
            "variance_result_logical_type_or_argument_drift",
            "window_default_integer_out_of_signed64_range",
            "window_distribution_result_not_float",
            "window_frame_offset_out_of_signed64_range",
            "window_order_comparison_domain_unsupported",
            "window_partition_comparison_domain_unsupported",
            "window_range_boundary_out_of_signed64_range",
            "window_range_key_domain_out_of_storage_range",
            "window_rank_result_not_non_null_int",
            "window_result_logical_type_drift",
            "window_value_domain_out_of_storage_range",
        ],
        "Use an expression whose result fits its actual source carrier, logical type and nullability. Keep unsupported expressions in check/plan; changing the contract or forcing a cast does not establish that proof.",
    ),
    (
        &[
            "avg_int_range_evidence_missing",
            "decimal_aggregate_range_proof_missing",
            "decimal_source_carrier_missing",
            "expression_logical_type_evidence_missing",
            "float_aggregate_finite_result_proof_missing",
            "float_carrier_missing",
            "group_key_decimal_parameters_missing",
            "group_key_int_range_evidence_missing",
            "group_key_text_comparison_domain_missing",
            "int_range_proof_missing",
            "join_port_logical_type_evidence_missing",
            "limit_static_evidence_missing",
            "logical_temporal_or_uuid_meaning_missing",
            "logical_type_evidence_missing",
            "lpad_result_bound_missing",
            "match_condition_evidence_missing",
            "match_reference_logical_type_missing",
            "membership_condition_missing",
            "membership_typed_null_context_missing",
            "order_direction_evidence_missing",
            "set_operand_field_representation_missing",
            "substring_result_bound_missing",
            "sum_int_aggregate_range_proof_missing",
            "text_case_result_bound_missing",
            "text_concat_result_bound_missing",
            "text_length_bound_missing",
            "text_replace_result_bound_missing",
            "window_bucket_static_evidence_missing",
            "window_count_parameter_evidence_missing",
            "window_default_static_evidence_missing",
            "window_frame_bound_evidence_missing",
            "window_frame_offset_evidence_missing",
            "window_offset_static_evidence_missing",
            "window_order_direction_evidence_missing",
            "window_policy_evidence_missing",
            "window_position_static_evidence_missing",
            "window_range_arithmetic_evidence_missing",
            "window_result_anchor_missing",
            "window_value_argument_evidence_missing",
        ],
        "Keep this expression in check/plan, or select a direct field with a reviewed carrier: the compiler lacks the required proof. Do not invent a range, meaning or bound in the contract.",
    ),
    (
        &[
            "decimal_comparison_parameter_conflict",
            "field_domain_premise_mismatch",
            "inconsistent_declared_scope",
            "mysql_window_count_exceeds_target_resource_limit",
            "predicate_retention_effects_changed",
            "set_column_decimal_parameter_mismatch",
            "set_column_text_domain_mismatch",
            "target_evidence_scope_conflict",
            "text_comparison_domain_conflict",
        ],
        "Make the source and contract describe the same actual carrier and target premises. Keep incompatible operations separate; do not discard a conflicting requirement to force emission.",
    ),
    (
        &[
            "negative_original_target_evidence",
            "original_enforcement_not_fulfilled",
            "original_profile_composition_unresolved",
        ],
        "Choose a target whose reviewed capabilities satisfy the original requirement, or keep this declaration in check/plan. Do not drop the requirement.",
    ),
    (
        &[
            "any_predicate_requires_bool",
            "arithmetic_requires_signed_int_operands",
            "between_type_pair_not_admitted",
            "binary_operator_not_admitted",
            "cast_realization_not_admitted",
            "comparison_operator_not_admitted",
            "comparison_type_pair_not_admitted",
            "conditional_realization_not_admitted",
            "date_trunc_unit_not_a_static_supported_text",
            "decimal_direct_source_operands_required",
            "decimal_scale_mismatch",
            "float_division_not_realized",
            "float_literal_operands_required",
            "float_remainder_exact_binary64_not_realized",
            "like_text_domain_not_admitted",
            "list_operation_operand_not_admitted",
            "literal_type_or_sign_context_not_supported",
            "logical_operands_require_bool",
            "membership_realization_not_admitted",
            "membership_type_pair_not_admitted",
            "operator_not_implemented_in_slice6",
            "relation_membership_width_not_one",
            "round_scale_not_a_static_supported_int",
            "row_expression_not_admitted_in_slice6",
            "scalar_call_signature_not_admitted",
            "scalar_expression_not_in_literal_sign_domain",
            "typed_null_sign_not_admitted",
            "unary_not_requires_bool_operand",
            "unary_operator_not_admitted",
            "unary_sign_requires_int_operand",
        ],
        "Use an already supported scalar form with its reviewed operand carriers, or keep this expression in check/plan. Do not use a cast or a different contract to force emission.",
    ),
    (
        &[
            "aggregate_argument_not_a_direct_established_field",
            "aggregate_function_not_promised_in_slice8",
            "distinct_field_comparison_domain_unsupported",
            "first_last_order_key_outside_reviewed_order_domain",
            "group_key_type_outside_reviewed_comparison_domain",
            "hidden_strict_fd_order_approved_non_support",
            "non_field_projection_or_later_shape",
            "order_carrier_not_recognized",
            "order_comparison_domain_unsupported",
            "order_expression_requires_established_port",
            "representation_not_in_initial_domain",
            "scalar_meaning_requires_field_projection",
            "set_body_shape_not_admitted",
            "string_agg_argument_requires_postgres_text",
        ],
        "Use a reviewed direct projection or grouping/order/set form with matching carriers, or keep this declaration in check/plan; do not widen equality or coerce operands to force emission.",
    ),
    (
        &[
            "full_join_condition_not_an_equality",
            "full_join_condition_not_an_equality_tree",
            "full_join_condition_uses_or",
            "full_join_equality_operand_not_a_direct_field",
            "full_join_equality_outside_reviewed_int_domain",
            "full_join_equality_within_one_input",
            "full_join_requires_cross_input_equality",
            "match_binary_operator_not_admitted",
            "match_comparison_operator_not_admitted",
            "match_condition_not_in_row_domain",
            "mysql_full_join_approved_non_support",
        ],
        "For FULL JOIN use direct == comparisons between fields of the two inputs. Combine supported equalities with and. Check the target's comparison domains for other joins.",
    ),
    (
        &[
            "aggregate_composition_not_admitted_on_target",
            "collect_not_admitted_on_target",
            "group_key_type_not_admitted",
            "list_operation_not_admitted_on_target",
            "mysql_correlated_order_or_limit_read_not_admitted",
            "query_parameter_type_not_admitted_on_target",
            "table_function_not_admitted_on_target",
            "unnest_not_admitted_on_target",
            "zero_physical_source_not_admitted_on_target",
        ],
        "Keep this declaration in check/plan or select an artifact using the forms reviewed for the requested target. Do not relabel the target or source carrier to bypass this refusal.",
    ),
    (
        &[
            "window_argument_role_not_realized_yet",
            "window_default_literal_kind_not_realized_yet",
            "window_frame_unit_not_promised_in_phase66",
            "window_from_last_approved_non_support_in_phase66",
            "window_function_not_promised_in_phase66",
            "window_ignore_nulls_approved_non_support_in_phase66",
            "window_parameter_value_kind_not_realized_yet",
        ],
        "Use the documented window function, argument and frame surface for this target, or keep this window in check/plan; unsupported modifiers cannot be enabled by a contract premise.",
    ),
    (
        &[
            "active_output_unavailable",
            "call_authority_unavailable",
            "distinct",
            "expression_evidence_unavailable",
            "group",
            "ir_stage",
            "join",
            "limit",
            "qualify",
            "satisfying",
            "semantic_result_unsuccessful",
            "set_operation",
            "static_source_unavailable",
            "window",
        ],
        "Run check --project and resolve the declaration diagnostics or missing planning prerequisite, then emit again. Keep a still-unsupported declaration in check/plan rather than fabricating plan evidence.",
    ),
    (
        &[
            "aggregate_projection_outside_result_scope",
            "aggregate_result_denominator",
            "aggregate_result_port_drift",
            "any_producer_not_realized",
            "any_reference_outside_input_scope",
            "any_reference_outside_lexical_scope",
            "group_key_outside_pre_aggregate_input",
            "group_key_result_port_drift",
            "join_input_terminal_drift",
            "join_input_use_not_bound",
            "join_predecessor_not_realized",
            "join_predecessor_port_drift",
            "limit_boundary_evidence_missing",
            "nested_read_without_group",
            "relationship_equality_not_retained",
            "relationship_equality_outside_pre_match_scope",
            "unnest_children_drift",
            "unnest_collect_drift",
            "unnest_input_use_not_bound",
            "unnest_join_ambiguity",
            "unnest_join_kind_drift",
            "unnest_source_not_in_left_input",
            "unnest_source_not_nested",
            "unnest_withheld_port_drift",
            "unnest_without_left_input",
            "window_export_denominator",
            "window_order_outside_pre_window_input",
            "window_partition_outside_pre_window_input",
            "window_projection_drift",
            "window_projection_outside_result_scope",
            "window_projection_reads_non_window_port",
            "window_result_port_drift",
            "window_value_outside_pre_window_input",
        ],
        "Re-emit from the original checked project and emission contract. If this correspondence error persists, report its code and detail; do not edit generated SQL or metadata.",
    ),
    (
        &[
            "match_condition_root_not_bool",
            "postgres_window_structural_argument_out_of_int32_range",
            "relationship_equality_type_pair_drift",
            "table_function_binding_unrepresentable",
        ],
        "Use a value within the reviewed logical and physical domain for this operation. Keep unsupported arguments in check/plan; do not change the contract to claim a different carrier.",
    ),
    (
        &[
            "aggregate_argument_signature_not_admitted",
            "aggregate_requires_its_authored_argument",
            "distinct_field_equivalence_unsupported",
            "sum_avg_result_realization_rule_not_reviewed_in_phase66",
            "window_argument_signature_not_admitted",
        ],
        "Use the reviewed argument and result carrier for the selected aggregate, window or equality operation, or keep this declaration in check/plan.",
    ),
    (
        &[
            "aggregate_result_logical_type_evidence_missing",
            "group_key_logical_type_evidence_missing",
            "window_named_declaration_evidence_missing",
            "window_result_logical_type_evidence_missing",
        ],
        "Run check --project and retain the source declaration that establishes this type or window. If the compiler still cannot prove it, keep the expression in check/plan; do not fabricate evidence.",
    ),
];

/// py: `_project/project_sql_emission_suggestions.py:468`
pub const _ACTIONS: &[(&str, &str)] = &[
    (
        "merged_expression_exceeds_target_resource_limit",
        "The server puts each table, query and let into every read of it, so a value that each step reads twice doubles at each step, here past 100000 expression nodes in one SELECT. Read the repeated value once, aggregate between the steps, or split the query.",
    ),
    (
        "mysql_select_nesting_exceeds_target_resource_limit",
        "MySQL takes at most 64 SELECTs inside one another, and each let, filter, table or query that is read through another is one more. Put several lets into one expression, read fewer tables through one another, or split the query.",
    ),
    (
        "mysql_relation_copies_exceed_target_resource_limit",
        "MySQL writes a table, query or let again for each read of it, here more than 30000 SELECTs with a JOIN counting as ten; a FULL JOIN reads its inputs twice. Read each relation once at each step, or split the query.",
    ),
    (
        "join_input_source_field_not_bound",
        "Map every field of the JOIN input shape in the emission contract, in shape order, using its actual physical column.",
    ),
    (
        "join_input_field_representation_missing",
        "Use a source shape with an admitted representation for every JOIN input field; omitting an unsupported field only in SELECT does not establish that representation.",
    ),
    (
        "mysql_bool_window_result_representation_not_supported_in_phase66",
        "Keep this Bool window result in check/plan; the current MySQL window path does not establish its required Bool representation.",
    ),
    (
        "mysql_window_integer_result_origin_not_supported_in_phase66",
        "Use a reviewed direct-source Int argument for this MySQL window, or keep the computed argument in check/plan; its result carrier has not been established.",
    ),
    (
        "unnest_child_leaf_not_admitted",
        "Use an admitted Int, Bool or bounded Text collection child for Unnest; wider child types remain outside this execution/emission path.",
    ),
    (
        "source_mapping_missing",
        "Add the selected source's exact module/kind/name selector and actual physical relation to the emission contract.",
    ),
    (
        "source_family_mismatch",
        "Use a dialect and contract target matching the actual selected sources; do not relabel a source from another database family.",
    ),
    (
        "source_identifier_unrepresentable",
        "Map the source to its actual physical relation using identifiers supported by the requested target; do not substitute a different relation.",
    ),
    (
        "column_identifier_unrepresentable_or_colliding",
        "Map each source field to its actual physical column, using distinct target-representable identifiers; do not invent columns or aliases in the contract.",
    ),
    (
        "output_label_unrepresentable",
        "Choose a projection label within the requested target's identifier limits.",
    ),
    (
        "validated_decimal_parameters_missing",
        "Declare this field, or the type alias it uses, as Decimal(p, s) with the precision and scale of its column, such as Decimal(12, 2); a plain Decimal has none to match the contract.",
    ),
    (
        "set_row_equivalence_domain_unsupported",
        "Use Int, Bool, Text, Decimal or Float with exact matching carriers. On MySQL a Float set, a window distribution result included, is limited to UNION ALL, and Timestamp to UNION ALL/DISTINCT; keep other unreviewed set carriers in check --project.",
    ),
    (
        "conditional_count_not_admitted_on_target",
        "Check the predicate and operands of this conditional count on MySQL, or try PostgreSQL.",
    ),
    (
        "conditional_test_reads_no_field",
        "Test a field of the member, such as `if o.paid`: a test that reads no field is the same for every row.",
    ),
    (
        "group_test_not_admitted_on_target",
        "Check the member predicate of this group test on MySQL, or try PostgreSQL.",
    ),
    (
        "group_test_reads_no_field",
        "Test a field of the member, such as `any(o.paid for o in group)`: a test that reads no field is the same for every row.",
    ),
    (
        "join_shape_not_admitted_in_slice7",
        "Use the admitted JOIN shape and scalar SELECT projection, or keep this query in check/plan; complex ON, joined LET and WHERE sites remain separately restricted.",
    ),
    (
        "scalar_projection_requires_later_slice",
        "Use an admitted scalar SELECT projection; keep other unsupported expression sites in check/plan.",
    ),
    (
        "offset_range_requires_exactly_one_order_key",
        "Use exactly one reviewed ORDER key for an offset RANGE frame, or keep this frame in check/plan.",
    ),
    (
        "offset_range_requires_a_non_null_order_key",
        "Use a non-null signed-Int ORDER key for an offset RANGE frame; do not declare a nullable source non-null in the contract.",
    ),
    (
        "offset_range_requires_a_signed_int_order_key",
        "Use a signed-Int ORDER key for an offset RANGE frame, or keep the frame in check/plan.",
    ),
    (
        "count_distinct_tuple_not_admitted_on_target",
        "For a MySQL distinct tuple use direct Int, Bool or binary-collated NO PAD Text fields. Check other tuples for PostgreSQL.",
    ),
    (
        "first_last_not_admitted_on_target",
        "Emit this first or last for PostgreSQL, or keep it in check/plan: this first or last form is not admitted on MySQL yet.",
    ),
    (
        "quantile_not_admitted_on_target",
        "Emit this median or quantile for PostgreSQL, or keep it in check/plan: MySQL has no interpolated percentile.",
    ),
    (
        "rewrite_rules_not_admitted_on_target",
        "MySQL emission takes --rewrite-rules off only; rewrite rules are reviewed for PostgreSQL 18.6",
    ),
    (
        "stddev_int_not_admitted_on_target",
        "Emit this Int stddev for PostgreSQL, or keep it in check/plan: MySQL computes an integer deviation in DOUBLE, which loses Int accuracy; casting the input does not restore it.",
    ),
    (
        "variance_int_not_admitted_on_target",
        "Emit this Int variance for PostgreSQL, or keep it in check/plan: MySQL computes an integer variance in DOUBLE, which loses Int accuracy; casting the input does not restore it.",
    ),
    (
        "pvariance_int_not_admitted_on_target",
        "Emit this Int pvariance for PostgreSQL, or keep it in check/plan: MySQL computes an integer variance in DOUBLE, which loses Int accuracy; casting the input does not restore it.",
    ),
    (
        "pstdev_int_not_admitted_on_target",
        "Emit this Int pstdev for PostgreSQL, or keep it in check/plan: MySQL computes an integer deviation in DOUBLE, which loses Int accuracy; casting the input does not restore it.",
    ),
    (
        "mysql_stored_relation_read_twice",
        "Read this relation at most twice in the statement, and once a relation that picks among tied rows (a limit, a row_number, ntile, lag, lead, first_value, last_value or nth_value window, or a rows frame), an INTERSECT or EXCEPT or a relation whose SQL holds a parameter, or emit it for PostgreSQL: MySQL 8.4.12 keeps a grouped, DISTINCT, windowed or limited relation, a set operation, VALUES, a FULL JOIN or a relation with a subquery output in one temporary table for the whole statement and loses rows of a second read once that table leaves memory, so Pietto gives each of two reads its own copy of the relation; a third copy would cost more than twice the time, and two copies of a relation that picks among tied rows could differ.",
    ),
    (
        "mysql_every_row_relation_read_twice",
        "Select a column of this relation that is never None for a row that exists, such as its table's key, so that the outer JOIN tests that column and the relation needs no LIMIT 18446744073709551615, or read it at most twice, or emit it for PostgreSQL: MySQL 8.4.12 keeps the limited relation in one temporary table for the whole statement and loses rows of a second read once that table leaves memory, so Pietto gives each of two reads its own copy of the relation.",
    ),
    (
        "window_aggregate_approved_non_support_on_mysql",
        "For a MySQL sum or avg window use a direct signed Int field. Check this aggregate window for PostgreSQL.",
    ),
    (
        "zero_column_stage_not_admitted_on_target",
        "Give the source's shape a field and map it in the contract, or keep this declaration in check/plan: a WHERE or JOIN carries every field of its input, and its CTE cannot have an empty column list (MySQL has no SELECT without a column).",
    ),
];

/// py: `_project/project_sql_emission_suggestions.py:506`
pub const _MYSQL_SUM_INT: &str = "On MySQL, the project sum(Int) forms that emit are listed in docs/language.md#mysql-project-sumint-forms.";

/// The conditional sum that MySQL has no range proof for, in the queries that it checks at run time.
pub const MYSQL_CONDITIONAL_SUM: &str = "`sum(x.qty for x in group if test)` in three queries or `let` blocks: select `v = qty if test else None`, then `total = sum(v * 1)`, then `coalesce(total, 0)`";

/// The way past a B1003, B1004 or B1005 refusal of a project, in user words. Another code with these
/// details keeps its general action.
pub(crate) fn named_way(code: &str, detail: &str, family: &str) -> Option<String> {
    let owner = match detail {
        "decimal_aggregate_range_proof_missing" | "sum_int_aggregate_range_proof_missing" => {
            "PIE-B1004"
        }
        "decimal_comparison_parameter_conflict" => "PIE-B1005",
        _ => "PIE-B1003",
    };
    if code != owner {
        return None;
    }
    let one_source = if family == "mysql" {
        " and in a query that reads one source with no clause but `where`"
    } else {
        ""
    };
    let way = match detail {
        "comparison_type_pair_not_admitted" => format!(
            "Compare two values of one type and carrier. In place of a Text or number literal beside a Date \
             or Decimal field, read a header parameter of the field's type, such as `query q(since: \
             Date):` with `where shipped >= since`, outside `any(...)`{one_source}; otherwise, \
             {SINGLE_FILE}."
        ),
        "decimal_comparison_parameter_conflict" => format!(
            "A project compares only Decimals of one precision and scale. Declare a header parameter with \
             those of its field; otherwise, {SINGLE_FILE}."
        ),
        "decimal_aggregate_range_proof_missing" if family == "mysql" => format!(
            "A MySQL project emits a Decimal sum only of a field read directly, over every row of one source \
             with a non-null unique Int key and no `where`, `group by` or JOIN, where it can prove that the \
             total fits, and no Decimal avg; otherwise, {SINGLE_FILE}. Do not invent a range in the \
             contract."
        ),
        // `decimal_sum_parameters` adds 19 digits to the field's own, within 65.
        "decimal_aggregate_range_proof_missing" => format!(
            "A PostgreSQL project emits a Decimal sum only of a field read directly with a precision of at \
             most 46, and no Decimal avg. Select a computed argument as a column of an earlier query or \
             `let` block and sum that column where its precision is at most 46; otherwise, {SINGLE_FILE}. \
             Do not invent a range in the contract."
        ),
        // PostgreSQL emits every Int sum, and a MySQL single file no conditional one.
        "sum_int_aggregate_range_proof_missing" if family == "mysql" => format!(
            "The compiler cannot prove that this Int total fits a signed 64-bit result. Write `sum(qty)` as \
             `sum(qty * 1)`, which MySQL checks at run time, and {MYSQL_CONDITIONAL_SUM}. The test may \
             read a header parameter; a summed value such as `qty + low` may not. Do not invent a range \
             in the contract. {_MYSQL_SUM_INT}"
        ),
        _ => return None,
    };
    Some(way)
}

/// py: `_project/project_sql_emission_suggestions.py:512`
pub fn blocker_suggestion(code: &str, detail: &str, family: Option<&str>) -> String {
    if lookup(CODES, code).is_none() || !matches!(family, None | Some("postgres" | "mysql")) {
        // Python raises ValueError, which no caller catches: a defect, not an outcome.
        panic!("invalid blocker suggestion context");
    }
    let families: &[&str] = match family {
        None => &["postgres", "mysql"],
        Some(family) => &[family],
    };
    let hints: Vec<Option<String>> = families
        .iter()
        .map(|t| {
            // A refusal without a family (a DuckDB or SQLite fallback) keeps the shared action.
            _specific_hint(detail, t).or_else(|| family.and_then(|_| named_way(code, detail, t)))
        })
        .collect();
    if hints.iter().all(Option::is_some) {
        let hints: Vec<String> = hints.into_iter().flatten().collect();
        if hints.iter().all(|hint| *hint == hints[0]) {
            return hints[0].clone();
        }
        return families
            .iter()
            .zip(&hints)
            .map(|(target, hint)| format!("{target}: {hint}"))
            .collect::<Vec<_>>()
            .join("; ");
    }
    if detail == super::project_sql_emission_lineage::LINEAGE_MISMATCH {
        return "The column lineage and the plan of this statement name different source fields for one output, \
                a defect in Pietto. Please report this code and detail with the statement; no edit of the \
                contract or of the generated SQL repairs it."
            .to_owned();
    }
    if code == "PIE-B1008" {
        return "Re-emit from the original checked project and contract. If artifact integrity still fails, report this code and detail; do not edit generated SQL, ranges or requirements.".to_owned();
    }
    if detail == "sum_int_aggregate_range_proof_missing" && family == Some("mysql") {
        return format!(
            "{} {_MYSQL_SUM_INT}",
            action(detail).expect("_ACTIONS[detail]")
        );
    }
    if let Some(action) = action(detail) {
        return action.to_owned();
    }
    const INT_DOMAIN: &[&str] = &[
        "sum",
        "avg",
        "count",
        "count_distinct",
        "min",
        "max",
        "stddev",
        "variance",
        "pvariance",
        "pstdev",
        "median",
        "quantile",
        "filtered_count",
        "filtered_sum",
    ];
    if detail == "group_test_argument_outside_reviewed_bool_domain"
        || detail
            .strip_suffix("_argument_outside_reviewed_int_domain")
            .is_some_and(|name| INT_DOMAIN.contains(&name))
    {
        return "Use the aggregate's reviewed direct argument carrier, or keep it in check/plan; do not coerce its input to force emission.".to_owned();
    }
    let targets = ["postgres", "mysql"];
    if ["rows", "range", "groups"].iter().any(|unit| {
        targets
            .iter()
            .any(|target| detail == format!("window_frame_{unit}_approved_non_support_on_{target}"))
    }) {
        return "Use a frame unit reviewed for the requested target, or keep this window in check/plan.".to_owned();
    }
    if targets
        .iter()
        .any(|target| detail == format!("window_frame_exclusion_approved_non_support_on_{target}"))
    {
        return "Use NO OTHERS or an exclusion reviewed for the requested target, or keep this window in check/plan.".to_owned();
    }
    if let Some(function) = detail
        .strip_prefix("window_")
        .and_then(|rest| rest.strip_suffix("_exclude_ties_approved_non_support_on_postgres"))
        .filter(|function| windowing::FRAME_VALUE.contains(function))
    {
        return format!(
            "PostgreSQL misreads {function} with EXCLUDE TIES over a ROWS frame that leaves out the current row. Write `exclude group`, which keeps the same rows over such a frame."
        );
    }
    panic!("unclassified blocker suggestion: {code}/{detail}");
}
