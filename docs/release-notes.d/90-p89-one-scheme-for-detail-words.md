### One scheme for the detail words of project SQL emission

The word beside the code of a blocker of project `emit-sql`, `compile_sql`,
`compile_all_sql`, `compile_query` and `pietto capabilities`, `subject.detail`
in the JSON, now names the object and what is wrong with it:
`<subject>_<problem>`, with one closed list of problems. The words no longer
name a target, a review or a development phase: a MySQL FULL JOIN that Pietto
cannot write is `full_join_not_admitted`, and a contract for another server
release `target_release_mismatch`. The
[detail words table](../spec/diagnostics.md#detail-words) gives the meaning,
the place and the way past each word.

The codes, reasons, order, locations, exit codes, JSON members and
the SQL are unchanged, but for the refusals of "A refused form is named by its
clause" below. **A script that compares a detail word must use the new
one; the old words have no alias.** `pietto capabilities` still gives
`unsupported` only for a FULL JOIN that MySQL has no rule for. The details of
execution errors (`PIE-R`) keep their words.

- A word that starts with `internal_` names a check of Pietto's own records
  that failed. Beside another blocker it is most often a consequence of that
  one, such as a wrong entry of the contract: repair that one and emit again.
  One that stands alone is a defect of Pietto to report. The suggestion of
  each such blocker now says so. The words of these checks keep their text
  behind the prefix, such as `internal_plan_ast_correspondence`, but for a
  final `not_realized`, now `missing`, and `internal_row_lowering_unavailable`,
  before `row_realization_unavailable`.
- Some old words named one cause, so they are one word now.
- PostgreSQL and MySQL project SQL still refuses a `count()` window without a
  partition or order key. Its word is now `window_key_missing`, with a
  suggestion that names the way past it. The same holds for a literal as the
  value of `lag`, `lead`, `first_value`, `last_value` or `nth_value`, whose
  word is now `window_value_not_admitted`.
- An enum name such as `order` or `group` was the word of a plan that Pietto
  could not complete; it is now `order_by_evidence_missing`,
  `group_by_evidence_missing` and so on.
- `check --project` ended with a traceback for an `order by` key that names a
  group key holding a collected list, such as `order by xs` after
  `group by xs`, and accepted `order by y` after `select y = xs`, which no
  target emits. Both now report PIE-S2805 at the key.

The other notes of this release give the word of an earlier refusal as it is now,
unless a table of former words has it on the left.

| Word before | Word now |
| --- | --- |
| `abs_result_outside_physical_range` | `abs_result_out_of_range` |
| `active_output_unavailable` | `output_evidence_missing` |
| `aggregate_argument_not_a_direct_established_field` | `aggregate_argument_not_admitted` |
| `aggregate_argument_signature_not_admitted` | `aggregate_signature_not_admitted` |
| `aggregate_function_not_promised_in_slice8` | `aggregate_function_not_admitted` |
| `aggregate_requires_its_authored_argument` | `aggregate_argument_missing` |
| `aggregate_result_logical_type_evidence_missing` | `aggregate_result_type_missing` |
| `any_predicate_requires_bool` | `any_predicate_type_mismatch` |
| `arithmetic_outside_physical_range` | `arithmetic_result_out_of_range` |
| `arithmetic_requires_signed_int_operands` | `arithmetic_operand_not_admitted` |
| `avg_argument_outside_reviewed_int_domain` | `avg_argument_type_not_admitted` |
| `avg_int_range_evidence_missing` | `avg_range_proof_missing` |
| `between_type_pair_not_admitted` | `between_types_not_admitted` |
| `call_authority_unavailable` | `call_evidence_missing` |
| `cast_realization_not_admitted` | `cast_not_admitted` |
| `client_encoding_declaration_mismatch` | `client_encoding_premise_mismatch` |
| `client_encoding_declaration_missing` | `client_encoding_premise_missing` |
| `client_encoding_mismatch` | `client_encoding_premise_mismatch` |
| `collect_not_admitted_on_target` | `collect_not_admitted` |
| `column_identifier_unrepresentable_or_colliding` | `column_identifier_unrepresentable` |
| `comparison_type_pair_not_admitted` | `comparison_types_not_admitted` |
| `complete_ordered_source_schema_required` | `contract_fields_mismatch` |
| `conditional_count_not_admitted_on_target` | `conditional_count_not_admitted` |
| `conditional_realization_not_admitted` | `conditional_not_admitted` |
| `conditional_test_reads_no_field` | `conditional_test_field_missing` |
| `count_argument_outside_reviewed_int_domain` | `count_argument_type_not_admitted` |
| `count_distinct_argument_outside_reviewed_int_domain` | `count_distinct_argument_type_not_admitted` |
| `count_distinct_tuple_not_admitted_on_target` | `count_distinct_tuple_not_admitted` |
| `date_trunc_unit_not_a_static_supported_text` | `date_trunc_unit_not_admitted` |
| `decimal_comparison_parameter_conflict` | `decimal_comparison_parameters_conflict` |
| `decimal_direct_source_operands_required` | `decimal_operand_not_admitted` |
| `decimal_result_outside_physical_range` | `decimal_result_out_of_range` |
| `decimal_source_carrier_missing` | `decimal_field_storage_missing` |
| `distinct` | `distinct_evidence_missing` |
| `distinct_field_comparison_domain_unsupported` | `distinct_field_not_admitted` |
| `distinct_field_equivalence_unsupported` | `distinct_field_equality_not_admitted` |
| `distinct_field_temporal_physical_representation_mismatch` | `distinct_field_storage_mismatch` |
| `distinct_field_uuid_physical_representation_mismatch` | `distinct_field_storage_mismatch` |
| `duckdb_aggregate_not_admitted` | `aggregate_not_admitted` |
| `duckdb_arrow_key_mismatch` | `contract_relation_mismatch` |
| `duckdb_field_type_not_admitted` | `field_type_not_admitted` |
| `duckdb_filter_not_admitted` | `filter_predicate_not_admitted` |
| `duckdb_grouping_not_admitted` | `group_key_not_admitted` |
| `duckdb_order_not_admitted` | `order_key_not_admitted` |
| `duckdb_parameter_not_admitted` | `parameter_not_admitted` |
| `duckdb_projection_not_admitted` | `select_expression_not_admitted` |
| `duckdb_relation_shape_not_admitted` | `query_shape_not_admitted` |
| `duckdb_source_count_not_admitted` | `source_count_not_admitted` |
| `duckdb_text_literal_nul_not_admitted` | `text_literal_nul_not_admitted` |
| `expression_evidence_unavailable` | `expression_evidence_missing` |
| `expression_logical_type_evidence_missing` | `expression_type_missing` |
| `filtered_count_argument_outside_reviewed_int_domain` | `filtered_count_argument_type_not_admitted` |
| `filtered_sum_argument_outside_reviewed_int_domain` | `filtered_sum_argument_type_not_admitted` |
| `first_last_not_admitted_on_target` | `first_last_not_admitted` |
| `first_last_order_key_outside_reviewed_order_domain` | `first_last_order_key_not_admitted` |
| `float_aggregate_finite_result_proof_missing` | `float_aggregate_range_proof_missing` |
| `float_carrier_missing` | `float_field_storage_missing` |
| `float_division_not_realized` | `float_division_not_admitted` |
| `float_literal_operands_required` | `float_operand_not_admitted` |
| `float_remainder_exact_binary64_not_realized` | `float_remainder_not_admitted` |
| `float_result_not_finite` | `float_result_out_of_range` |
| `full_join_condition_not_an_equality` | `full_join_condition_not_admitted` |
| `full_join_condition_not_an_equality_tree` | `full_join_condition_not_admitted` |
| `full_join_condition_uses_or` | `full_join_condition_not_admitted` |
| `full_join_equality_operand_not_a_direct_field` | `full_join_operand_not_admitted` |
| `full_join_equality_outside_reviewed_int_domain` | `full_join_operand_type_not_admitted` |
| `full_join_equality_within_one_input` | `full_join_equality_not_admitted` |
| `full_join_requires_cross_input_equality` | `full_join_equality_missing` |
| `generated_structure_limit` | `generated_structure_limit_exceeded` |
| `group` | `group_by_evidence_missing` |
| `group_key_int_range_evidence_missing` | `group_key_range_proof_missing` |
| `group_key_logical_type_evidence_missing` | `group_key_type_missing` |
| `group_key_outside_bool_domain` | `group_key_out_of_range` |
| `group_key_temporal_physical_representation_mismatch` | `group_key_storage_mismatch` |
| `group_key_text_comparison_domain_missing` | `group_key_collation_missing` |
| `group_key_type_outside_reviewed_comparison_domain` | `group_key_type_not_admitted` |
| `group_key_uuid_physical_representation_mismatch` | `group_key_storage_mismatch` |
| `group_test_argument_outside_reviewed_bool_domain` | `group_test_argument_type_not_admitted` |
| `group_test_not_admitted_on_target` | `group_test_not_admitted` |
| `group_test_reads_no_field` | `group_test_field_missing` |
| `hidden_strict_fd_order_approved_non_support` | `hidden_order_key_not_admitted` |
| `identifier_case_declaration_mismatch` | `identifier_case_premise_mismatch` |
| `identifier_case_declaration_missing` | `identifier_case_premise_missing` |
| `identifier_case_mismatch` | `identifier_case_premise_mismatch` |
| `inconsistent_declared_scope` | `declared_scope_conflict` |
| `ir_stage` | `stage_evidence_missing` |
| `join` | `join_evidence_missing` |
| `join_input_field_representation_missing` | `join_input_storage_missing` |
| `join_input_source_field_not_bound` | `contract_field_missing` |
| `join_port_logical_type_evidence_missing` | `join_field_type_missing` |
| `join_shape_not_admitted_in_slice7` | the word of the clause that holds the refused form, such as `join_on_expression_not_admitted`; else `join_shape_not_admitted` |
| `like_text_domain_not_admitted` | `like_collation_not_admitted` |
| `limit` | `limit_evidence_missing` |
| `limit_static_evidence_missing` | `limit_static_value_missing` |
| `list_operation_not_admitted_on_target` | `list_operation_not_admitted` |
| `literal_leaf_representation` | `literal_unrepresentable` |
| `literal_policy_not_admitted_on_target` | `literal_policy_not_admitted` |
| `literal_type_or_sign_context_not_supported` | `literal_context_not_admitted` |
| `logical_operand_outside_bool_domain` | `logical_operand_out_of_range` |
| `logical_operands_require_bool` | `logical_operand_type_mismatch` |
| `logical_temporal_or_uuid_meaning_missing` | `field_meaning_missing` |
| `logical_type_evidence_missing` | `logical_type_missing` |
| `lpad_width_outside_physical_range` | `lpad_width_out_of_range` |
| `match_binary_operator_not_admitted` | none: such an operator is admitted, and a refused form beside it has its own word |
| `match_comparison_operator_not_admitted` | none, as the row above |
| `match_condition_evidence_missing` | `join_on_evidence_missing` |
| `match_condition_not_in_row_domain` | `join_on_expression_not_admitted` |
| `match_reference_logical_type_missing` | `join_on_field_type_missing` |
| `max_argument_outside_reviewed_int_domain` | `max_argument_type_not_admitted` |
| `median_argument_outside_reviewed_int_domain` | `median_argument_type_not_admitted` |
| `membership_realization_not_admitted` | `membership_not_admitted` |
| `membership_type_pair_not_admitted` | `membership_types_not_admitted` |
| `membership_typed_null_context_missing` | `membership_null_type_missing` |
| `min_argument_outside_reviewed_int_domain` | `min_argument_type_not_admitted` |
| `mysql_bool_window_result_representation_not_supported_in_phase66` | `window_bool_result_not_admitted` |
| `mysql_correlated_order_or_limit_read_not_admitted` | `correlated_read_not_admitted` |
| `mysql_full_join_approved_non_support` | `full_join_not_admitted` |
| `mysql_window_count_exceeds_target_resource_limit` | `window_count_limit_exceeded` |
| `mysql_window_integer_result_origin_not_supported_in_phase66` | `window_int_argument_not_admitted` |
| `negative_original_target_evidence` | `requirement_conflict` |
| `non_field_projection_or_later_shape` | `query_shape_not_admitted` |
| `nullability_mismatch` | `contract_nullability_mismatch` |
| `offset_range_requires_a_non_null_order_key` | `range_frame_nullable_key_not_admitted` |
| `offset_range_requires_a_signed_int_order_key` | `range_frame_key_type_not_admitted` |
| `offset_range_requires_exactly_one_order_key` | `range_frame_key_count_mismatch` |
| `operator_environment_declaration_mismatch` | `operator_environment_premise_mismatch` |
| `operator_environment_declaration_missing` | `operator_environment_premise_missing` |
| `operator_environment_mismatch` | `operator_environment_premise_mismatch` |
| `operator_not_implemented_in_slice6` | the word of the clause that holds the refused form, such as `join_on_expression_not_admitted`; else `query_clause_not_admitted` |
| `order` | `order_by_evidence_missing` |
| `order_carrier_not_recognized` | `order_key_storage_not_admitted` |
| `order_comparison_domain_unsupported` | `order_key_not_admitted` |
| `order_direction_evidence_missing` | `order_direction_missing` |
| `order_expression_requires_established_port` | `order_expression_not_admitted` |
| `original_enforcement_not_fulfilled` | `requirement_enforcement_missing` |
| `original_profile_composition_unresolved` | `requirement_profile_conflict` |
| `parameter_occurrence_limit` | `parameter_occurrence_limit_exceeded` |
| `parameter_protocol_declaration_mismatch` | `parameter_protocol_premise_mismatch` |
| `parameter_protocol_declaration_missing` | `parameter_protocol_premise_missing` |
| `parameter_protocol_mismatch` | `parameter_protocol_premise_mismatch` |
| `physical_storage_or_domain_mismatch` | `contract_storage_mismatch` |
| `postgres_window_structural_argument_out_of_int32_range` | `window_argument_out_of_range` |
| `predicate_retention_effects_changed` | `predicate_retention_conflict` |
| `premise_not_admitted_on_target` | `premise_not_admitted` |
| `pstdev_argument_outside_reviewed_int_domain` | `pstdev_argument_type_not_admitted` |
| `pstdev_int_not_admitted_on_target` | `pstdev_int_not_admitted` |
| `public_artifact_byte_limit` | `artifact_byte_limit_exceeded` |
| `pvariance_argument_outside_reviewed_int_domain` | `pvariance_argument_type_not_admitted` |
| `pvariance_int_not_admitted_on_target` | `pvariance_int_not_admitted` |
| `qualify` | `qualify_evidence_missing` |
| `quantile_argument_outside_reviewed_int_domain` | `quantile_argument_type_not_admitted` |
| `quantile_not_admitted_on_target` | `quantile_not_admitted` |
| `query_parameter_type_not_admitted_on_target` | `parameter_type_not_admitted` |
| `read_only_object_declaration_required` | `read_only_premise_missing` |
| `relation_membership_width_not_one` | `membership_relation_width_mismatch` |
| `representation_not_in_initial_domain` | `field_storage_not_admitted` |
| `rewrite_rules_not_admitted_on_target` | `rewrite_rules_not_admitted` |
| `round_result_outside_physical_range` | `round_result_out_of_range` |
| `round_scale_not_a_static_supported_int` | `round_digits_not_admitted` |
| `row_domain_matches_declaration_required` | `row_domain_premise_missing` |
| `row_expression_not_admitted_in_slice6` | the word of the clause, such as `where_predicate_not_admitted` |
| `satisfying` | `group_test_evidence_missing` |
| `scalar_call_signature_not_admitted` | `call_signature_not_admitted` |
| `scalar_expression_not_in_literal_sign_domain` | `sign_operand_not_admitted` |
| `scalar_meaning_requires_field_projection` | `field_meaning_not_admitted` |
| `scalar_projection_requires_later_slice` | the word of the clause that holds the refused form, such as `join_on_expression_not_admitted` |
| `semantic_result_unsuccessful` | `semantic_check_failed` |
| `set_body_shape_not_admitted` | `set_operand_not_admitted` |
| `set_column_decimal_parameter_mismatch` | `set_column_decimal_parameters_mismatch` |
| `set_column_physical_representation_mismatch` | `set_column_storage_mismatch` |
| `set_column_text_domain_mismatch` | `set_column_collation_mismatch` |
| `set_operand_field_representation_missing` | `set_operand_storage_missing` |
| `set_operation` | `set_operation_evidence_missing` |
| `set_row_equivalence_domain_unsupported` | `set_row_types_not_admitted` |
| `sql_byte_limit` | `sql_byte_limit_exceeded` |
| `sqlite_aggregate_not_admitted` | `aggregate_not_admitted` |
| `sqlite_expression_not_admitted` | `expression_not_admitted` |
| `sqlite_field_type_not_admitted` | `field_type_not_admitted` |
| `sqlite_group_key_not_admitted` | `group_key_not_admitted` |
| `sqlite_join_not_admitted` | `join_condition_not_admitted` |
| `sqlite_limit_not_admitted` | `limit_not_admitted` |
| `sqlite_order_not_admitted` | `order_key_not_admitted` |
| `sqlite_parameter_not_admitted` | `parameter_not_admitted` |
| `sqlite_projection_not_admitted` | `select_expression_not_admitted` |
| `sqlite_relation_shape_not_admitted` | `query_shape_not_admitted` |
| `sqlite_source_count_not_admitted` | `source_count_not_admitted` |
| `sqlite_table_name_mismatch` | `contract_relation_mismatch` |
| `sqlite_window_not_admitted` | `window_not_admitted` |
| `sqlite_window_sum_frame_not_admitted` | `window_sum_frame_not_admitted` |
| `static_source_unavailable` | `source_evidence_missing` |
| `stddev_argument_outside_reviewed_int_domain` | `stddev_argument_type_not_admitted` |
| `stddev_int_not_admitted_on_target` | `stddev_int_not_admitted` |
| `string_agg_argument_requires_postgres_text` | `string_agg_argument_not_admitted` |
| `substring_index_outside_physical_range` | `substring_index_out_of_range` |
| `sum_argument_outside_reviewed_int_domain` | `sum_argument_type_not_admitted` |
| `sum_avg_result_realization_rule_not_reviewed_in_phase66` | `aggregate_result_not_admitted` |
| `sum_int_aggregate_range_proof_missing` | `sum_range_proof_missing` |
| `table_function_not_admitted_on_target` | `table_function_not_admitted` |
| `target_evidence_scope_conflict` | `target_profile_conflict` |
| `target_release_not_reviewed` | `target_release_mismatch` |
| `text_comparison_domain_conflict` | `text_collation_conflict` |
| `text_length_outside_physical_range` | `text_length_out_of_range` |
| `typed_null_sign_not_admitted` | `null_sign_not_admitted` |
| `unary_not_requires_bool_operand` | `not_operand_type_mismatch` |
| `unary_result_outside_physical_range` | `unary_result_out_of_range` |
| `unary_result_representation` | `unary_result_unrepresentable` |
| `unary_sign_requires_int_operand` | `sign_operand_type_mismatch` |
| `unnest_child_leaf_not_admitted` | `unnest_child_type_not_admitted` |
| `unnest_not_admitted_on_target` | `unnest_not_admitted` |
| `validated_decimal_parameters_missing` | `decimal_parameters_missing` |
| `values_cell_representation` | `values_cell_unrepresentable` |
| `variance_argument_outside_reviewed_int_domain` | `variance_argument_type_not_admitted` |
| `variance_int_not_admitted_on_target` | `variance_int_not_admitted` |
| `window` | `window_evidence_missing` |
| `window_aggregate_approved_non_support_on_mysql` | `window_aggregate_not_admitted` |
| `window_argument_role_not_realized_yet` | `window_argument_not_admitted` |
| `window_argument_signature_not_admitted` | `window_signature_not_admitted` |
| `window_bucket_static_evidence_missing` | `window_bucket_static_value_missing` |
| `window_count_parameter_evidence_missing` | `window_count_parameter_missing` |
| `window_default_integer_out_of_signed64_range` | `window_default_out_of_range` |
| `window_default_literal_kind_not_realized_yet` | `window_default_not_admitted` |
| `window_default_static_evidence_missing` | `window_default_static_value_missing` |
| `window_first_value_exclude_ties_approved_non_support_on_postgres` | `window_first_value_exclude_ties_not_admitted` |
| `window_frame_bound_evidence_missing` | `window_frame_bound_missing` |
| `window_frame_exclusion_approved_non_support_on_mysql` | `window_frame_exclusion_not_admitted` |
| `window_frame_exclusion_approved_non_support_on_postgres` | `window_frame_exclusion_not_admitted` |
| `window_frame_groups_approved_non_support_on_mysql` | `window_frame_groups_not_admitted` |
| `window_frame_groups_approved_non_support_on_postgres` | `window_frame_groups_not_admitted` |
| `window_frame_offset_evidence_missing` | `window_frame_offset_missing` |
| `window_frame_offset_out_of_signed64_range` | `window_frame_offset_out_of_range` |
| `window_frame_range_approved_non_support_on_mysql` | `window_frame_range_not_admitted` |
| `window_frame_range_approved_non_support_on_postgres` | `window_frame_range_not_admitted` |
| `window_frame_rows_approved_non_support_on_mysql` | `window_frame_rows_not_admitted` |
| `window_frame_rows_approved_non_support_on_postgres` | `window_frame_rows_not_admitted` |
| `window_frame_unit_not_promised_in_phase66` | `window_frame_unit_not_admitted` |
| `window_from_last_approved_non_support_in_phase66` | `window_from_last_not_admitted` |
| `window_function_not_promised_in_phase66` | `window_function_not_admitted` |
| `window_ignore_nulls_approved_non_support_in_phase66` | `window_ignore_nulls_not_admitted` |
| `window_last_value_exclude_ties_approved_non_support_on_postgres` | `window_last_value_exclude_ties_not_admitted` |
| `window_nth_value_exclude_ties_approved_non_support_on_postgres` | `window_nth_value_exclude_ties_not_admitted` |
| `window_offset_static_evidence_missing` | `window_offset_static_value_missing` |
| `window_order_comparison_domain_unsupported` | `window_order_key_not_admitted` |
| `window_order_direction_evidence_missing` | `window_order_direction_missing` |
| `window_parameter_value_kind_not_realized_yet` | `window_parameter_not_admitted` |
| `window_partition_comparison_domain_unsupported` | `window_partition_key_not_admitted` |
| `window_policy_evidence_missing` | `window_policy_missing` |
| `window_position_static_evidence_missing` | `window_position_static_value_missing` |
| `window_range_arithmetic_evidence_missing` | `window_range_arithmetic_proof_missing` |
| `window_range_boundary_out_of_signed64_range` | `window_range_boundary_out_of_range` |
| `window_range_key_domain_out_of_storage_range` | `window_range_key_out_of_range` |
| `window_result_anchor_missing` | `window_key_missing` |
| `window_result_logical_type_evidence_missing` | `window_result_type_missing` |
| `window_value_argument_evidence_missing` | `window_value_argument_type_missing` |
| `window_value_domain_out_of_storage_range` | `window_value_out_of_range` |
| `zero_column_stage_not_admitted_on_target` | `stage_columns_missing` |
| `zero_physical_source_not_admitted_on_target` | `physical_source_missing` |
