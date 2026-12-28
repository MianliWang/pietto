//! Verify compiled plan records against their semantic owner and obligations.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::Arc;

/// py: `_project/project_sql_plan_verification.py:7252`
pub struct CompiledSQLPlanVerification {
    pub plan: std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLPlan>,
    pub completed: std::sync::Arc<
        pietto_project_core::_project::project_completed_semantics::CompiledCompletedSemanticResult,
    >,
    pub selected_owner: std::sync::Arc<
        pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence,
    >,
}
pyvalue::identity_eq!(CompiledSQLPlanVerification);
impl CompiledSQLPlanVerification {
    /// py: line 7258
    pub fn literal_policy(
        &self,
    ) -> crate::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy {
        self.plan.literal_policy
    }
    /// py: line 7262
    pub fn verified(&self) -> bool {
        true
    }
}

type CompiledResult<T> =
    Result<T, pietto_project_base::_project::project_compiled_schema::SchemaError>;

/// `records[value]` of the compiled root (a missing or non-address key is a KeyError).
fn compiled_record<'a>(
    records: &'a crate::_project::project_sql_plan::CompiledRecords,
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> CompiledResult<&'a Arc<pietto_project_base::_project::project_compiled_schema::Record>> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    value
        .address()
        .and_then(|address| records.get(address))
        .ok_or(SchemaError::Python("KeyError"))
}

/// `refs[value]` of the compiled plan.
fn compiled_reference<'a>(
    refs: &'a crate::_project::project_sql_plan::CompiledRefs,
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> CompiledResult<
    &'a Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>,
> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    value
        .address()
        .and_then(|address| refs.get(address))
        .ok_or(SchemaError::Python("KeyError"))
}

/// `tuple(value)` of a record field (checked records hold tuples there).
fn compiled_items(
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> CompiledResult<&[pietto_project_base::_project::project_compiled_schema::Value]> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    value.tuple().ok_or(SchemaError::Python("TypeError"))
}

/// `a is b` over two reference tuples, length first.
fn same_references(
    actual: &[Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >],
    expected: &[Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >],
) -> bool {
    actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// `value == text` for a record value.
fn value_is(
    value: &pietto_project_base::_project::project_compiled_schema::Value,
    text: &str,
) -> bool {
    matches!(value, pietto_project_base::_project::project_compiled_schema::Value::Str(s) if s == text)
}

/// py: `_project/project_sql_plan_verification.py:7266`
///
/// # Errors
/// `CompiledError("COMPILED_PLAN_…")` (or a lower layer's) for a failed check, or the Python
/// exception class a malformed record graph raises.
/// `port` is the completion port the compiled IR verifier reads (emit's `CompletionPortImpl`).
pub fn _verify_compiled_sql_plan(
    port: &dyn pietto_project_core::ports::CompletionPort,
    plan: &Arc<crate::_project::project_sql_plan::CompiledSQLPlan>,
) -> CompiledResult<Arc<CompiledSQLPlanVerification>> {
    use crate::_project::project_sql_emission_parameters::{
        HEADER_PHYSICAL, Original, PHYSICAL, Parameter, Slot, parameter_physical, same_value,
    };
    use crate::_project::project_sql_plan_expressions::CompiledPlanValue as V;
    use pietto_ir::ir::model::SymbolNamespace;
    use pietto_project_base::_project::project_compiled_schema::{
        Address, SchemaError, Value, selected_relations,
    };
    use pietto_project_base::moved::_project::project_compiled_verification::need;
    use std::collections::{HashMap, HashSet};

    let same = |left: &crate::_project::project_sql_emission_parameters::PyValue,
                right: &crate::_project::project_sql_emission_parameters::PyValue| {
        same_value(left, right).map_err(|error| SchemaError::Python(error.class))
    };
    pietto_qbir::_project::project_query_block_ir_verification::verify_compiled_query_block_ir(
        port, &plan.ir,
    )?;
    let ir = &plan.ir;
    let root = &ir.completed.root;
    let records = &root.records;
    let query = Value::Address(root.description.query.clone());
    let active = selected_relations(records, compiled_record(records, &query)?)?;
    // `plan.scope is ir.scope` holds by type; `plan.references is ir.references` compares the
    // plan's copy of the map entry by entry.
    need(
        plan.references.len() == ir.references.len()
            && plan
                .references
                .iter()
                .zip(&ir.references)
                .all(|((a, x), (b, y))| a == b && Arc::ptr_eq(x, y)),
        "PLAN_SCOPE",
    )?;
    need(
        plan.definitions.len() == ir.operators.len(),
        "PLAN_DEFINITIONS",
    )?;
    let mut expected_ports: indexmap::IndexMap<
        Address,
        &Arc<crate::_project::project_sql_plan::CompiledSQLPort>,
    > = indexmap::IndexMap::new();
    let mut expected_sources = Vec::new();
    for (definition, operator) in plan.definitions.iter().zip(&ir.operators) {
        need(
            Arc::ptr_eq(&definition.r#ref, &operator.r#ref)
                && Arc::ptr_eq(&definition.entry, operator),
            "PLAN_DEFINITION",
        )?;
        need(
            definition.exports.len() == operator.fields.len(),
            "PLAN_EXPORTS",
        )?;
        for (port, retained) in definition.exports.iter().zip(&operator.fields) {
            let address = Address::new(&retained.r#ref.kind, retained.r#ref.position);
            need(
                Arc::ptr_eq(&port.r#ref, &retained.r#ref)
                    && Arc::ptr_eq(&port.owner, &operator.r#ref)
                    && Arc::ptr_eq(&port.field, retained)
                    && port.identity.name == retained.evidence.name,
                "PLAN_PORT",
            )?;
            need(!expected_ports.contains_key(&address), "PLAN_PORT_ALIAS")?;
            expected_ports.insert(address, port);
        }
        if operator.kind == "source"
            && active.contains(&Value::Address(operator.record.address.clone()))
        {
            expected_sources.push(operator);
        }
    }
    need(
        plan.ports.len() == expected_ports.len()
            && expected_ports
                .iter()
                .all(|(k, v)| plan.ports.get(k).is_some_and(|p| Arc::ptr_eq(p, v))),
        "PLAN_PORT_INVENTORY",
    )?;
    need(plan.sources.len() == expected_sources.len(), "PLAN_SOURCES")?;
    for (source, operator) in plan.sources.iter().zip(&expected_sources) {
        need(
            Arc::ptr_eq(&source.r#ref, &operator.r#ref) && Arc::ptr_eq(&source.source, operator),
            "PLAN_SOURCE",
        )?;
    }
    let entry = compiled_record(records, &query)?;
    let exports = entry.get("exports")?;
    let mut output = exports
        .tuple()
        .is_some_and(|e| e.len() == plan.exports.len());
    if output {
        for (port, address) in plan.exports.iter().zip(compiled_items(exports)?) {
            let expected = address
                .address()
                .and_then(|a| plan.ports.get(a))
                .ok_or(SchemaError::Python("KeyError"))?;
            if !Arc::ptr_eq(port, expected) {
                output = false;
                break;
            }
        }
    }
    need(output, "PLAN_OUTPUT")?;
    let facts: indexmap::IndexMap<
        &Address,
        &Arc<pietto_project_core::_project::project_completed_semantics::CompiledScalarFact>,
    > = ir
        .completed
        .facts
        .iter()
        .map(|f| (&*f.address, f))
        .collect();
    let expression_kinds = [
        "literal",
        "null_literal",
        "parameter_read",
        "read",
        "operation",
    ];
    let expected_expressions: HashSet<&Address> = facts
        .keys()
        .copied()
        .filter(|a| expression_kinds.contains(&a.kind.as_str()))
        .collect();
    need(
        plan.expressions.len() == expected_expressions.len()
            && plan
                .expressions
                .keys()
                .all(|a| expected_expressions.contains(&**a)),
        "PLAN_EXPRESSION_INVENTORY",
    )?;
    let declared: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "parameter")
        .collect();
    need(
        plan.parameters.len() == declared.len()
            && plan
                .parameters
                .iter()
                .zip(&declared)
                .all(|(parameter, record)| {
                    let decimal = parameter.decimal.map_or(Value::None, |(p, s)| {
                        Value::Tuple(vec![Value::Int(p), Value::Int(s)])
                    });
                    Value::Tuple(vec![
                        Value::Int(parameter.ordinal),
                        Value::str(&parameter.label),
                        Value::str(&parameter.tag),
                        Value::Bool(parameter.nullable),
                        decimal,
                    ]) == Value::Tuple(record.values.get(1..).unwrap_or_default().to_vec())
                }),
        "PLAN_PARAMETERS",
    )?;
    let parameter_of: HashMap<
        &Address,
        &Arc<crate::_project::project_sql_plan_expressions::CompiledQueryParameter>,
    > = declared
        .iter()
        .map(|r| &r.address)
        .zip(&plan.parameters)
        .collect();
    // shortcut: Python walks this set in hash order; facts order picks the same failure unless two
    // identities fail differently (a KeyError and a check), which only a forged plan has.
    let expected_identities: Vec<&Address> = facts
        .iter()
        .filter(|(a, f)| a.kind == "operation" && f.operator.is_some())
        .map(|(a, _)| *a)
        .collect();
    need(
        plan.expression_identities.len() == expected_identities.len()
            && expected_identities
                .iter()
                .all(|a| plan.expression_identities.contains_key(*a)),
        "PLAN_EXPRESSION_IDENTITIES",
    )?;
    for address in &expected_identities {
        let fact = facts[address];
        let Some((role, token)) = &fact.operator else {
            continue;
        };
        let identity = &plan.expression_identities[*address];
        let reference = plan
            .references
            .get(*address)
            .ok_or(SchemaError::Python("KeyError"))?;
        let negated = matches!(
            (role.as_str(), token.as_str()),
            ("membership", "not_in") | ("null_test", "is_not_null")
        );
        need(
            Arc::ptr_eq(&identity.r#ref, reference)
                && Arc::ptr_eq(&identity.value_type, &fact.value_type)
                && identity.expression.operator.as_deref() == Some(token.as_str())
                && identity.expression.negated == negated
                && if role == "scalar_call" {
                    identity.callee_symbol.as_ref().is_some_and(|s| {
                        s.namespace == SymbolNamespace::Callable && s.name == *token
                    })
                } else {
                    identity.callee_symbol.is_none()
                },
            "PLAN_EXPRESSION_IDENTITY",
        )?;
    }
    let sites: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "site")
        .collect();
    let slots: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "slot")
        .collect();
    need(
        plan.literal_sites.len() == sites.len() && plan.literal_slots.len() == slots.len(),
        "PLAN_LITERAL_INVENTORY",
    )?;
    let mut bound: HashSet<Value> = HashSet::new();
    for slot in &slots {
        bound.insert(slot.get("literal")?.clone());
    }
    for (address, expression) in &plan.expressions {
        let fact = facts[&**address];
        let key = Value::Address((**address).clone());
        let kind_ok = match expression {
            V::CompiledBoundLiteral(_) => bound.contains(&key),
            V::CompiledLiteral(_) => {
                !bound.contains(&key) && matches!(address.kind.as_str(), "literal" | "null_literal")
            }
            V::CompiledParameterRead(_) => {
                !bound.contains(&key) && address.kind == "parameter_read"
            }
            V::CompiledPlanValueBase(_) => {
                !bound.contains(&key)
                    && !matches!(
                        address.kind.as_str(),
                        "literal" | "null_literal" | "parameter_read"
                    )
            }
        };
        let mut ok = kind_ok;
        if ok {
            let reference = plan
                .references
                .get(&**address)
                .ok_or(SchemaError::Python("KeyError"))?;
            ok = Arc::ptr_eq(expression.r#ref(), reference)
                && Arc::ptr_eq(expression.value_type(), &fact.value_type);
        }
        if ok && address.kind == "parameter_read" {
            ok = match expression {
                V::CompiledParameterRead(read) => {
                    let declared = compiled_record(records, &key)?.get("parameter")?;
                    let parameter = declared
                        .address()
                        .and_then(|a| parameter_of.get(a))
                        .ok_or(SchemaError::Python("KeyError"))?;
                    Arc::ptr_eq(&read.parameter, parameter)
                }
                _ => false,
            };
        }
        need(ok, "PLAN_EXPRESSION")?;
        let primitive = expression.expression();
        need(
            same(&primitive.value, &fact.value)?
                && primitive.operator.as_deref() == fact.operator.as_ref().map(|(_, t)| t.as_str())
                && primitive.negated
                    == (fact
                        .operator
                        .as_ref()
                        .is_some_and(|(r, t)| r == "null_test" && t == "is_not_null")),
            "PLAN_SCALAR",
        )?;
        let operands = match expression {
            V::CompiledLiteral(v) => &v.operands,
            V::CompiledBoundLiteral(v) => &v.operands,
            V::CompiledParameterRead(v) => &v.operands,
            V::CompiledPlanValueBase(v) => &v.operands,
        };
        let mut same_operands = operands.len() == fact.operands.len();
        if same_operands {
            for (a, b) in operands.iter().zip(&fact.operands) {
                let reference = plan
                    .references
                    .get(&**b)
                    .ok_or(SchemaError::Python("KeyError"))?;
                if !Arc::ptr_eq(a, reference) {
                    same_operands = false;
                    break;
                }
            }
        }
        need(same_operands, "PLAN_OPERANDS")?;
    }
    for (site, record) in plan.literal_sites.iter().zip(&sites) {
        need(
            Arc::ptr_eq(
                &site.r#ref,
                compiled_reference(&plan.references, &Value::Address(record.address.clone()))?,
            ),
            "PLAN_SITE",
        )?;
        let site_address = Value::Address(record.address.clone());
        let originals = [
            records.with("literal", "site", &site_address)?,
            records.with("null_literal", "site", &site_address)?,
        ]
        .concat();
        need(originals.len() == 1, "PLAN_SITE_LITERAL")?;
        let original = originals[0];
        let literal = &site.position.literal;
        let literal_ok = if original.address.kind == "literal" {
            let expression = plan
                .expressions
                .get(&original.address)
                .ok_or(SchemaError::Python("KeyError"))?;
            Arc::ptr_eq(literal, expression.expression())
        } else {
            matches!(
                literal.value,
                crate::_project::project_sql_emission_parameters::PyValue::None
            ) && literal.operator.is_none()
                && !literal.negated
        };
        let ok = literal_ok
            && Arc::ptr_eq(
                &site.position.expression,
                compiled_reference(&plan.references, &Value::Address(original.address.clone()))?,
            )
            && value_is(record.get("role")?, site.position.role.value())
            && site.position.ancestry == *record.get("ancestry")?
            && value_is(record.get("disposition")?, site.disposition.value())
            && match site.reason {
                None => matches!(record.get("reason")?, Value::None),
                Some(reason) => value_is(record.get("reason")?, reason.value()),
            };
        need(ok, "PLAN_SITE_CORRESPONDENCE")?;
    }
    for (slot, record) in plan.literal_slots.iter().zip(&slots) {
        // `plan.references[record.get("site")]` is read once per site, so never without one.
        let here: Vec<_> = if plan.literal_sites.is_empty() {
            Vec::new()
        } else {
            let site_ref = compiled_reference(&plan.references, record.get("site")?)?;
            plan.literal_sites
                .iter()
                .filter(|s| Arc::ptr_eq(&s.r#ref, site_ref))
                .collect()
        };
        need(
            here.len() == 1
                && Arc::ptr_eq(&slot.site, here[0])
                && Arc::ptr_eq(
                    &slot.r#ref,
                    compiled_reference(&plan.references, &Value::Address(record.address.clone()))?,
                )
                && value_is(record.get("tag")?, slot.tag.value())
                && slot.decimal
                    == pietto_project_core::_project::project_completed_semantics::compiled_slot_digits(
                        records, record,
                    )?,
            "PLAN_SLOT",
        )?;
        let expression = record
            .get("literal")?
            .address()
            .and_then(|a| plan.expressions.get(a))
            .ok_or(SchemaError::Python("KeyError"))?;
        let V::CompiledBoundLiteral(bound_literal) = expression else {
            return Err(SchemaError::Python("AttributeError"));
        };
        need(
            Arc::ptr_eq(&bound_literal.r#use.slot, slot)
                && Arc::ptr_eq(&bound_literal.r#use.expression, &bound_literal.r#ref),
            "PLAN_BOUND_EXPRESSION",
        )?;
    }
    need(
        plan.fixed_envelope.values.len() == slots.len(),
        "PLAN_FIXED_VALUES",
    )?;
    for (fixed, slot) in plan.fixed_envelope.values.iter().zip(&plan.literal_slots) {
        need(
            Arc::ptr_eq(&fixed.slot, slot)
                && fixed.tag == slot.tag
                && same(&fixed.value, &slot.site.position.literal.value)?,
            "PLAN_FIXED_VALUE",
        )?;
    }
    let family = compiled_record(records, &Value::Address(Address::new("target", 0)))?
        .get("family")?
        .clone();
    // `PHYSICAL[family].get(tag) or HEADER_PHYSICAL[family].get(tag)`: an unknown family is a KeyError.
    let physical = |tag: &str| -> CompiledResult<Option<&'static str>> {
        let known = |table: &[(&str, &[(&str, &str)])]| matches!(&family, Value::Str(name) if table.iter().any(|(n, _)| n == name));
        let Value::Str(name) = &family else {
            return Err(SchemaError::Python("KeyError"));
        };
        if !known(PHYSICAL) {
            return Err(SchemaError::Python("KeyError"));
        }
        if let Some(found) = crate::_project::project_sql_emission_parameters::physical(name, tag) {
            return Ok(Some(found));
        }
        if !known(HEADER_PHYSICAL) {
            return Err(SchemaError::Python("KeyError"));
        }
        Ok(parameter_physical(name, tag))
    };
    let uses: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "native_use")
        .collect();
    need(
        plan.parameter_uses.len() == uses.len(),
        "PLAN_PARAMETER_INVENTORY",
    )?;
    // `allocated`: the owners in first-use order, by identity.
    #[derive(Clone)]
    enum Key {
        Parameter(Arc<crate::_project::project_sql_plan_expressions::CompiledQueryParameter>),
        Slot(Arc<crate::_project::project_sql_plan::CompiledLiteralSlot>),
    }
    let same_key = |a: &Key, b: &Key| match (a, b) {
        (Key::Parameter(a), Key::Parameter(b)) => Arc::ptr_eq(a, b),
        (Key::Slot(a), Key::Slot(b)) => Arc::ptr_eq(a, b),
        _ => false,
    };
    let mut allocated: Vec<Key> = Vec::new();
    let mut owned: HashSet<Address> = HashSet::new();
    for (r#use, record) in plan.parameter_uses.iter().zip(&uses) {
        let owner = record
            .get("slot")?
            .address()
            .ok_or(SchemaError::Python("AttributeError"))?;
        let (original, slot, parameter, key, tag) = if owner.kind == "parameter_read" {
            // One native occurrence per writing of a read; reads of one parameter share $n.
            owned.insert(owner.clone());
            let original = plan
                .expressions
                .get(owner)
                .ok_or(SchemaError::Python("KeyError"))?;
            let V::CompiledParameterRead(read) = original else {
                return Err(SchemaError::Python("AttributeError"));
            };
            let parameter = read.parameter.clone();
            let tag = parameter.tag.clone();
            (
                original,
                None,
                Some(parameter.clone()),
                Key::Parameter(parameter),
                tag,
            )
        } else {
            let slot = compiled_index(&plan.literal_slots, owner.position)?.clone();
            let literal =
                compiled_record(records, &Value::Address(owner.clone()))?.get("literal")?;
            let original = literal
                .address()
                .and_then(|a| plan.expressions.get(a))
                .ok_or(SchemaError::Python("KeyError"))?;
            let tag = slot.tag.value().to_owned();
            (original, Some(slot.clone()), None, Key::Slot(slot), tag)
        };
        if !allocated.iter().any(|s| same_key(s, &key)) {
            allocated.push(key.clone());
        }
        let expected_index = if value_is(&family, "mysql") {
            r#use.ordinal + 1
        } else {
            allocated
                .iter()
                .position(|s| same_key(s, &key))
                .unwrap_or_default() as i64
                + 1
        };
        need(
            r#use.original == Original::Compiled(original.clone())
                && r#use.slot == slot.map(Slot::Compiled)
                && r#use.parameter == parameter.map(Parameter::Compiled)
                && r#use.ordinal == record.address.position
                && r#use.server_index == expected_index
                && Value::Int(expected_index) == *record.get("index")?
                && physical(&tag)? == Some(r#use.physical_type.as_str()),
            "PLAN_PARAMETER_USE",
        )?;
    }
    let reads: HashSet<&Address> = plan
        .expressions
        .keys()
        .map(|a| &**a)
        .filter(|a| a.kind == "parameter_read")
        .collect();
    need(
        plan.literal_slots.iter().all(|slot| {
            allocated
                .iter()
                .any(|s| matches!(s, Key::Slot(s) if Arc::ptr_eq(s, slot)))
        }) && owned.len() == reads.len()
            && owned.iter().all(|a| reads.contains(a)),
        "PLAN_SLOT_USE_CLOSURE",
    )?;
    need(
        value_is(
            compiled_record(records, &Value::Address(Address::new("policy", 0)))?
                .get("literal_policy")?,
            plan.literal_policy.value(),
        ),
        "PLAN_LITERAL_POLICY",
    )?;
    crate::_project::project_sql_plan_windows::verify_compiled_window_policies(plan)?;
    crate::_project::project_sql_plan_requirements::verify_compiled_semantic_references(plan)?;
    _verify_compiled_match_inventory(plan)?;
    let block: Arc<dyn pietto_project_core::ports::CompiledIrBlock> = ir.clone();
    pietto_project_core::_project::project_joined_aggregation::verify_compiled_aggregate_evidence(
        &block,
        &plan.aggregate_evidence,
    )?;
    let expected_risks: Vec<_> = plan
        .aggregate_evidence
        .iter()
        .flat_map(|evidence| {
            let stage = evidence.stage.r#ref().clone();
            evidence
                .risks()
                .into_iter()
                .map(move |risk| (stage.clone(), risk))
        })
        .collect();
    need(
        plan.aggregate_risks.len() == expected_risks.len(),
        "PLAN_AGGREGATE_RISKS",
    )?;
    for (i, (risk, (stage, source))) in plan.aggregate_risks.iter().zip(&expected_risks).enumerate()
    {
        need(
            risk.r#ref.kind == "aggregate_risk"
                && risk.r#ref.position == i as i64
                && Arc::ptr_eq(&risk.aggregation, stage)
                && risk.source == *source,
            "PLAN_AGGREGATE_RISK",
        )?;
    }
    _verify_compiled_collects(plan)?;
    _verify_compiled_unnests(plan)?;
    Ok(Arc::new(CompiledSQLPlanVerification {
        plan: plan.clone(),
        completed: ir.completed.clone(),
        selected_owner: ir.selected.owner.clone(),
    }))
}

/// `sequence[index]` with Python's negative indexing.
fn compiled_index<T>(items: &[T], index: i64) -> CompiledResult<&T> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    let len = items.len() as i64;
    let at = if index < 0 { index + len } else { index };
    usize::try_from(at)
        .ok()
        .and_then(|at| items.get(at))
        .ok_or(SchemaError::Python("IndexError"))
}

/// `len(actual) == len(expected) and all(a is refs[b] ...)`: a missing reference is a KeyError
/// once the walk reaches it.
fn references_match(
    actual: &[Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >],
    expected: &[pietto_project_base::_project::project_compiled_schema::Value],
    refs: &crate::_project::project_sql_plan::CompiledRefs,
) -> CompiledResult<bool> {
    if actual.len() != expected.len() {
        return Ok(false);
    }
    for (a, b) in actual.iter().zip(expected) {
        if !Arc::ptr_eq(a, compiled_reference(refs, b)?) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `tuple(refs[value] for value in values)`.
fn references_of<'a>(
    values: &[pietto_project_base::_project::project_compiled_schema::Value],
    refs: &'a crate::_project::project_sql_plan::CompiledRefs,
) -> CompiledResult<
    Vec<&'a Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>>,
> {
    values
        .iter()
        .map(|value| compiled_reference(refs, value))
        .collect()
}

/// py: `_project/project_sql_plan_verification.py:7636`
/// Each compiled Collect record against its own records: one per Collect operation, in operation
/// order, never deleted, copied, reordered or grafted from another root.
///
/// # Errors
/// `CompiledError("COMPILED_PLAN_COLLECT…")`, or where Python's record reads raise.
pub fn _verify_compiled_collects(
    plan: &crate::_project::project_sql_plan::CompiledSQLPlan,
) -> CompiledResult<()> {
    use pietto_project_base::_project::project_compiled_schema::{COLLECT_OPERATOR, Record, Value};
    use pietto_project_base::moved::_project::project_compiled_verification::need;
    let (records, refs) = (&plan.ir.completed.root.records, &plan.references);
    let addresses = |found: Vec<&Arc<Record>>| -> Vec<Value> {
        (found.iter())
            .map(|r| Value::Address(r.address.clone()))
            .collect()
    };
    let mut operations = Vec::new();
    for r in records.values() {
        if r.address.kind == "operation"
            && r.get("operator")?
                .is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)
        {
            operations.push(r);
        }
    }
    need(
        plan.collects.len() == operations.len(),
        "PLAN_COLLECT_INVENTORY",
    )?;
    for (collect, operation) in plan.collects.iter().zip(&operations) {
        let address = Value::Address(operation.address.clone());
        let uses = records.with("expression_block_use", "operation", &address)?;
        let ports = addresses(records.with("port", "source", &address)?);
        need(uses.len() == 1 && ports.len() == 1, "PLAN_COLLECT")?;
        let r#use = uses[0];
        let use_address = Value::Address(r#use.address.clone());
        let producer = r#use.get("producer")?;
        let children = addresses(records.with("port", "owner", producer)?);
        let captures = addresses(records.with("capture_use", "read", &use_address)?);
        need(
            Arc::ptr_eq(&collect.r#ref, compiled_reference(refs, &address)?)
                && Arc::ptr_eq(
                    &collect.block,
                    compiled_reference(refs, r#use.get("consumer")?)?,
                )
                && Arc::ptr_eq(&collect.export, compiled_reference(refs, &ports[0])?)
                && Arc::ptr_eq(&collect.r#use, compiled_reference(refs, &use_address)?)
                && Arc::ptr_eq(&collect.producer, compiled_reference(refs, producer)?)
                && !children.is_empty()
                && references_match(&collect.children, &children, refs)?
                && references_match(&collect.captures, &captures, refs)?,
            "PLAN_COLLECT",
        )?;
    }
    Ok(())
}

/// py: `_project/project_sql_plan_verification.py:7699`
/// Rebind each private Unnest to its one JOIN and collection port.
///
/// # Errors
/// `CompiledError("COMPILED_PLAN_UNNEST…")`, or where Python's record reads raise.
pub fn _verify_compiled_unnests(
    plan: &crate::_project::project_sql_plan::CompiledSQLPlan,
) -> CompiledResult<()> {
    use pietto_project_base::_project::project_compiled_schema::{
        SchemaError, Value, collection_source,
    };
    use pietto_project_base::moved::_project::project_compiled_verification::need;
    let (records, refs) = (&plan.ir.completed.root.records, &plan.references);
    let described: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "unnest")
        .collect();
    need(
        plan.unnests.len() == described.len(),
        "PLAN_UNNEST_INVENTORY",
    )?;
    for (image, record) in plan.unnests.iter().zip(&described) {
        let [owner, position, source, fields, outputs, layout] = record.values.as_slice() else {
            return Err(SchemaError::Python("ValueError"));
        };
        let address = Value::Address(record.address.clone());
        let joint = match layout.tuple() {
            Some(items) if items.len() == 5 => Some(&items[2]),
            _ => None,
        };
        let joins: Vec<_> = records
            .values()
            .filter(|r| {
                r.address.kind == "join"
                    && joint.is_some_and(|j| *j == Value::Address(r.address.clone()))
            })
            .collect();
        let right = match joins.first() {
            None => None,
            Some(join) => Some(compiled_record(
                records,
                compiled_index(compiled_items(join.get("inputs")?)?, 1)?,
            )?),
        };
        let source_record = source.address().and_then(|a| records.get(a));
        let source_operation = collection_source(records, source)?;
        let mut internal = Vec::new();
        if let Some(join) = joins.first() {
            let join_address = Value::Address(join.address.clone());
            for r in records.with("port", "owner", &join_address)? {
                let found = r.get("source")? == source || {
                    let value = compiled_record(records, r.get("source")?)?;
                    value.address.kind == "join_value"
                        && *value.get("owner")? == join_address
                        && compiled_record(records, value.get("input")?)?.get("port")? == source
                        && compiled_record(records, value.get("input")?)?.get("use")?
                            == compiled_index(compiled_items(join.get("inputs")?)?, 0)?
                };
                if found {
                    internal.push(r);
                }
            }
        }
        // shortcut: a non-tuple `fields`/`outputs` raises TypeError here, before the earlier
        // checks of the chain; the description verifier rejects such an unnest record first.
        let fields_list = compiled_items(fields)?;
        let outputs_list = compiled_items(outputs)?;
        let layout_items = layout.tuple().unwrap_or_default();
        let ok = Arc::ptr_eq(&image.r#ref, compiled_reference(refs, &address)?)
            && Arc::ptr_eq(&image.owner, compiled_reference(refs, owner)?)
            && Value::Int(image.position) == *position
            && Arc::ptr_eq(&image.source, compiled_reference(refs, source)?)
            && {
                let expected = references_of(fields_list, refs)?;
                image.fields.len() == expected.len()
                    && image
                        .fields
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| Arc::ptr_eq(a, b))
            }
            && {
                let expected = references_of(outputs_list, refs)?;
                image.outputs.len() == expected.len()
                    && image
                        .outputs
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| Arc::ptr_eq(a, b))
            }
            && Value::Tuple(image.layout.clone()) == *layout
            && matches!(position, Value::Int(_))
            && fields_list.len() == outputs_list.len()
            && !fields_list.is_empty()
            && layout_items.len() == 5
            && matches!(layout_items[0], Value::Str(_))
            && matches!(&layout_items[1], Value::Tuple(items) if items.len() == fields_list.len())
            && Value::Tuple(layout_items[3..].to_vec())
                == Value::Tuple(vec![Value::Int(1), Value::None])
            && match source_record {
                Some(r) => {
                    let logical = r.get("logical")?;
                    logical.is_pair("collection", "non_null")
                        || logical.is_pair("collection", "nullable")
                }
                None => false,
            }
            && match source_operation {
                Some(o) if o.get("operator")?.is_pair("collect", "collect") => Arc::ptr_eq(
                    &image.collect,
                    compiled_reference(refs, &Value::Address(o.address.clone()))?,
                ),
                _ => false,
            }
            && joins.len() == 1
            && match right {
                Some(right) => {
                    *right.get("producer")? == address
                        && *right.get("ordinal")? == Value::Int(1)
                        && *right.get("ports")? == Value::Tuple(outputs_list.to_vec())
                }
                None => false,
            }
            && internal.len() == 1
            && {
                let join = joins[0];
                let ports = compiled_record(
                    records,
                    compiled_index(compiled_items(join.get("inputs")?)?, 0)?,
                )?
                .get("ports")?;
                let index = compiled_items(ports)?
                    .iter()
                    .position(|p| p == source)
                    .ok_or(SchemaError::Python("ValueError"))?;
                Value::Address(internal[0].address.clone())
                    == *compiled_index(compiled_items(join.get("outputs")?)?, index as i64)?
            }
            && {
                let mut all = true;
                for (field, output) in fields_list.iter().zip(outputs_list) {
                    let output_record = compiled_record(records, output)?;
                    if !(*compiled_record(records, field)?.get("source")? == address
                        && *output_record.get("owner")? == address
                        && output_record.get("source")? == field)
                    {
                        all = false;
                        break;
                    }
                }
                all
            };
        need(ok, "PLAN_UNNEST")?;
    }
    Ok(())
}

/// py: `_project/project_sql_plan_verification.py:7787`
/// The complete plan check, once for a plan.
///
/// # Errors
/// As [`_verify_compiled_sql_plan`].
pub fn verify_compiled_sql_plan(
    port: &dyn pietto_project_core::ports::CompletionPort,
    plan: &Arc<crate::_project::project_sql_plan::CompiledSQLPlan>,
) -> CompiledResult<Arc<CompiledSQLPlanVerification>> {
    (plan.proven).once(
        "project_sql_plan_verification._verify_compiled_sql_plan",
        || _verify_compiled_sql_plan(port, plan).map(|_| ()),
    )?;
    Ok(Arc::new(CompiledSQLPlanVerification {
        plan: plan.clone(),
        completed: plan.ir.completed.clone(),
        selected_owner: plan.ir.selected.owner.clone(),
    }))
}

/// One expected proof: kind, boundary joins, retained roots and child grounds.
struct MatchGround {
    kind: pietto_project_core::_project::project_single_match::ProjectSingleMatchProofKind,
    joins: Vec<pietto_project_base::_project::project_compiled_schema::Value>,
    roots: Vec<pietto_project_core::_project::project_single_match::CompiledSingleMatchRoot>,
    children: Vec<MatchGround>,
}

/// py: `_project/project_sql_plan_verification.py:7793`
/// Check request multiplicity, current proof grounds and every proof image.
///
/// # Errors
/// `CompiledError("COMPILED_PLAN_MATCH…"/"…PROOF…")`, or where Python's record reads raise.
pub fn _verify_compiled_match_inventory(
    plan: &Arc<crate::_project::project_sql_plan::CompiledSQLPlan>,
) -> CompiledResult<()> {
    use pietto_project_base::_project::project_compiled_schema::{
        Address, SchemaError, Value, predicate_calls, predicate_equalities, selected_relations,
    };
    use pietto_project_base::moved::_project::project_compiled_verification::need;
    use pietto_project_core::_project::project_join_conditions::resolved_matching_keys;
    use pietto_project_core::_project::project_single_match::{
        _compiled_right_bounds, CompiledSingleMatchRoot as Root,
        ProjectSingleMatchProofKind as Kind, ProjectSingleMatchScope as Scope,
        ProjectSingleMatchState as State,
    };
    use std::collections::HashMap;

    let (ir, refs) = (&plan.ir, &plan.references);
    let records = &ir.completed.root.records;
    let shared = |record: &pietto_project_base::_project::project_compiled_schema::Record| {
        records
            .get(&record.address)
            .cloned()
            .ok_or(SchemaError::Python("KeyError"))
    };
    let mut operators: HashMap<
        &Address,
        &Arc<pietto_qbir::_project::project_query_block_ir::CompiledIROperator>,
    > = HashMap::new();
    for operator in &ir.operators {
        operators.insert(&operator.record.address, operator);
    }
    let mut ordered = Vec::new();
    for (index, request) in ir.completed.single_match_requests.iter().enumerate() {
        match request.r#use.get("position")? {
            Value::Int(key) => ordered.push((*key, index, request)),
            _ => return Err(SchemaError::Python("TypeError")),
        }
    }
    ordered.sort_by_key(|(key, index, _)| (*key, *index));
    need(
        plan.all_single_matches.len() == ordered.len(),
        "PLAN_MATCH_INVENTORY",
    )?;
    let in_classes = |keys: &[Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputCandidateKey>],
                      right: &pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
                      positions: &[Value]| {
        resolved_matching_keys(
            keys,
            &right
                .value_classes
                .iter()
                .filter(|c| c.members.iter().any(|m| positions.contains(&Value::Int(m.field_position))))
                .cloned()
                .collect::<Vec<_>>(),
        )
    };
    let boundary_grounds = |address: &Value| -> CompiledResult<Vec<MatchGround>> {
        let record = compiled_record(records, address)?;
        let uses = compiled_items(record.get("inputs")?)?;
        let right_use = compiled_record(records, compiled_index(uses, 1)?)?;
        let producer = right_use.get("producer")?;
        let right = &producer
            .address()
            .and_then(|a| operators.get(a))
            .ok_or(SchemaError::Python("KeyError"))?
            .properties
            .relational;
        // The keys of the right input, as `key_matches` reaches them (PL.61 (1)).
        let right_keys = right.keys.clone();
        let mut grounds = Vec::new();
        let declared = record.get("equalities")?;
        if !compiled_items(declared)?.is_empty() {
            let mut positions = Vec::new();
            for a in compiled_items(declared)? {
                let right_read =
                    compiled_record(records, compiled_record(records, a)?.get("right")?)?;
                positions.push(
                    compiled_record(records, right_read.get("port")?)?
                        .get("ordinal")?
                        .clone(),
                );
            }
            let keys = in_classes(&right_keys, right, &positions);
            if !keys.is_empty() {
                let kind = if record.get("predicate")?.is_none() {
                    Kind::Relationship
                } else {
                    Kind::Refinement
                };
                let mut roots = vec![
                    Root::Record(record.clone()),
                    Root::Record(right_use.clone()),
                ];
                roots.extend(keys.into_iter().map(Root::Key));
                for a in compiled_items(declared)? {
                    roots.push(Root::Record(compiled_record(records, a)?.clone()));
                }
                grounds.push(MatchGround {
                    kind,
                    joins: vec![address.clone()],
                    roots,
                    children: Vec::new(),
                });
            }
        }
        let equalities = predicate_equalities(records, record)?
            .into_iter()
            .map(&shared)
            .collect::<CompiledResult<Vec<_>>>()?;
        let mut calls = Vec::new();
        for call in predicate_calls(records, record)? {
            if value_is(call.get("role")?, "on") {
                calls.push(shared(call)?);
            }
        }
        let mut positions = Vec::new();
        for equality in &equalities {
            let operands = compiled_items(equality.get("operands")?)?;
            let [first, second] = operands else {
                return Err(SchemaError::Python("ValueError"));
            };
            for (left, right_read) in [(first, second), (second, first)] {
                let (Some(l), Some(r)) = (left.address(), right_read.address()) else {
                    return Err(SchemaError::Python("AttributeError"));
                };
                if l.kind == "read"
                    && r.kind == "read"
                    && compiled_record(records, left)?.get("use")? == compiled_index(uses, 0)?
                    && compiled_record(records, right_read)?.get("use")? == compiled_index(uses, 1)?
                {
                    let port = compiled_record(
                        records,
                        compiled_record(records, right_read)?.get("port")?,
                    )?;
                    positions.push(port.get("ordinal")?.clone());
                }
            }
        }
        for key in in_classes(&right_keys, right, &positions) {
            let mut roots = vec![
                Root::Record(record.clone()),
                Root::Record(right_use.clone()),
                Root::Key(key),
            ];
            roots.extend(calls.iter().cloned().map(Root::Record));
            roots.extend(equalities.iter().cloned().map(Root::Record));
            grounds.push(MatchGround {
                kind: Kind::MatchedKey,
                joins: vec![address.clone()],
                roots,
                children: Vec::new(),
            });
        }
        let producer = producer.address().ok_or(SchemaError::Python("KeyError"))?;
        for (kind, bounds) in _compiled_right_bounds(&**ir, producer)? {
            let mut roots = vec![Root::Record(right_use.clone())];
            roots.extend(bounds.into_iter().map(Root::Record));
            grounds.push(MatchGround {
                kind,
                joins: vec![address.clone()],
                roots,
                children: Vec::new(),
            });
        }
        Ok(grounds)
    };
    let same_roots = |actual: &[Root], expected: &[Root]| {
        actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| a == b)
    };
    let mut assessments: HashMap<
        &Address,
        &Arc<pietto_project_core::_project::project_single_match::CompiledSingleMatchAssessment>,
    > = HashMap::new();
    let mut all_images: Vec<&Arc<crate::_project::project_sql_plan::CompiledSQLSingleMatchProof>> =
        Vec::new();
    for (position, (obligation, (_, _, request))) in
        plan.all_single_matches.iter().zip(&ordered).enumerate()
    {
        need(
            obligation.r#ref.kind == "single_match"
                && obligation.r#ref.position == position as i64
                && Arc::ptr_eq(&obligation.request, request),
            "PLAN_MATCH",
        )?;
        let assessment = &obligation.assessment;
        need(
            Arc::ptr_eq(&assessment.request, request),
            "PLAN_MATCH_ASSESSMENT",
        )?;
        need(
            assessments
                .get(&request.address)
                .is_none_or(|a| Arc::ptr_eq(a, assessment)),
            "PLAN_MATCH_ALIAS",
        )?;
        assessments.insert(&request.address, assessment);
        let all = compiled_items(request.r#use.get("boundaries")?)?;
        let boundaries: Vec<Value> = if request.scope == Scope::PathHop {
            let hop = request
                .hop
                .as_ref()
                .and_then(Value::tuple)
                .ok_or(SchemaError::Python("TypeError"))?;
            let Value::Int(index) = compiled_index(hop, 1)? else {
                return Err(SchemaError::Python("TypeError"));
            };
            vec![compiled_index(all, *index)?.clone()]
        } else {
            all.to_vec()
        };
        let mut pairs = Vec::new();
        for a in &boundaries {
            pairs.push(compiled_record(records, a)?.get("inputs")?.clone());
        }
        let ok = assessment.joins.len() == boundaries.len()
            && assessment
                .joins
                .iter()
                .zip(&boundaries)
                .all(|(j, b)| Value::Address(j.clone()) == *b)
            && assessment.input_pairs == pairs
            && {
                let expected = references_of(&boundaries, refs)?;
                obligation.joins.len() == expected.len()
                    && obligation
                        .joins
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| Arc::ptr_eq(a, b))
            }
            && obligation.input_pairs.len() == pairs.len()
            && {
                let mut all_same = true;
                for (actual, expected) in obligation.input_pairs.iter().zip(&pairs) {
                    let expected = references_of(compiled_items(expected)?, refs)?;
                    if !(actual.len() == expected.len()
                        && actual.iter().zip(&expected).all(|(a, b)| Arc::ptr_eq(a, b)))
                    {
                        all_same = false;
                        break;
                    }
                }
                all_same
            };
        need(ok, "PLAN_MATCH_INPUTS")?;
        let groups = boundaries
            .iter()
            .map(&boundary_grounds)
            .collect::<CompiledResult<Vec<_>>>()?;
        let grounds: Vec<MatchGround> = if request.scope == Scope::WholePath {
            if groups.iter().all(|g| !g.is_empty()) {
                let mut roots: Vec<Root> = request.path.iter().cloned().map(Root::Record).collect();
                for a in &boundaries {
                    roots.push(Root::Record(compiled_record(records, a)?.clone()));
                }
                vec![MatchGround {
                    kind: Kind::WholePath,
                    joins: boundaries.clone(),
                    roots,
                    children: groups.into_iter().flatten().collect(),
                }]
            } else {
                Vec::new()
            }
        } else {
            groups
                .into_iter()
                .next()
                .ok_or(SchemaError::Python("IndexError"))?
        };
        need(
            assessment.proofs.len() == grounds.len()
                && assessment.state
                    == if grounds.is_empty() {
                        State::LegalUnproved
                    } else {
                        State::Proved
                    }
                && obligation.downstream_enforcement_required == grounds.is_empty(),
            "PLAN_MATCH_STATE",
        )?;
        type Pending<'g> = (
            &'g Arc<pietto_project_core::_project::project_single_match::CompiledSingleMatchProof>,
            &'g MatchGround,
            Option<&'g Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>>,
        );
        let mut pending: Vec<Pending> = assessment
            .proofs
            .iter()
            .zip(&grounds)
            .rev()
            .map(|(p, g)| (p, g, None))
            .collect();
        let mut top_refs = Vec::new();
        while let Some((proof, ground, parent)) = pending.pop() {
            need(
                proof.kind == ground.kind
                    && proof.boundaries.len() == ground.joins.len()
                    && proof
                        .boundaries
                        .iter()
                        .zip(&ground.joins)
                        .all(|(a, b)| Value::Address(a.clone()) == *b)
                    && same_roots(&proof.roots, &ground.roots)
                    && proof.children.len() == ground.children.len(),
                "PLAN_PROOF_GROUNDS",
            )?;
            let index = all_images.len();
            need(
                index < plan.all_single_match_proofs.len(),
                "PLAN_PROOF_INVENTORY",
            )?;
            let image = &plan.all_single_match_proofs[index];
            need(
                image.r#ref.kind == "single_match_proof"
                    && image.r#ref.position == index as i64
                    && Arc::ptr_eq(&image.obligation, &obligation.r#ref)
                    && match (&image.parent, parent) {
                        (None, None) => true,
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        _ => false,
                    }
                    && Arc::ptr_eq(&image.source, proof)
                    && {
                        let expected = references_of(&ground.joins, refs)?;
                        image.joins.len() == expected.len()
                            && image
                                .joins
                                .iter()
                                .zip(&expected)
                                .all(|(a, b)| Arc::ptr_eq(a, b))
                    },
                "PLAN_PROOF_IMAGE",
            )?;
            all_images.push(image);
            if parent.is_none() {
                top_refs.push(image.r#ref.clone());
            }
            pending.extend(
                proof
                    .children
                    .iter()
                    .zip(&ground.children)
                    .rev()
                    .map(|(child, expected)| (child, expected, Some(&image.r#ref))),
            );
        }
        need(
            same_references(&obligation.proofs, &top_refs),
            "PLAN_MATCH_PROOFS",
        )?;
    }
    need(
        all_images.len() == plan.all_single_match_proofs.len(),
        "PLAN_PROOF_INVENTORY",
    )?;
    for image in &all_images {
        let children: Vec<_> = all_images
            .iter()
            .filter(|child| {
                child
                    .parent
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(p, &image.r#ref))
            })
            .map(|child| child.r#ref.clone())
            .collect();
        need(
            same_references(&image.children, &children),
            "PLAN_PROOF_CHILDREN",
        )?;
    }
    let query = Value::Address(ir.completed.root.description.query.clone());
    let active = selected_relations(records, compiled_record(records, &query)?)?;
    let selected_by = |joins: &[Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >]| {
        joins
            .iter()
            .any(|j| active.contains(&Value::Address(Address::new(&j.kind, j.position))))
    };
    let selected: Vec<_> = plan
        .all_single_matches
        .iter()
        .filter(|o| selected_by(&o.joins))
        .collect();
    let proof_selection: Vec<_> = plan
        .all_single_match_proofs
        .iter()
        .filter(|p| selected_by(&p.joins))
        .collect();
    need(
        plan.single_matches.len() == selected.len()
            && plan
                .single_matches
                .iter()
                .zip(&selected)
                .all(|(a, b)| Arc::ptr_eq(a, b))
            && plan.single_match_proofs.len() == proof_selection.len()
            && plan
                .single_match_proofs
                .iter()
                .zip(&proof_selection)
                .all(|(a, b)| Arc::ptr_eq(a, b)),
        "PLAN_SELECTED_OBLIGATIONS",
    )?;
    Ok(())
}
