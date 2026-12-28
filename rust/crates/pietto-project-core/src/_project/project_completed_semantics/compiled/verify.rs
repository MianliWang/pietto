//! Check compiled facts against their records independently of the derivation pass.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _Compiled, _SCALAR_KINDS, _canonical, _captured, _civil_realization, _civil_type, _common_type,
    _comparison_value_type, _compiled_address, _compiled_at, _compiled_at_value, _compiled_fail,
    _compiled_nested_type, _compiled_str, _compiled_tuple, _compiled_written_literal,
    _decimal_pair, _default_parameter, _described_realization, _field_operands, _forwards_digits,
    _int64, _is_str, _json_loads, _literal_digits, _literal_range, _literal_type, _logical,
    _null_arithmetic_type, _null_parents, _null_reason, _operand_origin, _or_none,
    _ordered_value_type, _raised, _ranked_values, _reads_a_let_value, _realization_json,
    _realization_of, _retyped, _scalar_call_type, _scalar_value, _set_parameters, _shows_key,
    _signed, _signed64_reads, _slot_digits, _source_argument, _source_value, _static_values,
    _str_dict, _totals_key, _truthy, _unread_nulls, _value_dependencies, _value_type, _widest,
    _window_default, _window_digits, _written_nonzero, _written_texts, Address, Arc,
    CompiledCompletedSemanticResult, CompiledScalarFact, Conversion, IndexMap, Record, SchemaError,
    Value, aggregate_function, civil_literals, compiled_collected_ports, compiled_fraction,
    compiled_nested_value, compiled_repeatable_operands, is_described,
    mysql_unique_expression_sites, null_bound_type, null_siblings, single_input_values,
};

/// py: `_project/project_completed_semantics.py:4991`. Independently inspect derived facts;
/// never invoke their constructor. The error is a `CompiledError` category or a Python exception
/// class (qbir's compiled IR verification calls it). Python's exact-type checks (`SEMANTIC_ROOT`,
/// the tuple and fact types) are the Rust types.
pub fn verify_compiled_semantics(
    port: &dyn crate::ports::CompletionPort,
    value: &Arc<CompiledCompletedSemanticResult>,
) -> Result<(), SchemaError> {
    #[cfg(feature = "forge-hooks")]
    let _caller = crate::_project::forge_hooks::frame(
        "project_completed_semantics.verify_compiled_semantics",
    );
    use crate::_project::model::ProjectRowFieldNullability;
    use crate::_project::project_single_match::{ProjectSingleMatchScope, ProjectSingleMatchUnit};
    use crate::ports::{PyValue, Realization};
    use crate::py::BoolOrStr;
    use pietto_project_base::_project::project_compiled_schema::{
        COLLECT_OPERATOR, scalar_read_port, selected_records,
    };
    use pietto_project_base::moved::_project::project_compiled_verification::need;
    use pietto_semantic::semantic::expressions::{
        resolved_binary_value_type, resolved_like_value_type, resolved_unary_value_type,
    };
    use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};
    use std::collections::{HashMap, HashSet};

    let root = &value.root;
    root.verify()?;
    let records = &root.records;
    let query = _compiled_at(records, &root.description.query)?;
    let executable = selected_records(records, query)?;

    let declarations: Vec<&Arc<Record>> = records
        .values()
        .filter(|r| r.address.kind == "declaration")
        .collect();
    need(
        value.declarations.len() == declarations.len(),
        "SEMANTIC_DECLARATIONS",
    )?;
    let mut owners = HashMap::new();
    for (declaration, record) in value.declarations.iter().zip(&declarations) {
        let expected = [
            Value::Path(declaration.module_path.clone()),
            Value::Int(declaration.module_position),
            Value::Int(declaration.declaration_position),
            Value::Str(declaration.namespace.clone()),
            Value::Str(declaration.kind.clone()),
            Value::Str(declaration.name.clone()),
            declaration.let_position.map_or(Value::None, Value::Int),
        ];
        need(
            Arc::ptr_eq(&declaration.root, root)
                && *declaration.address == record.address
                && record.values[..] == expected[..],
            "SEMANTIC_DECLARATION",
        )?;
        owners.insert(&record.address, declaration);
    }
    let expected_requests = _compiled_tuple(query.get("requests")?)?;
    need(
        value.single_match_requests.len() == expected_requests.len(),
        "SEMANTIC_REQUEST_INVENTORY",
    )?;
    let mut request_objects: HashMap<&Address, &Arc<_>> = HashMap::new();
    for (request, address) in value.single_match_requests.iter().zip(expected_requests) {
        let record = _compiled_at_value(records, address)?;
        let address = _compiled_address(address)?;
        let same = 'same: {
            if !(Arc::ptr_eq(&request.root, root) && request.address == *address) {
                break 'same false;
            }
            let owner = record
                .get("owner")?
                .address()
                .and_then(|owner| owners.get(owner))
                .ok_or(SchemaError::Python("KeyError"))?;
            if !Arc::ptr_eq(&request.owner, owner)
                || !Arc::ptr_eq(
                    &request.r#use,
                    _compiled_at_value(records, record.get("use")?)?,
                )
            {
                break 'same false;
            }
            let scope = record.get("scope")?;
            let scope = ProjectSingleMatchScope::ALL
                .iter()
                .copied()
                .find(|item| _is_str(scope, item.value()))
                .ok_or(SchemaError::Python("ValueError"))?;
            if request.scope != scope {
                break 'same false;
            }
            let unit = record.get("unit")?;
            let unit = ProjectSingleMatchUnit::ALL
                .iter()
                .copied()
                .find(|item| _is_str(unit, item.value()))
                .ok_or(SchemaError::Python("ValueError"))?;
            if request.unit != unit {
                break 'same false;
            }
            let path = match record.get("path")? {
                Value::None => None,
                path => Some(_compiled_at_value(records, path)?),
            };
            (match (&request.path, path) {
                (None, None) => true,
                (Some(ours), Some(theirs)) => Arc::ptr_eq(ours, theirs),
                _ => false,
            }) && request.hop.as_ref().unwrap_or(&Value::None) == record.get("hop")?
                && request.input_pairs == *record.get("pairs")?
        };
        need(same, "SEMANTIC_REQUEST")?;
        need(
            request_objects
                .get(address)
                .is_none_or(|known| Arc::ptr_eq(known, request)),
            "SEMANTIC_REQUEST_ALIAS",
        )?;
        request_objects.insert(address, request);
    }
    // shortcut: a non-str family (the description check admits none) reads as "".
    let family = match _compiled_at(records, &Address::new("target", 0))?.get("family")? {
        Value::Str(family) => family.as_str(),
        _ => "",
    };
    let (unique_operations, unique_reads) = mysql_unique_expression_sites(family, records)?;
    need(family != "mysql" || unique_operations, "SEMANTIC_DOMAIN")?;
    let ranked = _ranked_values(port, records, query, family)?;
    let single_inputs = single_input_values(records)?;
    let (mysql_checked, mysql_remainders) = if family == "mysql" {
        port.mysql_compiled_cells(records, query)?
    } else {
        Default::default()
    };
    let slots: Vec<&Arc<Record>> = records
        .values()
        .filter(|r| r.address.kind == "slot")
        .collect();
    need(slots.len() == value.values.len(), "SEMANTIC_BINDING")?;
    let mut replacements: HashMap<Value, PyValue> = HashMap::new();
    for (slot, scalar) in slots.iter().zip(&value.values) {
        let valid = match slot.get("tag")? {
            Value::Str(tag) => port.value_valid(tag, scalar, family),
            _ => false,
        };
        need(valid, "SEMANTIC_BINDING")?;
        replacements.insert(slot.get("literal")?.clone(), scalar.clone());
    }
    let slot_digits = _slot_digits(records, &slots)?;
    let declared_parameters: Vec<&Arc<Record>> = records
        .values()
        .filter(|r| r.address.kind == "parameter")
        .collect();
    let parameters_valid = match &value.parameters {
        None => true,
        Some(parameters) if parameters.len() != declared_parameters.len() => false,
        Some(parameters) => 'valid: {
            for (r, v) in declared_parameters.iter().zip(parameters) {
                let valid = if matches!(v, PyValue::None) {
                    _truthy(r.get("nullable")?)
                } else {
                    match r.get("tag")? {
                        Value::Str(tag) => port.value_valid(tag, v, family),
                        _ => false,
                    }
                };
                if !valid {
                    break 'valid false;
                }
            }
            true
        }
    };
    need(parameters_valid, "SEMANTIC_BINDING")?;
    let parameters = value.parameters.as_deref();
    let texts = _written_texts(port, root, family, &slots, &value.values, parameters)?;
    let bound_parameters: Option<HashMap<&Address, &PyValue>> =
        value.parameters.as_ref().map(|parameters| {
            declared_parameters
                .iter()
                .map(|r| &r.address)
                .zip(parameters)
                .collect()
        });
    // A window count parameter, against the emission verifier's own interval.
    let mut count_roles: HashMap<Address, String> = HashMap::new();
    for r in records
        .values()
        .filter(|r| r.address.kind == "window_value")
    {
        for argument in _compiled_tuple(r.get("arguments")?)? {
            let [role, address] = _compiled_tuple(argument)? else {
                return Err(SchemaError::Python("ValueError"));
            };
            if let Value::Str(role) = role
                && port.count_lower().iter().any(|(item, _)| item == role)
                && address.kind()? == "parameter_read"
            {
                count_roles.insert(_compiled_address(address)?.clone(), role.clone());
            }
        }
    }
    let signed64: HashSet<Address> = _signed64_reads(records)?.into_iter().collect();
    let null_parents = _null_parents(records)?;
    let unread_nulls = _unread_nulls(records, &null_parents)?;
    let expected_records: Vec<&Arc<Record>> = records
        .values()
        .filter(|r| _SCALAR_KINDS.contains(&r.address.kind.as_str()))
        .collect();
    need(
        value.facts.len() == expected_records.len(),
        "SEMANTIC_INVENTORY",
    )?;
    let mut by_address: IndexMap<Address, &Arc<CompiledScalarFact>> = IndexMap::new();
    for (fact, record) in value.facts.iter().zip(&expected_records) {
        need(
            Arc::ptr_eq(&fact.root, root)
                && *fact.address == record.address
                && !by_address.contains_key(&*fact.address),
            "SEMANTIC_FACT",
        )?;
        need(
            if executable.contains(&*fact.address) && fact.nested.is_none() {
                fact.realization.is_some()
            } else {
                fact.realization.is_none()
            },
            "SEMANTIC_FACT_TYPE",
        )?;
        by_address.insert(record.address.clone(), fact);
    }
    let fact_of = |value: &Value| -> _Compiled<&Arc<CompiledScalarFact>> {
        value
            .address()
            .and_then(|address| by_address.get(address))
            .copied()
            .ok_or(SchemaError::Python("KeyError"))
    };
    let mut checked: HashSet<Address> = HashSet::new();
    let mut active: HashSet<Address> = HashSet::new();
    for address in by_address.keys() {
        if address.kind == "null_literal" && !unread_nulls.contains(address) {
            continue;
        }
        let mut stack = vec![(address.clone(), false)];
        while let Some((current, returning)) = stack.pop() {
            if checked.contains(&current) {
                continue;
            }
            let record = _compiled_at(records, &current)?;
            let actual = *by_address
                .get(&current)
                .ok_or(SchemaError::Python("KeyError"))?;
            let kind = record.address.kind.as_str();
            let get = move |name: &str| record.get(name);
            let at_current = Value::Address(current.clone());
            let collect = kind == "operation"
                && get("operator")?.is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1);
            let raw_children =
                if kind == "operation" && get("operator")?.is_pair("scalar", "scalar") {
                    Some(
                        scalar_read_port(records, &at_current)?
                            .into_iter()
                            .map(Value::Address)
                            .collect(),
                    )
                } else if collect {
                    Some(
                        compiled_collected_ports(records, &at_current)?
                            .into_iter()
                            .map(Value::Address)
                            .collect(),
                    )
                } else {
                    _value_dependencies(records, record)?
                };
            let children: Option<Vec<Address>> = raw_children.and_then(|items| {
                items
                    .iter()
                    .map(|child| {
                        child
                            .address()
                            .filter(|child| by_address.contains_key(*child))
                            .cloned()
                    })
                    .collect()
            });
            let Some(children) = children else {
                return _compiled_fail("COMPILED_SEMANTIC_DEPENDENCY");
            };
            if !returning {
                need(!active.contains(&current), "SEMANTIC_CYCLE")?;
                active.insert(current.clone());
                stack.push((current, true));
                let mut ordered = children;
                ordered.sort_by_key(|child| child.kind == "null_literal");
                stack.extend(ordered.into_iter().rev().map(|child| (child, false)));
                continue;
            }
            active.remove(&current);
            let inputs: Vec<&Arc<CompiledScalarFact>> =
                children.iter().map(|child| by_address[child]).collect();
            let input = |position: usize| {
                inputs
                    .get(position)
                    .copied()
                    .ok_or(SchemaError::Python("IndexError"))
            };
            let mut expected_value = PyValue::None;
            let mut operator: Option<Value> = None;
            let physical_required = executable.contains(&current);
            let mut origin = String::from("unsupported");
            let mut type_parameters: Option<(i64, i64)> = None;
            let mut introduction: Option<Arc<Address>> = None;
            let mut nulling: Vec<Arc<Address>> = Vec::new();
            let mut nested = None;
            let typed: Arc<pietto_semantic::semantic::model::ValueType>;
            let mut realization: Option<Arc<Realization>>;
            let join_like = kind == "join_value"
                || kind == "port"
                    && get("owner")?.kind()? == "join"
                    && get("source")?.kind()? == "port";
            if kind == "field" {
                origin = "field".to_owned();
                type_parameters = _decimal_pair(get("decimal")?);
                let (name, nullability) = _logical(get("logical")?)?;
                typed = _civil_type(name, nullability);
                if let Some(child) = inputs.first() {
                    if *child.value_type != *typed
                        || child.nested.is_some()
                        || !_forwards_digits(port, family, child, type_parameters)
                    {
                        return Err(SchemaError::Python("ValueError"));
                    }
                    type_parameters = child.parameters;
                    realization = if physical_required {
                        child.realization.clone()
                    } else {
                        None
                    };
                    if physical_required {
                        let same = match &realization {
                            None => false,
                            Some(realization) => is_described(realization, get("physical")?)?,
                        };
                        if !same {
                            return Err(SchemaError::Python("ValueError"));
                        }
                    }
                } else if physical_required {
                    let expected = _json_loads(get("physical")?)?;
                    realization = _source_value(port, record, name, &expected)?;
                    if realization.is_none() {
                        return Err(SchemaError::Python("ValueError"));
                    }
                } else {
                    realization = None;
                }
            } else if kind == "literal" {
                origin = "literal".to_owned();
                let Value::Scalar(original) = get("value")? else {
                    return Err(SchemaError::Python("AttributeError"));
                };
                expected_value = replacements
                    .get(&at_current)
                    .cloned()
                    .unwrap_or_else(|| _scalar_value(original));
                typed = _literal_type(records, record, original, &expected_value)?;
                realization = if physical_required {
                    let tag = _compiled_str(get("tag")?)?;
                    let digits = _literal_digits(&slot_digits, &record.address, &typed);
                    let expected =
                        port.literal_representation(tag, &expected_value, family, digits)?;
                    let proven = _literal_range(tag, &typed, &expected_value);
                    Some(Arc::new(_described_realization(tag, &expected, proven)?))
                } else {
                    None
                };
            } else if kind == "parameter_read" {
                origin = "parameter".to_owned();
                let declaration = _compiled_at_value(records, get("parameter")?)?;
                need(
                    declaration.address.kind == "parameter",
                    "SEMANTIC_PARAMETER",
                )?;
                let tag = _compiled_str(declaration.get("tag")?)?;
                let nullable = _truthy(declaration.get("nullable")?);
                typed = _value_type(
                    tag,
                    TypeKind::Builtin,
                    if nullable {
                        EffectiveNullability::Nullable
                    } else {
                        EffectiveNullability::NonNull
                    },
                );
                if !physical_required {
                    realization = None;
                } else if let role = count_roles.get(&current)
                    && let signed64 = signed64.contains(&current)
                    && (signed64 || role.is_some())
                {
                    need(
                        tag == "Int" && *declaration.get("nullable")? == Value::Bool(false),
                        "SEMANTIC_WINDOW_COUNT",
                    )?;
                    let entry = |table: &[(&'static str, i64)], key: &str| {
                        table
                            .iter()
                            .find(|(item, _)| *item == key)
                            .map(|(_, bound)| *bound)
                            .ok_or(SchemaError::Python("KeyError"))
                    };
                    let (mut low, mut high) = match role {
                        Some(role) if !signed64 => (
                            entry(port.count_lower(), role)?,
                            entry(port.count_upper(), family)?,
                        ),
                        _ => (0, i64::MAX),
                    };
                    if let Some(bound) = &bound_parameters {
                        let bound_value = bound
                            .get(&declaration.address)
                            .ok_or(SchemaError::Python("KeyError"))?;
                        let Some(number) =
                            _int64(bound_value).filter(|number| (low..=high).contains(number))
                        else {
                            return _compiled_fail("COMPILED_SEMANTIC_WINDOW_COUNT");
                        };
                        (low, high) = (number, number);
                    }
                    let storage = port
                        .count_storage()
                        .iter()
                        .find(|(item, _)| *item == family)
                        .map(|(_, storage)| *storage)
                        .ok_or(SchemaError::Python("KeyError"))?;
                    let storage = match family {
                        "postgres" if signed64 => "pg_int8",
                        _ => storage,
                    };
                    realization = Some(Arc::new(Realization {
                        tag: "Int".to_owned(),
                        storage: _str_dict(&[("kind", storage)]),
                        nullable: BoolOrStr::Bool(false),
                        domain: _str_dict(&[
                            ("kind", "int_range"),
                            ("min", &low.to_string()),
                            ("max", &high.to_string()),
                        ]),
                        proven_int_range: Some((low, high)),
                        binding: bound_parameters.is_none(),
                        varies: false,
                        absent: false,
                        obligation: bound_parameters
                            .is_none()
                            .then(|| "structural_count_interval".to_owned()),
                        proven_most: None,
                        origins: std::collections::BTreeSet::new(),
                    }));
                } else {
                    let bound_value = match &bound_parameters {
                        None => PyValue::None,
                        Some(bound) => (*bound
                            .get(&declaration.address)
                            .ok_or(SchemaError::Python("KeyError"))?)
                        .clone(),
                    };
                    realization = Some(port.parameter_realization(
                        family,
                        tag,
                        nullable,
                        bound_parameters.is_some(),
                        &bound_value,
                        _decimal_pair(declaration.get("decimal")?),
                    )?);
                }
            } else if kind == "null_literal" {
                let site = _compiled_at_value(records, get("site")?)?;
                let parents = null_parents
                    .get(&current)
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let unread = unread_nulls.contains(&current);
                need(
                    unread || _is_str(site.get("reason")?, _null_reason(parents)),
                    "SEMANTIC_NULL",
                )?;
                // A candidate: a builtin type name or a fact's value type.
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
                        .and_then(|address| by_address.get(address))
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
                    let role = if let Value::Str(role) = role {
                        role.as_str()
                    } else {
                        ""
                    };
                    let token = if let Value::Str(token) = token {
                        token.as_str()
                    } else {
                        ""
                    };
                    let parent_operands = _compiled_tuple(parent.get("operands")?)?;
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
                        candidates.push(Err(null_bound_type(
                            fact_of(&parent_operands[0])?,
                            fact_of(&parent_operands[3 - position])?,
                        )));
                    } else if role == "binary"
                        && ["+", "-", "*", "/", "%"].contains(&token)
                        && parent_operands.len() == 2
                    {
                        candidates.extend(sibling_type(&parent_operands[1 - position]).map(Err));
                    } else if (role == "membership" || role == "scalar_call")
                        && (role == "membership" || token == "coalesce" || token == "nullif")
                    {
                        let siblings: Vec<_> = (parent_operands.iter())
                            .filter(|operand| **operand != at_current)
                            .filter_map(|operand| by_address.get(operand.address()?).copied())
                            .collect();
                        candidates.extend(null_siblings(role, token, &siblings));
                    } else if role == "relation_membership" && position == 0 {
                        // A bare NULL left value takes the read column's type.
                        let here = Value::Address(parent.address.clone());
                        for r#use in records.with("expression_block_use", "operation", &here)? {
                            for column in records.with("port", "owner", r#use.get("producer")?)? {
                                let fact = by_address
                                    .get(&column.address)
                                    .ok_or(SchemaError::Python("KeyError"))?;
                                candidates.push(Err(Arc::clone(&fact.value_type)));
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
                    return _compiled_fail("COMPILED_SEMANTIC_NULL");
                };
                typed = _retyped(common, EffectiveNullability::Nullable);
                origin = "literal".to_owned();
                realization = physical_required.then(|| {
                    let typed_null = _str_dict(&[("kind", "typed_null")]);
                    Arc::new(Realization::new(
                        &typed.resolved_type.name,
                        typed_null.clone(),
                        BoolOrStr::Bool(true),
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
                    _ => "",
                };
                need(
                    port.aggregate_spelling()
                        .iter()
                        .any(|(name, _)| *name == function)
                        && port.signature_arity(function, inputs.len() as i64),
                    "SEMANTIC_AGGREGATE_SIGNATURE",
                )?;
                let mut lets: Vec<Value> =
                    _field_operands(port, function, _compiled_tuple(get("arguments")?)?).to_vec();
                // `string_agg` takes a computed `let:` value as an order key.
                if function != "string_agg" {
                    for item in _compiled_tuple(get("order_by")?)? {
                        lets.push(_compiled_at_value(records, item)?.get("value")?.clone());
                    }
                }
                for item in &lets {
                    need(
                        !_reads_a_let_value(records, _compiled_address(item)?)?,
                        "SEMANTIC_AGGREGATE_ARGUMENT",
                    )?;
                }
                let distinct_tuple = function == "count_distinct_tuple";
                if distinct_tuple && physical_required {
                    // Each field of a distinct-tuple count is one direct read.
                    need(
                        inputs.iter().skip(1).all(|member| {
                            port.resolved_argument_problem(
                                function,
                                member.address.kind == "read",
                                member.realization.as_deref(),
                                family,
                                false,
                            )
                            .is_none()
                        }),
                        "SEMANTIC_AGGREGATE_ARGUMENT",
                    )?;
                }
                let argument = inputs.first().copied();
                let delimiter = inputs.get(1).copied();
                let filtered = port.filtered_functions().contains(&function);
                if !filtered {
                    let members = if distinct_tuple {
                        inputs.len()
                    } else {
                        inputs.len().min(1)
                    };
                    let mut sourced = true;
                    for member in &inputs[..members] {
                        if !_source_argument(
                            records,
                            function,
                            member,
                            single_inputs.contains(&record.address),
                        )? {
                            sourced = false;
                            break;
                        }
                    }
                    need(sourced, "SEMANTIC_AGGREGATE_ARGUMENT")?;
                }
                if physical_required && function == "string_agg" {
                    let admitted = match (argument, delimiter) {
                        (Some(argument), Some(delimiter)) => {
                            port.string_agg_argument_problem(_realization_of(argument)?)
                                .is_none()
                                && port
                                    .string_agg_argument_problem(_realization_of(delimiter)?)
                                    .is_none()
                        }
                        _ => false,
                    };
                    need(admitted, "SEMANTIC_AGGREGATE_ARGUMENT")?;
                } else if physical_required && filtered {
                    need(
                        port.resolved_filtered_problem(
                            function,
                            &inputs
                                .iter()
                                .map(|item| (item.address.kind.clone(), item.realization.clone()))
                                .collect::<Vec<_>>(),
                            family,
                        )
                        .is_none(),
                        "SEMANTIC_AGGREGATE_ARGUMENT",
                    )?;
                } else if physical_required && let Some(argument) = argument {
                    need(
                        ["read", "operation"].contains(&argument.address.kind.as_str())
                            && port
                                .resolved_argument_problem(
                                    function,
                                    argument.address.kind == "read",
                                    argument.realization.as_deref(),
                                    family,
                                    ranked.contains(&Value::Address(record.address.clone())),
                                )
                                .is_none(),
                        "SEMANTIC_AGGREGATE_ARGUMENT",
                    )?;
                }
                let result = if filtered {
                    filtered_aggregate_result_value_type(
                        function,
                        &inputs
                            .iter()
                            .map(|item| Arc::clone(&item.value_type))
                            .collect::<Vec<_>>(),
                    )
                } else {
                    _ordered_value_type(
                        records,
                        record,
                        semantic_aggregate_result_value_type(
                            if distinct_tuple {
                                "count_distinct"
                            } else {
                                function
                            },
                            argument.map(|argument| &*argument.value_type),
                        ),
                    )?
                };
                let Some(result) = result else {
                    return Err(SchemaError::Python("ValueError"));
                };
                typed = result;
                realization = if physical_required {
                    let retained = (
                        typed.resolved_type.name.clone(),
                        port.nullability(typed.nullability),
                    );
                    Some(
                        port._aggregate_result_realization(
                            family,
                            function,
                            argument.and_then(|argument| argument.realization.as_deref()),
                            (delimiter.filter(|_| function == "quantile"))
                                .and_then(|fraction| fraction.realization.as_deref()),
                            &retained,
                        )
                        .map_err(_raised)?,
                    )
                } else {
                    None
                };
            } else if join_like {
                let join = _compiled_at_value(records, get("owner")?)?;
                let join_kind = _compiled_str(join.get("kind")?)?;
                let (incoming, r#use, input_port) = if kind == "join_value" {
                    let read = _compiled_at_value(records, get("input")?)?;
                    let incoming = *by_address
                        .get(&read.address)
                        .ok_or(SchemaError::Python("KeyError"))?;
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
                        _ => return Err(SchemaError::Python("ValueError")),
                    };
                    let incoming = fact_of(input_port)?;
                    if incoming.nested.is_none() {
                        return Err(SchemaError::Python("ValueError"));
                    }
                    expected_value = incoming.value.clone();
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
                    need(
                        get("logical")?.is_pair("collection", nullable.value()),
                        "SEMANTIC_JOIN_NULLABILITY",
                    )?;
                    nested = incoming.nested.clone();
                    realization = None;
                } else if physical_required {
                    realization = match port.resolved_port_realization(
                        &typed.resolved_type.name,
                        &port.nullability(nullable),
                        incoming.realization.as_deref(),
                        true,
                        rejected,
                    ) {
                        (Some(realization), None) => Some(realization),
                        _ => return Err(SchemaError::Python("ValueError")),
                    };
                } else {
                    realization = None;
                }
            } else if kind == "set_value" {
                use pietto_ast::ast_nodes::{SetOperationKind, SetOperationQuantifier};
                let operation = _compiled_at_value(records, get("owner")?)?;
                let common = _set_parameters(&inputs);
                need(common.is_some(), "SEMANTIC_SET_TYPE")?;
                let (common, parameters) = common.ok_or(SchemaError::Python("ValueError"))?;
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
                realization = if physical_required {
                    let reasons: Vec<_> = inputs
                        .iter()
                        .map(|item| {
                            crate::_project::project_row_equivalence::resolved_builtin_equivalence_reason(
                                &item.value_type.resolved_type.name,
                            )
                        })
                        .collect();
                    let reads = inputs
                        .iter()
                        .map(|item| _realization_of(item))
                        .collect::<_Compiled<Vec<_>>>()?;
                    Some(
                        port.resolved_set_column_realization(
                            set_kind,
                            quantifier,
                            &port.nullability(typed.nullability),
                            &reads,
                            &reasons,
                        )
                        .map_err(_raised)?,
                    )
                } else {
                    None
                };
            } else if kind == "window_value" {
                origin = "window".to_owned();
                let function = _compiled_str(get("function")?)?;
                let arguments = get("arguments")?;
                let r#static = port.resolved_arguments(function, arguments, records, family)?;
                let mut reads = Vec::new();
                for argument in _compiled_tuple(arguments)? {
                    let [role, read] = _compiled_tuple(argument)? else {
                        return Err(SchemaError::Python("ValueError"));
                    };
                    if _is_str(role, "value") {
                        reads.push(read);
                    }
                }
                let mut let_read = false;
                for read in &reads {
                    if _reads_a_let_value(records, _compiled_address(read)?)? {
                        let_read = true;
                        break;
                    }
                }
                need(!let_read, "SEMANTIC_WINDOW_ARGUMENT")?;
                let argument = match reads.first() {
                    Some(read) => Some(fact_of(read)?),
                    None => None,
                };
                typed = port.resolved_result_type(
                    function,
                    argument.map(|argument| &*argument.value_type),
                    &r#static,
                )?;
                type_parameters = _window_digits(function, argument);
                let retained = (
                    typed.resolved_type.name.clone(),
                    port.nullability(typed.nullability),
                );
                realization = match argument {
                    _ if !physical_required => None,
                    Some(argument) if !port.window_aggregate_functions().contains(&function) => {
                        let default = _window_default(
                            port,
                            &r#static,
                            &typed.resolved_type.name,
                            family,
                            _default_parameter(records, arguments)?.and_then(|parameter| {
                                bound_parameters.as_ref()?.get(parameter).copied()
                            }),
                        )?;
                        // A parameter value is its own anchor (a MySQL SIGNED anchor reads like a
                        // literal), never a column origin.
                        let argument_origin = if reads[0].kind()? == "parameter_read" {
                            if family == "mysql" && argument.value_type.resolved_type.name == "Int"
                            {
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
                        Some(
                            port.resolved_window_value_result(
                                family,
                                _realization_of(argument)?,
                                argument_origin,
                                default.as_deref(),
                                &retained,
                            )
                            .map_err(_raised)?,
                        )
                    }
                    _ => {
                        need(
                            port.aggregate_argument_problem(family, function, argument)
                                .is_none(),
                            "SEMANTIC_WINDOW_ARGUMENT",
                        )?;
                        Some(
                            port._window_result_realization(family, function, argument, &retained)
                                .map_err(_raised)?,
                        )
                    }
                };
            } else if collect {
                need(!_truthy(get("operands")?), "SEMANTIC_COLLECT")?;
                origin = "collect".to_owned();
                operator = Some(get("operator")?.clone());
                nested = Some(_compiled_nested_type(
                    records,
                    &at_current,
                    &inputs
                        .iter()
                        .map(|item| Arc::clone(item))
                        .collect::<Vec<_>>(),
                )?);
                typed = compiled_nested_value();
                realization = None;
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
                // A list operation (S06): its type from its token and its container's
                // nullability; its operands' types are fixed.
                operator = Some(get("operator")?.clone());
                let token = match _compiled_tuple(get("operator")?)?
                    .get(1)
                    .ok_or(SchemaError::Python("IndexError"))?
                {
                    Value::Str(token) => token.as_str(),
                    _ => "",
                };
                let parts: Vec<&str> = inputs
                    .iter()
                    .skip(1)
                    .map(|item| item.value_type.resolved_type.name.as_str())
                    .collect();
                let wanted: &[&str] = match token {
                    "len" => &[],
                    "any" => &["Bool"],
                    _ if parts.len() == 1 => &["Int"],
                    _ => &["Int", "Bool"],
                };
                need(
                    family == "postgres" && input(0)?.nested.is_some() && parts == wanted,
                    "SEMANTIC_TYPE",
                )?;
                origin = "list".to_owned();
                let container = input(0)?.value_type.nullability;
                typed = _value_type(
                    if token == "any" { "Bool" } else { "Int" },
                    TypeKind::Builtin,
                    container,
                );
                let nullable = port.nullability(container);
                realization = if !physical_required {
                    None
                } else if token == "any" {
                    Some(Arc::new(Realization::new(
                        "Bool",
                        _str_dict(&[("kind", "pg_bool")]),
                        nullable,
                        _str_dict(&[("kind", "bool01")]),
                        None,
                    )))
                } else {
                    let low = if token == "len" { 0 } else { i64::MIN };
                    Some(Arc::new(Realization::new(
                        "Int",
                        _str_dict(&[("kind", "pg_int8")]),
                        nullable,
                        _str_dict(&[
                            ("kind", "int_range"),
                            ("min", &low.to_string()),
                            ("max", &i64::MAX.to_string()),
                        ]),
                        Some((low, i64::MAX)),
                    )))
                };
            } else if kind == "read" || kind == "port" {
                origin = if kind == "port" && get("owner")?.kind()? == "aggregate" {
                    "aggregate".to_owned()
                } else {
                    input(0)?.origin.clone()
                };
                let first = input(0)?;
                expected_value = first.value.clone();
                let mut read_type = Arc::clone(&first.value_type);
                realization = first.realization.clone();
                if kind == "port" && _shows_key(records, record)? {
                    realization = realization.map(|key| port.binary_realization(&key));
                }
                if kind == "port" && _totals_key(records, record)? {
                    expected_value = PyValue::None;
                    (read_type, realization) = _or_none(&read_type, realization);
                }
                nested = first.nested.clone();
                if kind == "port" && nested.is_some() {
                    need(
                        get("logical")?.is_pair("collection", read_type.nullability.value()),
                        "SEMANTIC_COLLECT",
                    )?;
                }
                if kind == "read" && _is_str(get("role")?, "capture") {
                    (read_type, realization) =
                        _captured(records, &current, read_type, realization)?;
                }
                typed = read_type;
                type_parameters = first.parameters;
                introduction = first.introduction.clone();
                nulling = first.nulling.clone();
            } else {
                let raw = get("operator")?;
                let [role, token] = _compiled_tuple(raw)? else {
                    return Err(SchemaError::Python("ValueError"));
                };
                operator = Some(raw.clone());
                let role = if let Value::Str(role) = role {
                    role.as_str()
                } else {
                    ""
                };
                let token = if let Value::Str(token) = token {
                    token.as_str()
                } else {
                    ""
                };
                let civil = civil_literals(role, token, &inputs);
                let arguments: Vec<Arc<pietto_semantic::semantic::model::ValueType>> =
                    (inputs.iter().zip(&civil))
                        .map(|(item, civil)| match civil {
                            Some(tag) => _civil_type(tag, item.value_type.nullability),
                            None => Arc::clone(&item.value_type),
                        })
                        .collect();
                let n = arguments.len();
                let comparison =
                    |left: &pietto_semantic::semantic::model::ValueType,
                     right: &pietto_semantic::semantic::model::ValueType| {
                        _comparison_value_type(left, right)
                    };
                let bool_type = |nullability| _value_type("Bool", TypeKind::Builtin, nullability);
                // `f(*types)` of a two-operand law: a TypeError for another arity.
                let two = || match &arguments[..] {
                    [left, right] => Ok((left, right)),
                    _ => Err(SchemaError::Python("TypeError")),
                };
                let mut problem: Option<String> = None;
                let result: Arc<pietto_semantic::semantic::model::ValueType>;
                if role == "unary" || role == "not" {
                    origin = if input(0)?.origin == "literal" {
                        "literal"
                    } else {
                        "unsupported"
                    }
                    .to_owned();
                    let (unary, error) = resolved_unary_value_type(token, &input(0)?.value_type);
                    (result, problem) = (unary, error.map(str::to_owned));
                } else if role == "binary" {
                    let (left, right) = two()?;
                    let nonzero = _written_nonzero(records, record, token, &input(1)?.address)?;
                    let (binary, error) =
                        resolved_binary_value_type(token, left, right, true, nonzero);
                    let kinds: Vec<&str> = inputs
                        .iter()
                        .map(|item| item.address.kind.as_str())
                        .collect();
                    (result, problem) = (_null_arithmetic_type(token, &binary, &kinds), error);
                } else if role == "comparison" {
                    let (left, right) = two()?;
                    let (compared, error) = if token == "like" || token == "not like" {
                        resolved_like_value_type(left, right)
                    } else {
                        comparison(left, right)
                    };
                    (result, problem) = (compared, error.map(str::to_owned));
                } else if role == "null_test"
                    && (token == "is_null" || token == "is_not_null")
                    && n == 1
                {
                    result = bool_type(EffectiveNullability::NonNull);
                } else if role == "between" && n == 3 {
                    problem = arguments[1..]
                        .iter()
                        .find_map(|bound| comparison(&arguments[0], bound).1)
                        .map(str::to_owned);
                    result = bool_type(_widest(arguments.iter().map(|item| item.nullability))?);
                } else if role == "conditional" && n == 3 {
                    let branches = [arguments[0].clone(), arguments[2].clone()];
                    let common = _common_type(&branches);
                    if arguments[1].resolved_type.name != "Bool" || common.is_none() {
                        problem = Some("conditional operands".to_owned());
                    }
                    result = _retyped(
                        common.unwrap_or(&branches[0].resolved_type),
                        _widest([branches[0].nullability, branches[1].nullability])?,
                    );
                } else if role == "membership" && n > 0 {
                    if _common_type(&arguments).is_none() {
                        problem = Some("membership operands".to_owned());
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
                    result = bool_type(EffectiveNullability::NonNull);
                } else if role == "scalar"
                    && token == "scalar"
                    && n == 1
                    && !_truthy(get("operands")?)
                {
                    result = _retyped(&arguments[0].resolved_type, EffectiveNullability::Nullable);
                } else if role == "relation_membership"
                    && (token == "in" || token == "not_in")
                    && n == 1
                {
                    result = bool_type(EffectiveNullability::Nullable);
                } else if role == "cast"
                    && n == 1
                    && let Some(conversion) = Conversion::read(token)
                {
                    if arguments[0].resolved_type.name != conversion.source {
                        problem = Some("cast operand".to_owned());
                    }
                    result = _value_type(
                        conversion.target,
                        TypeKind::Builtin,
                        arguments[0].nullability,
                    );
                } else if role == "scalar_call" {
                    (result, problem) = _scalar_call_type(token, &arguments)?;
                } else {
                    problem = Some("operator".to_owned());
                    result = _value_type(
                        "<unknown>",
                        TypeKind::Unknown,
                        EffectiveNullability::Unknown,
                    );
                }
                need(problem.is_none(), "SEMANTIC_TYPE")?;
                typed = result;
                if role == "unary"
                    && let Some(first) = inputs.first()
                    && let Some(signed) = _signed(&first.value, token)
                {
                    expected_value = signed;
                }
                realization = if !physical_required {
                    None
                } else {
                    let realizations = (inputs.iter().zip(&civil))
                        .map(|(item, civil)| match civil {
                            Some(tag) => {
                                _civil_realization(port, family, tag, item, &inputs).map(Some)
                            }
                            None => Ok(item.realization.clone()),
                        })
                        .collect::<_Compiled<Vec<Option<Arc<Realization>>>>>()?;
                    // The emission laws read each realization (an AttributeError on None).
                    let required = || {
                        realizations
                            .iter()
                            .map(|item| item.clone().ok_or(SchemaError::Python("AttributeError")))
                            .collect::<_Compiled<Vec<_>>>()
                    };
                    let domain = |resolved: crate::ports::RowResolved| {
                        resolved.or_else(|_| _compiled_fail("COMPILED_SEMANTIC_DOMAIN"))
                    };
                    let nullable = port.nullability(typed.nullability);
                    let tag = typed.resolved_type.name.as_str();
                    if role == "scalar_call" {
                        let static_values = _static_values(records, &children, &inputs, token)?;
                        let resolved = domain(if token == "round" && tag == "Decimal" {
                            let value = &children[0];
                            let fraction = compiled_fraction(records, value, |address| {
                                by_address.get(address).copied()
                            })?;
                            let arguments = &static_values[1..];
                            port.resolved_decimal_rounding(family, &nullable, &fraction, arguments)
                        } else {
                            port.resolved_scalar_call_realization(
                                family,
                                token,
                                tag,
                                &nullable,
                                &required()?,
                                Some(static_values.as_slice()),
                                compiled_repeatable_operands(records, token, tag, &children)?,
                                mysql_checked.contains(&current),
                            )
                        })?;
                        match texts.and_then(|texts| texts.get(&current)) {
                            None => Some(resolved),
                            Some(written) => {
                                let cast = port.cast_text(&resolved, *written);
                                need(cast.is_some(), "SEMANTIC_DOMAIN")?;
                                cast
                            }
                        }
                    } else if role == "conditional" {
                        let static_values = _static_values(records, &children, &inputs, token)?;
                        Some(domain(port.resolved_conditional_realization(
                            family,
                            tag,
                            &nullable,
                            &required()?,
                            &static_values,
                        ))?)
                    } else if role == "membership" {
                        Some(domain(port.resolved_membership_realization(
                            family,
                            tag,
                            &nullable,
                            &required()?,
                        ))?)
                    } else if role == "cast" {
                        Some(domain(port.resolved_cast_realization(
                            family,
                            tag,
                            Conversion::read(token).and_then(|conversion| conversion.decimal),
                            &nullable,
                            &required()?[0],
                            _operand_origin(port, family, records, &children[0], input(0)?)?,
                        ))?)
                    } else if role == "between" {
                        Some(domain(port.resolved_between_realization(
                            family,
                            tag,
                            &nullable,
                            &required()?,
                        ))?)
                    } else if role == "not" || role == "exists" || role == "relation_membership" {
                        Some(port._bool(family, &nullable))
                    } else if role == "scalar" {
                        let read = input(0)?.require_realization()?;
                        Some(Arc::new(
                            Realization::new(
                                &read.tag,
                                read.storage.clone(),
                                BoolOrStr::Bool(true),
                                read.domain.clone(),
                                read.proven_int_range,
                            )
                            .from_texts([&*read]),
                        ))
                    } else if role == "unary"
                        && let Some(signed) = _signed(&input(0)?.value, token)
                    {
                        expected_value = signed;
                        let digits =
                            port._decimal_parameters(family, &input(0)?.require_realization()?);
                        let expected =
                            port.literal_representation(tag, &expected_value, family, digits)?;
                        let proven = _literal_range(tag, &arguments[0], &expected_value);
                        Some(Arc::new(_described_realization(tag, &expected, proven)?))
                    } else {
                        let origins = (children.iter().zip(&inputs))
                            .map(|(operand, item)| {
                                _operand_origin(port, family, records, operand, item)
                                    .map(|origin| origin.map(str::to_owned))
                            })
                            .collect::<_Compiled<Vec<_>>>()?;
                        let mut floats = Some(Vec::new());
                        for (child, item) in children.iter().zip(&inputs) {
                            match item.value {
                                _ if !_compiled_written_literal(records, child)? => {
                                    floats = None;
                                    break;
                                }
                                PyValue::Float(number) if number.is_finite() => {
                                    if let Some(floats) = &mut floats {
                                        floats.push(number);
                                    }
                                }
                                _ => {
                                    floats = None;
                                    break;
                                }
                            }
                        }
                        Some(
                            port.resolved_row_realization(
                                family,
                                role,
                                token,
                                tag,
                                &nullable,
                                &realizations,
                                inputs.iter().all(|item| item.origin == "field"),
                                Some(origins.as_slice()),
                                floats.as_deref(),
                                mysql_checked.contains(&current),
                                mysql_remainders.contains(&current),
                            )
                            .map_err(_raised)?,
                        )
                    }
                };
            }
            if kind == "operation" {
                let logical = get("logical")?;
                need(
                    if collect {
                        logical.is_pair("collection", typed.nullability.value())
                    } else {
                        logical.is_pair(&typed.resolved_type.name, typed.nullability.value())
                    },
                    "SEMANTIC_LOGICAL",
                )?;
            }
            need(actual.nested == nested, "SEMANTIC_COLLECT")?;
            let same_operator = match (&actual.operator, &operator) {
                (None, None) => true,
                (Some((role, token)), Some(expected)) => expected.is_pair(role, token),
                _ => false,
            };
            need(
                *actual.value_type == *typed
                    && actual.origin == origin
                    && actual.parameters == type_parameters
                    && actual.introduction == introduction
                    && actual.nulling == nulling
                    && port.same_value(&actual.value, &expected_value)?
                    && same_operator
                    && actual.operands.len() == children.len()
                    && actual
                        .operands
                        .iter()
                        .zip(&children)
                        .all(|(ours, theirs)| **ours == *theirs),
                "SEMANTIC_DERIVATION",
            )?;
            if physical_required && nested.is_none() {
                let observed = actual.require_realization()?;
                let Some(realization) = &realization else {
                    return Err(SchemaError::Python("ValueError"));
                };
                need(
                    matches!(
                        (&observed.nullable, &realization.nullable),
                        (BoolOrStr::Bool(_), BoolOrStr::Bool(_))
                            | (BoolOrStr::Str(_), BoolOrStr::Str(_))
                    ) && observed.proven_int_range.is_some()
                        == realization.proven_int_range.is_some(),
                    "SEMANTIC_REALIZATION",
                )?;
                // The proven Int range feeds every later arithmetic proof.
                need(
                    observed.tag == realization.tag
                        && observed.binding == realization.binding
                        && observed.obligation == realization.obligation
                        && observed.proven_int_range == realization.proven_int_range
                        && _canonical(&_realization_json(&observed))?
                            == _canonical(&_realization_json(realization))?,
                    "SEMANTIC_REALIZATION",
                )?;
            } else {
                need(actual.realization.is_none(), "SEMANTIC_LOGICAL_ONLY")?;
            }
            checked.insert(current);
        }
    }
    need(
        checked.len() == by_address.len() && by_address.keys().all(|a| checked.contains(a)),
        "SEMANTIC_NULL",
    )?;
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
        // Membership pairs the left value with the producer's one column.
        let mut columns = Vec::new();
        for r in records.with("port", "owner", record.get("producer")?)? {
            columns.push(fact_of(r.get("source")?)?);
        }
        let left = fact_of(
            _compiled_tuple(operation.get("operands")?)?
                .first()
                .ok_or(SchemaError::Python("IndexError"))?,
        )?;
        need(
            columns.len() == 1
                && left.value_type.resolved_type == columns[0].value_type.resolved_type,
            "SEMANTIC_TYPE",
        )?;
        if executable.contains(&operation.address) {
            let pair = match (&left.realization, &columns[0].realization) {
                (Some(left), Some(column)) => [Arc::clone(left), Arc::clone(column)],
                _ => return _compiled_fail("COMPILED_SEMANTIC_DOMAIN"),
            };
            let resolved =
                port.resolved_membership_realization(family, "Bool", &BoolOrStr::Bool(true), &pair);
            need(resolved.is_ok(), "SEMANTIC_DOMAIN")?;
        }
    }
    let effects = &crate::_project::project_joined_row_filter::_SQL_ROW_RETENTION_EFFECTS;
    let mut expected_retention = Vec::new();
    for (address, record) in records {
        if address.kind == "row" && !record.get("predicate")?.is_none() {
            expected_retention.push(address);
        }
    }
    need(
        value.retention.len() == expected_retention.len()
            && value.retention.iter().zip(&expected_retention).all(
                |((address, retained), expected)| {
                    **address == ***expected
                        && retained.len() == effects.len()
                        && retained
                            .iter()
                            .zip(effects.iter())
                            .all(|(ours, theirs)| Arc::ptr_eq(ours, theirs) || ours == theirs)
                },
            ),
        "SEMANTIC_RETENTION",
    )?;
    need(unique_reads, "SEMANTIC_DOMAIN")?;
    Ok(())
}
