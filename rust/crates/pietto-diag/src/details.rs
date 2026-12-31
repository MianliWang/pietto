//! The registry of the public detail words: `subject.detail` of a compile-time blocker and
//! `failure.detail` of an execution failure.
//!
//! A public word is `<subject>_<problem>`: the subject names a noun of the language or the API,
//! the problem comes from [`PROBLEMS`]. A check of Pietto's own records gives
//! `internal_<label>`, which the scheme covers and [`WORDS`] does not list. The table "Detail
//! words" of `docs/spec/diagnostics.md` has one row for each entry of [`WORDS`], with its
//! meaning, location and fix; `tests/details_page.rs` keeps the two equal.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

/// The closed list of problems. A new one enters here first.
pub const PROBLEMS: &[&str] = &[
    "not_admitted",
    "missing",
    "mismatch",
    "conflict",
    "out_of_range",
    "unrepresentable",
    "limit_exceeded",
    "proof_missing",
    "unproven",
    "found",
    "duplicate",
    "failed",
    "overflow",
    "underflow",
    "division_by_zero",
    "mapped",
];

/// Tokens that name how the work was planned, a target, a route or a layer. The pair
/// `on_target` and a numbered `slice`, `phase` or `v` are forbidden with them.
pub const FORBIDDEN: &[&str] = &[
    "adbc",
    "approval",
    "approved",
    "duckdb",
    "implemented",
    "later",
    "mysql",
    "pg",
    "phase",
    "postgres",
    "postgresql",
    "promised",
    "public",
    "r2",
    "realization",
    "realized",
    "review",
    "reviewed",
    "slice",
    "sqlite",
    "supported",
    "unsupported",
    "yet",
];

/// Tokens that mark a check of Pietto's own records: only an `internal_*` label holds them.
pub const INTERNAL_ONLY: &[&str] = &["denominator", "drift"];

/// Why a word is outside the scheme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bad {
    /// Not `[a-z][a-z0-9]*` tokens joined by single `_`.
    Spelling,
    /// A forbidden token, or a subject that ends in `not`, `is` or `has`.
    Forbidden,
    /// No subject before a problem of [`PROBLEMS`].
    Problem,
}

/// `(Some(subject), problem)` of a public word, `(None, label)` of an `internal_*` word. The
/// parameters that follow a word's first colon are not part of it.
pub fn split(word: &str) -> Result<(Option<&str>, &str), Bad> {
    let spelled = |token: &str| {
        token.starts_with(|c: char| c.is_ascii_lowercase())
            && token
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    };
    if !word.split('_').all(spelled) {
        return Err(Bad::Spelling);
    }
    let forbidden = |token: &str| {
        let numbered = ["slice", "phase", "v"].iter().any(|prefix| {
            token
                .strip_prefix(prefix)
                .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
        });
        numbered || FORBIDDEN.contains(&token)
    };
    let on_target = || {
        word.split('_')
            .zip(word.split('_').skip(1))
            .any(|pair| pair == ("on", "target"))
    };
    if word.split('_').any(forbidden) || on_target() {
        return Err(Bad::Forbidden);
    }
    if let Some(label) = word.strip_prefix("internal_") {
        return Ok((None, label));
    }
    // The longest problem wins, so that `proof_missing` is not a `missing`.
    let (subject, problem) = PROBLEMS
        .iter()
        .filter_map(|problem| {
            let subject = word.strip_suffix(problem)?.strip_suffix('_')?;
            Some((subject, *problem))
        })
        .max_by_key(|(_, problem)| problem.len())
        .ok_or(Bad::Problem)?;
    let verb = matches!(subject.rsplit('_').next(), Some("not" | "is" | "has"));
    if verb || subject.split('_').any(|t| INTERNAL_ONLY.contains(&t)) {
        return Err(Bad::Forbidden);
    }
    Ok((Some(subject), problem))
}

/// Whether [`split`] admits `word`, public or `internal_*`.
pub fn grammatical(word: &str) -> bool {
    split(word).is_ok()
}

/// One public word and what carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Word {
    pub word: &'static str,
    /// The PIE-B codes whose blockers carry it.
    pub compile: &'static [&'static str],
    /// The PIE-R codes whose failures carry it.
    pub run: &'static [&'static str],
    /// The PIE-M codes of `pietto import` that carry it.
    pub import: &'static [&'static str],
    /// The reports that carry it without a code, by the name of their layer on the page.
    pub reports: &'static [&'static str],
    /// The names of the parameters that follow it after colons.
    pub params: &'static [&'static str],
}

const fn word(
    word: &'static str,
    compile: &'static [&'static str],
    run: &'static [&'static str],
) -> Word {
    Word {
        word,
        compile,
        run,
        import: &[],
        reports: &[],
        params: &[],
    }
}

const fn import(word: &'static str, code: &'static [&'static str]) -> Word {
    Word {
        import: code,
        ..self::word(word, &[], &[])
    }
}

/// The entry of a public word, without its parameters; `None` for any other text, an
/// `internal_*` word included.
pub fn lookup(word: &str) -> Option<&'static Word> {
    let at = WORDS.binary_search_by(|entry| entry.word.cmp(word)).ok()?;
    WORDS.get(at)
}

/// Every public word that some path emits, in the order of the words. One with parameters or
/// reports is `Word { params: &["code"], ..word("...", &[], &["PIE-R3003"]) }`.
pub const WORDS: &[Word] = &[
    word("abs_result_out_of_range", &["PIE-B1002"], &[]),
    word("accepted_compatibility_mismatch", &[], &["PIE-R1005"]),
    word("access_missing", &[], &["PIE-R1001"]),
    word("access_not_admitted", &[], &["PIE-R1002"]),
    word("access_profile_not_admitted", &[], &["PIE-R1002"]),
    word("access_type_mismatch", &[], &["PIE-R1002"]),
    word("account_authentication_not_admitted", &[], &["PIE-R3999"]),
    word("account_limit_exceeded", &[], &["PIE-R3003"]),
    word("aggregate_argument_missing", &["PIE-B1003"], &[]),
    word("aggregate_argument_not_admitted", &["PIE-B1003"], &[]),
    word("aggregate_function_not_admitted", &["PIE-B1003"], &[]),
    word("aggregate_not_admitted", &["PIE-B1003"], &[]),
    word("aggregate_result_not_admitted", &["PIE-B1003"], &[]),
    word("aggregate_result_type_missing", &["PIE-B1004"], &[]),
    word("aggregate_signature_not_admitted", &["PIE-B1003"], &[]),
    word("ambient_connection_profile_conflict", &[], &["PIE-R2003"]),
    word("any_predicate_type_mismatch", &["PIE-B1003"], &[]),
    word("arithmetic_operand_not_admitted", &["PIE-B1003"], &[]),
    word("arithmetic_result_out_of_range", &["PIE-B1002"], &[]),
    word("artifact_byte_limit_exceeded", &["PIE-B1007"], &[]),
    word("avg_argument_type_not_admitted", &["PIE-B1003"], &[]),
    word("avg_range_proof_missing", &["PIE-B1004"], &[]),
    word("batch_limit_exceeded", &[], &["PIE-R1009", "PIE-R3004"]),
    word("batch_rows_out_of_range", &[], &["PIE-R1009"]),
    word("between_types_not_admitted", &["PIE-B1003"], &[]),
    word("binary_operator_not_admitted", &["PIE-B1003"], &[]),
    word(
        "bundle_compatibility_mismatch",
        &[],
        &["PIE-R1008", "PIE-R1009"],
    ),
    word("bundle_format_mismatch", &[], &["PIE-R1008", "PIE-R1009"]),
    word("bundle_inputs_failed", &[], &["PIE-R1008", "PIE-R1009"]),
    word("bundle_inputs_unrepresentable", &[], &["PIE-R1004"]),
    word("bundle_pin_mismatch", &[], &["PIE-R1007", "PIE-R1009"]),
    word("bundle_producer_mismatch", &[], &["PIE-R1008", "PIE-R1009"]),
    word("bundle_size_out_of_range", &[], &["PIE-R1002", "PIE-R1009"]),
    word("busy_seconds_out_of_range", &[], &["PIE-R1002"]),
    word("busy_seconds_type_mismatch", &[], &["PIE-R1002"]),
    word("call_evidence_missing", &["PIE-B1003"], &[]),
    word("call_signature_not_admitted", &["PIE-B1003"], &[]),
    word("capture_copy_failed", &[], &["PIE-R1999"]),
    word("capture_limit_exceeded", &[], &["PIE-R1002"]),
    word("cast_not_admitted", &["PIE-B1003"], &[]),
    word("check_condition_not_admitted", &["PIE-B1003"], &[]),
    word("checkpoint_mismatch", &[], &["PIE-R1009"]),
    word("checkpoint_missing", &[], &["PIE-R1001"]),
    word("checkpoint_type_mismatch", &[], &["PIE-R1002"]),
    word("checks_missing", &[], &["PIE-R1001"]),
    word("checks_type_mismatch", &[], &["PIE-R1002"]),
    word("client_encoding_premise_mismatch", &["PIE-B1005"], &[]),
    word("client_encoding_premise_missing", &["PIE-B1004"], &[]),
    word("closed_batch_not_admitted", &[], &["PIE-R4002"]),
    word("closing_missing", &[], &["PIE-R1001"]),
    word("code_identity_mismatch", &[], &["PIE-R1005"]),
    word("code_origin_unproven", &[], &["PIE-R1005"]),
    word("collect_not_admitted", &["PIE-B1003"], &[]),
    word("collection_child_not_admitted", &[], &["PIE-R1004"]),
    Word {
        reports: &["lineage"],
        ..word("collection_field_unrepresentable", &[], &[])
    },
    word(
        "collection_limit_exceeded",
        &[],
        &["PIE-R3003", "PIE-R3004"],
    ),
    word("collection_route_not_admitted", &[], &["PIE-R1003"]),
    word("column_identifier_unrepresentable", &["PIE-B1001"], &[]),
    word("comparison_operator_not_admitted", &["PIE-B1003"], &[]),
    word("comparison_types_not_admitted", &["PIE-B1003"], &[]),
    word("compatibility_type_mismatch", &[], &["PIE-R1002"]),
    word("compile_argument_mismatch", &[], &["PIE-R1002"]),
    word("compile_argument_missing", &[], &["PIE-R1001"]),
    word("conditional_count_not_admitted", &["PIE-B1003"], &[]),
    word("conditional_not_admitted", &["PIE-B1003"], &[]),
    word("conditional_test_field_missing", &["PIE-B1003"], &[]),
    word("connection_memory_limit_exceeded", &[], &["PIE-R3003"]),
    word("consumer_type_mismatch", &[], &["PIE-R1002"]),
    Word {
        reports: &["contract"],
        ..word("contract_field_missing", &["PIE-B1001"], &[])
    },
    word("contract_fields_mismatch", &["PIE-B1001"], &[]),
    Word {
        reports: &["contract"],
        ..word("contract_nullability_mismatch", &["PIE-B1002"], &[])
    },
    Word {
        reports: &["contract"],
        ..word("contract_relation_mismatch", &["PIE-B1001"], &[])
    },
    Word {
        reports: &["contract"],
        ..word("contract_storage_mismatch", &["PIE-B1002"], &[])
    },
    word("count_argument_type_not_admitted", &["PIE-B1003"], &[]),
    word(
        "count_distinct_argument_type_not_admitted",
        &["PIE-B1003"],
        &[],
    ),
    word("count_distinct_tuple_not_admitted", &["PIE-B1003"], &[]),
    word("date_out_of_range", &[], &["PIE-R3003"]),
    word("date_trunc_unit_not_admitted", &["PIE-B1003"], &[]),
    import("dbt_manifest_mismatch", &["PIE-M1005"]),
    import("dbt_model_not_admitted", &["PIE-M1005"]),
    Word {
        reports: &["contract"],
        ..word("ddl_statement_not_admitted", &[], &[])
    },
    word("deadline_limit_exceeded", &[], &["PIE-R3001"]),
    word("decimal_digits_limit_exceeded", &["PIE-B1004"], &[]),
    word("decimal_division_by_zero", &[], &["PIE-R3003"]),
    word("decimal_field_storage_missing", &["PIE-B1004"], &[]),
    word("decimal_operand_not_admitted", &["PIE-B1003"], &[]),
    word("decimal_overflow", &[], &["PIE-R3003"]),
    word("decimal_parameters_missing", &["PIE-B1004"], &[]),
    word("decimal_scale_limit_exceeded", &["PIE-B1002"], &[]),
    word("decimal_scale_mismatch", &["PIE-B1003"], &[]),
    word("decimal_sum_limit_exceeded", &["PIE-B1004"], &[]),
    word("declared_scope_conflict", &["PIE-B1005"], &[]),
    word(
        "dependency_missing",
        &[],
        &["PIE-R1009", "PIE-R2001", "PIE-R4004"],
    ),
    word("disk_space_limit_exceeded", &[], &["PIE-R3003"]),
    word("distinct_evidence_missing", &["PIE-B1003"], &[]),
    word("distinct_field_equality_not_admitted", &["PIE-B1003"], &[]),
    word("distinct_field_not_admitted", &["PIE-B1003"], &[]),
    word("distinct_field_storage_mismatch", &["PIE-B1003"], &[]),
    word("driver_library_mismatch", &[], &["PIE-R1009", "PIE-R2002"]),
    word("driver_profile_mismatch", &[], &["PIE-R1009", "PIE-R2002"]),
    word("duration_division_by_zero", &[], &["PIE-R3003"]),
    word("duration_overflow", &[], &["PIE-R3003"]),
    word("engine_build_mismatch", &[], &["PIE-R2002"]),
    Word {
        params: &["code"],
        ..word(
            "engine_call_failed",
            &[],
            &["PIE-R2004", "PIE-R3001", "PIE-R3003"],
        )
    },
    Word {
        reports: &["contract"],
        ..word("enum_labels_mismatch", &["PIE-B1001"], &[])
    },
    word("enum_storage_not_admitted", &["PIE-B1003"], &[]),
    word("expression_evidence_missing", &["PIE-B1003"], &[]),
    word("expression_not_admitted", &["PIE-B1003"], &[]),
    word("expression_type_missing", &["PIE-B1004"], &[]),
    word("field_domain_premise_mismatch", &["PIE-B1005"], &[]),
    word("field_meaning_missing", &["PIE-B1004"], &["PIE-R1004"]),
    word("field_meaning_not_admitted", &["PIE-B1003"], &[]),
    word("field_storage_not_admitted", &["PIE-B1003"], &[]),
    word("field_type_not_admitted", &["PIE-B1003"], &[]),
    word("file_encoding_mismatch", &[], &["PIE-R2007"]),
    word("file_open_conflict", &[], &["PIE-R2004"]),
    word("file_size_limit_exceeded", &[], &["PIE-R3004"]),
    word("file_type_mismatch", &[], &["PIE-R2004"]),
    word("filter_predicate_not_admitted", &["PIE-B1003"], &[]),
    word(
        "filtered_count_argument_type_not_admitted",
        &["PIE-B1003"],
        &[],
    ),
    word(
        "filtered_sum_argument_type_not_admitted",
        &["PIE-B1003"],
        &[],
    ),
    word("finalization_failed", &[], &["PIE-R3006"]),
    word("first_last_not_admitted", &["PIE-B1003"], &[]),
    word("first_last_order_key_not_admitted", &["PIE-B1003"], &[]),
    word("float_aggregate_range_proof_missing", &["PIE-B1004"], &[]),
    word("float_division_by_zero", &[], &["PIE-R3003"]),
    word("float_division_not_admitted", &["PIE-B1003"], &[]),
    word("float_field_storage_missing", &["PIE-B1004"], &[]),
    word("float_operand_not_admitted", &["PIE-B1003"], &[]),
    word("float_operand_parameter_not_admitted", &["PIE-B1003"], &[]),
    word("float_operand_relation_not_admitted", &["PIE-B1003"], &[]),
    word("float_overflow", &[], &["PIE-R3003"]),
    word("float_remainder_not_admitted", &["PIE-B1003"], &[]),
    word("float_result_out_of_range", &["PIE-B1002"], &[]),
    word("float_underflow", &[], &["PIE-R3003"]),
    word("fresh_profile_missing", &[], &["PIE-R1003"]),
    word("full_join_condition_not_admitted", &["PIE-B1003"], &[]),
    word("full_join_equality_missing", &["PIE-B1003"], &[]),
    word("full_join_equality_not_admitted", &["PIE-B1003"], &[]),
    word("full_join_not_admitted", &["PIE-B1003"], &[]),
    word("full_join_operand_not_admitted", &["PIE-B1003"], &[]),
    word("full_join_operand_type_not_admitted", &["PIE-B1003"], &[]),
    word("generated_structure_limit_exceeded", &["PIE-B1007"], &[]),
    word("generation_missing", &[], &["PIE-R1001"]),
    word("generation_type_mismatch", &[], &["PIE-R1002"]),
    word(
        "global_connection_memory_limit_exceeded",
        &[],
        &["PIE-R3003"],
    ),
    word("group_by_evidence_missing", &["PIE-B1003"], &[]),
    word("group_key_collation_missing", &["PIE-B1004"], &[]),
    word("group_key_decimal_parameters_missing", &["PIE-B1004"], &[]),
    word("group_key_not_admitted", &["PIE-B1003"], &[]),
    word("group_key_out_of_range", &["PIE-B1002"], &[]),
    word("group_key_range_proof_missing", &["PIE-B1004"], &[]),
    word("group_key_storage_mismatch", &["PIE-B1002"], &[]),
    word("group_key_type_missing", &["PIE-B1004"], &[]),
    word("group_key_type_not_admitted", &["PIE-B1003"], &[]),
    word("group_test_argument_type_not_admitted", &["PIE-B1003"], &[]),
    word("group_test_evidence_missing", &["PIE-B1003"], &[]),
    word("group_test_field_missing", &["PIE-B1003"], &[]),
    word("group_test_not_admitted", &["PIE-B1003"], &[]),
    word("guard_resource_limit_exceeded", &[], &["PIE-R3004"]),
    word("handle_reuse_not_admitted", &[], &["PIE-R4001"]),
    word("hidden_order_key_not_admitted", &["PIE-B1003"], &[]),
    word("identifier_case_premise_mismatch", &["PIE-B1005"], &[]),
    word("identifier_case_premise_missing", &["PIE-B1004"], &[]),
    word("instant_out_of_range", &[], &["PIE-R3003"]),
    word("int_division_by_zero", &[], &["PIE-R3003"]),
    word("int_overflow", &[], &["PIE-R3003"]),
    word("int_range_proof_missing", &["PIE-B1004"], &[]),
    word("ipc_frame_mismatch", &[], &["PIE-R1009"]),
    word("isolation_missing", &[], &["PIE-R1001"]),
    word("isolation_not_admitted", &[], &["PIE-R1002"]),
    word("job_code_mismatch", &[], &["PIE-R1009"]),
    word("job_missing", &[], &["PIE-R1001"]),
    word("job_type_mismatch", &[], &["PIE-R1002"]),
    word("join_condition_not_admitted", &["PIE-B1003"], &[]),
    word("join_evidence_missing", &["PIE-B1003"], &[]),
    word("join_field_type_missing", &["PIE-B1004"], &[]),
    word("join_input_storage_missing", &["PIE-B1004"], &[]),
    word("join_on_evidence_missing", &["PIE-B1004"], &[]),
    word("join_on_expression_not_admitted", &["PIE-B1003"], &[]),
    word("join_on_field_type_missing", &["PIE-B1004"], &[]),
    word("join_shape_not_admitted", &["PIE-B1003"], &[]),
    word("join_size_limit_exceeded", &[], &["PIE-R3003"]),
    word("join_where_predicate_not_admitted", &["PIE-B1003"], &[]),
    word("joined_let_expression_not_admitted", &["PIE-B1003"], &[]),
    word("let_expression_not_admitted", &["PIE-B1003"], &[]),
    word("like_collation_not_admitted", &["PIE-B1003"], &[]),
    word("limit_evidence_missing", &["PIE-B1003"], &[]),
    word("limit_not_admitted", &["PIE-B1003"], &[]),
    word("limit_static_value_missing", &["PIE-B1004"], &[]),
    word("limits_missing", &[], &["PIE-R1001"]),
    word("limits_not_admitted", &[], &["PIE-R1002"]),
    word("limits_type_mismatch", &[], &["PIE-R1002"]),
    word("list_operation_not_admitted", &["PIE-B1003"], &[]),
    word("list_operation_operand_not_admitted", &["PIE-B1003"], &[]),
    word("literal_context_not_admitted", &["PIE-B1003"], &[]),
    word("literal_policy_not_admitted", &["PIE-B1003"], &[]),
    word("literal_unrepresentable", &["PIE-B1002"], &[]),
    word("local_disk_limit_exceeded", &[], &["PIE-R1009"]),
    word("local_time_duplicate", &[], &["PIE-R3003"]),
    word("local_time_missing", &[], &["PIE-R3003"]),
    word("lock_wait_limit_exceeded", &[], &["PIE-R3003"]),
    word("logical_operand_out_of_range", &["PIE-B1002"], &[]),
    word("logical_operand_type_mismatch", &["PIE-B1003"], &[]),
    word("logical_type_missing", &["PIE-B1004"], &[]),
    word("lpad_result_bound_missing", &["PIE-B1004"], &[]),
    word("lpad_result_limit_exceeded", &[], &["PIE-R3003"]),
    word("lpad_width_out_of_range", &["PIE-B1002"], &[]),
    word("matches_stack_limit_exceeded", &[], &["PIE-R3003"]),
    word("matches_time_limit_exceeded", &[], &["PIE-R3003"]),
    word("max_argument_type_not_admitted", &["PIE-B1003"], &[]),
    word("measure_plan_not_admitted", &["PIE-B1003"], &["PIE-R1004"]),
    word("median_argument_type_not_admitted", &["PIE-B1003"], &[]),
    Word {
        reports: &["lineage"],
        ..word("membership_column_unrepresentable", &[], &[])
    },
    word("membership_condition_missing", &["PIE-B1004"], &[]),
    word("membership_not_admitted", &["PIE-B1003"], &[]),
    word("membership_null_type_missing", &["PIE-B1004"], &[]),
    word("membership_relation_width_mismatch", &["PIE-B1003"], &[]),
    word("membership_types_not_admitted", &["PIE-B1003"], &[]),
    word("memory_limit_exceeded", &[], &["PIE-R3003"]),
    word("merged_expression_limit_exceeded", &["PIE-B1007"], &[]),
    word("min_argument_type_not_admitted", &["PIE-B1003"], &[]),
    word("not_operand_type_mismatch", &["PIE-B1003"], &[]),
    word("null_device_missing", &[], &["PIE-R3999"]),
    word("null_sign_not_admitted", &["PIE-B1003"], &[]),
    word("operation_duplicate", &[], &["PIE-R1010"]),
    word("operation_identity_mismatch", &[], &["PIE-R1010"]),
    word("operation_missing", &[], &["PIE-R1001"]),
    word("operation_type_mismatch", &[], &["PIE-R1002"]),
    word("operator_environment_premise_mismatch", &["PIE-B1005"], &[]),
    word("operator_environment_premise_missing", &["PIE-B1004"], &[]),
    word("order_by_evidence_missing", &["PIE-B1003"], &[]),
    word("order_direction_missing", &["PIE-B1004"], &[]),
    word("order_expression_not_admitted", &["PIE-B1003"], &[]),
    word("order_key_not_admitted", &["PIE-B1003"], &[]),
    word("order_key_storage_not_admitted", &["PIE-B1003"], &[]),
    word("output_evidence_missing", &["PIE-B1003"], &[]),
    word("output_label_unrepresentable", &["PIE-B1002"], &[]),
    word("package_root_query_not_admitted", &[], &["PIE-R1004"]),
    word("packet_size_limit_exceeded", &[], &["PIE-R3003"]),
    word("parameter_names_mismatch", &[], &["PIE-R1006"]),
    word("parameter_not_admitted", &["PIE-B1003"], &[]),
    word("parameter_occurrence_limit_exceeded", &["PIE-B1007"], &[]),
    word("parameter_output_not_admitted", &[], &["PIE-R1004"]),
    word("parameter_protocol_premise_mismatch", &["PIE-B1005"], &[]),
    word("parameter_protocol_premise_missing", &["PIE-B1004"], &[]),
    word("parameter_type_not_admitted", &["PIE-B1003"], &[]),
    Word {
        params: &["ordinal", "tag"],
        ..word("parameter_value_mismatch", &[], &["PIE-R1006"])
    },
    word("parameters_type_mismatch", &[], &["PIE-R1002"]),
    word("payload_missing", &[], &["PIE-R1001"]),
    word("payload_type_mismatch", &[], &["PIE-R1002"]),
    word("physical_source_missing", &["PIE-B1003"], &["PIE-R1003"]),
    word("policy_call_not_admitted", &[], &["PIE-R2007"]),
    word("policy_expression_not_admitted", &[], &["PIE-R2007"]),
    word("predicate_retention_conflict", &["PIE-B1005"], &[]),
    word("premise_missing", &[], &["PIE-R1001"]),
    word("premise_not_admitted", &["PIE-B1003"], &[]),
    word(
        "premise_scope_mismatch",
        &[],
        &["PIE-R1002", "PIE-R2007", "PIE-R3999"],
    ),
    word("premise_type_mismatch", &[], &["PIE-R1002"]),
    Word {
        reports: &["contract"],
        ..word("premise_unproven", &[], &[])
    },
    word("premise_verify_not_admitted", &[], &["PIE-R1002"]),
    word("prepared_statement_limit_exceeded", &[], &["PIE-R3003"]),
    word("pstdev_argument_type_not_admitted", &["PIE-B1003"], &[]),
    word("pstdev_int_not_admitted", &["PIE-B1003"], &[]),
    word("publication_argument_mismatch", &[], &["PIE-R1002"]),
    word("purpose_missing", &[], &["PIE-R1001"]),
    word("purpose_not_admitted", &[], &["PIE-R1002", "PIE-R1009"]),
    word("pvariance_argument_type_not_admitted", &["PIE-B1003"], &[]),
    word("pvariance_int_not_admitted", &["PIE-B1003"], &[]),
    word("pyarrow_missing", &[], &["PIE-R2001"]),
    word(
        "pyarrow_version_mismatch",
        &[],
        &["PIE-R1009", "PIE-R2002", "PIE-R4004"],
    ),
    word("qualify_evidence_missing", &["PIE-B1003"], &[]),
    word("qualify_predicate_not_admitted", &["PIE-B1003"], &[]),
    word("quantile_argument_type_not_admitted", &["PIE-B1003"], &[]),
    word("query_artifact_mismatch", &[], &["PIE-R1002"]),
    word("query_clause_not_admitted", &["PIE-B1003"], &[]),
    word("query_missing", &[], &["PIE-R1001"]),
    word("query_route_mismatch", &[], &["PIE-R1003"]),
    word("query_shape_not_admitted", &["PIE-B1003"], &[]),
    word("query_type_mismatch", &[], &["PIE-R1002"]),
    word("range_frame_key_count_mismatch", &["PIE-B1003"], &[]),
    word("range_frame_key_type_not_admitted", &["PIE-B1003"], &[]),
    word("range_frame_nullable_key_not_admitted", &["PIE-B1003"], &[]),
    word("read_only_premise_missing", &["PIE-B1001"], &[]),
    word("read_wait_limit_exceeded", &[], &["PIE-R3003"]),
    word("recovery_collection_not_admitted", &[], &["PIE-R1004"]),
    word("recovery_form_not_admitted", &[], &["PIE-R1004"]),
    word("recovery_group_key_not_admitted", &[], &["PIE-R1004"]),
    word("recovery_order_key_not_admitted", &[], &["PIE-R1004"]),
    word("recovery_paired_form_not_admitted", &[], &["PIE-R1004"]),
    word("recovery_source_closure_mismatch", &[], &["PIE-R1004"]),
    word("recovery_source_mismatch", &[], &["PIE-R1009"]),
    word("recovery_source_order_mismatch", &[], &["PIE-R1004"]),
    word("recovery_statement_time_not_admitted", &[], &["PIE-R1004"]),
    word("recovery_table_function_not_admitted", &[], &["PIE-R1004"]),
    word("recovery_trust_mismatch", &[], &["PIE-R1008"]),
    word("recovery_values_not_admitted", &[], &["PIE-R1004"]),
    word("recursion_depth_limit_exceeded", &[], &["PIE-R3003"]),
    word("refinement_comparison_not_admitted", &[], &["PIE-R1004"]),
    word("refinement_lateral_join_not_admitted", &[], &["PIE-R1004"]),
    word("refinement_relation_read_not_admitted", &[], &["PIE-R1004"]),
    word("refinement_resource_limit_exceeded", &[], &["PIE-R1004"]),
    word("refinement_sql_not_admitted", &[], &["PIE-R1004"]),
    word("register_operation_mismatch", &[], &["PIE-R1002"]),
    word("relation_copy_limit_exceeded", &["PIE-B1007"], &[]),
    Word {
        reports: &["lineage"],
        ..word("relation_field_unrepresentable", &[], &[])
    },
    word("relation_read_limit_exceeded", &["PIE-B1003"], &[]),
    Word {
        reports: &["contract"],
        ..word("relationship_unproven", &[], &[])
    },
    word("relay_collection_not_admitted", &[], &["PIE-R1004"]),
    word("request_not_admitted", &[], &["PIE-R1002"]),
    word("requirement_conflict", &["PIE-B1006"], &[]),
    word("requirement_enforcement_missing", &["PIE-B1006"], &[]),
    word("requirement_profile_conflict", &["PIE-B1006"], &[]),
    word("resource_limit_exceeded", &[], &["PIE-R3004"]),
    word("resources_mismatch", &[], &["PIE-R1002"]),
    word("resources_not_admitted", &[], &["PIE-R1002"]),
    word("resources_out_of_range", &[], &["PIE-R1002"]),
    word("result_metadata_mismatch", &[], &["PIE-R3005", "PIE-R3999"]),
    word("result_null_found", &[], &["PIE-R3005"]),
    word("result_value_mismatch", &[], &["PIE-R3005"]),
    word("result_value_out_of_range", &[], &["PIE-R3005"]),
    word("result_width_limit_exceeded", &[], &["PIE-R1004"]),
    word("rewrite_rules_not_admitted", &["PIE-B1003"], &[]),
    word("round_digits_not_admitted", &["PIE-B1003"], &[]),
    word("route_dialect_mismatch", &[], &["PIE-R1003"]),
    word("route_missing", &[], &["PIE-R1001"]),
    word("route_not_admitted", &[], &["PIE-R1003"]),
    word("route_type_mismatch", &[], &["PIE-R1002"]),
    word("row_domain_premise_missing", &["PIE-B1001"], &[]),
    word("samples_out_of_range", &[], &["PIE-R1002"]),
    word("saved_attempt_limit_exceeded", &[], &["PIE-R1009"]),
    word("saved_batch_limit_exceeded", &[], &["PIE-R1009"]),
    word("saved_batch_mismatch", &[], &["PIE-R1002"]),
    word("saved_binding_limit_exceeded", &[], &["PIE-R1009"]),
    word("saved_binding_mismatch", &[], &["PIE-R1009"]),
    word("saved_page_missing", &[], &["PIE-R1009"]),
    word("saved_size_limit_exceeded", &[], &["PIE-R1009"]),
    word("scalar_read_type_mismatch", &["PIE-B1002"], &[]),
    word("seconds_missing", &[], &["PIE-R1001"]),
    word("seconds_out_of_range", &[], &["PIE-R1002", "PIE-R1009"]),
    word("select_expression_not_admitted", &["PIE-B1003"], &[]),
    word("select_nesting_limit_exceeded", &["PIE-B1007"], &[]),
    word("semantic_check_failed", &["PIE-B1003"], &[]),
    word("server_memory_limit_exceeded", &[], &["PIE-R3003"]),
    Word {
        reports: &["contract"],
        ..word("server_version_mismatch", &[], &["PIE-R2005", "PIE-R3999"])
    },
    word("session_account_mismatch", &[], &["PIE-R3999"]),
    word("session_connection_mismatch", &[], &["PIE-R2006"]),
    word("session_context_mismatch", &[], &["PIE-R2006", "PIE-R3999"]),
    word("session_missing", &[], &["PIE-R3003"]),
    word("session_setting_mismatch", &[], &["PIE-R2006"]),
    word("session_time_zone_premise_mismatch", &["PIE-B1005"], &[]),
    word("session_time_zone_premise_missing", &["PIE-B1004"], &[]),
    word("set_column_collation_mismatch", &["PIE-B1005"], &[]),
    word(
        "set_column_decimal_parameters_mismatch",
        &["PIE-B1005"],
        &[],
    ),
    word(
        "set_column_parameter_width_not_admitted",
        &["PIE-B1003"],
        &[],
    ),
    word("set_column_storage_mismatch", &["PIE-B1002"], &[]),
    word("set_operand_not_admitted", &["PIE-B1003"], &[]),
    word("set_operand_storage_missing", &["PIE-B1004"], &[]),
    word("set_operation_evidence_missing", &["PIE-B1003"], &[]),
    word("set_row_types_not_admitted", &["PIE-B1003"], &[]),
    word("sign_operand_not_admitted", &["PIE-B1003"], &[]),
    word("sign_operand_type_mismatch", &["PIE-B1003"], &[]),
    word("sink_budget_limit_exceeded", &[], &["PIE-R1002"]),
    word("sink_budget_mismatch", &[], &["PIE-R1002"]),
    word("sink_budget_missing", &[], &["PIE-R1001"]),
    word("sink_budget_out_of_range", &[], &["PIE-R1002"]),
    word("sink_contract_mismatch", &[], &["PIE-R1002"]),
    word("sink_epoch_mismatch", &[], &["PIE-R1002"]),
    word("sink_epoch_missing", &[], &["PIE-R1001"]),
    word("sink_identity_mismatch", &[], &["PIE-R1002"]),
    word("sink_identity_missing", &[], &["PIE-R1001"]),
    word("sink_in_use_conflict", &[], &["PIE-R1002"]),
    word("sink_namespace_mismatch", &[], &["PIE-R1002"]),
    word("sink_namespace_missing", &[], &["PIE-R1001"]),
    word("sink_open_conflict", &[], &["PIE-R1009"]),
    word("sink_retention_mismatch", &[], &["PIE-R1002"]),
    word("sink_retention_missing", &[], &["PIE-R1001"]),
    word("sink_root_mismatch", &[], &["PIE-R1002"]),
    word("sink_root_missing", &[], &["PIE-R1001"]),
    word("sink_settings_mismatch", &[], &["PIE-R1002"]),
    word("slot_count_mismatch", &[], &["PIE-R1006"]),
    Word {
        params: &["ordinal", "tag"],
        ..word("slot_value_mismatch", &[], &["PIE-R1006"])
    },
    word("slot_value_out_of_range", &[], &["PIE-R1004"]),
    word("sort_memory_limit_exceeded", &[], &["PIE-R3003"]),
    word("source_catalog_missing", &[], &["PIE-R2007", "PIE-R3999"]),
    Word {
        reports: &["contract"],
        ..word("source_collation_mismatch", &[], &["PIE-R2007"])
    },
    word("source_collation_not_admitted", &[], &["PIE-R2007"]),
    Word {
        reports: &["contract"],
        ..word("source_column_missing", &[], &["PIE-R1002", "PIE-R2007"])
    },
    Word {
        reports: &["contract"],
        ..word(
            "source_column_type_mismatch",
            &[],
            &["PIE-R1002", "PIE-R2007"],
        )
    },
    Word {
        reports: &["contract"],
        ..word("source_column_unrepresentable", &[], &[])
    },
    Word {
        reports: &["contract"],
        ..word("source_columns_mismatch", &[], &["PIE-R2007"])
    },
    word("source_context_missing", &[], &["PIE-R2007"]),
    word("source_count_not_admitted", &["PIE-B1003"], &[]),
    Word {
        reports: &["contract"],
        ..word("source_domain_unproven", &[], &[])
    },
    word("source_encoding_mismatch", &[], &["PIE-R2007"]),
    word("source_engine_not_admitted", &[], &["PIE-R3999"]),
    Word {
        reports: &["contract"],
        ..word("source_enum_labels_mismatch", &[], &["PIE-R2007"])
    },
    word("source_evidence_missing", &["PIE-B1003"], &[]),
    word("source_family_mismatch", &["PIE-B1001"], &[]),
    word("source_generated_column_not_admitted", &[], &["PIE-R2007"]),
    Word {
        reports: &["contract"],
        ..word("source_identifier_unrepresentable", &["PIE-B1001"], &[])
    },
    word("source_integrity_failed", &[], &["PIE-R2007"]),
    word("source_key_duplicate", &[], &["PIE-R2007"]),
    Word {
        reports: &["contract"],
        ..word("source_key_unproven", &[], &["PIE-R2007"])
    },
    word("source_mapping_missing", &["PIE-B1001"], &[]),
    Word {
        reports: &["contract"],
        ..word("source_name_mapped", &[], &[])
    },
    word("source_null_found", &[], &["PIE-R1002", "PIE-R2007"]),
    Word {
        reports: &["contract"],
        ..word("source_null_unproven", &[], &["PIE-R2007"])
    },
    Word {
        reports: &["contract"],
        ..word("source_object_mismatch", &[], &["PIE-R2007"])
    },
    word("source_premise_missing", &[], &["PIE-R2007"]),
    word("source_profile_missing", &[], &["PIE-R2007"]),
    word("source_relation_conflict", &[], &["PIE-R2007"]),
    Word {
        reports: &["contract"],
        ..word("source_relation_missing", &[], &["PIE-R1002", "PIE-R2007"])
    },
    word("source_relation_not_admitted", &[], &["PIE-R2007"]),
    word("source_resource_limit_exceeded", &[], &["PIE-R3004"]),
    word("source_row_limit_exceeded", &[], &["PIE-R3004"]),
    word("source_row_security_not_admitted", &[], &["PIE-R2007"]),
    word("source_row_security_policy_missing", &[], &["PIE-R2007"]),
    word("source_row_security_role_mismatch", &[], &["PIE-R2007"]),
    word("source_schema_mismatch", &[], &["PIE-R1002"]),
    word("source_type_io_not_admitted", &[], &["PIE-R2007"]),
    word("source_type_not_admitted", &[], &["PIE-R2007"]),
    word(
        "source_value_out_of_range",
        &[],
        &["PIE-R1002", "PIE-R2007"],
    ),
    word("source_view_rows_missing", &[], &["PIE-R3003"]),
    word("sql_byte_limit_exceeded", &["PIE-B1007"], &[]),
    import("sql_column_conflict", &["PIE-M1003"]),
    import("sql_column_missing", &["PIE-M1003"]),
    import("sql_construct_not_admitted", &["PIE-M1002"]),
    import("sql_literal_out_of_range", &["PIE-M1004"]),
    import("sql_parse_failed", &["PIE-M1001"]),
    import("sql_table_conflict", &["PIE-M1003"]),
    import("sql_table_missing", &["PIE-M1003"]),
    import("sql_text_limit_exceeded", &["PIE-M1002"]),
    import("sql_type_unrepresentable", &["PIE-M1004"]),
    word("stack_depth_limit_exceeded", &[], &["PIE-R3003"]),
    word("stage_columns_missing", &["PIE-B1003"], &[]),
    word("stage_evidence_missing", &["PIE-B1003"], &[]),
    word("statement_time_limit_exceeded", &[], &["PIE-R3003"]),
    word("statement_warning_found", &[], &["PIE-R3003"]),
    word("stddev_argument_type_not_admitted", &["PIE-B1003"], &[]),
    word("stddev_int_not_admitted", &["PIE-B1003"], &[]),
    word("string_agg_argument_not_admitted", &["PIE-B1003"], &[]),
    word("substring_index_out_of_range", &["PIE-B1002"], &[]),
    word("substring_result_bound_missing", &["PIE-B1004"], &[]),
    word("sum_argument_type_not_admitted", &["PIE-B1003"], &[]),
    word("sum_range_proof_missing", &["PIE-B1004"], &[]),
    word(
        "table_function_binding_unrepresentable",
        &["PIE-B1002"],
        &[],
    ),
    Word {
        reports: &["lineage"],
        ..word("table_function_field_unrepresentable", &[], &[])
    },
    word(
        "table_function_not_admitted",
        &["PIE-B1003"],
        &["PIE-R1003"],
    ),
    word("target_profile_conflict", &["PIE-B1005"], &[]),
    word("target_release_mismatch", &["PIE-B1003"], &[]),
    word("temporary_space_limit_exceeded", &[], &["PIE-R3003"]),
    word("temporary_table_memory_limit_exceeded", &[], &["PIE-R3003"]),
    word("text_case_collation_conflict", &["PIE-B1005"], &[]),
    word("text_case_result_bound_missing", &["PIE-B1004"], &[]),
    word("text_collation_conflict", &["PIE-B1005"], &[]),
    word("text_concat_result_bound_missing", &["PIE-B1004"], &[]),
    word("text_length_bound_missing", &["PIE-B1004"], &[]),
    word("text_length_out_of_range", &["PIE-B1002"], &[]),
    word("text_literal_nul_not_admitted", &["PIE-B1003"], &[]),
    word("text_replace_result_bound_missing", &["PIE-B1004"], &[]),
    word("text_replace_result_out_of_range", &["PIE-B1002"], &[]),
    word("time_zone_missing", &[], &["PIE-R2006", "PIE-R3003"]),
    word("time_zone_not_admitted", &["PIE-B1003"], &[]),
    word("time_zone_out_of_range", &[], &["PIE-R3003"]),
    word("timestamp_out_of_range", &[], &["PIE-R3003"]),
    word("transaction_idle_limit_exceeded", &[], &["PIE-R3003"]),
    word("transaction_mismatch", &[], &["PIE-R2006"]),
    word("transaction_missing", &[], &["PIE-R2006"]),
    word("transaction_status_mismatch", &[], &["PIE-R2006"]),
    word("transaction_time_limit_exceeded", &[], &["PIE-R3003"]),
    word("trust_input_missing", &[], &["PIE-R1001"]),
    word("trust_input_type_mismatch", &[], &["PIE-R1002"]),
    word("unary_operator_not_admitted", &["PIE-B1003"], &[]),
    word("unary_result_out_of_range", &["PIE-B1002"], &[]),
    word("unary_result_unrepresentable", &["PIE-B1002"], &[]),
    word("unnest_child_type_not_admitted", &["PIE-B1003"], &[]),
    word("unnest_not_admitted", &["PIE-B1003"], &[]),
    word("values_cell_unrepresentable", &["PIE-B1002"], &[]),
    word("values_missing", &[], &["PIE-R1001"]),
    word("values_type_mismatch", &[], &["PIE-R1002"]),
    word("variance_argument_type_not_admitted", &["PIE-B1003"], &[]),
    word("variance_int_not_admitted", &["PIE-B1003"], &[]),
    word("variance_key_not_admitted", &["PIE-B1003"], &[]),
    word("view_call_not_admitted", &[], &["PIE-R2007"]),
    word("view_computed_column_not_admitted", &[], &["PIE-R2007"]),
    word("view_cycle_found", &[], &["PIE-R2007", "PIE-R3999"]),
    word("view_definition_limit_exceeded", &[], &["PIE-R3004"]),
    word("view_edge_limit_exceeded", &[], &["PIE-R3004"]),
    word("view_expression_not_admitted", &[], &["PIE-R2007"]),
    word("view_lexical_context_mismatch", &[], &["PIE-R2007"]),
    word("view_nesting_limit_exceeded", &[], &["PIE-R2007"]),
    word("view_object_limit_exceeded", &[], &["PIE-R3004"]),
    word("view_read_twice_not_admitted", &[], &["PIE-R2007"]),
    word("view_resource_limit_exceeded", &[], &["PIE-R3004"]),
    word("view_security_limit_exceeded", &[], &["PIE-R3004"]),
    word("view_token_limit_exceeded", &[], &["PIE-R3004"]),
    word("where_predicate_not_admitted", &["PIE-B1003"], &[]),
    word("window_aggregate_not_admitted", &["PIE-B1003"], &[]),
    word("window_argument_not_admitted", &["PIE-B1003"], &[]),
    word("window_argument_out_of_range", &["PIE-B1002"], &[]),
    word("window_bool_result_not_admitted", &["PIE-B1002"], &[]),
    word("window_bucket_static_value_missing", &["PIE-B1004"], &[]),
    word("window_count_limit_exceeded", &["PIE-B1005"], &[]),
    word("window_count_parameter_missing", &["PIE-B1004"], &[]),
    word("window_default_not_admitted", &["PIE-B1003"], &[]),
    word("window_default_out_of_range", &["PIE-B1002"], &[]),
    word("window_default_static_value_missing", &["PIE-B1004"], &[]),
    word("window_evidence_missing", &["PIE-B1003"], &[]),
    word(
        "window_first_value_exclude_ties_not_admitted",
        &["PIE-B1003"],
        &[],
    ),
    word("window_frame_bound_missing", &["PIE-B1004"], &[]),
    word("window_frame_exclusion_not_admitted", &["PIE-B1003"], &[]),
    word("window_frame_groups_not_admitted", &["PIE-B1003"], &[]),
    word("window_frame_offset_missing", &["PIE-B1004"], &[]),
    word("window_frame_offset_out_of_range", &["PIE-B1002"], &[]),
    word("window_frame_parameter_not_admitted", &["PIE-B1003"], &[]),
    word("window_frame_range_not_admitted", &["PIE-B1003"], &[]),
    word("window_frame_rows_not_admitted", &["PIE-B1003"], &[]),
    word("window_frame_unit_not_admitted", &["PIE-B1003"], &[]),
    word("window_from_last_not_admitted", &["PIE-B1003"], &[]),
    word("window_function_not_admitted", &["PIE-B1003"], &[]),
    word("window_ignore_nulls_not_admitted", &["PIE-B1003"], &[]),
    word("window_int_argument_not_admitted", &["PIE-B1002"], &[]),
    word("window_key_missing", &["PIE-B1004"], &[]),
    word(
        "window_last_value_exclude_ties_not_admitted",
        &["PIE-B1003"],
        &[],
    ),
    word("window_not_admitted", &["PIE-B1003"], &[]),
    word(
        "window_nth_value_exclude_ties_not_admitted",
        &["PIE-B1003"],
        &[],
    ),
    word("window_offset_static_value_missing", &["PIE-B1004"], &[]),
    word("window_order_direction_missing", &["PIE-B1004"], &[]),
    word("window_order_key_not_admitted", &["PIE-B1002"], &[]),
    word("window_parameter_not_admitted", &["PIE-B1003"], &[]),
    word("window_partition_key_not_admitted", &["PIE-B1002"], &[]),
    word("window_policy_missing", &["PIE-B1004"], &[]),
    word("window_position_static_value_missing", &["PIE-B1004"], &[]),
    word("window_range_arithmetic_proof_missing", &["PIE-B1004"], &[]),
    word("window_range_boundary_out_of_range", &["PIE-B1002"], &[]),
    word("window_range_key_out_of_range", &["PIE-B1002"], &[]),
    word("window_result_type_missing", &["PIE-B1004"], &[]),
    word("window_signature_not_admitted", &["PIE-B1003"], &[]),
    word("window_sum_frame_not_admitted", &["PIE-B1003"], &[]),
    word("window_value_argument_type_missing", &["PIE-B1004"], &[]),
    word("window_value_not_admitted", &["PIE-B1003"], &[]),
    word("window_value_out_of_range", &["PIE-B1002"], &[]),
    word("workspace_budget_limit_exceeded", &[], &["PIE-R1009"]),
    word("workspace_budget_mismatch", &[], &["PIE-R1002"]),
    word("workspace_budget_missing", &[], &["PIE-R1001"]),
    word("workspace_budget_out_of_range", &[], &["PIE-R1009"]),
    word("workspace_engine_mismatch", &[], &["PIE-R1009"]),
    word("workspace_identity_mismatch", &[], &["PIE-R1002"]),
    word("workspace_identity_missing", &[], &["PIE-R1001"]),
    word("workspace_open_conflict", &[], &["PIE-R1009"]),
    word("workspace_platform_mismatch", &[], &["PIE-R1009"]),
    word("workspace_record_limit_exceeded", &[], &["PIE-R1009"]),
    word("workspace_reference_mismatch", &[], &["PIE-R1002"]),
    word("workspace_root_mismatch", &[], &["PIE-R1002"]),
    word("workspace_root_missing", &[], &["PIE-R1001"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_is_sorted_and_follows_the_scheme() {
        assert!(WORDS.is_sorted_by(|a, b| a.word < b.word));
        for entry in WORDS {
            assert!(matches!(split(entry.word), Ok((Some(_), _))), "{entry:?}");
            assert_eq!(lookup(entry.word), Some(entry));
            assert!(
                entry.compile.iter().all(|code| code.starts_with("PIE-B"))
                    && entry.run.iter().all(|code| code.starts_with("PIE-R"))
                    && entry.import.iter().all(|code| code.starts_with("PIE-M")),
                "{entry:?}"
            );
            let carriers = [entry.compile, entry.run, entry.import, entry.reports];
            assert!(carriers.iter().any(|names| !names.is_empty()), "{entry:?}");
            assert!(
                carriers
                    .iter()
                    .all(|names| names.is_sorted_by(|a, b| a < b)),
                "{entry:?}"
            );
        }
    }

    #[test]
    fn a_word_splits_into_its_subject_and_the_longest_problem() {
        for (word, parts) in [
            (
                "join_where_predicate_not_admitted",
                (Some("join_where_predicate"), "not_admitted"),
            ),
            (
                "int_range_proof_missing",
                (Some("int_range"), "proof_missing"),
            ),
            ("source_null_found", (Some("source_null"), "found")),
            (
                "float_division_by_zero",
                (Some("float"), "division_by_zero"),
            ),
            ("internal_stage_port_drift", (None, "stage_port_drift")),
        ] {
            assert_eq!(split(word), Ok(parts), "{word}");
            assert!(grammatical(word), "{word}");
        }
    }

    #[test]
    fn a_word_outside_the_scheme_says_why() {
        for (word, bad) in [
            ("join_shape_not_admitted_in_slice7", Bad::Forbidden),
            ("mysql_full_join_approved_non_support", Bad::Forbidden),
            (
                "window_frame_rows_approved_non_support_on_postgres",
                Bad::Forbidden,
            ),
            ("collect_on_target_not_admitted", Bad::Forbidden),
            ("contract_v2_mismatch", Bad::Forbidden),
            ("x_unsupported", Bad::Forbidden),
            ("stage_drift_found", Bad::Forbidden),
            ("source_field_not_found", Bad::Forbidden),
            ("internal_reviewed_shape", Bad::Forbidden),
            ("PUBLIC_R2_TRUST", Bad::Spelling),
            ("internal_", Bad::Spelling),
            ("join__shape_missing", Bad::Spelling),
            ("slot_value_mismatch:3:Int", Bad::Spelling),
            ("", Bad::Spelling),
            ("internal", Bad::Problem),
            ("missing", Bad::Problem),
            ("order", Bad::Problem),
        ] {
            assert_eq!(split(word), Err(bad), "{word}");
            assert!(!grammatical(word) && lookup(word).is_none(), "{word}");
        }
    }
}
