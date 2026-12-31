//! Infer call arguments and results, including aggregate and overload checks.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// py: `semantic/expressions.py:4204`
pub fn _call_value_type(
    ast: &mut Ast,
    expression: Id<CallExpr>,
    cx: &Infer<'_>,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
) -> Arc<ValueType> {
    let operand_cx = cx.child();
    let row_schema = cx.row_schema;
    let type_expansions = cx.type_expansions;
    let lets = cx.lets();
    let whole = Expr::CallExpr(expression);
    let function_name = _callee_name(ast, expression);
    if let Some(listed) = _list_operation_value_type(
        ast,
        cx.shadows,
        expression,
        row_schema,
        value_types,
        diagnostics,
        cx.field_qualifier,
        type_expansions,
    ) {
        return listed;
    }
    let call = ast.get(expression).clone();
    if !call.aggregate_order_by.is_empty()
        && !ORDERED_AGGREGATE_NAMES.contains(&function_name.as_str())
    {
        diagnostics.push(_call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            INTERNAL_ORDER_ONLY,
        ));
        return unknown();
    }
    if is_unknown_function_call_in(ast, cx.shadows, expression) {
        // The callee is resolved first, so an unknown one is the error
        // (PIE-S2103). A bare name it is given is typed but reports nothing:
        // it may name a row, as for a relationship the module does not
        // declare. Each other argument keeps its own errors.
        let mut own: Diags = Vec::new();
        for &argument in &call.arguments {
            if matches!(argument, Expr::NameExpr(_)) {
                let mut silent: Diags = Vec::new();
                _infer(ast, argument, &operand_cx, value_types, &mut silent, None);
            } else {
                _infer(ast, argument, &operand_cx, value_types, &mut own, None);
            }
        }
        // The way for the callee reads the types of the arguments.
        diagnostics.push(_unknown_function_diagnostic(
            ast,
            cx.shadows,
            expression,
            &function_name,
            Some(cx),
            Some(&value_types.items),
        ));
        diagnostics.append(&mut own);
        return unknown();
    }
    let diagnostic_count = diagnostics.len();
    let (mut argument_types, erroneous) = infer_call_arguments(
        ast,
        expression,
        &function_name,
        &call.arguments,
        cx,
        value_types,
        diagnostics,
    );
    for &item in &call.aggregate_order_by {
        let key = ast.get(item).expression;
        _infer(ast, key, &operand_cx, value_types, diagnostics, None);
    }
    // An argument's own error explains an Unknown argument; the call then adds
    // nothing. An unknown input row explains no name, arity or window check,
    // since none of them reads an argument's type.
    let unknown_argument = argument_types
        .iter()
        .any(|argument_type| argument_type.kind == ValueTypeKind::Unknown);
    let cascade = diagnostics.len() > diagnostic_count && unknown_argument;
    // So is a read of a `let:` binding with an error of its own, or of a name
    // whose error is reported where it is bound or referenced (a forward or
    // self reference, a refused binding).
    let explained = cascade
        || (unknown_argument && {
            let mut names: BTreeSet<String> = let_values(cx.bare_value_expressions)
                .map(|values| values.erroneous.clone())
                .unwrap_or_default();
            names.extend(cx.suppressed_unknown_names.into_iter().flatten().cloned());
            _reads_erroneous_let(ast, whole, row_schema, lets.unwrap_or(&EMPTY_LETS), &names)
        });
    if GROUPING_FLAG_NAMES.contains(&function_name.as_str()) && !is_flag(ast, whole) {
        if !explained {
            diagnostics.push(_grouping_flag_diagnostic(ast, expression, &function_name));
        }
        return unknown();
    }
    let values = matches!(function_name.as_str(), "coalesce" | "nullif");
    let nulls = _null_reads(
        ast,
        &call.arguments,
        row_schema,
        cx.bare_value_types,
        cx.bare_value_expressions,
        values,
        Some(&erroneous),
    );
    if values {
        let contextual = _contextual_null_literal_types(
            ast,
            &call.arguments,
            &argument_types,
            value_types,
            type_expansions,
            &nulls,
            true,
        );
        let Some(contextual) = contextual else {
            // A wrong number of arguments is one whatever their types are.
            let count = argument_types.len();
            if !explained && (count < 2 || function_name == "nullif" && count != 2) {
                let refuse = if function_name == "coalesce" {
                    _coalesce_value_type
                } else {
                    _nullif_value_type
                };
                return refuse(
                    ast,
                    expression,
                    &argument_types,
                    type_expansions,
                    diagnostics,
                );
            }
            // Beside an argument of unknown type the arguments of known type
            // must still have one type where two of them are of families that
            // do not compare, as the database then has no common type for
            // them; others keep the type of the argument of unknown type to
            // decide.
            let known: Vec<(Expr, Arc<ValueType>)> = call
                .arguments
                .iter()
                .zip(&argument_types)
                .filter(|(_, argument_type)| argument_type.kind == ValueTypeKind::Known)
                .map(|(argument, argument_type)| (*argument, argument_type.clone()))
                .collect();
            if function_name == "coalesce"
                && !explained
                && _operands_do_not_compare(ast, &known, row_schema, lets, type_expansions)
            {
                let known_types: Vec<Arc<ValueType>> = known
                    .into_iter()
                    .map(|(_, value_type)| value_type)
                    .collect();
                _coalesce_value_type(ast, expression, &known_types, type_expansions, diagnostics);
            }
            return unknown();
        };
        argument_types = contextual;
        constants_follow(
            ast,
            &call.arguments,
            &mut argument_types,
            value_types,
            type_expansions,
        );
        count_declared_ints(
            ast,
            &call.arguments,
            &mut argument_types,
            value_types,
            type_expansions,
        );
        let null_number = if argument_types.len() < 2
            || _membership_canonical_type(ast, &argument_types, type_expansions).is_some()
        {
            None
        } else {
            _null_number_type(
                ast,
                &call.arguments,
                &argument_types,
                row_schema,
                cx.bare_value_expressions,
                type_expansions,
                false,
                Some(&_membership_canonical_type),
            )
        };
        if let Some(null_number) = null_number {
            // The NULL number takes the other numbers' type, as the database does.
            argument_types = argument_types
                .iter()
                .map(|argument_type| {
                    Arc::new(ValueType {
                        nullability: argument_type.nullability,
                        ..(*null_number).clone()
                    })
                })
                .collect();
        } else if argument_types.len() > 1
            && let Some(mixed) = decimal_beside_float(
                ast,
                whole,
                &call.arguments,
                &argument_types,
                type_expansions,
            )
        {
            diagnostics.push(mixed);
            return unknown();
        }
        if function_name == "coalesce" {
            return _coalesce_value_type(
                ast,
                expression,
                &argument_types,
                type_expansions,
                diagnostics,
            );
        }
        return _nullif_value_type(
            ast,
            expression,
            &argument_types,
            type_expansions,
            diagnostics,
        );
    }

    if function_name == "same_value" {
        constants_follow(
            ast,
            &call.arguments,
            &mut argument_types,
            value_types,
            type_expansions,
        );
        return _same_value_call_type(
            ast,
            expression,
            &argument_types,
            &nulls,
            diagnostics,
            explained,
            row_schema,
            lets,
            type_expansions,
        );
    }
    if is_semantic_aggregate_call(ast, whole) {
        if let Some(unordered) = internal_order_diagnostic(ast, expression) {
            diagnostics.push(unordered);
            return unknown();
        }
        if !ORDERED_AGGREGATE_NAMES.contains(&function_name.as_str())
            && !call.aggregate_order_by.is_empty()
        {
            diagnostics.push(_call_diagnostic(
                ast,
                expression,
                "PIE-S2104",
                &format!(
                    "Invalid arguments for aggregate {function_name}: ORDER BY is only supported by string_agg, first and last"
                ),
            ));
            return unknown();
        }
        if let Some(fraction) = quantile_fraction_diagnostic(ast, expression) {
            diagnostics.push(fraction);
            return unknown();
        }
        if function_name == "string_agg" {
            // A null literal, also through a `let:` name or composed of null
            // literals only, is no Text value.
            let bound: NameExprs = lets
                .into_iter()
                .flatten()
                .filter(|(name, _)| {
                    cx.bare_value_types
                        .is_some_and(|types| types.contains_key(*name))
                })
                .map(|(name, value)| (name.clone(), *value))
                .collect();
            assert_eq!(
                call.arguments.len(),
                argument_types.len(),
                "zip() arguments differ in length"
            );
            for ((&argument, argument_type), &null) in
                call.arguments.iter().zip(&argument_types).zip(&nulls)
            {
                if null
                    || (argument_type.kind == ValueTypeKind::Known
                        && !_is_canonical_builtin(ast, argument_type, "Text", type_expansions))
                    || (argument_type.kind == ValueTypeKind::Unknown
                        && !explained
                        && _reads_only_null(ast, argument, &bound))
                {
                    diagnostics.push(_call_diagnostic(
                        ast,
                        expression,
                        "PIE-S2104",
                        "Invalid arguments for aggregate string_agg: expected two Text arguments",
                    ));
                    return unknown();
                }
            }
        }
        if is_count_distinct_tuple(ast, whole) {
            // The distinct tuples of two or more direct fields, also of a
            // source without a shape (`count_distinct_tuple_checked`).
            let accepted = cx.allow_aggregate_projection
                && !explained
                && {
                    let canonical: Vec<Option<Arc<ValueType>>> = argument_types
                        .iter()
                        .map(|argument_type| {
                            Some(_canonical_value_type(
                                ast,
                                argument_type,
                                type_expansions,
                                true,
                            ))
                        })
                        .collect();
                    count_distinct_tuple_diagnostic(ast, expression, &canonical, lets).is_none()
                }
                && call
                    .arguments
                    .iter()
                    .zip(&argument_types)
                    .all(|(&argument, argument_type)| {
                        argument_type.kind == ValueTypeKind::Known
                            || has_unknown_field_reference(ast, argument, Some(&value_types.items))
                    });
            return if accepted {
                _builtin_value_type("Int", EffectiveNullability::NonNull)
            } else {
                unknown()
            };
        }
        if argument_types
            .iter()
            .any(|argument_type| argument_type.kind == ValueTypeKind::Unknown)
        {
            // `count` and `count_distinct` count whatever they read: of a
            // field of unknown type, such as of a source without a shape, in
            // a form they accept, they are an `Int`.
            if cx.allow_aggregate_projection
                && !explained
                && matches!(function_name.as_str(), "count" | "count_distinct")
                && call.arguments.len() == 1
                && has_unknown_field_reference(ast, call.arguments[0], Some(&value_types.items))
                && accepts_argument_form(ast, &function_name, call.arguments[0], lets)
            {
                return _builtin_value_type("Int", EffectiveNullability::NonNull);
            }
            return unknown();
        }
        if cx.allow_aggregate_projection {
            if let Some(result_type) = _aggregate_value_type(
                ast,
                expression,
                &argument_types,
                lets,
                row_schema,
                type_expansions,
                false,
            ) {
                // The decimal places that an exact quantile needs and no value can hold.
                let value = (argument_types.first())
                    .map(|value| _canonical_value_type(ast, value, type_expansions, false));
                if let Some(refusal) = (value.as_ref())
                    .and_then(|value| unknown_places_diagnostic(ast, expression, value))
                {
                    diagnostics.push(refusal);
                    return unknown();
                }
                let quantile =
                    (value.as_ref()).and_then(|value| quantile_digits(ast, expression, value));
                if let Some(Err(fine)) = quantile {
                    diagnostics.extend(_too_fine_diagnostic(
                        ast,
                        call.arguments.get(1).copied().unwrap_or(whole),
                        fine,
                        value.as_deref(),
                        type_expansions,
                    ));
                }
                return result_type;
            }
            if function_name == "string_agg" {
                diagnostics.push(_call_diagnostic(
                    ast,
                    expression,
                    "PIE-S2104",
                    "Invalid arguments for aggregate string_agg: expected two Text arguments",
                ));
            }
        }
        return unknown();
    }

    if (function_name == "sign" || CIVIL_DATE_PART_NAMES.contains(&function_name.as_str()))
        && argument_types
            .iter()
            .any(|argument_type| argument_type.kind == ValueTypeKind::Unknown)
        && (cascade || argument_types.len() == 1)
    {
        return if explained {
            unknown()
        } else {
            _builtin_value_type("Int", EffectiveNullability::Unknown)
        };
    }
    if function_name == "sign" {
        if argument_types.len() == 1
            && _is_canonical_builtin(ast, &argument_types[0], "Float", type_expansions)
            && _null_number_type(
                ast,
                &call.arguments,
                &argument_types,
                row_schema,
                cx.bare_value_expressions,
                type_expansions,
                false,
                None,
            )
            .is_some()
        {
            // PostgreSQL and MySQL take the sign of a NULL number of any type.
            return _builtin_value_type("Int", EffectiveNullability::Nullable);
        }
        return _sign_value_type(
            ast,
            expression,
            &argument_types,
            diagnostics,
            type_expansions,
        );
    }
    if CIVIL_DATE_PART_NAMES.contains(&function_name.as_str()) {
        return _civil_date_part_value_type(
            ast,
            expression,
            &argument_types,
            diagnostics,
            type_expansions,
        );
    }
    if function_name == "months_between" {
        return _months_between_value_type(
            ast,
            expression,
            &argument_types,
            diagnostics,
            type_expansions,
            explained,
        );
    }
    if function_name == "round" {
        if let Some(&value) = call.arguments.first()
            && matches!(argument_types.len(), 1..=3)
            && argument_types[0].kind == ValueTypeKind::Unknown
            && (
                // An aggregate over fields of known type is Unknown only
                // where its position or its own check refuses it (such as
                // PIE-S2308, PIE-S2310, PIE-S2311, PIE-S2314, PIE-S2315 or
                // its own PIE-S2104).
                (is_semantic_aggregate_call(ast, value)
                    && !has_unknown_field_reference(ast, value, Some(&value_types.items)))
                // A `let:` binding with an error of its own; not any
                // suppressed name, as a project suppresses each `let:` name.
                // shortcut: an aggregate's argument re-wraps the `let:` values
                // without their erroneous set, so `sum(round(bad, 2))` keeps
                // PIE-S2104; carry the set through to drop it there too.
                || unknown_explained(ast, value, &[], row_schema, cx.bare_value_expressions)
                // A name that is no field, also in an aggregate, whose
                // PIE-S2102 is reported; a field of unknown type has none.
                || _reads_reported_unknown_name(ast, value, diagnostics)
            )
        {
            // That error is reported; `round` adds none.
            return unknown();
        }
        return _round_value_type(
            ast,
            expression,
            &argument_types,
            &value_types.items,
            diagnostics,
            type_expansions,
            lets,
        );
    }
    if function_name == "date_trunc" {
        return _date_trunc_value_type(
            ast,
            expression,
            &argument_types,
            diagnostics,
            type_expansions,
            lets,
        );
    }

    if function_name == "concat" && argument_types.len() < 2 {
        diagnostics.push(_call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            &format!(
                "Invalid arguments for function concat: expected at least 2, got {}",
                argument_types.len()
            ),
        ));
        return unknown();
    }
    let Some(signature) = builtin_signature(
        &function_name,
        i64::try_from(argument_types.len()).unwrap_or(i64::MAX),
    ) else {
        if cascade {
            return unknown();
        }
        if crate::semantic::window_semantics::WINDOW_FUNCTION_NAMES
            .contains(&function_name.as_str())
        {
            diagnostics.push(_window_without_spec_diagnostic(
                ast,
                expression,
                &function_name,
            ));
            return unknown();
        }
        diagnostics.push(_unknown_function_diagnostic(
            ast,
            cx.shadows,
            expression,
            &function_name,
            None,
            None,
        ));
        return unknown();
    };

    if argument_types.len() != signature.parameter_types.len() {
        diagnostics.push(_wrong_arity_diagnostic(ast, expression, &signature));
        return unknown();
    }

    let argument_types = _contextual_fixed_null_literal_types(
        &call.arguments,
        &argument_types,
        &signature.parameter_types,
        value_types,
        &nulls,
    );
    let signature = _overload_signature(ast, signature, &argument_types, type_expansions);
    let mut argument_types = argument_types;
    for (index, argument) in call.arguments.iter().enumerate() {
        match times::civil_text(ast, &signature, index, *argument, lets) {
            None => {}
            Some(true) => {
                argument_types[index] =
                    _builtin_value_type("Timestamp", EffectiveNullability::NonNull);
            }
            Some(false) => {
                let refusal = _call_diagnostic(
                    ast,
                    expression,
                    "PIE-S2104",
                    &format!(
                        "Invalid arguments for function {function_name}: the Text literal at position {} is no Timestamp; {}",
                        index + 1,
                        times::CIVIL_TEXT
                    ),
                );
                diagnostics.push(with_suggestion(refusal, times::CIVIL_TEXT));
                return unknown();
            }
        }
    }
    if function_name == "abs" {
        // `abs` keeps an Int, Float or Decimal argument's type, so over an
        // argument of unknown type that no error explains it is a number of
        // unknown type; its signature, which also types a null argument, is
        // the Decimal one.
        if argument_types[0].kind == ValueTypeKind::Unknown {
            return if explained {
                unknown()
            } else {
                _UNKNOWN_NUMBER.clone()
            };
        }
        for name in ["Int", "Float", "Duration"] {
            if _is_canonical_builtin(ast, &argument_types[0], name, type_expansions) {
                return _builtin_value_type(name, argument_types[0].nullability);
            }
        }
    }
    let kept = (argument_types.first().map(|argument| argument.digits))
        .filter(|Digits(digits, _)| {
            function_name == "abs" && digits.is_none_or(|digits| digits.precision > 0)
        })
        .unwrap_or_default();
    if explained
        && argument_types
            .iter()
            .any(|argument_type| argument_type.kind == ValueTypeKind::Unknown)
    {
        // The `substr` bounds check reads only literals, so a silent Unknown
        // argument, such as a read of a `let:` binding with an error, does not
        // hide it.
        if !cascade && let Some(problem) = text_argument_refusal(ast, expression, &function_name) {
            diagnostics.push(problem);
        }
        return unknown();
    }

    if let Some(refusal) = times::dotted_refusal(ast, expression) {
        diagnostics.push(refusal);
        return unknown();
    }
    if let Some((_, mismatch)) = _builtin_argument_mismatch(
        ast,
        expression,
        &signature,
        &argument_types,
        type_expansions,
    ) {
        diagnostics.push(mismatch);
        return unknown();
    }

    if let Some(problem) = text_argument_refusal(ast, expression, &function_name) {
        diagnostics.push(problem);
        return unknown();
    }

    if let Some(refusal) = times::call_refusal(ast, expression, lets) {
        diagnostics.push(refusal);
        return unknown();
    }

    if function_name == "matches" {
        return _builtin_value_type("Bool", EffectiveNullability::Unknown);
    }

    let kept = if function_name == "total_seconds" {
        times::SECONDS
    } else {
        kept
    };
    _with_digits(
        _builtin_value_type(
            &signature.return_type,
            argument_nullability(&argument_types),
        ),
        kept,
    )
}

fn text_argument_refusal(
    ast: &Ast,
    expression: Id<CallExpr>,
    name: &str,
) -> Option<Arc<Diagnostic>> {
    match name {
        "substr" if !_valid_static_substr_bounds(ast, expression) => {
            Some(_invalid_substr_bounds_diagnostic(ast, expression))
        }
        "lpad" if !_lpad_fill(ast, expression) => {
            Some(_invalid_lpad_fill_diagnostic(ast, expression))
        }
        _ => None,
    }
}

/// The signature of `signature`'s function that a call with `argument_types` takes: a Timestamp
/// moves by whole months too, keeping its time of day; the catalog's Date signature types the
/// rest, a None argument included.
fn _overload_signature(
    ast: &Ast,
    signature: Arc<BuiltinFunction>,
    argument_types: &[Arc<ValueType>],
    type_expansions: Option<&TypeExpansions>,
) -> Arc<BuiltinFunction> {
    if signature.name == "add_months"
        && argument_types
            .first()
            .is_some_and(|first| _is_canonical_builtin(ast, first, "Timestamp", type_expansions))
    {
        return _ADD_MONTHS_TIMESTAMP.clone();
    }
    signature
}

/// py: `semantic/expressions.py:4687`
#[must_use]
pub fn _builtin_argument_mismatch(
    ast: &Ast,
    expression: Id<CallExpr>,
    signature: &BuiltinFunction,
    argument_types: &[Arc<ValueType>],
    type_expansions: Option<&TypeExpansions>,
) -> Option<(usize, Arc<Diagnostic>)> {
    assert_eq!(
        argument_types.len(),
        signature.parameter_types.len(),
        "zip() arguments differ in length"
    );
    for (position, (argument_type, expected_name)) in argument_types
        .iter()
        .zip(&signature.parameter_types)
        .enumerate()
        .map(|(index, item)| (index + 1, item))
    {
        if argument_type.kind == ValueTypeKind::Unknown {
            continue;
        }
        if _is_canonical_builtin(ast, argument_type, expected_name, type_expansions)
            || (signature.name == "abs"
                && ["Int", "Float", "Duration"]
                    .iter()
                    .any(|name| _is_canonical_builtin(ast, argument_type, name, type_expansions)))
        {
            continue;
        }
        let expected = if signature.name == "abs" {
            "Int, Float, Decimal or Duration"
        } else if signature.name == "add_months" && position == 1 {
            "Date or Timestamp"
        } else {
            expected_name.as_str()
        };
        let diagnostic = _wrong_argument_type_diagnostic(
            ast,
            expression,
            signature,
            position,
            expected,
            &argument_type.resolved_type.name,
        );
        let hint =
            _canonical_resolved_type(ast, argument_type, type_expansions).and_then(|canonical| {
                times::argument_hint(&signature.name, position, expected, &canonical.name)
            });
        let diagnostic = hint.map_or(diagnostic.clone(), |hint| hinted(&diagnostic, hint));
        return Some((position, diagnostic));
    }
    None
}

/// py: `semantic/expressions.py:4731`
#[must_use]
pub fn null_arithmetic_argument_diagnostics(
    ast: &Ast,
    shadows: &ShadowScope,
    expression: Expr,
    row_schema: &RowSchema,
    value_types: &TypeMap,
    let_expressions: Option<&NameExprs>,
    type_expansions: Option<&TypeExpansions>,
    reported_errors: &[Arc<Diagnostic>],
) -> Diags {
    let reads_typed_null_arithmetic = |value: Expr| {
        let mut pending = vec![value];
        let mut seen: HashSet<NodeId> = HashSet::new();
        while let Some(node) = pending.pop() {
            if !seen.insert(node.raw()) {
                continue;
            }
            let Some(typed) = value_types.get(&node) else {
                continue;
            };
            if !_is_number(ast, typed, type_expansions) {
                continue;
            }
            if let Expr::BinaryExpr(id) = node {
                let binary = ast.get(id);
                if matches!(binary.operator.as_str(), "+" | "-" | "*" | "/" | "%")
                    && _reads_null_literal(
                        ast,
                        &[binary.left, binary.right],
                        row_schema,
                        let_expressions,
                        false,
                    )
                {
                    return true;
                }
            }
            match node {
                Expr::NameExpr(_) => {
                    let bound = let_value(ast, node, row_schema, let_expressions);
                    if bound != node {
                        pending.push(bound);
                    }
                }
                Expr::CallExpr(id)
                    if matches!(_callee_name(ast, id).as_str(), "abs" | "nullif") =>
                {
                    pending.extend(ast.get(id).arguments.iter().copied());
                }
                _ => pending.extend(_null_operands(ast, node)),
            }
        }
        false
    };
    let mut found: Diags = Vec::new();
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        let mut children = _captured_field_children(ast, node);
        children.reverse();
        pending.extend(children);
        let Expr::CallExpr(call) = node else {
            continue;
        };
        if value_types
            .get(&node)
            .is_some_and(|value_type| value_type.kind != ValueTypeKind::Unknown)
        {
            continue;
        }
        let arguments = &ast.get(call).arguments;
        let signature = builtin_call_signature(ast, shadows, call);
        let Some(parameters) = _number_parameters(&_callee_name(ast, call), signature.as_deref())
            .filter(|parameters| parameters.len() == arguments.len())
        else {
            continue;
        };
        let argument_types: Vec<Arc<ValueType>> = arguments
            .iter()
            .map(|argument| value_types.get(argument).cloned().unwrap_or_else(unknown))
            .collect();
        if argument_types.iter().any(|value_type| {
            value_type.kind == ValueTypeKind::Unknown && !Arc::ptr_eq(value_type, &_UNKNOWN_NUMBER)
        }) {
            continue;
        }
        // The signature and parameters that typed the call, so that the error found is the
        // reported one.
        let mismatch = match signature {
            Some(signature) => {
                let signature =
                    _overload_signature(ast, signature, &argument_types, type_expansions);
                _builtin_argument_mismatch(ast, call, &signature, &argument_types, type_expansions)
            }
            None => _calendar_argument_mismatch(ast, call, &argument_types, type_expansions),
        }
        .or_else(|| _number_argument_mismatch(ast, call, &argument_types, &parameters));
        if let Some((position, diagnostic)) = mismatch
            && reported_errors.contains(&diagnostic)
            && reads_typed_null_arithmetic(arguments[position - 1])
        {
            found.push(diagnostic);
        }
    }
    found
}

/// The errors of `reported` at a part of `argument`, a conditional that an aggregate takes, or in
/// the body of a generator: each says at its place why the argument has no type.
#[must_use]
pub fn conditional_part_errors(ast: &Ast, argument: Expr, reported: &[Arc<Diagnostic>]) -> Diags {
    let parts = match argument {
        Expr::ConditionalExpr(_) => argument,
        Expr::GeneratorExpr(id) => ast.get(id).body,
        _ => return Vec::new(),
    };
    let parts = crate::py::span(ast, parts.raw());
    let own = _span_location(crate::py::span(ast, argument.raw()));
    (reported.iter())
        .filter(|error| error.severity == Severity::Error && error.location != own)
        .filter(|error| crate::semantic::emission_warnings::_holds_span(parts, &error.location))
        .cloned()
        .collect()
}

/// py: `semantic/expressions.py:4817`
#[must_use]
pub fn condition_value_type(
    ast: &Ast,
    shadows: &ShadowScope,
    expression: Expr,
    value_type: &Arc<ValueType>,
    row_schema: Option<&RowSchema>,
    lets: Option<&NameExprs>,
) -> Arc<ValueType> {
    if value_type.kind != ValueTypeKind::Unknown {
        return value_type.clone();
    }
    let empty = RowSchema::default();
    let expression = if lets.is_some() {
        let_value(ast, expression, row_schema.unwrap_or(&empty), lets)
    } else {
        expression
    };
    let Expr::CallExpr(call) = expression else {
        return value_type.clone();
    };
    let name = _callee_name(ast, call);
    let arguments = ast.get(call).arguments.len();
    let result = if name == "sign" || CIVIL_DATE_PART_NAMES.contains(&name.as_str()) {
        (arguments == 1).then(|| "Int".to_owned())
    } else if name == "months_between" {
        (arguments == 2).then(|| "Int".to_owned())
    } else {
        builtin_call_signature(ast, shadows, call)
            .filter(|signature| signature.parameter_types.len() == arguments)
            .map(|signature| signature.return_type.clone())
    };
    match result {
        Some(result) => _builtin_value_type(&result, EffectiveNullability::Unknown),
        None => value_type.clone(),
    }
}

/// py: `semantic/expressions.py:4855`
#[must_use]
pub fn unknown_explained(
    ast: &Ast,
    expression: Expr,
    diagnostics: &[Arc<Diagnostic>],
    row_schema: &RowSchema,
    lets: Option<Lets<'_>>,
) -> bool {
    _has_error(diagnostics)
        || let_values(lets).is_some_and(|values| {
            _reads_erroneous_let(
                ast,
                expression,
                row_schema,
                &values.items,
                &values.erroneous,
            )
        })
}

/// py: `semantic/expressions.py:4873`
#[must_use]
pub fn _not_bool_condition(
    ast: &Ast,
    shadows: &ShadowScope,
    expression: Expr,
    value_type: &Arc<ValueType>,
    row_schema: &RowSchema,
    lets: Option<&NameExprs>,
    type_expansions: Option<&TypeExpansions>,
) -> bool {
    let condition =
        condition_value_type(ast, shadows, expression, value_type, Some(row_schema), lets);
    Arc::ptr_eq(value_type, &_UNKNOWN_NUMBER)
        || (condition.kind == ValueTypeKind::Known
            && !_is_canonical_builtin(ast, &condition, "Bool", type_expansions))
}

/// py: `semantic/expressions.py:4901` — a number of unknown type: equal to
/// `_UNKNOWN_VALUE_TYPE`, told apart by identity (`Arc::ptr_eq`).
pub static _UNKNOWN_NUMBER: LazyLock<Arc<ValueType>> =
    LazyLock::new(|| Arc::new((**_UNKNOWN_VALUE_TYPE).clone()));

/// py: `semantic/expressions.py:4907`
pub static _NUMBER_TYPES: LazyLock<Vec<Arc<ValueType>>> = LazyLock::new(|| {
    ["Int", "Float", "Decimal"]
        .into_iter()
        .map(|name| _builtin_value_type(name, EffectiveNullability::Unknown))
        .collect()
});

/// py: `semantic/expressions.py:4916`
#[must_use]
pub fn is_unknown_number(value_type: Option<&Arc<ValueType>>) -> bool {
    value_type.is_some_and(|value_type| Arc::ptr_eq(value_type, &_UNKNOWN_NUMBER))
}

/// py: `semantic/expressions.py:4923`
#[must_use]
pub fn _is_number(
    ast: &Ast,
    value_type: &Arc<ValueType>,
    type_expansions: Option<&TypeExpansions>,
) -> bool {
    let canonical = _canonical_value_type(ast, value_type, type_expansions, false);
    Arc::ptr_eq(value_type, &_UNKNOWN_NUMBER)
        || _is_numeric(&canonical)
        || _is_builtin(&canonical, "Decimal")
}

/// py: `semantic/expressions.py:4938`
#[must_use]
pub fn _of_numbers(
    ast: &Ast,
    operand_types: &[Arc<ValueType>],
    type_expansions: Option<&TypeExpansions>,
    division: bool,
) -> bool {
    operand_types
        .iter()
        .all(|operand_type| _is_number(ast, operand_type, type_expansions))
        && operand_types.iter().any(|operand_type| {
            Arc::ptr_eq(operand_type, &_UNKNOWN_NUMBER)
                || (division
                    && _is_builtin(
                        &_canonical_value_type(ast, operand_type, type_expansions, false),
                        "Decimal",
                    ))
        })
}

/// py: `semantic/expressions.py:4963`
#[must_use]
pub fn _nulls_as_numbers(
    operand_types: &[Arc<ValueType>],
    nulls: &dyn Fn() -> Vec<bool>,
) -> Vec<Arc<ValueType>> {
    if !operand_types
        .iter()
        .any(|operand_type| Arc::ptr_eq(operand_type, &_UNKNOWN_NUMBER))
    {
        return operand_types.to_vec();
    }
    let nulls = nulls();
    assert_eq!(
        nulls.len(),
        operand_types.len(),
        "zip() arguments differ in length"
    );
    operand_types
        .iter()
        .zip(nulls)
        .map(|(operand_type, null)| {
            if null {
                _UNKNOWN_NUMBER.clone()
            } else {
                operand_type.clone()
            }
        })
        .collect()
}

/// py: `semantic/expressions.py:4980`
pub fn _number_misfit<T>(
    ast: &Ast,
    rule: &dyn Fn(&[Arc<ValueType>]) -> Option<T>,
    operand_types: &[Arc<ValueType>],
    type_expansions: Option<&TypeExpansions>,
) -> Option<T> {
    if !operand_types
        .iter()
        .any(|operand_type| Arc::ptr_eq(operand_type, &_UNKNOWN_NUMBER))
        || operand_types.iter().any(|operand_type| {
            operand_type.kind == ValueTypeKind::Unknown
                && !Arc::ptr_eq(operand_type, &_UNKNOWN_NUMBER)
        })
    {
        return None;
    }
    let mut found: Vec<Option<T>> = Vec::new();
    for number_type in _NUMBER_TYPES.iter() {
        let types: Vec<Arc<ValueType>> = operand_types
            .iter()
            .map(|operand_type| {
                if _is_number(ast, operand_type, type_expansions) {
                    number_type.clone()
                } else {
                    _canonical_value_type(ast, operand_type, type_expansions, false)
                }
            })
            .collect();
        found.push(rule(&types));
    }
    if found.iter().any(Option::is_none) {
        return None;
    }
    found.into_iter().next().flatten()
}

/// py: `semantic/expressions.py:5014`
#[must_use]
pub fn _number_test_expected(
    ast: &Ast,
    expression: Expr,
    value_types: &TypeMap,
    row_schema: &RowSchema,
    lets: Option<&NameExprs>,
    type_expansions: Option<&TypeExpansions>,
) -> Option<String> {
    let operands: Vec<Expr> =
        match expression {
            Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
            Expr::BetweenExpr(id) => {
                // A null bound leaves the test to the other bound.
                let node = ast.get(id);
                std::iter::once(node.value)
                    .chain([node.lower, node.upper].into_iter().filter(|&bound| {
                        !_reads_null_literal(ast, &[bound], row_schema, lets, false)
                    }))
                    .collect()
            }
            Expr::MembershipExpr(id) => {
                let node = ast.get(id);
                std::iter::once(node.value)
                    .chain(node.options.iter().copied())
                    .collect()
            }
            _ => unreachable!("a comparison, between or membership test"),
        };
    let operand_types: Vec<Arc<ValueType>> = operands
        .iter()
        .map(|operand| value_types.get(operand).cloned().unwrap_or_else(unknown))
        .collect();
    if matches!(expression, Expr::MembershipExpr(_)) {
        return _number_misfit(
            ast,
            &|types: &[Arc<ValueType>]| {
                if _membership_canonical_type(ast, types, type_expansions).is_some() {
                    None
                } else {
                    Some("same canonical membership operands".to_owned())
                }
            },
            &operand_types,
            type_expansions,
        );
    }
    if let Expr::ComparisonExpr(id) = expression
        && matches!(ast.get(id).operator.as_str(), "like" | "not like")
    {
        return _number_misfit(
            ast,
            &|types: &[Arc<ValueType>]| {
                resolved_like_value_type(&types[0], &types[1])
                    .1
                    .map(str::to_owned)
            },
            &operand_types,
            type_expansions,
        );
    }
    // A comparison, and a `between` of its value with each bound.
    _number_misfit(
        ast,
        &|types: &[Arc<ValueType>]| {
            types[1..].iter().find_map(|bound_type| {
                resolved_comparison_value_type(ast, &types[0], bound_type, type_expansions, None)
                    .1
                    .map(str::to_owned)
            })
        },
        &operand_types,
        type_expansions,
    )
}

/// py: `semantic/expressions.py:5079`
pub fn _number_call_type(
    ast: &Ast,
    shadows: &ShadowScope,
    expression: Id<CallExpr>,
    value_type: Arc<ValueType>,
    value_types: &TypeMap,
    diagnostics: &mut Diags,
    type_expansions: Option<&TypeExpansions>,
    nulls: &dyn Fn() -> Vec<bool>,
) -> Arc<ValueType> {
    let name = _callee_name(ast, expression);
    let arguments = &ast.get(expression).arguments;
    if matches!(name.as_str(), "coalesce" | "nullif") {
        if arguments.len() < 2 || (name == "nullif" && arguments.len() > 2) {
            // A wrong argument count is left to emission, as beside any other
            // argument of unknown type.
            return value_type;
        }
        let coalesce = name == "coalesce";
        let refused = |types: &[Arc<ValueType>]| -> Option<Arc<Diagnostic>> {
            let mut found: Diags = Vec::new();
            if coalesce {
                _coalesce_value_type(ast, expression, types, type_expansions, &mut found);
            } else {
                _nullif_value_type(ast, expression, types, type_expansions, &mut found);
            }
            found.into_iter().next()
        };
        let argument_types = _nulls_as_numbers(
            &arguments
                .iter()
                .map(|argument| value_types.get(argument).cloned().unwrap_or_else(unknown))
                .collect::<Vec<_>>(),
            nulls,
        );
        if let Some(diagnostic) = _number_misfit(ast, &refused, &argument_types, type_expansions) {
            diagnostics.push(diagnostic);
            return unknown();
        }
        if _of_numbers(ast, &argument_types, type_expansions, false) {
            return _UNKNOWN_NUMBER.clone();
        }
        return value_type;
    }
    let signature = builtin_call_signature(ast, shadows, expression);
    let Some(parameters) = _number_parameters(&name, signature.as_deref())
        .filter(|parameters| parameters.len() == arguments.len())
    else {
        return value_type;
    };
    let argument_types: Vec<Arc<ValueType>> = arguments
        .iter()
        .map(|argument| value_types.get(argument).cloned().unwrap_or_else(unknown))
        .collect();
    if let Some((_, mismatch)) =
        _number_argument_mismatch(ast, expression, &argument_types, &parameters)
    {
        diagnostics.push(mismatch);
        return unknown();
    }
    value_type
}

/// The parameters `_number_argument_mismatch` checks a call of `name` against: a calendar
/// call's own, else those of `signature`, its catalog signature.
fn _number_parameters(name: &str, signature: Option<&BuiltinFunction>) -> Option<Vec<String>> {
    let civil = || "Date or Timestamp".to_owned();
    if CIVIL_DATE_PART_NAMES.contains(&name) {
        Some(vec![civil()])
    } else if name == "months_between" {
        Some(vec![civil(), civil()])
    } else if name == "add_months" {
        Some(vec![civil(), "Int".to_owned()])
    } else {
        signature.map(|signature| signature.parameter_types.clone())
    }
}

/// py: `semantic/expressions.py:5146`
pub const _NUMBER_NAMES: &[&str] = &["Int", "Decimal", "Float"];

/// py: `semantic/expressions.py:5149`
#[must_use]
pub fn _fits_null_number(
    canonical: &ResolvedType,
    slot: &InlinedArgument,
    is_null: &dyn Fn() -> bool,
) -> bool {
    _NUMBER_NAMES.contains(&canonical.name.as_str())
        && _NUMBER_NAMES.contains(&slot.type_name.as_str())
        && is_null()
}

/// py: `semantic/expressions.py:5165`
#[must_use]
pub fn _written_nulls(
    ast: &Ast,
    row_schema: &RowSchema,
    lets: Option<Lets<'_>>,
) -> IndexMap<String, bool> {
    let erroneous = let_values(lets).map_or(&*EMPTY_NAMES, |values| &values.erroneous);
    let mut names: IndexMap<String, bool> = IndexMap::new();
    for (name, &value) in lets_map(lets).into_iter().flatten() {
        if !has_bare_field(row_schema, name) && !erroneous.contains(name) {
            let null = always_null(ast, value, Some(&names));
            names.insert(name.clone(), null);
        }
    }
    names
}

/// The operator rule `_null_number_type` keeps for the operands that are not always null.
pub type SharedRule =
    dyn Fn(&Ast, &[Arc<ValueType>], Option<&TypeExpansions>) -> Option<Arc<ResolvedType>>;

/// py: `semantic/expressions.py:5180`
#[must_use]
pub fn _null_number_type(
    ast: &Ast,
    expressions: &[Expr],
    value_types: &[Arc<ValueType>],
    row_schema: &RowSchema,
    lets: Option<Lets<'_>>,
    type_expansions: Option<&TypeExpansions>,
    remainder: bool,
    shared: Option<&SharedRule>,
) -> Option<Arc<ValueType>> {
    let mut names: Vec<(&str, Arc<ValueType>)> = Vec::new();
    for value_type in value_types {
        let canonical = _canonical_value_type(ast, value_type, type_expansions, false);
        let name = _NUMBER_NAMES.iter().copied().find(|name| {
            value_type.kind == ValueTypeKind::Known && _is_builtin(&canonical, name)
        })?;
        if remainder && name == "Float" {
            return None;
        }
        names.push((name, canonical));
    }
    let written = _written_nulls(ast, row_schema, lets);
    let nulls: Vec<bool> = expressions
        .iter()
        .map(|&expression| always_null(ast, expression, Some(&written)))
        .collect();
    if !nulls.iter().any(|&null| null) {
        return None;
    }
    assert_eq!(
        nulls.len(),
        value_types.len(),
        "zip() arguments differ in length"
    );
    let others: Vec<Arc<ValueType>> = value_types
        .iter()
        .zip(&nulls)
        .filter(|(_, null)| !**null)
        .map(|(value_type, _)| value_type.clone())
        .collect();
    if let Some(shared) = shared
        && others.len() > 1
        && shared(ast, &others, type_expansions).is_none()
    {
        return None;
    }
    // `max` keeps the first of the widest.
    let mut widest = &names[0];
    for item in &names[1..] {
        let rank = |name: &str| _NUMBER_NAMES.iter().position(|item| *item == name);
        if rank(item.0) > rank(widest.0) {
            widest = item;
        }
    }
    Some(Arc::new(ValueType {
        resolved_type: widest.1.resolved_type.clone(),
        nullability: EffectiveNullability::Nullable,
        kind: ValueTypeKind::Known,
        digits: Default::default(),
    }))
}

/// py: `semantic/expressions.py:5242`
#[must_use]
pub fn _number_argument_mismatch(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument_types: &[Arc<ValueType>],
    parameters: &[String],
) -> Option<(usize, Arc<Diagnostic>)> {
    assert_eq!(
        argument_types.len(),
        parameters.len(),
        "zip() arguments differ in length"
    );
    for (index, (argument_type, parameter)) in argument_types.iter().zip(parameters).enumerate() {
        let position = index + 1;
        if !matches!(parameter.as_str(), "Int" | "Float" | "Decimal")
            && Arc::ptr_eq(argument_type, &_UNKNOWN_NUMBER)
        {
            return Some((
                position,
                _call_diagnostic(
                    ast,
                    expression,
                    "PIE-S2104",
                    &format!(
                        "Invalid argument type for function {} at position {position}: expected {parameter}, got numeric",
                        _callee_name(ast, expression)
                    ),
                ),
            ));
        }
    }
    None
}

/// py: `semantic/expressions.py:5267`
pub fn _coalesce_value_type(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument_types: &[Arc<ValueType>],
    type_expansions: Option<&TypeExpansions>,
    diagnostics: &mut Diags,
) -> Arc<ValueType> {
    if argument_types.len() < 2 {
        diagnostics.push(_call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            &format!(
                "Invalid arguments for function coalesce: expected at least 2, got {}",
                argument_types.len()
            ),
        ));
        return unknown();
    }
    let Some(canonical) = _membership_canonical_type(ast, argument_types, type_expansions) else {
        diagnostics.push(_call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            "Invalid argument types for function coalesce: expected same canonical type",
        ));
        return unknown();
    };
    let has = |state| argument_types.iter().any(|item| item.nullability == state);
    let nullability = if has(EffectiveNullability::NonNull) {
        EffectiveNullability::NonNull
    } else if has(EffectiveNullability::Unknown) {
        EffectiveNullability::Unknown
    } else {
        EffectiveNullability::Nullable
    };
    Arc::new(ValueType {
        digits: _branch_digits(ast, &canonical, argument_types, type_expansions),
        resolved_type: canonical,
        nullability,
        kind: ValueTypeKind::Known,
    })
}

/// py: `semantic/expressions.py:5311`
pub fn _report_extremum_at_call(
    ast: &Ast,
    expression: Id<ConditionalExpr>,
    written: &(String, Expr, Expr, Vec<Expr>),
    argument_types: &[Arc<ValueType>],
    diagnostics: &mut Diags,
    reported: usize,
    row_schema: &RowSchema,
    cx: &Infer<'_>,
) {
    let (name, first, second, parts) = written;
    let nulls = _null_reads(
        ast,
        &[*first, *second],
        row_schema,
        cx.bare_value_types,
        cx.bare_value_expressions,
        true,
        None,
    );
    let message = match nulls.iter().position(|&null| null) {
        Some(index) => format!(
            "Invalid argument type for function {name} at position {}: expected a non-None value, got None",
            index + 1
        ),
        None => format!(
            "Invalid argument types for function {name}: expected same canonical comparable type"
        ),
    };
    let whole = Expr::ConditionalExpr(expression);
    let mixed = decimal_beside_float(
        ast,
        whole,
        &[*first, *second],
        argument_types,
        cx.type_expansions,
    );
    let reported_at = mixed.unwrap_or_else(|| {
        Arc::new(Diagnostic::new(
            "PIE-S2104",
            Severity::Error,
            message,
            _span_location(&ast.get(expression).span),
            None,
        ))
    });
    let unwritten: HashSet<Arc<SourceLocation>> = parts
        .iter()
        .map(|&part| _span_location(span_of(ast, part)))
        .collect();
    // A def reports an argument that does not fit its parameter at the def
    // call (`_check_inlined_argument`), outside the argument's text.
    let mut fitted: HashSet<Arc<SourceLocation>> = HashSet::new();
    for argument in [*first, *second] {
        for node in crate::semantic::inline_functions::_tree_nodes(ast, argument.raw()) {
            let Some(node) = Expr::of(ast, node) else {
                continue;
            };
            for slot in ast.inlined_arguments(node) {
                fitted.insert(_span_location(&slot.call));
            }
        }
    }
    let arguments = [span_of(ast, *first).clone(), span_of(ast, *second).clone()];
    for diagnostic in diagnostics.iter_mut().skip(reported) {
        let location = diagnostic.location.clone();
        let inside = |argument: &Span| {
            argument.path.as_deref() == location.path.as_ref()
                && (i64::from(argument.line), i64::from(argument.column))
                    <= (location.line, location.column)
                && (location.end_line, location.end_column)
                    <= (
                        Some(i64::from(argument.end_line)),
                        Some(i64::from(argument.end_column)),
                    )
        };
        if unwritten.contains(&location)
            || (!fitted.contains(&location) && !arguments.iter().any(inside))
        {
            *diagnostic = reported_at.clone();
        }
    }
}

/// py: `semantic/expressions.py:5379`
pub fn _same_value_call_type(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument_types: &[Arc<ValueType>],
    nulls: &[bool],
    diagnostics: &mut Diags,
    explained: bool,
    row_schema: &RowSchema,
    lets: Option<&NameExprs>,
    type_expansions: Option<&TypeExpansions>,
) -> Arc<ValueType> {
    if argument_types.len() != 2 {
        diagnostics.push(_wrong_arity_diagnostic(
            ast,
            expression,
            &_SAME_VALUE_SIGNATURE,
        ));
        return unknown();
    }
    if let Some(index) = nulls.iter().position(|&null| null) {
        let hint = if nulls.iter().all(|&null| null) {
            ""
        } else {
            "; write `x is None` instead"
        };
        diagnostics.push(_call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            &format!(
                "Invalid argument type for function same_value at position {}: expected a non-None value, got None{hint}",
                index + 1
            ),
        ));
        return unknown();
    }
    if explained {
        return unknown();
    }
    let arguments = &ast.get(expression).arguments;
    let (left, right) = (arguments[0], arguments[1]);
    let literals = comparison_literals(ast, left, right, row_schema, lets);
    let (_, mut expected) = resolved_comparison_value_type(
        ast,
        &argument_types[0],
        &argument_types[1],
        type_expansions,
        Some(&literals),
    );
    if expected.is_none() {
        expected = _number_misfit(
            ast,
            &|types: &[Arc<ValueType>]| {
                resolved_comparison_value_type(ast, &types[0], &types[1], type_expansions, None).1
            },
            argument_types,
            type_expansions,
        );
    }
    if let Some(expected) = expected {
        let problem = misspelled(ast, argument_types, &literals, type_expansions)
            .unwrap_or_else(|| format!("expected {expected}"));
        diagnostics.push(_call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            &format!("Invalid argument types for function same_value: {problem}"),
        ));
        return unknown();
    }
    _builtin_value_type("Bool", EffectiveNullability::NonNull)
}

/// py: `semantic/expressions.py:5441`
pub fn _nullif_value_type(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument_types: &[Arc<ValueType>],
    type_expansions: Option<&TypeExpansions>,
    diagnostics: &mut Diags,
) -> Arc<ValueType> {
    if argument_types.len() != 2 {
        diagnostics.push(_wrong_arity_diagnostic(ast, expression, &_NULLIF_SIGNATURE));
        return unknown();
    }
    let Some(canonical) = _membership_canonical_type(ast, argument_types, type_expansions) else {
        diagnostics.push(_call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            "Invalid argument types for function nullif: expected same canonical comparable type",
        ));
        return unknown();
    };
    let left_nullability = argument_types[0].nullability;
    Arc::new(ValueType {
        digits: _branch_digits(ast, &canonical, argument_types, type_expansions),
        resolved_type: canonical,
        nullability: if left_nullability == EffectiveNullability::NonNull {
            EffectiveNullability::Nullable
        } else {
            left_nullability
        },
        kind: ValueTypeKind::Known,
    })
}

/// py: `semantic/expressions.py:5704`
pub fn _sign_value_type(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument_types: &[Arc<ValueType>],
    diagnostics: &mut Diags,
    type_expansions: Option<&TypeExpansions>,
) -> Arc<ValueType> {
    if argument_types.len() != 1 {
        diagnostics.push(_wrong_arity_diagnostic(ast, expression, &_SIGN_SIGNATURE));
        return unknown();
    }
    let argument_type = &argument_types[0];
    if !(_is_canonical_builtin(ast, argument_type, "Int", type_expansions)
        || _is_canonical_builtin(ast, argument_type, "Decimal", type_expansions))
    {
        let refusal = _call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            &format!(
                "Invalid argument type for function sign at position 1: expected Int or Decimal, got {}",
                argument_type.resolved_type.name
            ),
        );
        let way = _is_canonical_builtin(ast, argument_type, "Float", type_expansions)
            .then(|| {
                let value = written_name(ast, ast.get(expression).arguments[0]);
                python_words::way(Kind::Operator, "sign Float", "", &[value]).map(|way| way.text)
            })
            .flatten();
        diagnostics.push(with_way(refusal, way));
        return unknown();
    }
    _builtin_value_type("Int", argument_type.nullability)
}

/// py: `semantic/expressions.py:5733`
pub fn _civil_date_part_value_type(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument_types: &[Arc<ValueType>],
    diagnostics: &mut Diags,
    type_expansions: Option<&TypeExpansions>,
) -> Arc<ValueType> {
    let name = _callee_name(ast, expression);
    if argument_types.len() != 1 {
        diagnostics.push(_call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            &format!(
                "Invalid arguments for function {name}: expected 1, got {}",
                argument_types.len()
            ),
        ));
        return unknown();
    }
    if let Some((_, mismatch)) =
        _calendar_argument_mismatch(ast, expression, argument_types, type_expansions)
    {
        diagnostics.push(mismatch);
        return unknown();
    }
    _builtin_value_type("Int", argument_types[0].nullability)
}

/// The `Date` or `Timestamp` that `argument_type` is.
fn _civil_name(
    ast: &Ast,
    argument_type: &Arc<ValueType>,
    type_expansions: Option<&TypeExpansions>,
) -> Option<&'static str> {
    ["Date", "Timestamp"]
        .into_iter()
        .find(|name| _is_canonical_builtin(ast, argument_type, name, type_expansions))
}

/// The first argument of a calendar part or `months_between` that has another type than the
/// `Date` or `Timestamp` each argument is, at its position from 1.
fn _calendar_argument_mismatch(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument_types: &[Arc<ValueType>],
    type_expansions: Option<&TypeExpansions>,
) -> Option<(usize, Arc<Diagnostic>)> {
    let index = argument_types.iter().position(|argument_type| {
        argument_type.kind == ValueTypeKind::Known
            && _civil_name(ast, argument_type, type_expansions).is_none()
    })?;
    let diagnostic = _call_diagnostic(
        ast,
        expression,
        "PIE-S2104",
        &format!(
            "Invalid argument type for function {} at position {}: expected Date or Timestamp, got {}",
            _callee_name(ast, expression),
            index + 1,
            argument_types[index].resolved_type.name
        ),
    );
    let hint = _canonical_resolved_type(ast, &argument_types[index], type_expansions).and_then(
        |canonical| {
            times::argument_hint(
                &_callee_name(ast, expression),
                index + 1,
                "Date or Timestamp",
                &canonical.name,
            )
        },
    );
    let diagnostic = hint.map_or(diagnostic.clone(), |hint| hinted(&diagnostic, hint));
    Some((index + 1, diagnostic))
}

/// `months_between(a, b)`, the largest whole `n` with `add_months(a, n) <= b`: an Int of two
/// Dates or two Timestamps.
pub fn _months_between_value_type(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument_types: &[Arc<ValueType>],
    diagnostics: &mut Diags,
    type_expansions: Option<&TypeExpansions>,
    explained: bool,
) -> Arc<ValueType> {
    if argument_types.len() != 2 {
        diagnostics.push(_call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            &format!(
                "Invalid arguments for function months_between: expected 2, got {}",
                argument_types.len()
            ),
        ));
        return unknown();
    }
    if let Some((_, mismatch)) =
        _calendar_argument_mismatch(ast, expression, argument_types, type_expansions)
    {
        diagnostics.push(mismatch);
        return unknown();
    }
    let (start, stop) = (&argument_types[0], &argument_types[1]);
    if start.kind == ValueTypeKind::Unknown || stop.kind == ValueTypeKind::Unknown {
        return if explained {
            unknown()
        } else {
            _builtin_value_type("Int", EffectiveNullability::Unknown)
        };
    }
    let civil = |argument_type| _civil_name(ast, argument_type, type_expansions);
    if civil(start) != civil(stop) {
        diagnostics.push(_call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            &format!(
                "Invalid arguments for function months_between: expected two Dates or two Timestamps, got {} and {}; date_of(ts) gives a Timestamp's Date",
                start.resolved_type.name, stop.resolved_type.name
            ),
        ));
        return unknown();
    }
    _builtin_value_type(
        "Int",
        _join_nullability(&[start.nullability, stop.nullability]),
    )
}

/// A literal an admitted `let` chain ends at (`_static_literal`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StaticLiteral {
    Str(String),
    /// An `int`, None past the `i128` range.
    Int(Option<i128>),
}

/// py: `semantic/expressions.py:5772`
#[must_use]
pub fn _static_literal(
    ast: &Ast,
    expression: Expr,
    lets: Option<&NameExprs>,
) -> Option<StaticLiteral> {
    let mut expression = expression;
    let mut seen: HashSet<String> = HashSet::new();
    while let (Expr::NameExpr(id), Some(lets)) = (expression, lets) {
        let name = &ast.get(id).name;
        if seen.contains(name) || !lets.contains_key(name) {
            return None;
        }
        seen.insert(name.clone());
        expression = lets[name];
    }
    if let Expr::LiteralExpr(id) = expression {
        match &ast.get(id).value {
            LiteralValue::Str(text) => return Some(StaticLiteral::Str(text.to_string())),
            LiteralValue::Int(value) => return Some(StaticLiteral::Int(int_value(value).0)),
            _ => {}
        }
    }
    if let Expr::UnaryExpr(id) = expression
        && ast.get(id).operator == "-"
        && let Some((value, _)) = literal_int(ast, ast.get(id).operand)
    {
        return Some(StaticLiteral::Int(value.and_then(i128::checked_neg)));
    }
    None
}

/// py: `semantic/expressions.py:5813`
/// Whether `expression` reads a name whose PIE-S2102 is among `diagnostics`, as typing it, or
/// its aggregate before it, reported.
#[must_use]
pub fn _reads_reported_unknown_name(
    ast: &Ast,
    expression: Expr,
    diagnostics: &[Arc<Diagnostic>],
) -> bool {
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        if matches!(node, Expr::NameExpr(_) | Expr::DottedNameExpr(_)) {
            // Latest first: it was reported while typing this value. A hint may follow it.
            let reported = _unknown_field_diagnostic(ast, node);
            if diagnostics.iter().rev().any(|item| {
                (item.code == reported.code && item.location == reported.location)
                    && without_hint(item).as_ref().unwrap_or(&item.message) == &reported.message
            }) {
                return true;
            }
        } else {
            pending.extend(_captured_field_children(ast, node));
        }
    }
    false
}

/// py: `semantic/expressions.py:5799`
pub fn _round_value_type(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument_types: &[Arc<ValueType>],
    value_types: &TypeMap,
    diagnostics: &mut Diags,
    type_expansions: Option<&TypeExpansions>,
    lets: Option<&NameExprs>,
) -> Arc<ValueType> {
    let refused = |detail: String| {
        _call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            &format!("Invalid arguments for function round{detail}"),
        )
    };
    if !matches!(argument_types.len(), 1..=3) {
        diagnostics.push(refused(format!(
            ": expected 1 to 3, got {}",
            argument_types.len()
        )));
        return unknown();
    }
    let value = &argument_types[0];
    let arguments = &ast.get(expression).arguments;
    if _is_canonical_builtin(ast, value, "Float", type_expansions) {
        if argument_types.len() == 1 {
            return _builtin_value_type("Float", value.nullability);
        }
    } else if _is_canonical_builtin(ast, value, "Decimal", type_expansions) {
        let places = match arguments.get(1) {
            None => Some(0),
            Some(&places) => match _static_literal(ast, places, lets) {
                Some(StaticLiteral::Int(Some(places))) => decimal_quotients::round_places(places),
                _ => None,
            },
        };
        let mode = match arguments.get(2) {
            None => Ok(Rounding::HalfAwayFromZero),
            Some(&mode) => _rounding_mode(ast, mode, lets),
        };
        if let (Some(_), Err(problem), Some(&written)) = (places, &mode, arguments.get(2)) {
            let mut refusal = refused(format!(": {problem}"));
            if let Some((_, way)) = problem.split_once("; ") {
                let at = _span_location(span_of(ast, written));
                let text = "\"half_away_from_zero\"";
                refusal = with_suggestion(refusal, way);
                if stands_there(ast, written) {
                    refusal = refusal.with_fix(format!("Write {text}"), at, text);
                }
            }
            diagnostics.push(refusal);
            return unknown();
        }
        if let (Some(places), Ok(mode)) = (places, mode) {
            let read = _round_fraction(ast, arguments[0], value_types, type_expansions);
            let digits = read.read(|part| {
                let digits = value_types.get(part);
                digits
                    .and_then(|part| _operand_digits(ast, part, type_expansions))
                    .ok_or(())
            });
            let digits = digits.ok();
            // A project, whose analysis expands no type, takes the digits of its contract.
            if type_expansions.is_some() && digits.is_none() && arguments.len() == 3 {
                diagnostics.push(refused(
                    ": a bare Decimal has no digits to round exactly; declare its field as \
                     Decimal(p, s)"
                        .to_owned(),
                ));
                return unknown();
            }
            // At most 30 places never pass the 38 that a computed value holds.
            let digits = digits
                .and_then(|digits| digits.at(places, mode).ok())
                .map(|rounded| rounded.digits);
            return _with_digits(
                _builtin_value_type("Decimal", value.nullability),
                Digits(digits, false),
            );
        }
    }
    // A value of unknown type, such as a refused aggregate, has nothing to
    // rewrite in this call.
    let hint = if value.kind == ValueTypeKind::Unknown {
        ""
    } else {
        ": write round(value) with a Decimal or Float value, or round(value, digits) with a \
         Decimal value and digits an Int literal from -30 to 30"
    };
    let float = _is_canonical_builtin(ast, value, "Float", type_expansions);
    let places = arguments
        .get(1)
        .and_then(|&places| match _static_literal(ast, places, lets) {
            Some(StaticLiteral::Int(Some(places))) => i32::try_from(places).ok(),
            _ => None,
        });
    let of = if float {
        "Float"
    } else if _is_canonical_builtin(ast, value, "Int", type_expansions) {
        "Int"
    } else {
        ""
    };
    let places = places.or((arguments.len() == 1).then_some(0));
    let way = (arguments.len() < 3 && places.is_some())
        .then(|| rounding_way(written_name(ast, arguments[0]), of, places))
        .flatten();
    diagnostics.push(with_way(refused(hint.to_owned()), way));
    unknown()
}

/// The mode that the third argument of `round` writes, or what is wrong with it.
pub(crate) fn _rounding_mode(
    ast: &Ast,
    mode: Expr,
    lets: Option<&NameExprs>,
) -> Result<Rounding, String> {
    let written = match _static_literal(ast, mode, lets) {
        Some(StaticLiteral::Str(written)) => Some(written),
        _ => None,
    };
    if let Some(mode) = written.as_deref().and_then(Rounding::named) {
        return Ok(mode);
    }
    let names: Vec<String> = ROUNDINGS
        .iter()
        .map(|(name, _)| format!("\"{name}\""))
        .collect();
    let (last, names) = names.split_last().ok_or_else(String::new)?;
    let hint = if written.as_deref() == Some("half_up") {
        "; write \"half_away_from_zero\" for a tie that rounds away from zero"
    } else {
        ""
    };
    Err(format!(
        "the rounding mode is a Text literal, one of {} or {last}{hint}",
        names.join(", ")
    ))
}

/// The one exact fraction that a `round` over `value` takes (rule R).
pub fn _round_fraction(
    ast: &Ast,
    value: Expr,
    value_types: &TypeMap,
    type_expansions: Option<&TypeExpansions>,
) -> Fraction<Expr> {
    decimal_quotients::fraction(value, &|value: &Expr| {
        let decimal = value_types.get(value).is_some_and(|value_type| {
            _is_canonical_builtin(ast, value_type, "Decimal", type_expansions)
        });
        if decimal {
            _decimal_part(ast, *value)
        } else {
            Part::Whole
        }
    })
}

/// What the Decimal `value` is to that fraction.
pub fn _decimal_part(ast: &Ast, value: Expr) -> Part<Expr> {
    match value {
        Expr::BinaryExpr(id) => {
            let node = ast.get(id);
            let (left, right) = (node.left, node.right);
            match node.operator.as_str() {
                "/" => Part::Quotient(left, right),
                "*" => Part::Times(left, right),
                "+" => Part::Plus(left, right),
                "-" => Part::Minus(left, right),
                _ => Part::Of(vec![left, right]),
            }
        }
        Expr::UnaryExpr(id) if ast.get(id).operator == "-" => Part::Negated(ast.get(id).operand),
        Expr::UnaryExpr(id) => Part::Signed(ast.get(id).operand),
        Expr::ConditionalExpr(id) => {
            let node = ast.get(id);
            Part::Of(vec![node.when_true, node.when_false])
        }
        Expr::CastExpr(id) => Part::Of(vec![ast.get(id).value]),
        Expr::CallExpr(id) => match (
            semantic_aggregate_call_name(ast, value).as_deref(),
            &ast.get(id).arguments[..],
        ) {
            (Some("avg"), [argument]) => Part::Average(*argument),
            (Some(_), _) => Part::Whole,
            (None, _) if _callee_name(ast, id) == "round" => Part::Whole,
            (None, arguments) => Part::Of(arguments.to_vec()),
        },
        _ => Part::Whole,
    }
}

/// PIE-S2115: what a `round` with fewer places than its value does to a quotient that is
/// already rounded, with the way to round once; None for any other `round`.
pub fn round_of_a_rounded_quotient(
    ast: &Ast,
    expression: Id<CallExpr>,
    value_types: &TypeMap,
    type_expansions: Option<&TypeExpansions>,
) -> Option<String> {
    let scale = |value| value_types.get(&value)?.digits.0.map(|digits| digits.scale);
    // The places that a `round` keeps, where they are fewer than those of its value: 12, the fewest
    // of a quotient of declared digits, where its digits are not known.
    let shortened = |round: Id<CallExpr>| {
        let arguments = &ast.get(round).arguments;
        let places = match arguments.get(1) {
            None => 0,
            Some(&places) => match _static_literal(ast, places, None)? {
                StaticLiteral::Int(places) => places?,
                StaticLiteral::Str(_) => return None,
            },
        };
        let least = || decimal_quotients::least_places(0);
        let read = scale(*arguments.first()?).unwrap_or_else(least);
        (places < i128::from(read)).then_some(places)
    };
    let &value = ast.get(expression).arguments.first()?;
    let value_type = value_types.get(&value)?;
    if !_is_canonical_builtin(ast, value_type, "Decimal", type_expansions) {
        return None;
    }
    let first = holds_rounded_constant(ast, value, &|round| shortened(round).is_some());
    if !value_type.digits.1 && !first {
        return None;
    }
    let places = shortened(expression)?;
    // One fraction is rounded once, unless a value that it reads is rounded already.
    let fraction = _round_fraction(ast, value, value_types, type_expansions);
    let is_rounded = |value: &Expr| value_types.get(value).is_some_and(|read| read.digits.1);
    let operands = match &fraction.core {
        Core::Quotient(left, right) => Some(vec![left, right]),
        Core::Average(_) => Some(Vec::new()),
        Core::Value(_) => None,
    };
    let mut twice: Vec<Expr> = Vec::new();
    if let Some(operands) = operands {
        let read = (operands.into_iter()).chain(fraction.steps.iter().filter_map(Step::value));
        twice.extend(read.filter(|value| is_rounded(value)));
        if twice.is_empty() && !first {
            return None;
        }
    }
    let held = |value| match scale(value) {
        Some(scale) => format!(" already, at {scale} decimal places"),
        None => " already".to_owned(),
    };
    let name_of = |value| match as_written(ast, value) {
        Expr::NameExpr(id) => Some(ast.get(id).name.clone()),
        Expr::DottedNameExpr(id) => ast.get(id).parts.last().cloned(),
        _ => None,
    };
    if let Some(name) = name_of(value) {
        return Some(format!(
            "`{name}` holds a quotient or an average that is rounded{}, so this `round` rounds it \
             twice; round once where it is computed, such as `{name} = round(a / b, {places})`",
            held(value)
        ));
    }
    // The name behind which a value of the one quotient is rounded.
    while let Some(value) = twice.pop() {
        if let Some(name) = name_of(value) {
            return Some(format!(
                "`{name}` holds a quotient or an average that is rounded{}, so this `round` rounds \
                 it twice; divide once, by reading what `{name}` is computed from, such as \
                 `round(a / (b * c), {places})`",
                held(value)
            ));
        }
        let parts = _children(ast, value.raw()).into_iter();
        twice.extend(
            parts
                .filter_map(|part| Expr::of(ast, part))
                .filter(|part| is_rounded(part)),
        );
    }
    Some(format!(
        "this value holds a quotient or an average that is rounded before `round` reads it, so it \
         is rounded twice; round one quotient, such as `round(100 * part / whole, {places})`"
    ))
}

/// py: `semantic/expressions.py:5845`
pub fn _date_trunc_value_type(
    ast: &Ast,
    expression: Id<CallExpr>,
    argument_types: &[Arc<ValueType>],
    diagnostics: &mut Diags,
    type_expansions: Option<&TypeExpansions>,
    lets: Option<&NameExprs>,
) -> Arc<ValueType> {
    if argument_types.len() != 2 {
        diagnostics.push(_call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            &format!(
                "Invalid arguments for function date_trunc: expected 2, got {}",
                argument_types.len()
            ),
        ));
        return unknown();
    }
    let unit = _static_literal(ast, ast.get(expression).arguments[0], lets);
    let value = &argument_types[1];
    let unit_text = match &unit {
        Some(StaticLiteral::Str(text)) => Some(text.as_str()),
        _ => None,
    };
    // `week` is the ISO week, from its Monday.
    let date_unit = |unit| matches!(unit, "year" | "quarter" | "month" | "week" | "day");
    let timestamp_unit = |unit| date_unit(unit) || matches!(unit, "hour" | "minute" | "second");
    if let Some(unit) = unit_text {
        if _is_canonical_builtin(ast, value, "Date", type_expansions) && date_unit(unit) {
            return _builtin_value_type("Date", value.nullability);
        }
        if _is_canonical_builtin(ast, value, "Timestamp", type_expansions) && timestamp_unit(unit) {
            return _builtin_value_type("Timestamp", value.nullability);
        }
    }
    if _is_canonical_builtin(ast, value, "Instant", type_expansions) {
        let refusal = _call_diagnostic(
            ast,
            expression,
            "PIE-S2104",
            "Invalid arguments for function date_trunc: an Instant has no calendar",
        );
        let hint = "write `date_trunc(\"day\", local(i, \"UTC\"))`";
        diagnostics.push(hinted(&refusal, hint.to_owned()));
        return unknown();
    }
    // A known unit beside a value of unknown type, such as a refused aggregate,
    // has nothing to rewrite in this call.
    let hint = if unit_text.is_some_and(timestamp_unit) && value.kind == ValueTypeKind::Unknown {
        ""
    } else {
        ": write date_trunc(\"month\", value) with a Date or Timestamp value; the unit is a quoted \
         \"year\", \"quarter\", \"month\", \"week\" or \"day\", or for a Timestamp also \"hour\", \
         \"minute\" or \"second\""
    };
    diagnostics.push(_call_diagnostic(
        ast,
        expression,
        "PIE-S2104",
        &format!("Invalid arguments for function date_trunc{hint}"),
    ));
    unknown()
}

/// py: `semantic/expressions.py:5899`
#[must_use]
pub fn _invalid_substr_bounds_diagnostic(ast: &Ast, expression: Id<CallExpr>) -> Arc<Diagnostic> {
    _call_diagnostic(
        ast,
        expression,
        "PIE-S2104",
        "Invalid arguments for function substr: start must be a positive Int literal (the first character is at 1) and count must be \
         a non-negative Int literal",
    )
}

/// py: `semantic/expressions.py:5910`
pub const _LPAD_FILL_HINT: &str = "fill must be a one-character Text literal, such as \"0\"";

/// py: `semantic/expressions.py:5913`
#[must_use]
pub fn _invalid_lpad_fill_diagnostic(ast: &Ast, expression: Id<CallExpr>) -> Arc<Diagnostic> {
    let parameter = matches!(ast.get(expression).arguments[2], Expr::ParameterRefExpr(_));
    let hint = if parameter {
        "a parameter gives fill only where it is declared `Text`"
    } else {
        _LPAD_FILL_HINT
    };
    _call_diagnostic(
        ast,
        expression,
        "PIE-S2104",
        &format!("Invalid arguments for function lpad: {hint}"),
    )
}

/// py: `semantic/expressions.py:5921`
#[must_use]
pub fn _lpad_fill(ast: &Ast, expression: Id<CallExpr>) -> bool {
    let fill = ast.get(expression).arguments[2];
    match fill {
        Expr::LiteralExpr(id) => {
            matches!(&ast.get(id).value, LiteralValue::Str(text) if text.chars().count() == 1)
        }
        // Each binding is checked for its one character.
        Expr::ParameterRefExpr(id) => {
            ast.get(id).type_name == "Text" && ast.get(id).nullability == Nullability::NotNull
        }
        _ => false,
    }
}

/// py: `semantic/expressions.py:5931`
#[must_use]
pub fn _valid_static_substr_bounds(ast: &Ast, expression: Id<CallExpr>) -> bool {
    let arguments = &ast.get(expression).arguments;
    assert_eq!(arguments.len(), 3, "ValueError: too many values to unpack");
    let positive = literal_int(ast, arguments[1]).is_some_and(|(value, negative)| match value {
        Some(value) => value > 0,
        None => !negative,
    });
    let non_negative =
        literal_int(ast, arguments[2]).is_some_and(|(value, negative)| match value {
            Some(value) => value >= 0,
            None => !negative,
        });
    (positive || _is_count_parameter(ast, arguments[1]))
        && (non_negative || _is_count_parameter(ast, arguments[2]))
}

/// py: `semantic/expressions.py:5943`
pub fn _call_argument_types(
    ast: &mut Ast,
    expression: Id<CallExpr>,
    cx: &Infer<'_>,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
) -> (Vec<Arc<ValueType>>, HashSet<NodeId>) {
    let function_name = _callee_name(ast, expression);
    let arguments = ast.get(expression).arguments.clone();
    infer_call_arguments(
        ast,
        expression,
        &function_name,
        &arguments,
        cx,
        value_types,
        diagnostics,
    )
}

fn infer_call_arguments(
    ast: &mut Ast,
    expression: Id<CallExpr>,
    function_name: &str,
    arguments: &[Expr],
    cx: &Infer<'_>,
    value_types: &mut ValueTypes,
    diagnostics: &mut Diags,
) -> (Vec<Arc<ValueType>>, HashSet<NodeId>) {
    let operand_cx = cx.child();
    let row_schema = cx.row_schema;
    let lets = cx.lets();
    let whole = Expr::CallExpr(expression);
    if cx.allow_aggregate_projection
        && is_semantic_aggregate_call(ast, whole)
        // A `quantile` fraction, its second argument, is a literal. `string_agg` takes two
        // arguments, so nothing refuses one alone but that argument's own error or the count.
        && arguments.len() == if function_name == "quantile" { 2 } else { 1 }
        && function_name != "string_agg"
        && !contains_semantic_aggregate(ast, arguments[0])
    {
        let argument = arguments[0];
        let mut temporary_diagnostics: Diags = Vec::new();
        // Check row bindings at their own types before validating the
        // expanded argument shape and its projection or window context.
        let argument_bare_value_types =
            if aggregate_reads_let_values(ast, function_name, argument, lets)
                || extremum_reads_let(ast, function_name, argument, lets, row_schema)
            {
                cx.bare_value_types
            } else {
                None
            };
        // A `let:` name that an aggregate reads is checked with its binding's
        // type, not written in (`LetValues`), and is null where its binding
        // written in is, as a read of it written in place is.
        let written: IndexMap<String, Option<Arc<_Written>>> =
            match let_values(cx.bare_value_expressions) {
                Some(values) if argument_bare_value_types.is_some() => {
                    lock(&values.written).clone()
                }
                _ => IndexMap::new(),
            };
        let binding = match argument {
            Expr::NameExpr(id) => written.get(&ast.get(id).name).cloned().flatten(),
            _ => None,
        };
        let argument_cx = Infer {
            bare_value_types: argument_bare_value_types,
            bare_value_expressions: cx.bare_value_expressions.map(Lets::proxy),
            ..operand_cx
        };
        // So is one passed to a ``def`` inside the argument (`sum(nn(n) + 1)`):
        // it is typed first, and typing the argument keeps its type.
        let mut pending = if written.is_empty() {
            Vec::new()
        } else {
            _captured_field_children(ast, argument)
        };
        while let Some(node) = pending.pop() {
            if matches!(node, Expr::GeneratorExpr(_)) {
                continue;
            }
            pending.extend(_captured_field_children(ast, node));
            let read = match node {
                Expr::NameExpr(id)
                    if !ast.inlined_arguments(node).is_empty()
                        && !has_bare_field(row_schema, &ast.get(id).name) =>
                {
                    written.get(&ast.get(id).name).cloned().flatten()
                }
                _ => None,
            };
            if read.is_some_and(|read| read.always_null) {
                _infer(
                    ast,
                    node,
                    &argument_cx,
                    value_types,
                    &mut temporary_diagnostics,
                    Some(true),
                );
            }
        }
        // An aggregate reads a type alias argument as the type it expands to.
        let inferred = _infer(
            ast,
            argument,
            &argument_cx,
            value_types,
            &mut temporary_diagnostics,
            binding.as_ref().map(|binding| binding.always_null),
        );
        let argument_type = _canonical_value_type(ast, &inferred, cx.type_expansions, true);
        let owned_failure = value_types.holds_failures()
            && temporary_diagnostics.iter().any(|diagnostic| {
                value_types.failures.values().any(|failure| {
                    failure
                        .diagnostics
                        .iter()
                        .any(|owned| Arc::ptr_eq(diagnostic, owned))
                })
            });
        if accepts_projection_argument(ast, function_name, argument, &argument_type, lets, !row_schema.is_unknown && !row_schema.joined)
            || has_unknown_field_reference(ast, argument, Some(&value_types.items))
            // A def argument in it that does not fit is unknown to the
            // aggregate, as such a field is, and its PIE-S2395 is its error.
            || temporary_diagnostics.iter().any(|diagnostic| diagnostic.code == "PIE-S2395")
            || owned_failure
        {
            diagnostics.extend(temporary_diagnostics);
        } else if !temporary_diagnostics.is_empty() {
            let mut kept = null_arithmetic_argument_diagnostics(
                ast,
                cx.shadows,
                argument,
                row_schema,
                value_types,
                lets,
                cx.type_expansions,
                &temporary_diagnostics,
            );
            kept.extend(conditional_part_errors(
                ast,
                argument,
                &temporary_diagnostics,
            ));
            diagnostics.extend(
                temporary_diagnostics
                    .into_iter()
                    .filter(|diagnostic| kept.contains(diagnostic)),
            );
        }
        let mut types = vec![argument_type];
        for &fraction in &arguments[1..] {
            let written = _infer(ast, fraction, &operand_cx, value_types, diagnostics, None);
            type_quantile_fraction(ast, fraction, &types[0], value_types);
            types.push(value_types.get(&fraction).cloned().unwrap_or(written));
        }
        return (types, HashSet::new());
    }

    let mut inferred = Vec::with_capacity(arguments.len());
    let mut erroneous: HashSet<NodeId> = HashSet::new();
    for &argument in arguments {
        let start = diagnostics.len();
        let argument_type = _infer(ast, argument, &operand_cx, value_types, diagnostics, None);
        if argument_type.kind == ValueTypeKind::Unknown
            && _has_error(slice(diagnostics, start, usize::MAX))
        {
            erroneous.insert(argument.raw());
        }
        inferred.push(argument_type);
    }
    (inferred, erroneous)
}

/// py: `semantic/expressions.py:6136`
#[must_use]
pub fn _callee_name(ast: &Ast, expression: Id<CallExpr>) -> String {
    match ast.get(expression).callee {
        NameOrDotted::NameExpr(id) => ast.get(id).name.clone(),
        NameOrDotted::DottedNameExpr(id) => ast.get(id).parts.join("."),
    }
}

/// py: `semantic/expressions.py:6145`
pub fn _aggregate_value_type(
    ast: &mut Ast,
    expression: Id<CallExpr>,
    argument_types: &[Arc<ValueType>],
    let_expansions: Option<&NameExprs>,
    row_schema: &RowSchema,
    type_expansions: Option<&TypeExpansions>,
    window: bool,
) -> Option<Arc<ValueType>> {
    let whole = Expr::CallExpr(expression);
    let function_name = semantic_aggregate_call_name(ast, whole)?;
    let call = ast.get(expression).clone();
    if function_name == "string_agg" {
        if call.arguments.len() != 2
            || call.aggregate_order_by.is_empty()
            || argument_types.len() != 2
            || argument_types
                .iter()
                .any(|argument| !_is_canonical_builtin(ast, argument, "Text", type_expansions))
        {
            return None;
        }
        return Some(_builtin_value_type("Text", EffectiveNullability::Nullable));
    }
    if call.arguments.is_empty() {
        return semantic_projection_aggregate_result_value_type(&function_name, None);
    }
    // A `quantile` fraction is a literal that its typing checks.
    if call.arguments.len() != if function_name == "quantile" { 2 } else { 1 } {
        return None;
    }
    let argument = call.arguments[0];
    if matches!(argument, Expr::GeneratorExpr(_)) {
        return generator_aggregate_result_value_type(
            &function_name,
            &_canonical_value_type(ast, &argument_types[0], type_expansions, false),
        );
    }
    let refused = if window {
        extremum_reads_let(ast, &function_name, argument, let_expansions, row_schema)
            && renamed_field(ast, argument, let_expansions).is_none()
    } else {
        extremum_refuses_let(ast, &function_name, argument, let_expansions, row_schema)
    };
    if refused
        || !accepts_projection_argument(
            ast,
            &function_name,
            argument,
            &argument_types[0],
            let_expansions,
            !window && !row_schema.is_unknown && !row_schema.joined,
        )
    {
        return None;
    }
    let result =
        semantic_projection_aggregate_result_value_type(&function_name, Some(&argument_types[0]))?;
    Some(with_quantile_digits(
        ast,
        expression,
        Some(&argument_types[0]),
        result,
    ))
}

/// py: `semantic/expressions.py:6199`
pub fn _append_invalid_count_context_diagnostic(
    ast: &Ast,
    expression: Expr,
    diagnostics: &mut Diags,
    context: &str,
) {
    if contains_semantic_aggregate(ast, expression) {
        diagnostics.push(invalid_context_diagnostic(ast, expression, context));
    }
}
