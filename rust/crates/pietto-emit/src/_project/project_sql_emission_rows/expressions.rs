//! Realize scalar expressions and check their input carriers before SQL emission.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// py: `_project/project_sql_emission_rows.py:8066`
pub fn _comparison(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    comparison: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLComparison,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let _frame = crate::frames::enter("_comparison");
    let operator = ast.get(comparison.expression).operator.as_str();
    if !COMPARISONS.iter().any(|(known, _)| *known == operator) {
        return Err(("PIE-B1003", "comparison_operator_not_admitted"));
    }
    let values = _operands(
        ast,
        request,
        columns,
        &[&comparison.left, &comparison.right],
        uses,
        reference_type,
    )?;
    let family = request.family.as_str();
    let values = civil_operands(ast, family, values);
    let (left, right) = crate::frames::genexpr(|| {
        (
            realization_of(ast, &values[0], family),
            realization_of(ast, &values[1], family),
        )
    });
    if matches!(operator, "==" | "!=") && unrecovered_float_rows(&left, &values) {
        return Err(("PIE-B1003", "comparison_types_not_admitted"));
    }
    let checked = if matches!(operator, "like" | "not like") {
        resolved_like_realization(family, tag, nullable, &left, &right)
    } else {
        resolved_comparison_realization(family, tag, nullable, &left, &right, Some(operator))
    }?;
    Ok(operation(expression, "comparison", values, checked))
}

/// py: `_project/project_sql_emission_rows.py:8106`
pub fn _between(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    between: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLBetween,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let refs = [&between.value, &between.lower, &between.upper];
    let values = _operands(ast, request, columns, &refs, uses, reference_type)?;
    let family = request.family.as_str();
    let values = civil_operands(ast, family, values);
    let realized: Vec<_> = values
        .iter()
        .map(|value| realization_of(ast, value, family))
        .collect();
    let checked = resolved_between_realization(family, tag, nullable, &realized)?;
    if two_tests(ast, family, &values) && !written_twice(ast, family, &values[0]) {
        return Err(("PIE-B1003", "between_types_not_admitted"));
    }
    Ok(operation(expression, "between", values, checked))
}

/// Whether a chain is a test for each of its bounds: one BETWEEN would read its value and an exact
/// bound beside a Float as Floats, and binary64 does not keep all their values apart.
pub fn two_tests(ast: &Ast, family: &str, operands: &[RowValue]) -> bool {
    let is = |value: &RowValue, tags: &[&str]| {
        let realization = realization_of(ast, value, family);
        tags.contains(&&*realization.tag) && !_typed_null(&realization)
    };
    let [value, bounds @ ..] = operands else {
        return false;
    };
    let apart = |bound: &RowValue| {
        let digits = [value, bound].map(|value| decimal_digits(ast, family, value));
        !matches!(digits, [Some(value), Some(bound)] if decimal_types::compare_as_floats(value, bound))
    };
    is(value, &["Int", "Decimal"])
        && bounds.iter().any(|bound| is(bound, &["Float"]))
        && (bounds.iter()).any(|bound| is(bound, &["Int", "Decimal"]) && apart(bound))
}

/// `two_tests` of an operation.
pub fn split_range(ast: &Ast, family: &str, operation: &SQLOperation) -> bool {
    operation.kind == "between" && two_tests(ast, family, &operation.operands)
}

/// Two comparisons of a local expression need no derived table. Keep slots
/// and reads single, and do not double each level of a nested range.
pub(in crate::_project) fn paired_middle(value: &RowValue) -> bool {
    if reads_placeholder(value) {
        return false;
    }
    let mut nested = false;
    for part in value_nodes(value) {
        match part {
            RowValue::SQLBlockRead(_) | RowValue::SQLListOperation(_) => return false,
            RowValue::SQLOperation(op) if op.original.callee_name() == Some("lpad") => {
                return false;
            }
            RowValue::SQLOperation(op) if op.kind == "between" => {
                if nested {
                    return false;
                }
                nested = true;
            }
            _ => {}
        }
    }
    true
}

/// Whether the SQL may hold `value` twice: a bound value stands once, the statements of R2's recovery
/// are those of 0.1.11, the server reads a relation for each copy, and a chain inside such a chain
/// would double at each level.
fn written_twice(ast: &Ast, family: &str, value: &RowValue) -> bool {
    extended_expressions(family)
        && !mysql_reads_slot(value)
        && !(value_nodes(value).iter()).any(|node| match node {
            RowValue::SQLOperation(inner) => split_range(ast, family, inner),
            RowValue::SQLBlockRead(_) | RowValue::SQLListOperation(_) => true,
            _ => false,
        })
}

/// py: `_project/project_sql_emission_rows.py:8129`
/// A field, captured outer field or block read; a literal or a header parameter reads no row.
pub fn _reads_row(value: &RowValue) -> bool {
    let _frame = crate::frames::enter("_reads_row");
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) =
        crate::_project::forge_hooks::hook::<fn(&RowValue) -> bool>("rows._reads_row")
    {
        return replaced(value);
    }
    value_nodes(value).iter().any(|node| {
        matches!(
            node,
            RowValue::SQLStageReference(_)
                | RowValue::SQLCapturedReference(_)
                | RowValue::SQLBlockRead(_)
        )
    })
}

/// Whether an equality compares its first operand, a row read, with another one.
pub(in crate::_project) fn compares_rows(values: &[RowValue]) -> bool {
    matches!(values, [first, rest @ ..] if _reads_row(first) && rest.iter().any(_reads_row))
}

/// R2 recovers only what 0.1.11 emitted, which refused a MySQL Float equality of two row reads.
fn unrecovered_float_rows(first: &Realization, values: &[RowValue]) -> bool {
    RECOVERY_PROFILE.get() && first.tag == "Float" && compares_rows(values)
}

/// py: `_project/project_sql_emission_rows.py:9173`
/// Original comparison-domain law over already resolved physical inputs.
pub fn resolved_comparison_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    left: &Realization,
    right: &Realization,
    operator: Option<&str>,
) -> Resolved {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&str, &str, &crate::py::BoolOrStr, &Realization, &Realization, Option<&str>) -> Resolved,
    >("rows.resolved_comparison_realization")
    {
        return replaced(family, tag, nullable, left, right, operator);
    }
    const PAIR: Problem = ("PIE-B1003", "comparison_types_not_admitted");
    if tag != "Bool" {
        return Err(("PIE-B1002", "internal_comparison_result_not_bool"));
    }
    if let ("Decimal" | "Int", "Float") | ("Float", "Decimal" | "Int") =
        (left.tag.as_str(), right.tag.as_str())
    {
        let [left, right] =
            [left, right].map(|value| beside_float(family, &std::sync::Arc::new(value.clone())));
        return resolved_comparison_realization(
            family,
            tag,
            nullable,
            &*left.ok_or(PAIR)?,
            &*right.ok_or(PAIR)?,
            operator,
        );
    }
    if left.tag == "Decimal" || right.tag == "Decimal" {
        // Exact on every target, whatever the digits of the two.
        if ![left, right]
            .iter()
            .all(|value| decimal_branch_type(family, value, &None).is_some() && !_typed_null(value))
        {
            return Err(PAIR);
        }
        if matches!(operator, Some("==" | "!=")) {
            equality_types(family, &[left, right])?;
        }
        return Ok(_bool(family, nullable));
    }
    if left.tag != right.tag {
        // The target compares a Date as the midnight that begins it.
        return if civil_pair(family, left, right) {
            Ok(_bool(family, nullable))
        } else {
            Err(PAIR)
        };
    }
    if matches!(operator, Some("==" | "!=" | "<" | ">" | "<=" | ">="))
        && left.tag == "Bool"
        && extended_expressions(family)
        && bool_carrier(family, left)
        && bool_carrier(family, right)
    {
        return Ok(_bool(family, nullable));
    }
    let same_carrier =
        dict_eq(&left.storage, &right.storage) && dict_eq(&left.domain, &right.domain);
    if left.tag == "Bytes" {
        return if matches!(operator, Some("==" | "!="))
            && [left, right]
                .iter()
                .all(|v| document_or_bytes_carrier(family, "Bytes", &v.storage, &v.domain))
        {
            Ok(_bool(family, nullable))
        } else {
            Err(PAIR)
        };
    }
    if left.tag == "UUID" {
        // A UUID orders by its 16 bytes as unsigned big-endian values.
        return if same_carrier {
            Ok(_bool(family, nullable))
        } else {
            Err(PAIR)
        };
    }
    if !COMPARABLE.contains(&left.tag.as_str())
        || (TEMPORAL.contains(&left.tag.as_str()) || left.tag == enums::TAG) && !same_carrier
    {
        return Err(PAIR);
    }
    if left.tag == "Float"
        && (!float_carrier(left, Some(family), true) || !float_carrier(right, Some(family), true))
    {
        return Err(PAIR);
    }
    if left.tag == "Text" && !opts_eq(&_text_domain(left), &_text_domain(right)) {
        return Err(("PIE-B1005", "text_collation_conflict"));
    }
    Ok(_bool(family, nullable))
}

/// The one carrier of an `Instant` on `family`.
pub(in crate::_project) fn instant(
    family: &str,
    nullable: &crate::py::BoolOrStr,
) -> std::sync::Arc<Realization> {
    let kind = if family == "postgres" {
        "pg_timestamptz"
    } else {
        "my_datetime"
    };
    let domain = dict(&[("kind", "instant")]);
    realized("Instant", microseconds(kind), nullable, domain)
}

/// Two values that are each a `Date` or a `Timestamp` in the one carrier of its type on `family`,
/// which no typed NULL has.
pub(in crate::_project) fn civil_pair(
    family: &str,
    left: &Realization,
    right: &Realization,
) -> bool {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    extended_expressions(family)
        && [left, right].iter().all(|value| {
            matches!(value.tag.as_str(), "Date" | "Timestamp")
                && parameter_realization(family, &value.tag, false, false, &PyValue::None, None)
                    .is_ok_and(|own| {
                        dict_eq(&own.storage, &value.storage) && dict_eq(&own.domain, &value.domain)
                    })
        })
}

/// py: `_project/project_sql_emission_rows.py:9236`
pub fn resolved_like_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    left: &Realization,
    right: &Realization,
) -> Resolved {
    if tag != "Bool"
        || left.tag != "Text"
        || right.tag != "Text"
        || !opts_eq(&_text_domain(left), &_text_domain(right))
    {
        return Err(("PIE-B1003", "like_collation_not_admitted"));
    }
    Ok(_bool(family, nullable))
}

/// py: `_project/project_sql_emission_rows.py:9247`
/// The comparison-domain law applied to each ordered BETWEEN operand.
pub fn resolved_between_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    values: &[std::sync::Arc<Realization>],
) -> Resolved {
    let [first, lower, upper] = values else {
        return Err(("PIE-B1008", "internal_between_operand_arity"));
    };
    // Numbers beside a Float are compared as Floats (D7), else Decimals beside Ints exactly.
    let number = |value: &Realization| matches!(value.tag.as_str(), "Int" | "Decimal" | "Float");
    if !COMPARABLE.contains(&first.tag.as_str()) && !matches!(first.tag.as_str(), "UUID" | "Bool")
        || [lower, upper].iter().any(|value| {
            value.tag != first.tag
                && !(number(value) && number(first))
                && !civil_pair(family, first, value)
        })
    {
        return Err(("PIE-B1003", "between_types_not_admitted"));
    }
    if _typed_null(first) {
        return Err(("PIE-B1003", "comparison_types_not_admitted"));
    }
    if _typed_null(lower) && _typed_null(upper)
        || !extended_expressions(family) && (_typed_null(lower) || _typed_null(upper))
        || first.tag == "Bool"
            && (tag != "Bool"
                || values
                    .iter()
                    .any(|v| !_typed_null(v) && !bool_carrier(family, v)))
    {
        return Err(("PIE-B1003", "between_types_not_admitted"));
    }
    for (bound, operator) in [(lower, ">="), (upper, "<=")] {
        // The other inequality still checks the value's carrier when
        // one typed bound is NULL. SQL BETWEEN keeps three-valued logic.
        if !_typed_null(bound) {
            resolved_comparison_realization(family, tag, nullable, first, bound, Some(operator))?;
        }
    }
    equality_types(family, &[first, lower, upper])?;
    Ok(_bool(family, nullable))
}

/// The calls that MySQL took after 0.1.11 and that its other laws admit to R2's recovery.
const LATER_CALLS: &[&str] = &[
    "day_of_year",
    "iso_week",
    "iso_year",
    "microsecond",
    "months_between",
    "quarter",
    "second",
    "weekday",
];

/// py: `_project/project_sql_emission_rows.py:9268`
/// `expression` is a scalar call or an aggregate argument call.
pub fn _scalar_call(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let _frame = crate::frames::enter("_scalar_call");
    let (symbol, arguments) = match expression {
        PlanExpr::ProjectSQLScalarCall(call) => (&call.callee_symbol, &call.arguments),
        PlanExpr::ProjectSQLAggregateArgumentCall(call) => (&call.callee_symbol, &call.arguments),
        _ => return Err(("PIE-B1003", "call_signature_not_admitted")),
    };
    let refs: Vec<_> = arguments.iter().collect();
    let mut values = _operands(ast, request, columns, &refs, uses, reference_type)?;
    let family = request.family.as_str();
    if recovers(family) && LATER_CALLS.contains(&symbol.name.as_str()) {
        return Err(("PIE-B1003", "call_signature_not_admitted"));
    }
    if symbol.name == "same_value" {
        values = civil_operands(ast, family, values);
    }
    if symbol.name == "instant"
        && let Some(time) = values.first_mut()
    {
        *time = timestamp_text(ast, family, time);
        // The SQL reads the text of a `let` as a time, so no other text may take its place.
        let text = realization_of(ast, time, family).tag == "Text";
        if text && written_literal_value(ast, time).is_none() {
            return Err(("PIE-B1003", "call_signature_not_admitted"));
        }
    }
    let plan = request.plan().unwrap_or_else(|error| raise(error));
    let realized: Vec<_> = crate::frames::genexpr(|| {
        values
            .iter()
            .map(|value| realization_of(ast, value, family))
            .collect()
    });
    let statics = crate::frames::genexpr(|| scalar_call_literals(ast, &symbol.name, &values));
    if symbol.name == "same_value" && unrecovered_float_rows(&realized[0], &values) {
        return Err(("PIE-B1003", "comparison_types_not_admitted"));
    }
    let checked = if symbol.name == "round" && tag == "Decimal" {
        let fraction =
            decimal_quotients::fraction(values[0].clone(), &|value| decimal_part(ast, value));
        let value = |value: &RowValue| {
            let realization = realization_of(ast, value, family);
            Ok::<_, Problem>((realization, _written_literal_value(ast, value)))
        };
        resolved_decimal_rounding(family, nullable, &fraction.read(value)?, &statics[1..])
    } else {
        resolved_scalar_call_realization(
            family,
            symbol,
            tag,
            nullable,
            &realized,
            Some(&statics),
            repeatable_scalar_operands(ast, &values)
                || symbol.name == "round" && mysql_round_operands(ast, &values, 0),
            family == "mysql" && mysql_checked_cell(ast, &plan, expression, &values),
        )
    }?;
    if family == "mysql"
        && symbol.name == "concat"
        && (values.iter().zip(&realized))
            .any(|(value, text)| text.binding && text.tag == "Text" && !reads_placeholder(value))
    {
        // CONCAT writes its result's width, which no earlier stage's placeholder tells here.
        return Err(("PIE-B1004", "text_concat_result_bound_missing"));
    }
    if family == "mysql"
        && symbol.name == "replace"
        && checked.binding
        && !values.iter().any(reads_placeholder)
        && !(get(&realized[2].domain, "max_characters").and_then(int_wide))
            .is_some_and(|width| width <= 1)
    {
        // As CONCAT, a REPLACE that can add characters.
        return Err(("PIE-B1004", "text_replace_result_bound_missing"));
    }
    if family == "mysql"
        && symbol.name == "lpad"
        && realized[1].binding
        && least_spread(ast, family, &values[1]) > u32::MAX.into()
    {
        // No value of the parameter brings the width within int4.
        return Err(("PIE-B1002", "lpad_width_out_of_range"));
    }
    let mut repeats = Vec::new();
    for (position, again) in written_operand_order(
        family,
        "scalar_call",
        Some(&symbol.name),
        tag,
        values.len(),
        written_form(ast, Some(&symbol.name), &values),
    ) {
        if again && holds_placeholder(&values[position]) {
            let operand = [refs[position]];
            repeats.extend(_operands(
                ast,
                request,
                columns,
                &operand,
                uses,
                reference_type,
            )?);
        }
    }
    guarded_operands(
        ast,
        family,
        RowValue::SQLOperation(std::sync::Arc::new(SQLOperation {
            original: expression.clone().into(),
            kind: "scalar_call".to_owned(),
            operands: values,
            repeats,
            realization: checked,
        })),
    )
}

/// How far apart the ends of an Int's range are at least, whatever its header parameters are
/// bound to: a product is 0 beside one that is 0.
fn least_spread(ast: &Ast, family: &str, value: &RowValue) -> u64 {
    let own = realization_of(ast, value, family);
    if !own.binding {
        return proven_int_bounds(&own).map_or(0, |(low, high)| high.abs_diff(low));
    }
    match value {
        RowValue::SQLOperation(operation)
            if matches!(operation.kind.as_str(), "sign" | "conditional")
                || operation.kind == "arithmetic"
                    && operation.original.operator(ast) != Some("*")
                || operation.original.callee_name() == Some("coalesce") =>
        {
            (operation.operands.iter())
                .map(|operand| least_spread(ast, family, operand))
                .max()
                .unwrap_or(0)
        }
        _ => 0,
    }
}

/// py: `_project/project_sql_emission_rows.py:9304`
pub fn _conditional(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    conditional: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLConditional,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let _frame = crate::frames::enter("_conditional");
    let refs = [
        &conditional.condition,
        &conditional.when_true,
        &conditional.when_false,
    ];
    let mut values = _operands(ast, request, columns, &refs, uses, reference_type)?;
    values.swap(0, 1);
    let family = request.family.as_str();
    let realized: Vec<_> = crate::frames::genexpr(|| {
        values
            .iter()
            .map(|value| realization_of(ast, value, family))
            .collect()
    });
    let statics: Vec<StaticValue> = (values.iter())
        .map(|value| _written_literal_value(ast, value))
        .collect();
    let checked = resolved_conditional_realization(family, tag, nullable, &realized, &statics)?;
    Ok(operation(expression, "conditional", values, checked))
}

/// py: `_project/project_sql_emission_rows.py:9326`
/// `values` are (when_true, condition, when_false), the rendered order.
pub fn resolved_conditional_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    values: &[std::sync::Arc<Realization>],
    static_values: &[StaticValue],
) -> Resolved {
    const REFUSED: Problem = ("PIE-B1003", "conditional_not_admitted");
    let [when_true, condition, when_false] = values else {
        return Err(("PIE-B1008", "internal_conditional_operand_arity"));
    };
    let branches = [when_true.clone(), when_false.clone()];
    if tag == "Decimal" {
        let [yes, _, no] = static_values else {
            return Err(REFUSED);
        };
        return decimal_branches(family, &branches, &[yes.clone(), no.clone()], nullable)
            .filter(|_| condition.tag == "Bool" && kind_is(&condition.domain, "bool01"))
            .ok_or(REFUSED);
    }
    let carrier = _concrete_values(&branches);
    let Some(carrier) = carrier.filter(|carrier| {
        condition.tag == "Bool" && kind_is(&condition.domain, "bool01") && carrier.tag == tag
    }) else {
        return Err(REFUSED);
    };
    match tag {
        "Text" => {
            let result = _text_carrier_result(family, &branches, nullable, None);
            return _of_branches(result, &branches)
                .map(|result| collated_result(result, &branches))
                .ok_or(REFUSED);
        }
        "Int" => return _int_carrier_result(family, &branches, nullable, false).ok_or(REFUSED),
        "Bool" => return _bool_carrier_result(family, &branches, nullable, false).ok_or(REFUSED),
        "Float" | "Timestamp" | "UUID" | "Duration" | "Instant" | enums::TAG => {}
        "Date" if extended_expressions(family) => {}
        _ => return Err(REFUSED),
    }
    if branches.iter().any(|branch| {
        branch.tag != carrier.tag
            || !_typed_null(branch)
                && (!dict_eq(&branch.storage, &carrier.storage)
                    || !dict_eq(&branch.domain, &carrier.domain))
    }) {
        return Err(REFUSED);
    }
    Ok(realized(
        tag,
        carrier.storage.clone(),
        nullable,
        carrier.domain.clone(),
    ))
}

/// py: `_project/project_sql_emission_rows.py:9371`
pub fn _membership(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    membership: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLMembership,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let _frame = crate::frames::enter("_membership");
    let refs: Vec<_> = std::iter::once(&membership.value)
        .chain(&membership.options)
        .collect();
    let values = _operands(ast, request, columns, &refs, uses, reference_type)?;
    let family = request.family.as_str();
    let values = civil_operands(ast, family, values);
    let realized: Vec<_> = crate::frames::genexpr(|| {
        values
            .iter()
            .map(|value| realization_of(ast, value, family))
            .collect()
    });
    if unrecovered_float_rows(&realized[0], &values) {
        return Err(("PIE-B1003", "membership_types_not_admitted"));
    }
    let checked = resolved_membership_realization(family, tag, nullable, &realized)?;
    Ok(operation(expression, "membership", values, checked))
}

/// py: `_project/project_sql_emission_rows.py:9397`
/// `v [NOT] IN` one whole producer's one column, under the literal-list carrier rule; never
/// folded into options, SEMI/ANTI or COALESCE.
pub fn _relation_membership(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    membership: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLRelationMembership,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let Some(target) = scoped_target(columns, &membership.r#use) else {
        return Err(("PIE-B1001", "internal_expression_block_use_outside_scope"));
    };
    let column = if target.r#use.edge.column == Some(0) {
        block_read_column(&target)
    } else {
        None
    };
    let Some((_, column)) = column else {
        return Err(("PIE-B1003", "membership_relation_width_mismatch"));
    };
    let value = build_row_value(
        ast,
        request,
        columns,
        &membership.value,
        uses,
        reference_type,
        &PlanCells::new(),
    )?;
    let family = request.family.as_str();
    let left = realization_of(ast, &value, family);
    if left.tag != column.tag {
        return Err(("PIE-B1003", "membership_types_not_admitted"));
    }
    if tag != "Bool" || *nullable != crate::py::BoolOrStr::Bool(true) {
        return Err((
            "PIE-B1002",
            "internal_relation_membership_result_not_nullable_bool",
        ));
    }
    let checked = resolved_membership_realization(family, tag, nullable, &[left, column])?;
    let kind = if ast.get(membership.expression).negated {
        "not_in"
    } else {
        "in"
    };
    Ok(RowValue::SQLBlockRead(std::sync::Arc::new(SQLBlockRead {
        original: expression.clone().into(),
        target: target.clone(),
        realization: checked,
        kind: kind.to_owned(),
        column: Some(0),
        operands: vec![value],
        predicate: None,
    })))
}

/// py: `_project/project_sql_emission_rows.py:9452`
pub fn resolved_membership_realization(
    family: &str,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    values: &[std::sync::Arc<Realization>],
) -> Resolved {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&str, &str, &crate::py::BoolOrStr, &[std::sync::Arc<Realization>]) -> Resolved,
    >("rows.resolved_membership_realization")
    {
        return replaced(family, tag, nullable, values);
    }
    const PAIR: Problem = ("PIE-B1003", "membership_types_not_admitted");
    if values.is_empty() || tag != "Bool" {
        return Err(("PIE-B1003", "membership_not_admitted"));
    }
    if values.len() > 1
        && values
            .iter()
            .any(|value| value.tag == "Decimal" && !_typed_null(value))
    {
        // Exact on every target, whatever the digits of each.
        if !values
            .iter()
            .all(|value| decimal_branch_type(family, value, &None).is_some())
        {
            return Err(PAIR);
        }
        if let [value, option] = values {
            equality_types(family, &[value, option])?;
        }
        return Ok(_bool(family, nullable));
    }
    let first = _concrete_values(values);
    if first.is_none() && values.iter().all(|value| _typed_null(value)) {
        return Err(("PIE-B1004", "membership_null_type_missing"));
    }
    // Operands of two other carriers are a pair emission does not admit.
    let Some(first) = first.filter(|first| {
        MEMBERSHIP_TYPES.contains(&first.tag.as_str())
            || first.tag == "Date" && extended_expressions(family)
    }) else {
        return Err(PAIR);
    };
    if values.len() == 1 {
        // The empty list is a target-independent Boolean constant, even for NULL lhs.
        if !matches!(nullable, crate::py::BoolOrStr::Bool(false)) {
            return Err(("PIE-B1002", "internal_empty_membership_not_non_null_bool"));
        }
        return Ok(_bool(family, &crate::py::BoolOrStr::Bool(false)));
    }
    if values[1..]
        .iter()
        .any(|option| !_membership_carrier_matches(&first, option))
    {
        return Err(PAIR);
    }
    Ok(_bool(family, nullable))
}

/// py: `_project/project_sql_emission_rows.py:9485`
pub fn _cast(
    ast: &Ast,
    request: &PreparedEmission,
    columns: &RowScope,
    expression: &PlanExpr,
    cast: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLCast,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    uses: &mut Uses,
    reference_type: ReferenceNode,
) -> Result<RowValue, Problem> {
    let value = build_row_value(
        ast,
        request,
        columns,
        &cast.value,
        uses,
        reference_type,
        &PlanCells::new(),
    )?;
    let family = request.family.as_str();
    let read = realization_of(ast, &value, family);
    if recovers(family) && tag == "Float" && read.tag == "Decimal" {
        return Err(("PIE-B1003", "cast_not_admitted"));
    }
    let checked = resolved_cast_realization(
        family,
        tag,
        declared_decimal(ast, ast.get(cast.expression).target),
        nullable,
        &read,
        decimal_operand_origin(ast, &value, family),
    )?;
    guarded_operands(
        ast,
        family,
        operation(expression, "cast", vec![value], checked),
    )
}

/// py: `_project/project_sql_emission_rows.py:9500`
/// `decimal`: the digits that `Decimal(value, precision, scale)` writes; `origin`: the class of
/// the value (`decimal_operand_origin`).
pub fn resolved_cast_realization(
    family: &str,
    tag: &str,
    decimal: Option<(i64, i64)>,
    nullable: &crate::py::BoolOrStr,
    value: &std::sync::Arc<Realization>,
    origin: Option<&str>,
) -> Resolved {
    const REFUSED: Problem = ("PIE-B1003", "cast_not_admitted");
    if tag == "Decimal" && extended_expressions(family) {
        let digits = |(precision, scale)| DecimalType { precision, scale };
        let from = if _typed_null(value) {
            decimal_types::NULL
        } else {
            digits(decimal_operand_parameters(family, value, origin).ok_or(REFUSED)?)
        };
        let converted = decimal_types::converted(from, decimal.map(digits));
        let digits = decimal_scale_fits(family, converted)?.digits;
        return Ok(decimal_realization(family, digits, nullable));
    }
    if tag == "Float" && _decimal_parameters(family, value).is_some() {
        return Ok(float_of(family, nullable));
    }
    if value.tag != "Int" || proven_int_bounds(value).is_none() {
        return Err(REFUSED);
    }
    if tag == "Text" {
        if !extended_expressions(family) {
            return Err(REFUSED);
        }
        // A signed 64-bit value has at most 20 characters.
        let (storage, encoding, collation) = if family == "postgres" {
            (dict(&[("kind", "pg_text")]), "UTF8", "C")
        } else {
            let mut storage = dict(&[("kind", "my_varchar")]);
            storage.insert("length".to_owned(), int_value(20));
            (storage, "utf8mb4", "utf8mb4_0900_bin")
        };
        let mut domain = dict(&[("kind", "text")]);
        domain.insert("max_characters".to_owned(), int_value(20));
        domain.extend(dict(&[
            ("encoding", encoding),
            ("collation", collation),
            ("padding", "NO PAD"),
        ]));
        return Ok(realized("Text", storage, nullable, domain));
    }
    if tag != "Float" {
        return Err(REFUSED);
    }
    Ok(float_of(family, nullable))
}

/// py: `_project/project_sql_emission_rows.py:9531`
/// A literal or carried literal-only LET, never an inferred value range.
pub fn _static_literal_value(ast: &Ast, value: &RowValue) -> StaticValue {
    let _frame = crate::frames::enter("_static_literal_value");
    use pietto_plan::_project::project_sql_emission_parameters::{
        ValueNode, result_value, tag_of, value_nodes,
    };
    let candidate = match value {
        RowValue::SQLStageReference(r) => r.column.literal.as_ref()?.value.clone(),
        // `parameters.value_nodes` raises ValueError for any other node.
        other => {
            crate::frames::peak(&["value_nodes"]);
            constant_of(other)?
        }
    };
    crate::frames::peak(&["value_nodes"]);
    let nodes = value_nodes(&candidate);
    let leaf = nodes.last()?;
    if !matches!(leaf, ValueNode::SQLLiteral(_) | ValueNode::SQLParameter(_)) {
        return None;
    }
    let tag = tag_of(ast, leaf.original())?.to_owned();
    crate::frames::peak(&["result_value", "value_nodes"]);
    let result = match result_value(ast, &candidate) {
        Ok(result) => result,
        Err(raised) => return caught(raised),
    };
    Some((tag, result))
}

/// `_static_literal_value` of a value that the SQL holds. A `?` has none: another binding gives it
/// another value, and the text that a decision by its value writes must fit each of them.
pub fn written_literal_value(ast: &Ast, value: &RowValue) -> StaticValue {
    use pietto_plan::_project::project_sql_emission_parameters::{ValueNode, value_nodes};
    let constant = match value {
        RowValue::SQLStageReference(r) => r.column.literal.as_ref().map(|l| l.value.clone()),
        other => constant_of(other),
    }?;
    let bound = matches!(
        value_nodes(&constant).last(),
        Some(ValueNode::SQLParameter(_))
    );
    (!bound).then(|| _static_literal_value(ast, value))?
}

/// The operator that the SQL of a comparison has. No rank is below 1, and for `= 1` MySQL would
/// build an index over the whole relation that stores the ranks, which only a JOIN needs: `alone`,
/// in one of `alone_units`, `rank == 1` is `<= 1`.
pub fn written_operator<'a>(
    ast: &Ast,
    alone: bool,
    comparison: &SQLOperation,
    operator: &'a str,
) -> &'a str {
    use crate::_project::project_sql_emission_windows::RANKING;
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    let rank = |value: &RowValue| {
        matches!(value, RowValue::SQLStageReference(read)
            if read.column.window.as_ref().and_then(|window| window.function.as_deref())
                .is_some_and(|function| RANKING.contains(&function)))
    };
    let first = |value: &RowValue| matches!(written_literal_value(ast, value), Some((tag, PyValue::Int(number))) if tag == "Int" && number == 1_i64.into());
    match comparison.operands.as_slice() {
        [left, right] if alone && operator == "==" => {
            if rank(left) && first(right) {
                "<="
            } else if first(left) && rank(right) {
                ">="
            } else {
                operator
            }
        }
        _ => operator,
    }
}

/// A literal that is written in the operation that reads it, also under signs: beside a Decimal it
/// has the digits it writes, and every value that is read by a name those of its type.
pub fn _written_literal_value(ast: &Ast, value: &RowValue) -> StaticValue {
    constant_of(value)?;
    _static_literal_value(ast, value)
}

/// What a scalar call reads of the literals among its operands: the digits of one value of
/// `coalesce` and `nullif`, and a static value, also of a `let`, for every other function.
pub fn scalar_call_literals(ast: &Ast, name: &str, values: &[RowValue]) -> Vec<StaticValue> {
    let literal = if matches!(name, "coalesce" | "nullif") {
        _written_literal_value
    } else {
        _static_literal_value
    };
    values.iter().map(|value| literal(ast, value)).collect()
}

/// MySQL Float rounding repeats its operand. Limit it to a leaf or one
/// sign over a finite inline Float. Rounding also takes what
/// `mysql_round_operands` admits.
pub(in crate::_project) fn repeatable_scalar_operands(ast: &Ast, values: &[RowValue]) -> bool {
    use pietto_plan::py::{SQLAnchorOrSQLUnary, SQLLiteralOrSQLParameter};
    if let [value @ RowValue::SQLUnary(unary)] = values {
        return matches!(unary.original.operator(ast), Some("+" | "-"))
            && matches!(&unary.operand, SQLAnchorOrSQLUnary::SQLAnchor(anchor)
                if matches!(anchor.operand, SQLLiteralOrSQLParameter::SQLLiteral(_)))
            && _float_literal_value(ast, value).is_some();
    }
    values.iter().all(|v| {
        matches!(
            v,
            RowValue::SQLStageReference(_) | RowValue::SQLAnchor(_) | RowValue::SQLParameterRead(_)
        )
    })
}

/// The most parts of a text or a width that MySQL's `lpad` writes again at each use.
pub(in crate::_project) const PAD_PARTS: usize = 8;

/// Whether MySQL's `lpad` writes this operand again at each use: one with few parts, and among them
/// no placeholder, no read of a relation and no other `lpad`, whose text would grow with each. It
/// computes any other once, as a column of a derived table, and then MySQL merges no relation that
/// has the value.
pub(in crate::_project) fn repeated_in_place(value: &RowValue) -> bool {
    let nodes = value_nodes(value);
    let is_plain = |node: &RowValue| match node {
        RowValue::SQLOperation(operation) => operation.original.callee_name() != Some("lpad"),
        _ => !matches!(
            node,
            RowValue::SQLParameterRead(_)
                | RowValue::SQLBlockRead(_)
                | RowValue::SQLListOperation(_)
        ),
    };
    nodes.len() <= PAD_PARTS && nodes.iter().all(is_plain) && !reads_placeholder(value)
}

/// Whether MySQL reads this value from a subquery: a read of another relation, or a `lpad` that
/// computes its text or width in a derived table.
pub(in crate::_project) fn mysql_subquery(value: &RowValue) -> bool {
    match value {
        RowValue::SQLBlockRead(_) => true,
        RowValue::SQLOperation(operation) => {
            operation.kind == "scalar_call"
                && operation.original.callee_name() == Some("lpad")
                && !(operation.operands.iter().take(2)).all(repeated_in_place)
        }
        _ => false,
    }
}

/// Whether a MySQL `lpad` can pass `max_allowed_packet`, past which MySQL's LPAD() gives NULL:
/// unless its width is at most 256, whose text any packet holds.
pub fn mysql_guarded_pad(ast: &Ast, family: &str, operation: &SQLOperation) -> bool {
    use pietto_observe::_project::project_sql_emission_portable_schema::MYSQL_PACKET_FLOOR_CHARACTERS;
    family == "mysql"
        && operation.kind == "scalar_call"
        && operation.original.callee_name() == Some("lpad")
        && !(operation.operands.get(1))
            .and_then(|width| proven_int_bounds(&realization_of(ast, width, family)))
            .is_some_and(|(_, high)| i128::from(high) <= MYSQL_PACKET_FLOOR_CHARACTERS as i128)
}

/// One operand's literal, by one of the functions above: `(tag, value)`, or None.
pub type StaticValue = Option<(
    String,
    pietto_plan::_project::project_sql_emission_parameters::PyValue,
)>;

/// `type(x) is int` for a static value, within i128 (wider reads as out of every range).
pub(in crate::_project) fn static_int(value: &StaticValue, tag: &str) -> Option<Option<i128>> {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    match value {
        Some((t, PyValue::Int(n))) if t == tag => Some(n.decimal_unlimited().parse().ok()),
        _ => None,
    }
}

/// `type(x) is str` for a static value of `tag`.
pub(super) fn static_str<'a>(value: &'a StaticValue, tag: &str) -> Option<&'a pyvalue::PyStr> {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    match value {
        Some((t, PyValue::Str(s))) if t == tag => Some(s),
        _ => None,
    }
}

/// Letters, each with its pair, whose pair is one byte longer in UTF-8. MySQL's LOWER and UPPER
/// write each pair over the text that they read, so such a letter ends the text, unless pairs that
/// are shorter came before it. These are all of them under `utf8mb4_0900_bin`, which every project
/// Text has.
const MYSQL_LONGER_LOWER: &[(char, char)] = &[('Ⱥ', 'ⱥ'), ('Ⱦ', 'ⱦ')];
const MYSQL_LONGER_UPPER: &[(char, char)] = &[
    ('ȿ', 'Ȿ'),
    ('ɀ', 'Ɀ'),
    ('ɐ', 'Ɐ'),
    ('ɑ', 'Ɑ'),
    ('ɒ', 'Ɒ'),
    ('ɜ', 'Ɜ'),
    ('ɡ', 'Ɡ'),
    ('ɥ', 'Ɥ'),
    ('ɦ', 'Ɦ'),
    ('ɪ', 'Ɪ'),
    ('ɫ', 'Ɫ'),
    ('ɬ', 'Ɬ'),
    ('ɱ', 'Ɱ'),
    ('ɽ', 'Ɽ'),
    ('ʇ', 'Ʇ'),
    ('ʝ', 'Ʝ'),
    ('ʞ', 'Ʞ'),
];

/// What a MySQL `lower` or `upper` needs to return the whole text and to leave its operand as it is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::_project) enum MysqlCase {
    Bare,
    /// A copy of the operand. The function writes over the text that it reads, and the reads of
    /// a column that MySQL merged into its reader share one text, so `UPPER(y) = y` was true for
    /// every `y`.
    Copied,
    /// Its longer letters replaced by their pairs, which makes a copy too.
    Replaced,
}

// server fault: text-cut-at-a-longer-letter
pub(in crate::_project) fn mysql_longer_letters(name: &str) -> &'static [(char, char)] {
    if name == "lower" {
        MYSQL_LONGER_LOWER
    } else {
        MYSQL_LONGER_UPPER
    }
}

/// What the MySQL function `name`, `lower` or `upper`, needs for `value`.
pub(in crate::_project) fn mysql_case(ast: &Ast, name: &str, value: &RowValue) -> MysqlCase {
    if matches!(value, RowValue::SQLNull(_)) || realization_of(ast, value, "mysql").tag != "Text" {
        return MysqlCase::Bare;
    }
    if let Some(text) = static_str(&written_literal_value(ast, value), "Text") {
        let held = |text: &str| {
            let mut letters = mysql_longer_letters(name).iter();
            letters.any(|(letter, _)| text.contains(*letter))
        };
        return if text.as_str().is_none_or(held) {
            MysqlCase::Replaced
        } else if matches!(value, RowValue::SQLStageReference(_)) {
            MysqlCase::Copied
        } else {
            MysqlCase::Bare
        };
    }
    let RowValue::SQLOperation(operation) = value else {
        return MysqlCase::Replaced;
    };
    match (&*operation.kind, operation.original.callee_name()) {
        // Its value is whole and holds no letter that it changes.
        ("scalar_call", Some(callee)) if callee == name => MysqlCase::Bare,
        (
            "scalar_call",
            Some("trim" | "substr" | "nullif" | "concat" | "coalesce" | "replace" | "lpad"),
        )
        | ("conditional", _) => {
            let parts = operation.operands.iter();
            let needs = parts.map(|part| mysql_case(ast, name, part));
            needs.max().unwrap_or(MysqlCase::Replaced)
        }
        _ => MysqlCase::Replaced,
    }
}

// Fixed formats use only numeric calendar parts. Keep the static unit as a
// rendered operand even under binding and evaluate the temporal operand once.
pub(in crate::_project) fn mysql_truncation_format(
    value: &StaticValue,
) -> Option<(&'static str, &'static str)> {
    match static_str(value, "Text")?.as_str()? {
        "year" => Some(("year", "%Y-01-01")),
        "month" => Some(("month", "%Y-%m-01")),
        "day" => Some(("day", "%Y-%m-%d")),
        "hour" => Some(("hour", "%Y-%m-%d %H:00:00")),
        "minute" => Some(("minute", "%Y-%m-%d %H:%i:00")),
        _ => None,
    }
}

/// The argument types of a calendar call with this result, and the units of `date_trunc`.
pub(in crate::_project) fn calendar_types(
    operator: &str,
    result: &str,
    tags: &[&str],
    unit: Option<&str>,
) -> bool {
    let civil = |tag: &str| matches!(tag, "Date" | "Timestamp");
    match (operator, tags) {
        ("add_months", [value, "Int"]) => civil(value) && *value == result,
        ("months_between", [first, second]) => civil(first) && first == second,
        ("hour" | "minute" | "second" | "microsecond" | "date_of", [value]) => {
            *value == "Timestamp"
        }
        (
            "year" | "month" | "day" | "quarter" | "weekday" | "day_of_year" | "iso_year"
            | "iso_week",
            [value],
        ) => civil(value),
        ("date_trunc", [_, value]) => {
            *value == result
                && match unit {
                    Some("year" | "quarter" | "month" | "week" | "day") => true,
                    Some("hour" | "minute" | "second") => result == "Timestamp",
                    _ => false,
                }
        }
        _ => false,
    }
}

/// The MySQL name of a static `date_trunc` unit that no format keeps the parts of: its SQL counts
/// the units from 0001-01-01, a Monday, to the value.
pub(in crate::_project) fn mysql_counted_unit(value: &StaticValue) -> Option<&'static str> {
    match static_str(value, "Text")?.as_str()? {
        "quarter" => Some("QUARTER"),
        "week" => Some("WEEK"),
        "second" => Some("SECOND"),
        _ => None,
    }
}

/// Whether a static `date_trunc` unit is the week, the one unit whose result can leave the
/// civil range.
pub(in crate::_project) fn week_unit(value: &StaticValue) -> bool {
    static_str(value, "Text").and_then(|unit| unit.as_str()) == Some("week")
}

/// An int dict value of any width.
pub(super) fn wide_value(value: i128) -> pyvalue::json::Value {
    pyvalue::json::Value::Int(pyvalue::PyInt::from(value))
}

/// The longest text that a PostgreSQL database of UTF8 text pads to.
pub const POSTGRES_PAD_CHARACTERS: i64 = 268_435_454;

/// Whether a PostgreSQL `lpad` writes its width behind a guard: its proven range leaves int4.
pub fn postgres_guarded_pad(width: &Realization) -> bool {
    proven_int_bounds(width).is_none_or(|(low, high)| !int4_bounds(&[low, high]))
}

/// `-(1 << 31) <= bound <= (1 << 31) - 1` for every bound.
fn int4_bounds(bounds: &[i64]) -> bool {
    bounds.iter().all(|bound| i32::try_from(*bound).is_ok())
}

/// py: `_project/project_sql_emission_rows.py:9556`
/// Admit only a canonical builtin identity with its proved physical result. `static_values`
/// None is one None per operand; Python's default is `mysql_checked=False`.
pub fn resolved_scalar_call_realization(
    family: &str,
    symbol: &pietto_ir::ir::model::SymbolId,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    values: &[std::sync::Arc<Realization>],
    static_values: Option<&[StaticValue]>,
    leaf_operands: bool,
    mysql_checked: bool,
) -> Resolved {
    let resolved = scalar_call_realization(
        family,
        symbol,
        tag,
        nullable,
        values,
        static_values,
        leaf_operands,
        mysql_checked,
    );
    resolved.map(|result| result.varying(values))
}

fn scalar_call_realization(
    family: &str,
    symbol: &pietto_ir::ir::model::SymbolId,
    tag: &str,
    nullable: &crate::py::BoolOrStr,
    values: &[std::sync::Arc<Realization>],
    static_values: Option<&[StaticValue]>,
    leaf_operands: bool,
    mysql_checked: bool,
) -> Resolved {
    let _frame = crate::frames::enter("resolved_scalar_call_realization");
    use pietto_ir::ir::model::SymbolNamespace;
    const SIGNATURE: Problem = ("PIE-B1003", "call_signature_not_admitted");
    let postgres = family == "postgres";
    let callable = symbol.namespace == SymbolNamespace::Callable;
    let name = symbol.name.as_str();
    // Recovery only qualifies expressions available under the earlier
    // MySQL profile. SQL generation and its diagnostic retry are independent.
    if !extended_expressions(family)
        && matches!(
            name,
            "now" | "round" | "date_trunc" | "lpad" | "add_months" | "concat" | "matches"
        )
    {
        return Err(SIGNATURE);
    }
    if callable && name == "now" {
        // The statement's start as a UTC microsecond civil Timestamp.
        if !matches!(family, "postgres" | "mysql")
            || !values.is_empty()
            || tag != "Timestamp"
            || truthy(nullable)
        {
            return Err(SIGNATURE);
        }
        let kind = if postgres {
            "pg_timestamp"
        } else {
            "my_datetime"
        };
        return Ok(realized(
            "Timestamp",
            microseconds(kind),
            &crate::py::BoolOrStr::Bool(false),
            dict(&[("kind", "timestamp")]),
        ));
    }
    if !callable || values.is_empty() {
        return Err(SIGNATURE);
    }
    let value = &values[0];
    let nones;
    let static_values = match static_values {
        Some(values) => values,
        None => {
            nones = vec![None; values.len()];
            &nones
        }
    };
    let same = |r: &Realization| realized(tag, r.storage.clone(), nullable, r.domain.clone());
    let max_characters = |r: &Realization| get(&r.domain, "max_characters").and_then(int_wide);
    // The binding of a header parameter fixes its width or index, and the result's with it.
    let deferred = values.iter().any(|value| value.binding);
    if name == "round" {
        if !matches!(family, "postgres" | "mysql") || value.tag != tag {
            return Err(SIGNATURE);
        }
        if tag == "Float" && values.len() == 1 {
            if !postgres && !leaf_operands {
                return Err(SIGNATURE);
            }
            if float_carrier(value, Some(family), false) {
                return Ok(same(value));
            }
            return Err(if postgres {
                ("PIE-B1004", "float_field_storage_missing")
            } else {
                SIGNATURE
            });
        }
        // resolved_decimal_rounding types the `round` of a Decimal.
        return Err(SIGNATURE);
    }
    let timestamp = |r: &Realization| {
        r.tag == "Timestamp"
            && dict_eq(
                &r.storage,
                &microseconds(if postgres {
                    "pg_timestamp"
                } else {
                    "my_datetime"
                }),
            )
            && matches_fields(&r.domain, &[("kind", "timestamp")])
    };
    let date_kind = if postgres { "pg_date" } else { "my_date" };
    let date = |r: &Realization| {
        r.tag == "Date"
            && matches_fields(&r.storage, &[("kind", date_kind)])
            && matches_fields(&r.domain, &[("kind", "date")])
    };
    if name == "date_trunc" {
        if !matches!(family, "postgres" | "mysql") || values.len() != 2 || values[0].tag != "Text" {
            return Err(SIGNATURE);
        }
        let temporal = &values[1];
        if !postgres
            && !((tag == "Date" && kind_is(&temporal.storage, "my_date"))
                || (tag == "Timestamp" && kind_is(&temporal.storage, "my_datetime")))
        {
            return Err(SIGNATURE);
        }
        let units: &[&str] = if tag == "Date" {
            &["year", "quarter", "month", "week", "day"]
        } else {
            &[
                "year", "quarter", "month", "week", "day", "hour", "minute", "second",
            ]
        };
        let unit = static_values.first().and_then(|v| static_str(v, "Text"));
        if !unit.is_some_and(|unit| unit.as_str().is_some_and(|u| units.contains(&u))) {
            return Err(("PIE-B1003", "date_trunc_unit_not_admitted"));
        }
        if tag == temporal.tag && (date(temporal) || timestamp(temporal)) {
            return Ok(same(temporal));
        }
        return Err(SIGNATURE);
    }
    let text_result = |r: &Realization, maximum: Option<i128>| {
        _text_result(family, r, nullable, maximum.map(wide_value).as_ref())
            .map(|result| collated_result(result, values))
    };
    if name == "trim" && values.len() == 1 && tag == "Text" {
        let result = _text_result(family, value, nullable, value.domain.get("max_characters"));
        if let Some(result) = result {
            return Ok(collated_result(result, values));
        }
    }
    // A route compares the bound of each of these with the server's packet.
    let packet = if extended_expressions(family) {
        MYSQL_PACKET_CHARACTERS
    } else {
        MYSQL_VARCHAR_CHARACTERS
    };
    let checked_text =
        |maximum: Option<i128>| postgres || maximum.is_none_or(|maximum| maximum <= packet);
    if (name == "lower" || name == "upper") && values.len() == 1 && tag == "Text" {
        if postgres && value.origins.len() > 1 {
            return Err(("PIE-B1005", "text_case_collation_conflict"));
        }
        let longer = (max_characters(value).filter(|_| grows_in_case(family, value)))
            .map(|most| wide_value(most.saturating_mul(3)));
        let most = longer.as_ref().or(value.domain.get("max_characters"));
        return _text_result(family, value, nullable, most)
            .filter(|_| checked_text(max_characters(value).or(value.proven_most)))
            // MySQL's LOWER and UPPER read their argument under the binary COLLATE.
            .map(|result| {
                if postgres {
                    collated_result(result, values)
                } else {
                    std::sync::Arc::new((*result).clone().from_texts([&**value]))
                }
            })
            .ok_or(("PIE-B1004", "text_case_result_bound_missing"));
    }
    if name == "len" && values.len() == 1 && value.tag == "Text" && tag == "Int" {
        let storage = dict(&[("kind", if postgres { "pg_int8" } else { "my_bigint" })]);
        if value.binding
            && let Some(result) = deferred_int(Some(&storage), nullable)
        {
            return Ok(result);
        }
        let Some(maximum) = max_characters(value).filter(|maximum| *maximum >= 0) else {
            return Err(("PIE-B1004", "text_length_bound_missing"));
        };
        let Some(checked) = checked_wide(Some(&storage), 0, maximum, nullable) else {
            return Err(("PIE-B1002", "text_length_out_of_range"));
        };
        let proof = signed_range(&storage).ok_or(("PIE-B1004", "int_range_proof_missing"))?;
        return Ok(std::sync::Arc::new(Realization::new(
            &checked.tag,
            checked.storage.clone(),
            checked.nullable.clone(),
            checked.domain.clone(),
            Some(proof),
        )));
    }
    if name == "substr" && tag == "Text" {
        if !(values.len() == 3
            && value.tag == "Text"
            && values[1].tag == "Int"
            && values[2].tag == "Int")
        {
            return Err(SIGNATURE);
        }
        let most = || Some(written_most(value)?.min(written_most(&values[2])?));
        if deferred && let Some(result) = deferred_text(family, value, nullable, most()) {
            return Ok(collated_result(result, values));
        }
        let (start, count) = (proven_int_bounds(&values[1]), proven_int_bounds(&values[2]));
        let (Some(start), Some(count), Some(maximum)) = (start, count, max_characters(value))
        else {
            return Err(("PIE-B1004", "substring_result_bound_missing"));
        };
        if start.0 < 1 || count.0 < 0 {
            return Err(("PIE-B1004", "substring_result_bound_missing"));
        }
        if postgres && !int4_bounds(&[start.0, start.1, count.0, count.1]) {
            return Err(("PIE-B1002", "substring_index_out_of_range"));
        }
        if let Some(result) = text_result(value, Some(maximum.min(count.1.into()))) {
            return Ok(result);
        }
    }
    if name == "replace" {
        if values.len() != 3 || tag != "Text" {
            return Err(("PIE-B1004", "text_replace_result_bound_missing"));
        }
        let (text, replacement) = (value, &values[2]);
        if values[1..]
            .iter()
            .any(|item| item.tag != "Text" || !opts_eq(&_text_domain(item), &_text_domain(text)))
        {
            return Err(SIGNATURE);
        }
        // The text that it searches for gives no letter.
        let given = |result| {
            let result = (*collated_result(result, values)).clone();
            std::sync::Arc::new(result.from_texts([&**text, &**replacement]))
        };
        let (Some(input_maximum), Some(replacement_maximum)) =
            (max_characters(text), max_characters(replacement))
        else {
            let most = written_most(text).zip(written_most(replacement));
            let most =
                |least: i128| most.map(|(text, new)| text.max(least).saturating_mul(new.max(1)));
            if !checked_text(most(0)) {
                return Err(("PIE-B1002", "text_replace_result_out_of_range"));
            }
            // Of one character in the text that a parameter gives, the replacement is the result.
            let most = most(1).map(|most| most.min(packet));
            if deferred && let Some(result) = deferred_text(family, text, nullable, most) {
                return Ok(if postgres { given(result) } else { result });
            }
            return Err(("PIE-B1004", "text_replace_result_bound_missing"));
        };
        // A PostgreSQL text holds 1 GB, so a bound that stops at i128's largest value holds.
        let maximum = input_maximum.saturating_mul(replacement_maximum.max(1));
        if !checked_text(Some(maximum)) {
            return Err(("PIE-B1002", "text_replace_result_out_of_range"));
        }
        if let Some(result) = _text_result(family, text, nullable, Some(&wide_value(maximum))) {
            // MySQL's REPLACE that adds characters ends in the binary COLLATE.
            return Ok(if postgres || maximum == input_maximum {
                given(result)
            } else {
                result
            });
        }
    }
    if name == "lpad" {
        // Never truncates, so as wide as the text or the width. PostgreSQL's
        // guard fails a width that its lpad() cannot give; a range without an
        // int4 is refused.
        if !matches!(family, "postgres" | "mysql") || values.len() != 3 || tag != "Text" {
            return Err(SIGNATURE);
        }
        let (text, width, fill) = (&values[0], &values[1], &values[2]);
        let fill_literal = static_str(&static_values[2], "Text");
        if width.tag != "Int"
            || fill.tag != "Text"
            || !opts_eq(&_text_domain(fill), &_text_domain(text))
            || !fill_literal.map_or_else(
                // A bound parameter's width is its exact number of characters.
                || fill.binding || max_characters(fill) == Some(1),
                |fill| fill.len() == 1,
            )
        {
            return Err(SIGNATURE);
        }
        let bounds = proven_int_bounds(width).ok_or(("PIE-B1004", "lpad_result_bound_missing"))?;
        let wide = !int4_bounds(&[bounds.0, bounds.1]);
        let some = bounds.0 <= i32::MAX.into() && bounds.1 >= i32::MIN.into();
        if wide && !(postgres && some) && !width.binding {
            return Err(("PIE-B1002", "lpad_width_out_of_range"));
        }
        let most = || Some(written_most(text)?.max(written_most(width)?));
        if deferred && let Some(result) = deferred_text(family, text, nullable, most()) {
            return Ok(collated_result(result, values));
        }
        let maximum = max_characters(text).ok_or(("PIE-B1004", "lpad_result_bound_missing"))?;
        let padded = if wide {
            bounds.1.min(POSTGRES_PAD_CHARACTERS)
        } else {
            bounds.1
        };
        if let Some(result) = text_result(text, Some(maximum.max(padded.into()))) {
            return Ok(result);
        }
    }
    if name == "concat" {
        // NULL when any argument is NULL. On MySQL the result cast uses
        // this character bound and execution checks the UTF-8 byte budget.
        let concrete: Vec<_> = values.iter().filter(|item| !_typed_null(item)).collect();
        if !matches!(family, "postgres" | "mysql")
            || values.len() < 2
            || tag != "Text"
            || concrete.is_empty()
            || values.iter().any(|item| item.tag != "Text")
            || concrete
                .iter()
                .any(|item| !opts_eq(&_text_domain(item), &_text_domain(concrete[0])))
        {
            return Err(SIGNATURE);
        }
        // MySQL's CONCAT ends in the binary COLLATE.
        let joined = |result| {
            if postgres {
                collated_result(result, values)
            } else {
                result
            }
        };
        let widths: Option<Vec<i128>> = concrete.iter().map(|item| max_characters(item)).collect();
        let Some(widths) = widths else {
            let most = |least: i128| {
                (concrete.iter()).try_fold(0_i128, |sum, item| {
                    let least = if item.binding { least } else { 0 };
                    Some(sum.saturating_add(written_most(item)?.max(least)))
                })
            };
            if !checked_text(most(0)) {
                return Err(SIGNATURE);
            }
            // The cast has room for one character of each text that a parameter gives.
            let most = most(1).map(|most| most.min(packet));
            if deferred && let Some(result) = deferred_text(family, concrete[0], nullable, most) {
                return Ok(joined(result));
            }
            return Err(("PIE-B1004", "text_concat_result_bound_missing"));
        };
        let total = widths.into_iter().fold(0, i128::saturating_add);
        if checked_text(Some(total))
            && let Some(result) =
                _text_carrier_result(family, values, nullable, Some(&wide_value(total)))
        {
            return Ok(joined(result));
        }
    }
    if name == "same_value" && values.len() == 2 {
        // NULL-safe equality of two operands that `==` compares; never NULL.
        if !matches!(nullable, crate::py::BoolOrStr::Bool(false)) {
            return Err(SIGNATURE);
        }
        return resolved_comparison_realization(
            family,
            tag,
            nullable,
            &values[0],
            &values[1],
            Some("=="),
        );
    }
    if ["contains", "starts_with", "ends_with", "matches"].contains(&name)
        && values.len() == 2
        && tag == "Bool"
        && values[0].tag == "Text"
        && values[1].tag == "Text"
        && opts_eq(&_text_domain(&values[0]), &_text_domain(&values[1]))
    {
        return Ok(_bool(family, nullable));
    }
    if name == "coalesce" && values.len() >= 2 || name == "nullif" && values.len() == 2 {
        if tag == "Decimal" {
            return decimal_branches(family, values, static_values, nullable).ok_or(SIGNATURE);
        }
        let carrier = _concrete_values(values);
        let carrier_tag = carrier.as_ref().map(|carrier| carrier.tag.as_str());
        let preserve_input = name == "nullif";
        if carrier_tag == Some(tag) && tag == "Text" {
            let maximum = if preserve_input {
                values[0].domain.get("max_characters")
            } else {
                None
            };
            let result = _text_carrier_result(family, values, nullable, maximum);
            // `nullif` gives its first value only.
            let branches = if preserve_input { &values[..1] } else { values };
            return _of_branches(result, branches)
                .map(|result| collated_result(result, values))
                .map(|result| {
                    let given = branches.iter().map(|value| &**value);
                    std::sync::Arc::new((*result).clone().from_texts(given))
                })
                .ok_or(SIGNATURE);
        }
        if carrier_tag == Some(tag) && tag == "Int" {
            return _int_carrier_result(family, values, nullable, preserve_input).ok_or(SIGNATURE);
        }
        if carrier_tag == Some(tag) && tag == "Bool" {
            return _bool_carrier_result(family, values, nullable, preserve_input).ok_or(SIGNATURE);
        }
        if let Some(carrier) = carrier
            && ([
                "Float",
                "Timestamp",
                "UUID",
                "Duration",
                "Instant",
                enums::TAG,
            ]
            .contains(&tag)
                || tag == "Date" && extended_expressions(family))
            && values[1..].iter().all(|item| {
                item.tag == carrier.tag
                    && (_typed_null(item)
                        || dict_eq(&item.storage, &carrier.storage)
                            && dict_eq(&item.domain, &carrier.domain))
            })
            && values[0].tag == carrier.tag
            && tag == carrier.tag
        {
            return Ok(same(&carrier));
        }
    }
    if let Some(resolved) =
        durations::resolved_call(family, name, tag, nullable, values, static_values)
    {
        return resolved;
    }
    if name == "abs" && values.len() == 1 && value.tag == tag && tag == "Int" {
        let Some((low, high)) = proven_int_bounds(value) else {
            return Err(("PIE-B1004", "int_range_proof_missing"));
        };
        let (low, high) = (i128::from(low), i128::from(high));
        return _unary_int(
            family,
            value,
            low.max(-high).max(0),
            (-low).max(high),
            nullable,
            mysql_checked,
        )
        .ok_or(("PIE-B1002", "abs_result_out_of_range"));
    }
    if name == "abs"
        && values.len() == 1
        && value.tag == tag
        && (tag == "Decimal" || tag == "Float")
    {
        return Ok(same(value));
    }
    if name == "add_months"
        && matches!(family, "postgres" | "mysql")
        && values.len() == 2
        && tag == value.tag
        && (date(value) || timestamp(value))
        && values[1].tag == "Int"
        && !_typed_null(&values[1])
    {
        // Both engines clamp the day to the end of a shorter month.
        return Ok(same(value));
    }
    if name == "date_of"
        && values.len() == 1
        && value.tag == "Timestamp"
        && (_typed_null(value) || timestamp(value))
        && tag == "Date"
    {
        return Ok(realized(
            "Date",
            dict(&[("kind", date_kind)]),
            nullable,
            dict(&[("kind", "date")]),
        ));
    }
    let int_kind = dict(&[("kind", if postgres { "pg_int8" } else { "my_signed_int" })]);
    if name == "sign"
        && values.len() == 1
        && (value.tag == "Int" || value.tag == "Decimal")
        && tag == "Int"
        && let Some(checked) = _checked_int(Some(&int_kind), -1, 1, nullable.clone())
    {
        return Ok(checked);
    }
    let tags: Vec<&str> = values.iter().map(|value| value.tag.as_str()).collect();
    if tag == "Int"
        && values.iter().all(|value| date(value) || timestamp(value))
        && calendar_types(name, tag, &tags, None)
        && let Some((low, high)) = calendar_range(name)
        && let Some(checked) = _checked_int(Some(&int_kind), low, high, nullable.clone())
    {
        return Ok(checked);
    }
    Err(SIGNATURE)
}
