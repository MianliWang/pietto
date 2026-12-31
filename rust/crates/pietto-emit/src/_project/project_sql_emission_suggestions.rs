//! Mirror of `pietto._project.project_sql_emission_suggestions` (`src/pietto/_project/project_sql_emission_suggestions.py`, 560 lines; Pietto 191f0eed).

use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

use crate::_project::project_sql_emission_ast::{PREMISE_VALUES, SOURCE_PREMISES};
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
        let Some(value) = lookup(values, family) else {
            continue;
        };
        let premise = premise_text(key, "statement", Value::Str(PyStr::from(value)));
        if detail == format!("{key}_premise_missing") {
            return Some(format!("add {premise} to \"environment\""));
        }
        if detail == format!("{key}_premise_mismatch") {
            return Some(format!("the reviewed {family} value is {premise}"));
        }
    }
    if let Some((key, _)) = SOURCE_PREMISES.iter().find(|(_, word)| *word == detail) {
        let premise = premise_text(key, "source", Value::Bool(true));
        return Some(format!("add {premise} to the source's \"premises\""));
    }
    if (detail, family) == ("measure_plan_not_admitted", "mysql") {
        return Some(
            "Each SELECT of this query's measures reads the same INTERSECT or EXCEPT, and MySQL loses rows of one that a statement reads twice. Read it in one relation that MySQL stores, such as `table w:` with `from common` and `select distinct id, key`, and give the model to `w`; over an `intersect all` or `except all`, whose equal rows DISTINCT would merge, select `id`, `key` and `n = row_number() window(order by id, key)` there. Or read this measure in a query of its own, or emit the statement for PostgreSQL.".to_owned(),
        );
    }
    if detail == "enum_labels_mismatch" {
        // `enums::labels_way` names the labels.
        return Some("write the enum in the order of the database".to_owned());
    }
    if detail == "premise_not_admitted" {
        return Some(format!(
            "remove the row_security premise of this source; {family} has no row security"
        ));
    }
    if detail == "contract_fields_mismatch" {
        return Some(
            "map every field of the source's shape once in \"fields\", in shape order; related lists each field that is not at its place there, beginning with the first one left out or out of order".to_owned(),
        );
    }
    if let Some(way) = contract_entry_way(detail, family) {
        return Some(way);
    }
    if detail == "target_release_mismatch" {
        let release = lookup(RELEASES, family).expect("RELEASES[family]");
        return Some(format!("the reviewed {family} release is \"{release}\""));
    }
    if detail == "order_by_evidence_missing" {
        return Some(
            "without GROUP BY, a key must be an input field, an expression, a let name or a SELECT output, with every part of a known type that orders".to_owned(),
        );
    }
    if matches!(
        detail,
        "arithmetic_result_out_of_range" | "unary_result_out_of_range" | "abs_result_out_of_range"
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

/// What repairs the contract entry of a field that does not agree with its shape, on every target.
pub(crate) fn contract_entry_way(detail: &str, family: &str) -> Option<String> {
    let entry = match detail {
        "contract_nullability_mismatch" => {
            "Set \"nullable\" of this field in the emission contract to true where its shape says \
             `| None`, and to false where it does not. If the column can hold None and the shape \
             does not say so, add `| None` to the field of the shape."
                .to_owned()
        }
        "contract_storage_mismatch" => {
            let (column, length) = match family {
                "postgres" => (
                    "PostgreSQL",
                    " For Text, `length` is at most 10485760, `max_characters` is at most `length`, and \
                     `collation` is the column's as the catalog spells it, such as en_US.utf8.",
                ),
                "mysql" => (
                    "MySQL",
                    " For Text, `length` is at most 16383 for my_varchar, at most 255 for my_char, and \
                     255, 65535, 16777215 or 4294967295 for my_text, `max_characters` is at most \
                     `length`, and `collation` is the column's as the catalog spells it, such as \
                     utf8mb4_0900_ai_ci.",
                ),
                "duckdb" => ("DuckDB", ""),
                _ => (
                    "SQLite",
                    " For Decimal, `precision` is at most 18, and at most 15 for sqlite_decimal_real.",
                ),
            };
            format!(
                "Give this field in the emission contract the storage of its column and a domain that \
                 fits the field's type, from the {column} column of \
                 docs/project-package.md#emission-contract-values.{length}"
            )
        }
        _ => return None,
    };
    Some(format!(
        "{entry} `pietto contract draft --replace NAME` writes the entry of a source again."
    ))
}

/// The action of an `internal_*` detail, which no other blocker stands beside
/// (`EmissionOutcome::failure`).
pub const INTERNAL_CHECK: &str = "Report this code and the whole detail as a defect of Pietto; do not edit generated SQL, ranges or requirements.";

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
        &["decimal_scale_limit_exceeded"],
        "Round an operand first: round(x, n) keeps n decimal places, as in round(a * b, 12) * c for a product of three quotients of 12 places each, and round(a / b, n) rounds the exact quotient once. MySQL holds at most 30 decimal places in a Decimal, and a computed Decimal has at most 38 digits.",
    ),
    (
        &["decimal_digits_limit_exceeded"],
        "Round an operand to fewer decimal places first, such as round(a, 2) * b or round(a, 2) / b, or keep fewer of a quotient, such as round(a / b, 6). Write an average as sum(x) / count(x) if count(x) > 0 else None. MySQL computes in nine groups of nine digits, counted apart before and after the decimal point, and past them it drops decimal places without an error; it compares in at most 65 digits, 30 of them decimal places.",
    ),
    (
        &["decimal_sum_limit_exceeded"],
        "Round the values in an earlier query, such as v = round(x, 2), and write sum(v) or avg(v) over that query. Rounding drops decimal places only: where more than 45 digits stand before the decimal point, declare the field and its column, or a view of it, with the digits that the values have, such as Decimal(38, 0). MySQL holds at most 65 digits, and it adds values of at most 46 digits, because the total of 2^63 values can have 19 digits more. A PostgreSQL project adds values of up to 65 digits.",
    ),
    (
        &[
            "generated_structure_limit_exceeded",
            "parameter_occurrence_limit_exceeded",
            "artifact_byte_limit_exceeded",
            "sql_byte_limit_exceeded",
        ],
        "Reduce the selected query structure, parameter occurrences or output size to fit the reviewed emission limits; do not bypass the limit.",
    ),
    (
        &[
            "distinct_field_storage_mismatch",
            "float_result_out_of_range",
            "group_key_out_of_range",
            "group_key_storage_mismatch",
            "literal_unrepresentable",
            "logical_operand_out_of_range",
            "lpad_width_out_of_range",
            "scalar_read_type_mismatch",
            "substring_index_out_of_range",
            "text_length_out_of_range",
            "text_replace_result_out_of_range",
            "unary_result_unrepresentable",
            "values_cell_unrepresentable",
            "window_default_out_of_range",
            "window_frame_offset_out_of_range",
            "window_order_key_not_admitted",
            "window_partition_key_not_admitted",
            "window_range_boundary_out_of_range",
            "window_range_key_out_of_range",
            "window_value_out_of_range",
        ],
        "Use an expression whose result fits its actual source carrier, logical type and nullability. Keep unsupported expressions in check/plan; changing the contract or forcing a cast does not establish that proof.",
    ),
    (
        &[
            "avg_range_proof_missing",
            "decimal_field_storage_missing",
            "expression_type_missing",
            "float_aggregate_range_proof_missing",
            "float_field_storage_missing",
            "group_key_decimal_parameters_missing",
            "group_key_range_proof_missing",
            "group_key_collation_missing",
            "int_range_proof_missing",
            "join_field_type_missing",
            "limit_static_value_missing",
            "field_meaning_missing",
            "logical_type_missing",
            "lpad_result_bound_missing",
            "join_on_evidence_missing",
            "join_on_field_type_missing",
            "membership_condition_missing",
            "membership_null_type_missing",
            "order_direction_missing",
            "set_operand_storage_missing",
            "substring_result_bound_missing",
            "sum_range_proof_missing",
            "text_case_result_bound_missing",
            "text_concat_result_bound_missing",
            "text_length_bound_missing",
            "text_replace_result_bound_missing",
            "window_bucket_static_value_missing",
            "window_count_parameter_missing",
            "window_default_static_value_missing",
            "window_frame_bound_missing",
            "window_frame_offset_missing",
            "window_offset_static_value_missing",
            "window_order_direction_missing",
            "window_policy_missing",
            "window_position_static_value_missing",
            "window_range_arithmetic_proof_missing",
            "window_value_argument_type_missing",
        ],
        "Keep this expression in check/plan, or select a direct field with a reviewed carrier: the compiler lacks the required proof. Do not invent a range, meaning or bound in the contract.",
    ),
    (
        &[
            "field_domain_premise_mismatch",
            "declared_scope_conflict",
            "predicate_retention_conflict",
            "set_column_decimal_parameters_mismatch",
            "set_column_collation_mismatch",
            "target_profile_conflict",
            "text_collation_conflict",
        ],
        "Make the source and contract describe the same actual carrier and target premises. Keep incompatible operations separate; do not discard a conflicting requirement to force emission.",
    ),
    (
        &[
            "requirement_conflict",
            "requirement_enforcement_missing",
            "requirement_profile_conflict",
        ],
        "Choose a target whose reviewed capabilities satisfy the original requirement, or keep this declaration in check/plan. Do not drop the requirement.",
    ),
    (
        &[
            "any_predicate_type_mismatch",
            "arithmetic_operand_not_admitted",
            "between_types_not_admitted",
            "binary_operator_not_admitted",
            "cast_not_admitted",
            "comparison_operator_not_admitted",
            "comparison_types_not_admitted",
            "conditional_not_admitted",
            "date_trunc_unit_not_admitted",
            "decimal_operand_not_admitted",
            "decimal_scale_mismatch",
            "float_division_not_admitted",
            "float_operand_not_admitted",
            "float_remainder_not_admitted",
            "like_collation_not_admitted",
            "list_operation_operand_not_admitted",
            "literal_context_not_admitted",
            "logical_operand_type_mismatch",
            "membership_not_admitted",
            "membership_types_not_admitted",
            "query_clause_not_admitted",
            "membership_relation_width_mismatch",
            "round_digits_not_admitted",
            "expression_not_admitted",
            "join_where_predicate_not_admitted",
            "joined_let_expression_not_admitted",
            "let_expression_not_admitted",
            "qualify_predicate_not_admitted",
            "where_predicate_not_admitted",
            "call_signature_not_admitted",
            "sign_operand_not_admitted",
            "null_sign_not_admitted",
            "not_operand_type_mismatch",
            "unary_operator_not_admitted",
            "sign_operand_type_mismatch",
        ],
        "Use an already supported scalar form with its reviewed operand carriers, or keep this expression in check/plan. Do not use a cast or a different contract to force emission.",
    ),
    (
        &[
            "aggregate_argument_not_admitted",
            "distinct_field_not_admitted",
            "first_last_order_key_not_admitted",
            "group_key_type_not_admitted",
            "hidden_order_key_not_admitted",
            "query_shape_not_admitted",
            "order_key_storage_not_admitted",
            "order_key_not_admitted",
            "order_expression_not_admitted",
            "field_storage_not_admitted",
            "field_meaning_not_admitted",
            "set_operand_not_admitted",
            "string_agg_argument_not_admitted",
        ],
        "Use a reviewed direct projection or grouping/order/set form with matching carriers, or keep this declaration in check/plan; do not widen equality or coerce operands to force emission.",
    ),
    (
        &[
            "full_join_condition_not_admitted",
            "full_join_operand_not_admitted",
            "full_join_operand_type_not_admitted",
            "full_join_equality_not_admitted",
            "full_join_equality_missing",
            "join_on_expression_not_admitted",
            "full_join_not_admitted",
        ],
        "For FULL JOIN use direct == or same_value comparisons between fields of the two inputs. Combine supported equalities with and. Check the target's comparison domains for other joins.",
    ),
    (
        &[
            "parameter_type_not_admitted",
            "table_function_not_admitted",
            "physical_source_missing",
        ],
        "Keep this declaration in check/plan or select an artifact using the forms reviewed for the requested target. Do not relabel the target or source carrier to bypass this refusal.",
    ),
    (
        &[
            "collect_not_admitted",
            "list_operation_not_admitted",
            "unnest_not_admitted",
        ],
        "A collected list compiles for PostgreSQL and DuckDB projects. For this target join the rows and read them flat: one row for each child, ordered by the parent's key and then by the child's.",
    ),
    (
        &[
            "window_argument_not_admitted",
            "window_default_not_admitted",
            "window_frame_unit_not_admitted",
            "window_from_last_not_admitted",
            "window_function_not_admitted",
            "window_ignore_nulls_not_admitted",
            "window_parameter_not_admitted",
        ],
        "Use the documented window function, argument and frame surface for this target, or keep this window in check/plan; unsupported modifiers cannot be enabled by a contract premise.",
    ),
    (
        &["window_frame_parameter_not_admitted"],
        "MySQL computes the bounds of a RANGE frame in the type of the bound value, which its driver sends as UNSIGNED, so a bound below 0 fails. Write the offset as a literal, or emit this query for PostgreSQL. A ROWS frame takes the parameter, but it counts rows, not key values.",
    ),
    (
        &["set_column_storage_mismatch"],
        "The database keeps the columns at this place in types that it does not join, such as json beside jsonb, or two enum types. Read one of them from a view that converts it, and describe that view in the contract.",
    ),
    (
        &["set_column_parameter_width_not_admitted"],
        "Only the binding of the header parameter fixes the width of this MySQL Text column, and the columns of a set operation need one width. Compute the value in the query that reads the set operation, or emit this query for PostgreSQL.",
    ),
    (
        &["expression_evidence_missing"],
        "Run check --project and resolve its diagnostics. Where it warns of an output that is only None (PIE-S2385) and only a set operation reads the relation, write that relation as a `let` of the query that has the set: it has no SQL of its own. Keep any other part without a type in check/plan rather than fabricating plan evidence.",
    ),
    (
        &[
            "output_evidence_missing",
            "call_evidence_missing",
            "distinct_evidence_missing",
            "group_by_evidence_missing",
            "group_test_evidence_missing",
            "join_evidence_missing",
            "limit_evidence_missing",
            "qualify_evidence_missing",
            "semantic_check_failed",
            "set_operation_evidence_missing",
            "source_evidence_missing",
            "stage_evidence_missing",
            "window_evidence_missing",
        ],
        "Run check --project and resolve the declaration diagnostics or missing planning prerequisite, then emit again. Keep a still-unsupported declaration in check/plan rather than fabricating plan evidence.",
    ),
    (
        &[
            "window_argument_out_of_range",
            "table_function_binding_unrepresentable",
        ],
        "Use a value within the reviewed logical and physical domain for this operation. Keep unsupported arguments in check/plan; do not change the contract to claim a different carrier.",
    ),
    (
        &[
            "aggregate_signature_not_admitted",
            "aggregate_argument_missing",
            "distinct_field_equality_not_admitted",
            "aggregate_result_not_admitted",
            "window_signature_not_admitted",
        ],
        "Use the reviewed argument and result carrier for the selected aggregate, window or equality operation, or keep this declaration in check/plan.",
    ),
    (
        &[
            "aggregate_result_type_missing",
            "group_key_type_missing",
            "window_result_type_missing",
        ],
        "Run check --project and retain the source declaration that establishes this type or window. If the compiler still cannot prove it, keep the expression in check/plan; do not fabricate evidence.",
    ),
];

/// py: `_project/project_sql_emission_suggestions.py:468`
pub const _ACTIONS: &[(&str, &str)] = &[
    (
        "measure_plan_not_admitted",
        "Read this measure in a query over its own relation, or without what repeats the rows: in one SELECT its rows, or those that the rest of the query aggregates, would repeat.",
    ),
    (
        "time_zone_not_admitted",
        "convert with \"UTC\", or emit for another target: SQLite has no time zones",
    ),
    (
        "check_condition_not_admitted",
        "State the rule as a check whose condition this target can write, or select other rules with --name: this target has no statement for a Json key, for a test of this field's contract domain or, on MySQL, for a DECIMAL(65, s) key beside one with more digits before the point: no MySQL type holds both.",
    ),
    (
        "window_key_missing",
        "Give this window a partition or order key, or count a field that is never NULL: count() without a key reads no field, and this target has no rule for such a window.",
    ),
    (
        "window_value_not_admitted",
        "Name a field as the value of this window: this target has no rule for a literal there. To shift or repeat a constant, select it under a name in an earlier table or query and name that column; None needs a type there, so select nullif(3, 3) for a None beside an Int default.",
    ),
    (
        "merged_expression_limit_exceeded",
        "One expression has more than 100000 nodes once the server has copied each value that a call or test reads more than once, and each table, query and let that Pietto cannot have it store. Read the repeated value once, compute part of the expression in a let, or store a step in a database table.",
    ),
    (
        "select_nesting_limit_exceeded",
        "MySQL takes at most 64 SELECTs inside one another, and each let, filter, table or query that is read through another is one more. Put several lets into one expression, read fewer tables through one another, or split the query.",
    ),
    (
        "window_count_limit_exceeded",
        "MySQL takes at most 127 windows in one SELECT, where calls that name one window read one, and so do calls that write an equal one out. Give more calls the same window, compute some of the windows in another table, or split the query.",
    ),
    (
        "relation_copy_limit_exceeded",
        "MySQL writes a table, query or let again for each read of it, here more than 30000 SELECTs with a JOIN counting as ten, or parses one more than 1024 times again; a FULL JOIN reads its inputs twice. Read each relation once at each step, split the query, or store a step in a database table.",
    ),
    (
        "contract_field_missing",
        "Map every field of the JOIN input shape in the emission contract, in shape order, using its actual physical column.",
    ),
    (
        "join_input_storage_missing",
        "Use a source shape with an admitted representation for every JOIN input field; omitting an unsupported field only in SELECT does not establish that representation.",
    ),
    (
        "window_bool_result_not_admitted",
        "Keep this Bool window result in check/plan; the current MySQL window path does not establish its required Bool representation.",
    ),
    (
        "window_int_argument_not_admitted",
        "Use a reviewed direct-source Int argument for this MySQL window, or keep the computed argument in check/plan; its result carrier has not been established.",
    ),
    (
        "unnest_child_type_not_admitted",
        "Use an admitted Int, Bool or bounded Text collection child for Unnest; wider child types remain outside this execution/emission path.",
    ),
    (
        "source_mapping_missing",
        "Add this source to the \"sources\" of the emission contract, with its module, kind and name and its actual relation. `pietto contract draft` writes an entry for each source that has none and keeps the others.",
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
        "column_identifier_unrepresentable",
        "Map each source field to its actual physical column, using distinct target-representable identifiers; do not invent columns or aliases in the contract.",
    ),
    (
        "output_label_unrepresentable",
        "Choose a projection label within the requested target's identifier limits.",
    ),
    (
        "decimal_parameters_missing",
        "Declare this field, or the type alias it uses, as Decimal(p, s) with the precision and scale of its column, such as Decimal(12, 2); a plain Decimal has none to match the contract.",
    ),
    (
        "set_row_types_not_admitted",
        "Only `union all` takes this column: the other set operations compare rows. Write `union all`, or leave the column out of the operands.",
    ),
    (
        "conditional_count_not_admitted",
        "Check the predicate and operands of this conditional count on MySQL, or try PostgreSQL.",
    ),
    (
        "conditional_test_field_missing",
        "Test a field of the member, such as `if o.paid`: a test that reads no field is the same for every row.",
    ),
    (
        "group_test_not_admitted",
        "Check the member predicate of this group test on MySQL, or try PostgreSQL.",
    ),
    (
        "group_test_field_missing",
        "Test a field of the member, such as `any(o.paid for o in group)`: a test that reads no field is the same for every row.",
    ),
    (
        "join_shape_not_admitted",
        "Use an admitted JOIN shape, or keep this query in check/plan.",
    ),
    (
        "select_expression_not_admitted",
        "Use an admitted scalar SELECT projection; keep other unsupported expression sites in check/plan.",
    ),
    (
        "range_frame_key_count_mismatch",
        "Use exactly one reviewed ORDER key for an offset RANGE frame, or keep this frame in check/plan.",
    ),
    (
        "range_frame_nullable_key_not_admitted",
        "Use a never-None signed-Int ORDER key for an offset RANGE frame on MySQL, or emit this frame for PostgreSQL; do not declare a nullable source non-null in the contract.",
    ),
    (
        "range_frame_key_type_not_admitted",
        "Use a signed-Int ORDER key for an offset RANGE frame, or keep the frame in check/plan.",
    ),
    (
        "aggregate_function_not_admitted",
        "This target has no rule for this aggregate function: use one that the language page lists for it, or emit the query for another target.",
    ),
    (
        "count_distinct_tuple_not_admitted",
        "For a MySQL distinct tuple use direct Int and Bool fields and Text fields of VARCHAR or CHAR columns. Check other tuples for PostgreSQL.",
    ),
    (
        "first_last_not_admitted",
        "Emit this first or last for PostgreSQL, or keep it in check/plan: this first or last form is not admitted on MySQL yet.",
    ),
    (
        "rewrite_rules_not_admitted",
        concat!(
            "MySQL emission does not take --rewrite-rules v1; leave the option out, as its rules are reviewed for PostgreSQL ",
            crate::postgres_release!()
        ),
    ),
    (
        "stddev_int_not_admitted",
        "Emit this Int stddev for PostgreSQL, or keep it in check/plan: MySQL computes an integer deviation in DOUBLE, which loses Int accuracy; casting the input does not restore it.",
    ),
    (
        "variance_int_not_admitted",
        "Emit this Int variance for PostgreSQL, or keep it in check/plan: MySQL computes an integer variance in DOUBLE, which loses Int accuracy; casting the input does not restore it.",
    ),
    (
        "pvariance_int_not_admitted",
        "Emit this Int pvariance for PostgreSQL, or keep it in check/plan: MySQL computes an integer variance in DOUBLE, which loses Int accuracy; casting the input does not restore it.",
    ),
    (
        "pstdev_int_not_admitted",
        "Emit this Int pstdev for PostgreSQL, or keep it in check/plan: MySQL computes an integer deviation in DOUBLE, which loses Int accuracy; casting the input does not restore it.",
    ),
    (
        "variance_key_not_admitted",
        "Use a key, or a column of a set operation, that is not computed from a stddev, variance, pvariance or pstdev result, such as the GROUP BY key of the relation that computes it, or emit this query for PostgreSQL: each database sums the squares its own way, so two results that are equal on one can differ in their last digits on the other.",
    ),
    (
        "relation_read_limit_exceeded",
        "Read an INTERSECT or EXCEPT whose rows hold no Float once in a statement, where a FULL JOIN reads each of its inputs twice: read it in one relation that MySQL stores, such as `table w:` with `from common` and `select distinct id, key`, and read `w` in its place, or emit the statement for PostgreSQL. Over an `intersect all` or `except all`, whose equal rows DISTINCT would merge, select `id`, `key` and `n = row_number() window(order by id, key)` in `w` instead. MySQL 8.4.12 and 8.4.13 keep the rows of such a set in one temporary table for the whole statement, and a second read of it lost rows or failed with error 1030, even in memory. If an operand of a Float `*` or `/` reads this relation, MySQL SQL reads it once for each copy of the operand: select the read as a column of a table or a relation `let` first, such as `table w:` with `from t` and `select id, price, rate = scalar r.h`, and compute `price * rate` over `w`. An Int / or % writes each operand twice, and one inside another more often, unless the SQL holds its divisor as a literal such as 7, which bind-safe binds instead: select what an operand reads from this relation as an output of another relation, and use that output in the / or %.",
    ),
    (
        "window_aggregate_not_admitted",
        "For a MySQL sum or avg window use an Int or Float field. Check this aggregate window for PostgreSQL.",
    ),
    (
        "stage_columns_missing",
        "Give the source's shape a field and map it in the contract, or keep this declaration in check/plan: a WHERE or JOIN carries every field of its input, and its CTE cannot have an empty column list (MySQL has no SELECT without a column).",
    ),
];

/// The way past a B1003, B1004 or B1005 refusal of a project, in user words. Another code with
/// these details keeps its general action.
pub(crate) fn named_way(code: &str, detail: &str, family: &str) -> Option<String> {
    let owner = match detail {
        "sum_range_proof_missing" | "text_case_result_bound_missing" => "PIE-B1004",
        "text_case_collation_conflict" => "PIE-B1005",
        "merged_expression_limit_exceeded" => "PIE-B1007",
        _ => "PIE-B1003",
    };
    if code != owner {
        return None;
    }
    let way = match detail {
        // Both only from a MySQL guard, which writes the operands of its operation again.
        "float_operand_parameter_not_admitted" => "MySQL SQL writes each operand of a Float `*` or \
             `/` several times, and a query header parameter or a bind-safe literal is one read: \
             name it in a `let` first, such as `let r = rate` with `price * r`. A JOIN `on`, a \
             `qualify` and a relation `let` with `capture` lines read no such `let`: select it \
             there as a column of a relation `let`, such as `let w:` with `from t` and `select id, \
             price, r = rate`, and read `w` in place of `t`. A literal can also be a column of a \
             table, as `s = Float(2.0)`. In a `def`, which holds no `let`, take the literal as an argument and pass it \
             `r`. An aggregate takes no such `let` beside it: select it under a name in a \
             relation `let`, such as `let w:` with `from t` and `select s = sum(price)`, and \
             write `s * r` where the query reads `w`."
            .to_owned(),
        "float_operand_relation_not_admitted" => "MySQL SQL writes each operand of a Float `*` or \
             `/` several times, which this read of another relation does not allow: select the \
             read as a column of a table first, such as `table w:` with `from t` and `select id, \
             price, rate = Float(0.5) if id in reduced else 1.0`, and compute `price * rate` over `w`. A \
             relation `let` can hold it in place of the table, also where the other relation reads \
             a query header parameter, but not an `any(...)` or the read of a relation with \
             `capture` lines. Where one with `capture` lines reads such a parameter, no table can \
             hold it either: write the operation in each branch, such as `price * 0.5 if exists r \
             else price`, or that of a `scalar` inside the relation."
            .to_owned(),
        "parameter_type_not_admitted" if family == "mysql" => "MySQL has no DECIMAL of more than 30 \
             decimal places: declare a parameter of a type that it has, such as `Decimal(38, 30)`, or \
             emit the query for PostgreSQL."
            .to_owned(),
        "merged_expression_limit_exceeded" if family == "mysql" => format!(
            "{} MySQL SQL also writes each operand of a Float `*` or `/` three or four times: a chain of them \
             grows least as one expression.",
            action(detail)?
        ),
        "comparison_types_not_admitted" => format!(
            "Compare two values of one type and carrier, or two numbers: an Int, a Decimal and a Float \
             compare with each other. A Date or Timestamp also \
             compares with the other of the two and with a Text literal that writes its value in full, such \
             as \"2024-03-01\" or \"2024-03-01 12:30:00\". In place of any other Text literal beside a Date \
             field, read a header parameter of the field's \
             type, such as `query q(since: Date):` with `where shipped >= since`; \
             otherwise, {SINGLE_FILE}."
        ),
        "between_types_not_admitted" => format!(
            "Give every value of the range one type and carrier, or mix Int, Decimal and Float values; for a parameter, a relation read or another such range between an exact number and a Float \
             write two comparisons, such as `low <= n and n <= rate`. Beside a Date or Timestamp, a Text literal \
             writes its value in full, such as \"2024-03-01\" or \"2024-03-01 12:30:00\". Otherwise, \
             {SINGLE_FILE}."
        ),
        // Also the relation reads.
        "membership_types_not_admitted" => format!(
            "Give every value of a list one type and carrier, or mix Decimal and Int. Beside a Date or Timestamp, a Text literal writes \
             its value in full, such as \"2024-03-01\" or \"2024-03-01 12:30:00\". A relation read takes a \
             value of its column's type: to filter by a literal or to compare a Decimal with an Int write `where any(r.day == \"2024-03-01\" for r \
             in days)`, not `\"2024-03-01\" in days`. Otherwise, {SINGLE_FILE}."
        ),
        "decimal_operand_not_admitted" if family == "mysql" => "A MySQL project writes an operand of a \
             Decimal computation more than once where it is a divisor, where a result can have more than 38 \
             digits, and in a `round` whose mode is not `half_away_from_zero` or `toward_zero`. Where such \
             an operand reads a query parameter or another relation, or holds two \
             more such computations, one in the other, as in `a / b / c / d`, name it in a `let` and \
             compute from the name: `let r = a / b / c`, then `r / d`. Or round an operand to fewer digits \
             first. It also takes no value of `scalar(...)` as an operand: join the one-row query \
             with `cross join`, and compute with its field. Keep any other such operand in check/plan."
            .to_owned(),
        "decimal_operand_not_admitted" if family == "postgres" => format!(
            "PostgreSQL SQL writes the value of a `round` more than once where the mode is not \
             `half_away_from_zero` or `toward_zero`. Where that value reads a query parameter, name \
             the parameter in a `let` and round the name: `let r = rate`, then `round(r, 1, \
             \"half_even\")`. A Decimal computation also takes no value of `scalar(...)` as an \
             operand: join the one-row query with `cross join`, and compute with its field. \
             Otherwise, {SINGLE_FILE}."
        ),
        "text_case_result_bound_missing" if family == "mysql" => {
            "A MySQL project takes `lower` and `upper` of a text of at most 16,777,216 characters in the \
             target's encoding and collation. Cut a longer one first, such as \
             `upper(substr(lpad(code, width, \"0\"), 1, 100))`, or pad the changed text: \
             `lpad(upper(code), width, \"0\")`."
                .to_owned()
        }
        "text_case_collation_conflict" => {
            "PostgreSQL changes letters by the rules of one collation, and this text can come from \
             columns with two. Change them before the texts meet, such as \
             `coalesce(lower(a), lower(b))` in place of `lower(coalesce(a, b))`, or in each query \
             that a set operation reads."
                .to_owned()
        }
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
    // Only internal checks give PIE-B1008.
    if code == "PIE-B1008" || detail.starts_with("internal_") {
        return INTERNAL_CHECK.to_owned();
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
    if detail == "group_test_argument_type_not_admitted"
        || detail
            .strip_suffix("_argument_type_not_admitted")
            .is_some_and(|name| INT_DOMAIN.contains(&name))
    {
        return "Use the aggregate's reviewed direct argument carrier, or keep it in check/plan; do not coerce its input to force emission.".to_owned();
    }
    if detail == "window_frame_groups_not_admitted" && family == Some("mysql") {
        return "MySQL emits a GROUPS frame whose bounds are unbounded or current row. Use such bounds, or check this window for PostgreSQL.".to_owned();
    }
    if ["rows", "range", "groups"]
        .iter()
        .any(|unit| detail == format!("window_frame_{unit}_not_admitted"))
    {
        return "Use a frame unit reviewed for the requested target, or keep this window in check/plan.".to_owned();
    }
    if detail == "window_frame_exclusion_not_admitted" {
        return "Use NO OTHERS or an exclusion reviewed for the requested target, or keep this window in check/plan.".to_owned();
    }
    if let Some(function) = detail
        .strip_prefix("window_")
        .and_then(|rest| rest.strip_suffix("_exclude_ties_not_admitted"))
        .filter(|function| windowing::FRAME_VALUE.contains(function))
    {
        return format!(
            "PostgreSQL misreads {function} with EXCLUDE TIES over a ROWS frame that leaves out the current row. Write `exclude group`, which keeps the same rows over such a frame."
        );
    }
    panic!("unclassified blocker suggestion: {code}/{detail}");
}
