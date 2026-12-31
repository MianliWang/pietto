//! Derive scalar, aggregation and relation facts from compiled input records.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _Compiled, _SCALAR_KINDS, _captured, _civil_realization, _civil_type, _common_type,
    _comparison_value_type, _compiled_address, _compiled_at, _compiled_at_value, _compiled_fail,
    _compiled_nested_type, _compiled_parameter_values, _compiled_str, _compiled_tuple,
    _compiled_written_literal, _decimal_pair, _declared, _default_parameter,
    _described_realization, _fact, _field_operands, _forwards_digits, _int64, _is_str, _json_loads,
    _literal_digits, _literal_range, _literal_type, _null_arithmetic_type, _null_parents,
    _null_reason, _operand_origin, _or_none, _ordered_value_type, _ranked_values,
    _reads_a_let_value, _realization_of, _retyped, _scalar_call_type, _scalar_value,
    _set_parameters, _shows_key, _signed, _signed64_reads, _slot_digits, _source_argument,
    _source_value, _static_values, _totals_key, _truthy, _unread_nulls, _value_children,
    _value_type, _widest, _window_default, _window_digits, _written_nonzero, _written_texts,
    Address, Arc, CompiledCompletedSemanticResult, CompiledScalarFact, Conversion, Record,
    SIGNED64, SchemaError, Value, aggregate_function, civil_literals, compiled_fraction,
    compiled_nested_value, compiled_repeatable_operands, is_described,
    mysql_unique_expression_sites, null_bound_type, null_siblings, single_input_values,
};

/// py: `_project/project_completed_semantics.py:3575`. Derive resolved scalar inputs without
/// calling any source elaborator. `parameters` is None for the unbound template; a binding
/// re-derives every fact from its exact values. (`type(root)`/`type(values)` checks are the
/// signature's types.)
pub fn derive_compiled_semantics(
    port: &dyn crate::ports::CompletionPort,
    root: &Arc<crate::_project::model::CompiledProjectInput>,
    values: &[crate::ports::PyValue],
    parameters: Option<&[crate::ports::PyValue]>,
) -> _Compiled<Arc<CompiledCompletedSemanticResult>> {
    #[cfg(feature = "forge-hooks")]
    let _caller = crate::_project::forge_hooks::frame(
        "project_completed_semantics.derive_compiled_semantics",
    );
    use crate::_project::model::ProjectRowFieldNullability;
    use crate::ports::{PyValue, Realization};
    use pietto_project_base::_project::project_compiled_schema::{
        COLLECT_OPERATOR, selected_records,
    };
    use pietto_semantic::semantic::expressions::{
        resolved_binary_value_type, resolved_like_value_type, resolved_unary_value_type,
    };
    use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};
    use std::collections::{HashMap, HashSet};

    root.verify()?;
    let records = &root.records;
    let query = _compiled_at(records, &root.description.query)?;
    let executable = selected_records(records, query)?;
    let slots: Vec<&Arc<Record>> = records
        .values()
        .filter(|r| r.address.kind == "slot")
        .collect();
    // shortcut: a non-str family (the description check admits none) reads as "".
    let family = match _compiled_at(records, &Address::new("target", 0))?.get("family")? {
        Value::Str(family) => family.as_str(),
        _ => "",
    };
    let (unique_operations, unique_reads) = mysql_unique_expression_sites(family, records)?;
    if family == "mysql" && !unique_operations {
        return _compiled_fail("COMPILED_PHYSICAL_DOMAIN");
    }
    let ranked = _ranked_values(port, records, query, family)?;
    let single_inputs = single_input_values(records)?;
    let (mysql_checked, mysql_remainders) = if family == "mysql" {
        port.mysql_compiled_cells(records, query)?
    } else {
        Default::default()
    };
    if values.len() != slots.len() {
        return _compiled_fail("COMPILED_BINDING_SLOTS");
    }
    let mut replacements: HashMap<Value, PyValue> = HashMap::new();
    for (slot, value) in slots.iter().zip(values) {
        let valid = match slot.get("tag")? {
            Value::Str(tag) => port.value_valid(tag, value, family),
            _ => false,
        };
        if !valid {
            return _compiled_fail("COMPILED_BINDING_VALUE");
        }
        replacements.insert(slot.get("literal")?.clone(), value.clone());
    }
    let slot_digits = _slot_digits(records, &slots)?;
    let (_declared_parameters, bound) =
        _compiled_parameter_values(port, records, parameters, family)?;
    let texts = _written_texts(port, root, family, &slots, values, parameters)?;
    // A header parameter read as a window offset, bucket count or position.
    let mut counts: HashMap<Address, String> = HashMap::new();
    for r in records
        .values()
        .filter(|r| r.address.kind == "window_value")
    {
        for argument in _compiled_tuple(r.get("arguments")?)? {
            let [role, address] = _compiled_tuple(argument)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            if let Value::Str(role) = role
                && port.window_count_roles().contains(&role.as_str())
                && address.kind()? == "parameter_read"
            {
                counts.insert(_compiled_address(address)?.clone(), role.clone());
            }
        }
    }
    for address in _signed64_reads(records)? {
        counts.insert(address, SIGNED64.to_owned());
    }
    let mut facts: HashMap<Address, Arc<CompiledScalarFact>> = HashMap::new();
    let mut active: HashSet<Address> = HashSet::new();
    let null_parents = _null_parents(records)?;
    let unread_nulls = _unread_nulls(records, &null_parents)?;

    for address in records.keys() {
        if !_SCALAR_KINDS.contains(&address.kind.as_str())
            || address.kind == "null_literal" && !unread_nulls.contains(&**address)
        {
            // A contextual NULL has no leaf type. Its retained parent edge supplies the only
            // admitted local constraint after the non-NULL siblings exist.
            continue;
        }
        let mut pending: Vec<(Arc<Address>, bool)> = vec![(Arc::clone(address), false)];
        while let Some((r, returning)) = pending.pop() {
            if facts.contains_key(&*r) {
                continue;
            }
            let record = _compiled_at(records, &r)?;
            if !returning {
                if active.contains(&*r) {
                    return _compiled_fail("COMPILED_VALUE_CYCLE");
                }
                active.insert((*r).clone());
                pending.push((Arc::clone(&r), true));
                let Some(mut children) = _value_children(records, record)? else {
                    return _compiled_fail("COMPILED_VALUE_DEPENDENCY");
                };
                children.sort_by_key(|child| child.kind == "null_literal");
                pending.extend(children.into_iter().rev().map(|child| (child, false)));
                continue;
            }
            active.remove(&*r);
            let kind = record.address.kind.as_str();
            let get = move |name: &str| record.get(name);
            let mut value = PyValue::None;
            let mut operator: Option<(String, String)> = None;
            let operands = _value_children(records, record)?.unwrap_or_default();
            let physical_required = executable.contains(&*r);
            let mut origin = String::from("unsupported");
            let mut type_parameters: Option<(i64, i64)> = None;
            let mut introduction: Option<Arc<Address>> = None;
            let mut nulling: Vec<Arc<Address>> = Vec::new();
            let mut nested = None;
            let typed;
            let mut realized: Option<Arc<Realization>>;
            let operand_fact = |position: usize| -> _Compiled<&Arc<CompiledScalarFact>> {
                _fact(
                    &facts,
                    operands
                        .get(position)
                        .ok_or(SchemaError::Python("IndexError"))?,
                )
            };
            if kind == "field" {
                origin = "field".to_owned();
                type_parameters = _decimal_pair(get("decimal")?);
                typed = _declared(get("logical")?)?;
                if !operands.is_empty() {
                    let child = operand_fact(0)?;
                    if *child.value_type != *typed
                        || child.nested.is_some()
                        || !_forwards_digits(port, family, child, type_parameters)
                    {
                        return _compiled_fail("COMPILED_UNNEST_FIELD");
                    }
                    type_parameters = child.parameters;
                    realized = if physical_required {
                        child.realization.clone()
                    } else {
                        None
                    };
                    if physical_required {
                        let same = match &realized {
                            None => false,
                            Some(realized) => is_described(realized, get("physical")?)?,
                        };
                        if !same {
                            return _compiled_fail("COMPILED_UNNEST_FIELD");
                        }
                    }
                } else if physical_required {
                    let described = _json_loads(get("physical")?)?;
                    realized = _source_value(port, record, &typed.resolved_type.name, &described)?;
                    if realized.is_none() {
                        return _compiled_fail("COMPILED_FIELD_DOMAIN");
                    }
                } else {
                    realized = None;
                }
            } else if kind == "literal" {
                origin = "literal".to_owned();
                let Value::Scalar(original) = get("value")? else {
                    return _compiled_fail("COMPILED_LITERAL");
                };
                value = replacements
                    .get(&Value::Address((*r).clone()))
                    .cloned()
                    .unwrap_or_else(|| _scalar_value(original));
                if !port.value_valid(&original.tag, &value, family) {
                    return _compiled_fail("COMPILED_BINDING_VALUE");
                }
                typed = _literal_type(records, record, original, &value)?;
                realized = if physical_required {
                    let digits = _literal_digits(&slot_digits, &r, &typed);
                    let described =
                        port.literal_representation(&original.tag, &value, family, digits)?;
                    let proven = _literal_range(&original.tag, &typed, &value);
                    let mut held = _described_realization(&original.tag, &described, proven)?;
                    held.varies = replacements.contains_key(&Value::Address((*r).clone()));
                    Some(Arc::new(held))
                } else {
                    None
                };
            } else if kind == "parameter_read" {
                origin = "parameter".to_owned();
                let declaration = _compiled_at_value(records, get("parameter")?)?;
                let nullable = _truthy(declaration.get("nullable")?);
                let tag = _compiled_str(declaration.get("tag")?)?;
                typed = _value_type(
                    tag,
                    TypeKind::Builtin,
                    if nullable {
                        EffectiveNullability::Nullable
                    } else {
                        EffectiveNullability::NonNull
                    },
                );
                let bound_value = || match &bound {
                    None => Ok(PyValue::None),
                    Some(bound) => bound
                        .get(&declaration.address)
                        .cloned()
                        .ok_or(SchemaError::Python("KeyError")),
                };
                if !physical_required {
                    realized = None;
                } else if let Some(role) = counts.get(&*r) {
                    if tag != "Int" || nullable {
                        return _compiled_fail("COMPILED_WINDOW_PARAMETER");
                    }
                    realized = port.count_realization(
                        family,
                        role,
                        bound.is_some(),
                        _int64(&bound_value()?),
                    );
                    if realized.is_none() {
                        return _compiled_fail("COMPILED_PHYSICAL_DOMAIN");
                    }
                } else {
                    realized = Some(port.parameter_realization(
                        family,
                        tag,
                        nullable,
                        bound.is_some(),
                        &bound_value()?,
                        _decimal_pair(declaration.get("decimal")?),
                    )?);
                }
            } else if kind == "null_literal" {
                let site = _compiled_at_value(records, get("site")?)?;
                let parents = null_parents.get(&*r).map(Vec::as_slice).unwrap_or_default();
                let unread = unread_nulls.contains(&*r);
                if !unread && !_is_str(site.get("reason")?, _null_reason(parents)) {
                    return _compiled_fail("COMPILED_NULL_CONTEXT");
                }
                // A candidate: a builtin type name or a sibling's value type.
                let mut candidates: Vec<
                    Result<String, Arc<pietto_semantic::semantic::model::ValueType>>,
                > = Vec::new();
                if parents.is_empty() {
                    // No value reads it, or it is an output that is only None, which a set
                    // operation alone reads and writes as a NULL of its own: any type does.
                    candidates.push(Ok("Bool".to_owned()));
                }
                let sibling_type = |sibling: &Value| {
                    sibling
                        .address()
                        .and_then(|address| facts.get(address))
                        .map(|fact| Arc::clone(&fact.value_type))
                };
                for (parent, position) in parents {
                    let position = *position;
                    if parent.address.kind == "window_value" {
                        let arguments = _compiled_tuple(parent.get("arguments")?)?;
                        if let [_, value] = _compiled_tuple(&arguments[position])? {
                            candidates.extend(sibling_type(value).map(Err));
                        }
                        continue;
                    }
                    let [role, token] = _compiled_tuple(parent.get("operator")?)? else {
                        return Err(SchemaError::Python("ValueError"));
                    };
                    let (role, token) = (
                        if let Value::Str(role) = role {
                            role.as_str()
                        } else {
                            ""
                        },
                        if let Value::Str(token) = token {
                            token.as_str()
                        } else {
                            ""
                        },
                    );
                    let parent_operands = _compiled_tuple(parent.get("operands")?)?;
                    // A HAVING that names an output holds the output's NULLs too, beside reads of
                    // its own. A use whose other operands have no facts yet gives no type here.
                    // `verify` takes the type from each use.
                    let waits = |address: &Address| {
                        address.kind != "null_literal"
                            && _SCALAR_KINDS.contains(&address.kind.as_str())
                            && !facts.contains_key(address)
                    };
                    if parent_operands.iter().filter_map(Value::address).any(waits) {
                        continue;
                    }
                    if role == "exists"
                        && token == "exists"
                        && position == 0
                        && parent_operands.len() == 1
                        || role == "conditional" && position == 1
                    {
                        candidates.push(Ok("Bool".to_owned()));
                    } else if role == "conditional" && (position == 0 || position == 2) {
                        let sibling = parent_operands
                            .get(if position == 0 { 2 } else { 0 })
                            .ok_or(SchemaError::Python("IndexError"))?;
                        candidates.extend(sibling_type(sibling).map(Err));
                    } else if role == "between"
                        && parent_operands.len() == 3
                        && matches!(position, 1 | 2)
                        && parent_operands[3 - position].kind()? != "null_literal"
                    {
                        let fact = |i| _fact(&facts, _compiled_address(&parent_operands[i])?);
                        candidates.push(Err(null_bound_type(fact(0)?, fact(3 - position)?)));
                    } else if role == "binary"
                        && ["+", "-", "*", "/", "%"].contains(&token)
                        && parent_operands.len() == 2
                    {
                        // An arithmetic NULL takes its other operand's type (D-12), the Int its
                        // rendering CASTs to.
                        candidates.extend(sibling_type(&parent_operands[1 - position]).map(Err));
                    } else if (role == "membership" || role == "scalar_call")
                        && (role == "membership" || token == "coalesce" || token == "nullif")
                    {
                        let siblings: Vec<_> = (parent_operands.iter())
                            .filter_map(Value::address)
                            .filter(|address| *address != &*r)
                            .filter_map(|address| facts.get(address))
                            .collect();
                        candidates.extend(null_siblings(role, token, &siblings));
                    } else if role == "relation_membership" && position == 0 {
                        // A bare NULL left value takes the read column's type.
                        let here = Value::Address(parent.address.clone());
                        for r#use in records.with("expression_block_use", "operation", &here)? {
                            for column in records.with("port", "owner", r#use.get("producer")?)? {
                                candidates.push(Err(_declared(column.get("logical")?)?));
                            }
                        }
                    } else if role == "scalar_call"
                        && let Some(signature) =
                            pietto_semantic::semantic::catalog::builtin_signature(
                                token,
                                parent_operands.len() as i64,
                            )
                        && let Some(parameter) = signature.parameter_types.get(position)
                    {
                        candidates.push(Ok(parameter.clone()));
                    }
                }
                let mut resolved = Vec::new();
                for candidate in candidates {
                    let candidate = match candidate {
                        Ok(name) if name == "Int|Decimal" || name == "T" => continue,
                        Ok(name) => _civil_type(&name, EffectiveNullability::Nullable),
                        Err(value_type) => value_type,
                    };
                    if candidate.kind == ValueTypeKind::Known {
                        resolved.push(candidate);
                    }
                }
                let Some(common) = _common_type(&resolved) else {
                    return _compiled_fail("COMPILED_NULL_CONTEXT");
                };
                typed = _retyped(common, EffectiveNullability::Nullable);
                origin = "literal".to_owned();
                realized = physical_required.then(|| {
                    let typed_null: crate::ports::RealizationDict = [(
                        "kind".to_owned(),
                        pyvalue::json::Value::Str(pyvalue::PyStr::from("typed_null")),
                    )]
                    .into_iter()
                    .collect();
                    Arc::new(Realization::new(
                        &typed.resolved_type.name,
                        typed_null.clone(),
                        crate::py::BoolOrStr::Bool(true),
                        typed_null,
                        None,
                    ))
                });
            } else if kind == "aggregate_value" {
                origin = "aggregate".to_owned();
                use pietto_semantic::semantic::aggregates::{
                    filtered_aggregate_result_value_type, semantic_aggregate_result_value_type,
                };
                let function = match get("function")? {
                    Value::Str(function) => aggregate_function(function).0,
                    _ => return _compiled_fail("COMPILED_AGGREGATE_SIGNATURE"),
                };
                if !port
                    .aggregate_spelling()
                    .iter()
                    .any(|(name, _)| *name == function)
                    || !port.signature_arity(function, operands.len() as i64)
                {
                    return _compiled_fail("COMPILED_AGGREGATE_SIGNATURE");
                }
                let raw: Vec<Value> = operands
                    .iter()
                    .map(|o| Value::Address((**o).clone()))
                    .collect();
                let mut lets: Vec<Value> = _field_operands(port, function, &raw).to_vec();
                // `string_agg` takes a computed `let:` value as an order key.
                if function != "string_agg" {
                    for item in _compiled_tuple(get("order_by")?)? {
                        lets.push(_compiled_at_value(records, item)?.get("value")?.clone());
                    }
                }
                for item in &lets {
                    if _reads_a_let_value(records, _compiled_address(item)?)? {
                        return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                    }
                }
                if function == "count_distinct_tuple" {
                    for position in 1..operands.len() {
                        let item = operand_fact(position)?;
                        if physical_required
                            && port
                                .resolved_argument_problem(
                                    function,
                                    item.address.kind == "read",
                                    item.realization.as_deref(),
                                    family,
                                    false,
                                )
                                .is_some()
                            || semantic_aggregate_result_value_type(
                                "count_distinct",
                                Some(&item.value_type),
                            )
                            .is_none()
                        {
                            // Each field of a distinct-tuple count is one direct read.
                            return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                        }
                    }
                }
                let argument = if operands.is_empty() {
                    None
                } else {
                    Some(Arc::clone(operand_fact(0)?))
                };
                let delimiter = if operands.len() < 2 {
                    None
                } else {
                    Some(Arc::clone(operand_fact(1)?))
                };
                if physical_required && function == "string_agg" {
                    let problem = match (&argument, &delimiter) {
                        (Some(argument), Some(delimiter)) => {
                            port.string_agg_argument_problem(_realization_of(argument)?)
                                .is_some()
                                || port
                                    .string_agg_argument_problem(_realization_of(delimiter)?)
                                    .is_some()
                        }
                        _ => true,
                    };
                    if problem {
                        return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                    }
                }
                if function == "quantile"
                    && delimiter.as_ref().is_none_or(|d| {
                        !matches!(d.address.kind.as_str(), "literal" | "parameter_read")
                    })
                {
                    // Its fraction is a literal or a header parameter, never a field.
                    return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                }
                if function == "quantile"
                    && let (Some(fraction), Some(bound)) = (&delimiter, &bound)
                    && fraction.address.kind == "parameter_read"
                {
                    let read = _compiled_at(records, &fraction.address)?;
                    let value = bound.get(_compiled_address(read.get("parameter")?)?);
                    if !matches!(value, Some(PyValue::Float(q)) if (0.0..=1.0).contains(q)) {
                        return _compiled_fail("COMPILED_BINDING_VALUE");
                    }
                }
                let result = if port.filtered_functions().contains(&function) {
                    let inputs = (0..operands.len())
                        .map(operand_fact)
                        .collect::<_Compiled<Vec<_>>>()?;
                    if physical_required
                        && port
                            .resolved_filtered_problem(
                                function,
                                &inputs
                                    .iter()
                                    .map(|item| {
                                        (item.address.kind.clone(), item.realization.clone())
                                    })
                                    .collect::<Vec<_>>(),
                                family,
                            )
                            .is_some()
                    {
                        return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                    }
                    filtered_aggregate_result_value_type(
                        function,
                        &inputs
                            .iter()
                            .map(|item| Arc::clone(&item.value_type))
                            .collect::<Vec<_>>(),
                    )
                } else {
                    // Each field of a distinct-tuple count is an argument.
                    let members = if function == "count_distinct_tuple" {
                        operands.len()
                    } else {
                        operands.len().min(1)
                    };
                    for position in 0..members {
                        if !_source_argument(
                            records,
                            function,
                            operand_fact(position)?,
                            single_inputs.contains(&record.address),
                        )? {
                            return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                        }
                    }
                    if physical_required
                        && function != "string_agg"
                        && let Some(argument) = &argument
                        && (!["read", "operation"].contains(&argument.address.kind.as_str())
                            || port
                                .resolved_argument_problem(
                                    function,
                                    argument.address.kind == "read",
                                    argument.realization.as_deref(),
                                    family,
                                    ranked.contains(&Value::Address(record.address.clone())),
                                )
                                .is_some())
                    {
                        return _compiled_fail("COMPILED_AGGREGATE_ARGUMENT");
                    }
                    _ordered_value_type(
                        records,
                        record,
                        semantic_aggregate_result_value_type(
                            if function == "count_distinct_tuple" {
                                "count_distinct"
                            } else {
                                function
                            },
                            argument.as_ref().map(|argument| &*argument.value_type),
                        ),
                    )?
                };
                typed = match result {
                    Some(result) if *result == *_declared(get("logical")?)? => result,
                    _ => return _compiled_fail("COMPILED_AGGREGATE_TYPE"),
                };
                realized = if physical_required {
                    let retained = (
                        typed.resolved_type.name.clone(),
                        port.nullability(typed.nullability),
                    );
                    match port.result_realization(
                        family,
                        function,
                        argument
                            .as_ref()
                            .and_then(|argument| argument.realization.as_deref()),
                        (delimiter.as_ref().filter(|_| function == "quantile"))
                            .and_then(|fraction| fraction.realization.as_deref()),
                        &retained,
                    ) {
                        (Some(realized), None) => Some(realized),
                        _ => return _compiled_fail("COMPILED_AGGREGATE_DOMAIN"),
                    }
                } else {
                    None
                };
            } else if kind == "join_value"
                || kind == "port"
                    && get("owner")?.kind()? == "join"
                    && get("source")?.kind()? == "port"
            {
                let join = _compiled_at_value(records, get("owner")?)?;
                let join_kind = _compiled_str(join.get("kind")?)?;
                let (incoming, r#use, input_port) = if kind == "join_value" {
                    let read = _compiled_at_value(records, get("input")?)?;
                    let incoming = Arc::clone(_fact(&facts, &read.address)?);
                    (
                        incoming,
                        _compiled_at_value(records, read.get("use")?)?,
                        read.get("port")?.clone(),
                    )
                } else {
                    let uses = _compiled_tuple(join.get("inputs")?)?
                        .iter()
                        .map(|address| _compiled_at_value(records, address))
                        .collect::<_Compiled<Vec<_>>>()?;
                    let taken = if join_kind == "semi" || join_kind == "anti" {
                        uses.len().min(1)
                    } else {
                        uses.len()
                    };
                    let mut pairs = Vec::new();
                    for r#use in &uses[..taken] {
                        for item in _compiled_tuple(r#use.get("ports")?)? {
                            pairs.push((*r#use, item));
                        }
                    }
                    let (r#use, input_port) = match get("ordinal")? {
                        Value::Int(ordinal)
                            if (0..pairs.len() as i64).contains(ordinal)
                                && pairs[*ordinal as usize].1 == get("source")? =>
                        {
                            pairs[*ordinal as usize]
                        }
                        _ => return _compiled_fail("COMPILED_HIDDEN_JOIN_PORT"),
                    };
                    let incoming = Arc::clone(_fact(&facts, _compiled_address(input_port)?)?);
                    if incoming.nested.is_none() {
                        return _compiled_fail("COMPILED_HIDDEN_JOIN_PORT");
                    }
                    value = incoming.value.clone();
                    (incoming, r#use, input_port.clone())
                };
                let rejections = port.compiled_join_rejections(records, join)?;
                let rejected = input_port.address().is_some_and(|input_port| {
                    rejections.contains(&(r#use.address.clone(), input_port.clone()))
                });
                let ordinal = r#use.get("ordinal")?;
                let preserve =
                    *ordinal == Value::Int(0) && r#use.get("producer")?.kind()? == "join";
                introduction = if preserve {
                    incoming.introduction.clone()
                } else {
                    Some(Arc::new(r#use.address.clone()))
                };
                nulling = if preserve {
                    incoming.nulling.clone()
                } else {
                    Vec::new()
                };
                if join_kind == "full"
                    || join_kind == "left" && *ordinal == Value::Int(1)
                    || join_kind == "right" && *ordinal == Value::Int(0)
                {
                    nulling.push(Arc::new(join.address.clone()));
                }
                let join_kind_enum = pietto_ast::ast_nodes::AuthoredJoinKind::from_value(join_kind)
                    .ok_or(SchemaError::Python("ValueError"))?;
                let incoming_nullability = ProjectRowFieldNullability::ALL
                    .iter()
                    .copied()
                    .find(|item| item.value() == incoming.value_type.nullability.value())
                    .ok_or(SchemaError::Python("ValueError"))?;
                let resolved =
                    crate::_project::project_current_joins::resolved_join_field_nullability(
                        join_kind_enum,
                        incoming_nullability,
                        !nulling.is_empty(),
                        rejected,
                    );
                let nullable = EffectiveNullability::ALL
                    .iter()
                    .copied()
                    .find(|item| item.value() == resolved.value())
                    .ok_or(SchemaError::Python("ValueError"))?;
                origin = incoming.origin.clone();
                type_parameters = incoming.parameters;
                typed = _retyped(&incoming.value_type.resolved_type, nullable);
                if incoming.nested.is_some() {
                    if !get("logical")?.is_pair("collection", nullable.value()) {
                        return _compiled_fail("COMPILED_JOIN_NULLABILITY");
                    }
                    nested = incoming.nested.clone();
                    realized = None;
                } else if *typed != *_declared(get("logical")?)? {
                    return _compiled_fail("COMPILED_JOIN_NULLABILITY");
                } else if physical_required {
                    realized = match port.resolved_port_realization(
                        &typed.resolved_type.name,
                        &port.nullability(nullable),
                        incoming.realization.as_deref(),
                        true,
                        rejected,
                    ) {
                        (Some(realized), None) => Some(realized),
                        _ => return _compiled_fail("COMPILED_JOIN_DOMAIN"),
                    };
                } else {
                    realized = None;
                }
            } else if kind == "set_value" {
                use pietto_ast::ast_nodes::{SetOperationKind, SetOperationQuantifier};
                let operation = _compiled_at_value(records, get("owner")?)?;
                let inputs = (0..operands.len())
                    .map(operand_fact)
                    .collect::<_Compiled<Vec<_>>>()?;
                let Some((common, parameters)) = _set_parameters(&inputs) else {
                    return _compiled_fail("COMPILED_SET_TYPE");
                };
                type_parameters = parameters;
                let set_kind = SetOperationKind::from_value(_compiled_str(operation.get("kind")?)?)
                    .ok_or(SchemaError::Python("ValueError"))?;
                let quantifier = SetOperationQuantifier::from_value(_compiled_str(
                    operation.get("quantifier")?,
                )?)
                .ok_or(SchemaError::Python("ValueError"))?;
                let states = inputs
                    .iter()
                    .map(|item| {
                        ProjectRowFieldNullability::ALL
                            .iter()
                            .copied()
                            .find(|state| state.value() == item.value_type.nullability.value())
                            .ok_or(SchemaError::Python("ValueError"))
                    })
                    .collect::<_Compiled<Vec<_>>>()?;
                let nullable = crate::_project::project_set_operations::resolved_set_nullability(
                    set_kind, &states,
                );
                let nullable = EffectiveNullability::ALL
                    .iter()
                    .copied()
                    .find(|item| item.value() == nullable.value())
                    .ok_or(SchemaError::Python("ValueError"))?;
                typed = _retyped(&common, nullable);
                if *typed != *_declared(get("logical")?)? {
                    return _compiled_fail("COMPILED_SET_NULLABILITY");
                }
                let reasons: Vec<_> = inputs
                    .iter()
                    .map(|item| {
                        crate::_project::project_row_equivalence::resolved_builtin_equivalence_reason(
                            &item.value_type.resolved_type.name,
                        )
                    })
                    .collect();
                realized = if physical_required {
                    match port.resolved_column_realization(
                        set_kind,
                        quantifier,
                        &port.nullability(typed.nullability),
                        &inputs
                            .iter()
                            .map(|item| item.realization.clone())
                            .collect::<Vec<_>>(),
                        &reasons,
                    ) {
                        (Some(realized), None) => Some(realized),
                        _ => return _compiled_fail("COMPILED_SET_DOMAIN"),
                    }
                } else {
                    None
                };
            } else if kind == "window_value" {
                origin = "window".to_owned();
                let function = _compiled_str(get("function")?)?;
                let arguments = get("arguments")?;
                let r#static = port.resolved_arguments(function, arguments, records, family)?;
                let mut value_reads = Vec::new();
                for argument in _compiled_tuple(arguments)? {
                    if let [role, read] = _compiled_tuple(argument)?
                        && _is_str(role, "value")
                    {
                        value_reads.push(read);
                    }
                }
                for read in &value_reads {
                    if _reads_a_let_value(records, _compiled_address(read)?)? {
                        // A window's value is a field (an alias `let:` reads as one).
                        return _compiled_fail("COMPILED_WINDOW_ARGUMENT");
                    }
                }
                let argument = match value_reads.first() {
                    Some(read) => Some(Arc::clone(_fact(&facts, _compiled_address(read)?)?)),
                    None => None,
                };
                typed = port.resolved_result_type(
                    function,
                    argument.as_ref().map(|argument| &*argument.value_type),
                    &r#static,
                )?;
                type_parameters = _window_digits(function, argument.as_ref());
                if *typed != *_declared(get("logical")?)? {
                    return _compiled_fail("COMPILED_WINDOW_TYPE");
                }
                let retained = (
                    typed.resolved_type.name.clone(),
                    port.nullability(typed.nullability),
                );
                realized = if !physical_required {
                    None
                } else {
                    let result = match &argument {
                        Some(argument)
                            if !port.window_aggregate_functions().contains(&function) =>
                        {
                            let default = _window_default(
                                port,
                                &r#static,
                                &typed.resolved_type.name,
                                family,
                                _default_parameter(records, arguments)?
                                    .and_then(|parameter| bound.as_ref()?.get(parameter)),
                            )?;
                            // A parameter value is its carrier anchor: MySQL reads a SIGNED
                            // anchor like a literal's.
                            let argument_origin = if value_reads[0].kind()? == "parameter_read" {
                                let physical = port
                                    .physical(family, &argument.value_type.resolved_type.name)
                                    .ok_or(SchemaError::Python("KeyError"))?;
                                if physical == "my_signed_int" {
                                    "literal"
                                } else {
                                    "unsupported"
                                }
                            } else {
                                match argument.origin.as_str() {
                                    // The relation read computes it (a held parameter too).
                                    "unsupported" | "parameter" => "computed",
                                    origin => origin,
                                }
                            };
                            port.resolved_value_result(
                                family,
                                _realization_of(argument)?,
                                argument_origin,
                                default.as_deref(),
                                &retained,
                            )
                        }
                        _ => {
                            // An aggregate over a window keeps R13's argument law.
                            match port.aggregate_argument_problem(
                                family,
                                function,
                                argument.as_ref(),
                            ) {
                                Some(problem) => (None, Some(problem)),
                                None => port.project_sql_emission_windows_result_realization(
                                    family,
                                    function,
                                    argument.as_ref(),
                                    &retained,
                                ),
                            }
                        }
                    };
                    match result {
                        (Some(realized), None) => Some(realized),
                        _ => return _compiled_fail("COMPILED_WINDOW_DOMAIN"),
                    }
                };
            } else if kind == "operation"
                && get("operator")?.is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)
            {
                // A nested value: no scalar realization, so every scalar reader of it fails
                // closed (Phase71 S09).
                if !get("logical")?.is_pair("collection", "non_null") {
                    return _compiled_fail("COMPILED_COLLECT_LOGICAL");
                }
                origin = "collect".to_owned();
                operator = Some((COLLECT_OPERATOR.0.to_owned(), COLLECT_OPERATOR.1.to_owned()));
                let children = (0..operands.len())
                    .map(|position| operand_fact(position).map(Arc::clone))
                    .collect::<_Compiled<Vec<_>>>()?;
                nested = Some(_compiled_nested_type(
                    records,
                    &Value::Address(record.address.clone()),
                    &children,
                )?);
                typed = compiled_nested_value();
                realized = None;
            } else if kind == "operation"
                && match get("operator")? {
                    Value::Tuple(items) => _is_str(
                        items.first().ok_or(SchemaError::Python("IndexError"))?,
                        "list",
                    ),
                    Value::Str(_) => false,
                    _ => return Err(SchemaError::Python("TypeError")),
                }
            {
                // A list operation (S06) over its row's collected field: `len` and `sum` an Int,
                // `any` a Bool, NULL exactly when the container may be missing; a sum adds Int
                // elements and the tests are Bool.
                let pair = _compiled_tuple(get("operator")?)?;
                let token = match pair.get(1).ok_or(SchemaError::Python("IndexError"))? {
                    Value::Str(token) => token.as_str(),
                    _ => "",
                };
                let read = operand_fact(0)?;
                if read.nested.is_none() || !["len", "sum", "any"].contains(&token) {
                    return _compiled_fail("COMPILED_LIST_READ");
                }
                let parts = (1..operands.len())
                    .map(|position| {
                        operand_fact(position)
                            .map(|fact| fact.value_type.resolved_type.name.clone())
                    })
                    .collect::<_Compiled<Vec<_>>>()?;
                let wanted: &[&str] = match token {
                    "len" => &[],
                    "any" => &["Bool"],
                    _ if parts.len() == 1 => &["Int"],
                    _ => &["Int", "Bool"],
                };
                if parts != wanted {
                    return _compiled_fail("COMPILED_OPERATOR_TYPE");
                }
                origin = "list".to_owned();
                operator = Some(("list".to_owned(), token.to_owned()));
                let container = read.value_type.nullability;
                typed = _value_type(
                    if token == "any" { "Bool" } else { "Int" },
                    TypeKind::Builtin,
                    container,
                );
                if *typed != *_declared(get("logical")?)? {
                    return _compiled_fail("COMPILED_OPERATOR_TYPE");
                }
                let nullable = port.nullability(container);
                realized = if token == "any" {
                    Some(port._bool(family, &nullable))
                } else {
                    let storage: crate::ports::RealizationDict = [(
                        "kind".to_owned(),
                        pyvalue::json::Value::Str(pyvalue::PyStr::from("pg_int8")),
                    )]
                    .into_iter()
                    .collect();
                    let (low, high) = port.signed64();
                    port._checked_int(
                        Some(&storage),
                        if token == "len" { 0 } else { low },
                        high,
                        nullable,
                    )
                };
                if family != "postgres" || realized.is_none() {
                    return _compiled_fail("COMPILED_LIST_DOMAIN");
                }
            } else if kind == "port" || kind == "read" {
                let first = Arc::clone(operand_fact(0)?);
                origin = first.origin.clone();
                value = first.value.clone();
                type_parameters = first.parameters;
                introduction = first.introduction.clone();
                nulling = first.nulling.clone();
                if kind == "port" && get("owner")?.kind()? == "aggregate" {
                    origin = "aggregate".to_owned();
                }
                let mut read_type = Arc::clone(&first.value_type);
                realized = first.realization.clone();
                if kind == "port" && _shows_key(records, record)? {
                    realized = realized.map(|key| port.binary_realization(&key));
                }
                if kind == "port" && _totals_key(records, record)? {
                    value = PyValue::None;
                    (read_type, realized) = _or_none(&read_type, realized);
                }
                nested = first.nested.clone();
                if kind == "port"
                    && if nested.is_some() {
                        !get("logical")?.is_pair("collection", read_type.nullability.value())
                    } else {
                        *_declared(get("logical")?)? != *read_type
                    }
                {
                    return _compiled_fail("COMPILED_PORT_TYPE");
                }
                if kind == "read" && _is_str(get("role")?, "capture") {
                    (read_type, realized) = _captured(records, &r, read_type, realized)?;
                }
                typed = read_type;
            } else {
                let [role, token] = get("operator")?.tuple().unwrap_or_default() else {
                    return _compiled_fail("COMPILED_OPERATOR");
                };
                operator = Some((
                    if let Value::Str(role) = role {
                        role.clone()
                    } else {
                        String::new()
                    },
                    if let Value::Str(token) = token {
                        token.clone()
                    } else {
                        String::new()
                    },
                ));
                let (role, token) = operator
                    .as_ref()
                    .map(|(role, token)| (role.as_str(), token.as_str()))
                    .unwrap_or_default();
                let input_facts = (0..operands.len())
                    .map(|position| operand_fact(position).map(Arc::clone))
                    .collect::<_Compiled<Vec<_>>>()?;
                let civil = civil_literals(role, token, &input_facts.iter().collect::<Vec<_>>());
                let arguments: Vec<_> = (input_facts.iter().zip(&civil))
                    .map(|(fact, civil)| match civil {
                        Some(tag) => _civil_type(tag, fact.value_type.nullability),
                        None => Arc::clone(&fact.value_type),
                    })
                    .collect();
                let comparison =
                    |left: &pietto_semantic::semantic::model::ValueType,
                     right: &pietto_semantic::semantic::model::ValueType| {
                        _comparison_value_type(left, right)
                    };
                let mut error: Option<String> = None;
                let bool_type = |nullability| _value_type("Bool", TypeKind::Builtin, nullability);
                let n = arguments.len();
                let result: Arc<pietto_semantic::semantic::model::ValueType>;
                if (role == "unary" || role == "not")
                    && ["+", "-", "not"].contains(&token)
                    && n == 1
                {
                    let (unary, problem) = resolved_unary_value_type(token, &arguments[0]);
                    (result, error) = (unary, problem.map(str::to_owned));
                    origin = input_facts[0].origin.clone();
                    if origin != "literal" {
                        origin = "unsupported".to_owned();
                    }
                } else if role == "binary"
                    && ["+", "-", "*", "/", "%", "and", "or"].contains(&token)
                    && n == 2
                {
                    let nonzero = _written_nonzero(records, record, token, &operands[1])?;
                    let (binary, problem) = resolved_binary_value_type(
                        token,
                        &arguments[0],
                        &arguments[1],
                        true,
                        nonzero,
                    );
                    error = problem;
                    let kinds: Vec<&str> =
                        operands.iter().map(|child| child.kind.as_str()).collect();
                    result = _null_arithmetic_type(token, &binary, &kinds);
                } else if role == "comparison"
                    && ["==", "!=", "<", "<=", ">", ">=", "like", "not like"].contains(&token)
                    && n == 2
                {
                    let (compared, problem) = if token == "like" || token == "not like" {
                        resolved_like_value_type(&arguments[0], &arguments[1])
                    } else {
                        comparison(&arguments[0], &arguments[1])
                    };
                    (result, error) = (compared, problem.map(str::to_owned));
                } else if role == "null_test"
                    && (token == "is_null" || token == "is_not_null")
                    && n == 1
                {
                    result = bool_type(EffectiveNullability::NonNull);
                } else if role == "between" && n == 3 {
                    error = arguments[1..]
                        .iter()
                        .map(|bound| comparison(&arguments[0], bound).1)
                        .find_map(|problem| problem.map(str::to_owned));
                    result = bool_type(_widest(arguments.iter().map(|item| item.nullability))?);
                } else if role == "conditional" && n == 3 {
                    let branches = [arguments[0].clone(), arguments[2].clone()];
                    let common = _common_type(&branches);
                    if arguments[1].resolved_type.name != "Bool" || common.is_none() {
                        error = Some("conditional operands".to_owned());
                    }
                    result = _retyped(
                        common.unwrap_or(&branches[0].resolved_type),
                        _widest([branches[0].nullability, branches[1].nullability])?,
                    );
                } else if role == "membership" && n > 0 {
                    if _common_type(&arguments).is_none() {
                        error = Some("membership operands".to_owned());
                    }
                    result = bool_type(if n == 1 {
                        EffectiveNullability::NonNull
                    } else {
                        _widest(arguments.iter().map(|item| item.nullability))?
                    });
                } else if role == "exists"
                    && token == "exists"
                    && (n == 0 || n == 1 && arguments[0].resolved_type.name == "Bool")
                {
                    // An existence read of one whole producer block is never NULL.
                    result = bool_type(EffectiveNullability::NonNull);
                } else if role == "scalar" && token == "scalar" && n == 1 {
                    // A scalar read is its column's type; no row reads NULL.
                    result = _retyped(&arguments[0].resolved_type, EffectiveNullability::Nullable);
                } else if role == "relation_membership"
                    && (token == "in" || token == "not_in")
                    && n == 1
                {
                    // Three-valued membership in a whole producer block's one column is
                    // conservatively nullable.
                    result = bool_type(EffectiveNullability::Nullable);
                } else if role == "cast"
                    && n == 1
                    && let Some(conversion) = Conversion::read(token)
                {
                    if arguments[0].resolved_type.name != conversion.source {
                        error = Some("cast operand".to_owned());
                    }
                    result = _value_type(
                        conversion.target,
                        TypeKind::Builtin,
                        arguments[0].nullability,
                    );
                } else if role == "scalar_call" {
                    (result, error) = _scalar_call_type(token, &arguments)?;
                } else {
                    return _compiled_fail("COMPILED_OPERATOR");
                }
                if error.is_some() || *result != *_declared(get("logical")?)? {
                    return _compiled_fail("COMPILED_OPERATOR_TYPE");
                }
                typed = result;
                if role == "unary"
                    && let Some(signed) = _signed(&input_facts[0].value, token)
                {
                    value = signed;
                }
                realized = if !physical_required {
                    None
                } else {
                    let beside: Vec<_> = input_facts.iter().collect();
                    let inputs = (input_facts.iter().zip(&civil))
                        .map(|(item, civil)| match civil {
                            Some(tag) => _civil_realization(port, family, tag, item, &beside),
                            None => item.require_realization(),
                        })
                        .collect::<_Compiled<Vec<_>>>()?;
                    let nullable = port.nullability(typed.nullability);
                    let tag = typed.resolved_type.name.as_str();
                    let static_values = _static_values(records, &operands, &input_facts, token)?;
                    let resolved: crate::ports::RowResolved = if role == "scalar_call" {
                        if token == "round" && tag == "Decimal" {
                            let fraction = compiled_fraction(records, &operands[0], |address| {
                                facts.get(address)
                            })?;
                            let arguments = &static_values[1..];
                            port.resolved_decimal_rounding(family, &nullable, &fraction, arguments)
                        } else {
                            port.resolved_scalar_call_realization(
                                family,
                                token,
                                tag,
                                &nullable,
                                &inputs,
                                Some(static_values.as_slice()),
                                compiled_repeatable_operands(records, token, tag, &operands)?,
                                mysql_checked.contains(&*r),
                            )
                        }
                    } else if role == "conditional" {
                        port.resolved_conditional_realization(
                            family,
                            tag,
                            &nullable,
                            &inputs,
                            &static_values,
                        )
                    } else if role == "membership" {
                        port.resolved_membership_realization(family, tag, &nullable, &inputs)
                    } else if role == "cast" {
                        port.resolved_cast_realization(
                            family,
                            tag,
                            Conversion::read(token).and_then(|conversion| conversion.decimal),
                            &nullable,
                            &inputs[0],
                            _operand_origin(port, family, records, &operands[0], &input_facts[0])?,
                        )
                    } else if role == "between" {
                        port.resolved_between_realization(family, tag, &nullable, &inputs)
                    } else if (role == "unary" || role == "not") && token == "not" {
                        Ok(port._bool(family, &nullable))
                    } else if role == "binary" {
                        let origins = (operands.iter().zip(&input_facts))
                            .map(|(operand, item)| {
                                _operand_origin(port, family, records, operand, item)
                                    .map(|origin| origin.map(str::to_owned))
                            })
                            .collect::<_Compiled<Vec<_>>>()?;
                        let mut floats = Vec::new();
                        for (child, item) in operands.iter().zip(&input_facts) {
                            match item.value {
                                _ if !_compiled_written_literal(records, child)? => break,
                                PyValue::Float(number) if number.is_finite() => floats.push(number),
                                _ => break,
                            }
                        }
                        let float_values = (floats.len() == 2).then(|| (floats[0], floats[1]));
                        port.resolved_binary_realization(
                            family,
                            token,
                            tag,
                            &nullable,
                            &inputs[0],
                            &inputs[1],
                            input_facts.iter().all(|item| item.origin == "field"),
                            Some(origins.as_slice()),
                            float_values.as_ref(),
                            mysql_checked.contains(&*r),
                            mysql_remainders.contains(&*r),
                        )
                    } else if role == "comparison" {
                        if token == "like" || token == "not like" {
                            port.resolved_like_realization(
                                family, tag, &nullable, &inputs[0], &inputs[1],
                            )
                        } else {
                            port.resolved_comparison_realization(
                                family,
                                tag,
                                &nullable,
                                &inputs[0],
                                &inputs[1],
                                Some(token),
                            )
                        }
                    } else if role == "null_test" || role == "exists" {
                        Ok(port._bool(family, &crate::py::BoolOrStr::Bool(false)))
                    } else if role == "scalar" {
                        Ok(port.scalar_read_realization(&inputs[0]))
                    } else if role == "relation_membership" {
                        Ok(port._bool(family, &nullable))
                    } else if let Some(signed) = _signed(&input_facts[0].value, token) {
                        value = signed;
                        let digits = port._decimal_parameters(family, &inputs[0]);
                        let described = port.literal_representation(tag, &value, family, digits)?;
                        let proven = _literal_range(tag, &arguments[0], &value);
                        let signed = Arc::new(_described_realization(tag, &described, proven)?);
                        Ok(signed.varying(&inputs))
                    } else if tag == "Decimal" && matches!(family, "postgres" | "mysql") {
                        let inner = &inputs[0];
                        if port._decimal_parameters(family, inner).is_none() {
                            return _compiled_fail("COMPILED_UNARY_DOMAIN");
                        }
                        Ok(Arc::new(Realization::new(
                            "Decimal",
                            inner.storage.clone(),
                            nullable.clone(),
                            inner.domain.clone(),
                            None,
                        )))
                    } else if tag == "Float" {
                        port.float_sign(family, &inputs[0], &nullable)
                            .ok_or(("", ""))
                    } else if tag == "Duration" {
                        port.duration_sign(token, &inputs[0], &nullable)
                    } else {
                        let inner = &inputs[0];
                        let Some((low, high)) =
                            port.proven_int_bounds(inner).filter(|_| tag == "Int")
                        else {
                            return _compiled_fail("COMPILED_UNARY_DOMAIN");
                        };
                        let (low, high) = if token == "-" {
                            (-i128::from(high), -i128::from(low))
                        } else {
                            (i128::from(low), i128::from(high))
                        };
                        port._unary_int(
                            family,
                            inner,
                            low,
                            high,
                            &nullable,
                            mysql_checked.contains(&*r),
                        )
                        .ok_or(("", ""))
                    };
                    let written = texts.and_then(|texts| texts.get(&*r));
                    let realized = match (resolved, written) {
                        (Ok(text), Some(written)) => port.cast_text(&text, *written),
                        (resolved, _) => resolved.ok(),
                    };
                    let Some(realized) = realized else {
                        return _compiled_fail("COMPILED_PHYSICAL_DOMAIN");
                    };
                    Some(realized)
                };
            }
            if !physical_required {
                realized = None;
            }
            facts.insert(
                (*r).clone(),
                Arc::new(CompiledScalarFact {
                    root: Arc::clone(root),
                    address: Arc::clone(&r),
                    value_type: typed,
                    value,
                    operator,
                    operands,
                    realization: realized,
                    origin,
                    parameters: type_parameters,
                    introduction,
                    nulling,
                    nested,
                }),
            );
        }
    }
    let scalar_count = records
        .keys()
        .filter(|address| _SCALAR_KINDS.contains(&address.kind.as_str()))
        .count();
    if facts.len() != scalar_count {
        return _compiled_fail("COMPILED_NULL_CONTEXT");
    }
    for record in records.values() {
        if record.address.kind != "expression_block_use" {
            continue;
        }
        let operation = _compiled_at_value(records, record.get("operation")?)?;
        let role = _compiled_tuple(operation.get("operator")?)?
            .first()
            .ok_or(SchemaError::Python("IndexError"))?;
        if !_is_str(role, "relation_membership") {
            continue;
        }
        // A membership read pairs its left value with its producer's one column under the
        // literal-list type and carrier rules of emission.
        let mut columns = Vec::new();
        for r in records.with("port", "owner", record.get("producer")?)? {
            columns.push(r.get("source")?);
        }
        let left_address = _compiled_tuple(operation.get("operands")?)?
            .first()
            .ok_or(SchemaError::Python("IndexError"))?;
        let left = _fact(&facts, _compiled_address(left_address)?)?;
        let [column] = columns[..] else {
            return _compiled_fail("COMPILED_OPERATOR_TYPE");
        };
        let column = _fact(&facts, _compiled_address(column)?)?;
        if left.value_type.resolved_type != column.value_type.resolved_type {
            return _compiled_fail("COMPILED_OPERATOR_TYPE");
        }
        if executable.contains(&operation.address) {
            let resolved = port.resolved_membership_realization(
                family,
                "Bool",
                &crate::py::BoolOrStr::Bool(true),
                &[left.require_realization()?, column.require_realization()?],
            );
            if resolved.is_err() {
                return _compiled_fail("COMPILED_PHYSICAL_DOMAIN");
            }
        }
    }
    let mut retention = Vec::new();
    for (address, record) in records {
        if address.kind == "row" && !record.get("predicate")?.is_none() {
            retention.push((
                Arc::clone(address),
                crate::_project::project_joined_row_filter::_SQL_ROW_RETENTION_EFFECTS.clone(),
            ));
        }
    }
    let declarations = crate::_project::module_attribution::compiled_declarations(root)?;
    let single_match_requests =
        crate::_project::project_single_match::compiled_requests(root, &declarations)?;
    if !unique_reads {
        return _compiled_fail("COMPILED_PHYSICAL_DOMAIN");
    }
    if family == "mysql" && texts.is_none() {
        let cast = |fact: &CompiledScalarFact| {
            let (role, token) = fact.operator.as_ref()?;
            (role == "scalar_call" && matches!(token.as_str(), "concat" | "replace"))
                .then(|| port.written_most(fact.realization.as_ref()?))?
        };
        root.texts.get_or_init(|| {
            (facts.iter())
                .filter_map(|(address, fact)| Some((address.clone(), cast(fact)?)))
                .collect()
        });
    }
    Ok(Arc::new(CompiledCompletedSemanticResult {
        root: Arc::clone(root),
        values: values.to_vec(),
        declarations,
        facts: records
            .keys()
            .filter_map(|address| facts.get(&**address).cloned())
            .collect(),
        retention,
        single_match_requests,
        parameters: parameters.map(<[PyValue]>::to_vec),
    }))
}
