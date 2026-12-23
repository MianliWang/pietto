//! `verify_logical_export` (py 8081-9178): retained inputs compared to the actual source plan,
//! without the exporter. Python's dicts keyed by plan refs are keyed by the refs' `Arc` pointers
//! (the plan keeps every ref alive). `zip(..., strict=True)` checks its lengths after the pairs it
//! could form, as Python does.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, LiteralValue};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLCapture, ProjectSQLDefinition, ProjectSQLExpressionBlockUse, ProjectSQLPlan,
    ProjectSQLPlanRef, ProjectSQLSelectBlock,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as JoinedField;
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, Record, Records, Scalar, ScalarValue, SchemaError, Value,
    declaration_values, scalar_wire, unit_position,
};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;

use super::export::{verify_any_export, verify_predicate_export};
use super::{_hidden_unnest_port, RELATIONS, at, items, length, need, nth, raise};

type R<T> = Result<T, SchemaError>;
type Ref = ProjectSQLPlanRef;

fn k(reference: &Arc<Ref>) -> usize {
    Arc::as_ptr(reference) as usize
}

fn s(text: &str) -> Value {
    Value::str(text)
}

fn a(address: &Address) -> Value {
    Value::Address(address.clone())
}

/// `zip(left, right, strict=True)` once its pairs are done.
fn strict(left: usize, right: usize) -> R<()> {
    if left == right {
        Ok(())
    } else {
        raise("ValueError")
    }
}

fn owner_values(owner: &ProjectDeclarationOccurrence) -> Vec<Value> {
    declaration_values(
        &owner.identity.module_path,
        owner.module_position,
        owner.declaration_position,
        owner.identity.namespace.value(),
        owner.identity.declaration_kind.value(),
        &owner.identity.declared_name,
        owner.let_position,
    )
}

/// `logical(field)` of a JOIN port's field.
fn joined_logical(field: &JoinedField) -> Value {
    match field {
        JoinedField::ProjectIROutputFieldOccurrence(f) => Value::Tuple(vec![
            s(&f.evidence.resolved_type.name),
            s(f.effective_nullability.value()),
        ]),
        JoinedField::ProjectIRJoinedRowField(f) => Value::Tuple(vec![
            s(&f.evidence.resolved_type.name),
            s(f.effective_nullability.value()),
        ]),
    }
}

fn field_logical(
    field: &pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence,
) -> Value {
    Value::Tuple(vec![
        s(&field.evidence.resolved_type.name),
        s(field.effective_nullability.value()),
    ])
}

/// `scalar_wire(value) == scalar_wire(Scalar(tag, raw))` of a literal's value; `None` for SQL
/// NULL.
fn literal_matches(record: &Record, raw: &LiteralValue) -> R<Option<bool>> {
    let (tag, value) = match raw {
        LiteralValue::None => return Ok(None),
        LiteralValue::Bool(b) => ("Bool", ScalarValue::Bool(*b)),
        LiteralValue::Int(i) => (
            "Int",
            ScalarValue::Int(
                (i.decimal_unlimited().parse())
                    .map_err(|_| SchemaError::Python("OverflowError"))?,
            ),
        ),
        LiteralValue::Float(f) => ("Float", ScalarValue::Float(*f)),
        LiteralValue::Decimal(d) => ("Float", ScalarValue::Float(d.to_f64())),
        LiteralValue::Str(t) => ("Text", ScalarValue::Str(t.to_string())),
        LiteralValue::Date(d) => ("Date", ScalarValue::Str(d.isoformat())),
        LiteralValue::DateTime(t) => ("Timestamp", ScalarValue::Str(t.isoformat())),
    };
    if record.address.kind != "literal" {
        return Ok(Some(false));
    }
    let Value::Scalar(actual) = record.get("value")? else {
        return raise("AttributeError");
    };
    let expected = Scalar {
        tag: tag.to_owned(),
        value,
    };
    Ok(Some(scalar_wire(actual)? == scalar_wire(&expected)?))
}

struct Logical<'a> {
    ast: &'a Ast,
    plan: &'a ProjectSQLPlan,
    records: &'a Records,
    references: &'a IndexMap<usize, Address>,
    ports: HashMap<usize, Value>,
    aliases: HashMap<usize, Arc<Ref>>,
    expressions: HashMap<usize, X>,
    block_uses: HashMap<usize, Arc<ProjectSQLExpressionBlockUse>>,
    read_edges: HashSet<usize>,
    terminals: HashMap<usize, Value>,
    source_defs: HashMap<usize, Arc<ProjectSQLDefinition>>,
    captures: HashMap<usize, Arc<ProjectSQLCapture>>,
    plan_blocks: HashMap<usize, Arc<ProjectSQLSelectBlock>>,
    any_inputs: HashMap<usize, Value>,
    predicate_values: HashMap<usize, (Value, Vec<Value>)>,
    literal_addresses: HashMap<usize, Value>,
}

impl<'a> Logical<'a> {
    fn owner(&self, address: &Value, original: &ProjectDeclarationOccurrence) -> R<()> {
        need(
            at(self.records, address)?.values == owner_values(original),
            "RETAINED_DECLARATION",
        )?;
        Ok(())
    }

    fn reference(&self, reference: &Arc<Ref>) -> R<&'a Address> {
        self.references
            .get(&k(reference))
            .ok_or(SchemaError::Python("KeyError"))
    }

    fn unit(&self, reference: &Arc<Ref>) -> R<&'a Record> {
        at(self.records, &a(self.reference(reference)?))
    }

    fn terminal(&self, reference: &Arc<Ref>) -> R<Value> {
        (self.terminals.get(&k(reference)).cloned()).ok_or(SchemaError::Python("KeyError"))
    }

    /// The port records `p.get("owner") == producer`, in record order.
    fn owned_ports(&self, producer: &Value) -> R<Vec<&'a Record>> {
        let mut found = Vec::new();
        for record in self.records.values() {
            if record.address.kind == "port" && record.get("owner")? == producer {
                found.push(record);
            }
        }
        Ok(found)
    }

    /// py: line 8204
    fn port(&self, reference: Option<&Arc<Ref>>) -> R<Value> {
        let mut visited = HashSet::new();
        let mut current = reference.cloned();
        loop {
            let at = current.as_ref().map(k);
            if let Some(port) = at.and_then(|at| self.ports.get(&at)) {
                return Ok(port.clone());
            }
            let next = at.and_then(|at| self.aliases.get(&at));
            need(next.is_some() && visited.insert(at), "RETAINED_PORT_INPUT")?;
            current = next.cloned();
        }
    }

    /// py: line 8213
    fn read(&self, address: &Value, original: Option<&Arc<Ref>>, uses: &[Value]) -> R<()> {
        let record = at(self.records, address)?;
        let ok = record.address.kind == "read"
            && *record.get("port")? == self.port(original)?
            && uses.contains(record.get("use")?)
            && {
                let r#use = at(self.records, record.get("use")?)?;
                super::contains(r#use.get("ports")?, record.get("port")?)?
            };
        need(ok, "RETAINED_READ_INPUT")?;
        // Exact MATCH input occurrence matters when two uses share a producer.
        let join_ports: HashMap<usize, _> = (self.plan.join_ports.iter())
            .map(|p| (k(&p.r#ref), p.clone()))
            .collect();
        let mut current = original.cloned();
        let mut seen = HashSet::new();
        while let Some(reference) = current.clone() {
            let Some(item) = join_ports.get(&k(&reference)) else {
                break;
            };
            if !seen.insert(k(&reference)) {
                break;
            }
            if let Some(input) = &item.input {
                let original_input = (self.plan.join_inputs.iter())
                    .find(|i| Arc::ptr_eq(&i.r#ref, input))
                    .ok_or(SchemaError::Python("StopIteration"))?;
                let r#use = at(self.records, record.get("use")?)?;
                need(
                    *r#use.get("ordinal")? == Value::Int(original_input.ordinal),
                    "RETAINED_READ_OCCURRENCE",
                )?;
                break;
            }
            current = Some(item.source.clone());
        }
        Ok(())
    }

    /// py: line 8240
    fn expression(&mut self, address: &Value, original_ref: &Arc<Ref>, uses: &[Value]) -> R<()> {
        self.predicate_values
            .insert(k(original_ref), (address.clone(), uses.to_vec()));
        let records = self.records;
        let record = at(records, address)?;
        let original = (self.expressions.get(&k(original_ref)).cloned())
            .ok_or(SchemaError::Python("KeyError"))?;
        need(
            !matches!(
                original,
                X::ProjectSQLParameterRead(_)
                    | X::ProjectSQLListOperation(_)
                    | X::ProjectSQLElementReference(_)
                    | X::ProjectSQLAggregateArgumentCall(_)
            ),
            "RETAINED_EXPRESSION_DOMAIN",
        )?;
        let ast = self.ast;
        let (expected, inputs): ((&str, String), Vec<Arc<Ref>>) = match &original {
            X::ProjectSQLAnyReference(o) => {
                let Some(any) = &o.r#use else {
                    return self.read(address, o.port.as_ref(), uses);
                };
                let local = self.any_inputs.get(&k(any));
                let edge = self.block_uses.get(&k(any));
                let definition = edge.and_then(|e| self.source_defs.get(&k(&e.producer)));
                let position = o.position.and_then(|p| usize::try_from(p).ok());
                let ok = match (local, definition, position) {
                    (Some(local), Some(definition), Some(position))
                        if position < definition.exports.len() =>
                    {
                        record.address.kind == "read"
                            && *record.get("role")? == s("any")
                            && record.get("use")? == local
                            && *record.get("port")?
                                == self.port(Some(&definition.exports[position].r#ref))?
                    }
                    _ => false,
                };
                need(ok, "RETAINED_ANY_REFERENCE")?;
                return Ok(());
            }
            X::ProjectSQLCapturedField(o) => {
                // A captured field reads the reading body's input row through that body's own
                // use.
                let capture = self.captures.get(&k(&o.capture)).cloned();
                let index = (capture.as_ref())
                    .and_then(|c| c.edge.fields.iter().position(|f| *f == o.position));
                need(index.is_some(), "RETAINED_CAPTURE_READ")?;
                let (Some(capture), Some(index)) = (capture, index) else {
                    return raise("AssertionError");
                };
                let outer = (self.plan_blocks.get(&k(&capture.block)).cloned())
                    .ok_or(SchemaError::Python("KeyError"))?;
                let reference =
                    (capture.ports.get(index).cloned()).ok_or(SchemaError::Python("IndexError"))?;
                let consumer = (self.references.get(&k(&capture.block))).map_or(Value::None, a);
                let mut outer_uses = Vec::new();
                for r in records.values() {
                    if r.address.kind == "use" && *r.get("consumer")? == consumer {
                        outer_uses.push(r);
                    }
                }
                let position = (outer.inputs.iter()).position(|i| Arc::ptr_eq(i, &reference));
                let ok = outer_uses.len() == 1
                    && position.is_some()
                    && record.address.kind == "read"
                    && *record.get("role")? == s("capture")
                    && *record.get("use")? == a(&outer_uses[0].address)
                    && *record.get("port")?
                        == nth(outer_uses[0].get("ports")?, position.unwrap_or_default())?;
                need(ok, "RETAINED_CAPTURE_READ")?;
                return Ok(());
            }
            X::ProjectSQLLiteral(o) => {
                let ok = match literal_matches(record, &ast.get(o.expression).value)? {
                    None => record.address.kind == "null_literal",
                    Some(ok) => ok,
                };
                need(ok, "RETAINED_LITERAL")?;
                return Ok(());
            }
            X::ProjectSQLBoundLiteral(o) => {
                let ok = match literal_matches(record, &ast.get(o.expression).value)? {
                    None => record.address.kind == "null_literal",
                    Some(ok) => ok,
                };
                need(ok, "RETAINED_LITERAL")?;
                return Ok(());
            }
            X::ProjectSQLReference(_)
            | X::ProjectSQLJoinedReference(_)
            | X::ProjectSQLMatchReference(_)
            | X::ProjectSQLResultReference(_)
            | X::ProjectSQLWindowReference(_) => {
                return self.read(address, original.port(), uses);
            }
            X::ProjectSQLUnary(o) => {
                let operator = ast.get(o.expression).operator.clone();
                if operator == "not" {
                    (("not", "not".to_owned()), vec![o.operand.clone()])
                } else {
                    (("unary", operator), vec![o.operand.clone()])
                }
            }
            X::ProjectSQLBinary(o) => (
                ("binary", ast.get(o.expression).operator.clone()),
                vec![o.left.clone(), o.right.clone()],
            ),
            X::ProjectSQLComparison(o) => (
                ("comparison", ast.get(o.expression).operator.clone()),
                vec![o.left.clone(), o.right.clone()],
            ),
            X::ProjectSQLIsNull(o) => (
                (
                    "null_test",
                    if ast.get(o.expression).negated {
                        "is_not_null"
                    } else {
                        "is_null"
                    }
                    .to_owned(),
                ),
                vec![o.value.clone()],
            ),
            X::ProjectSQLBetween(o) => (
                ("between", "between".to_owned()),
                vec![o.value.clone(), o.lower.clone(), o.upper.clone()],
            ),
            X::ProjectSQLScalarCall(o) => (
                ("scalar_call", o.callee_symbol.name.clone()),
                o.arguments.clone(),
            ),
            X::ProjectSQLConditional(o) => (
                ("conditional", "if_else".to_owned()),
                vec![
                    o.when_true.clone(),
                    o.condition.clone(),
                    o.when_false.clone(),
                ],
            ),
            X::ProjectSQLMembership(o) => (
                (
                    "membership",
                    if ast.get(o.expression).negated {
                        "not_in"
                    } else {
                        "in"
                    }
                    .to_owned(),
                ),
                std::iter::once(o.value.clone())
                    .chain(o.options.iter().cloned())
                    .collect(),
            ),
            X::ProjectSQLCast(o) => (
                (
                    "cast",
                    format!(
                        "int_to_{}",
                        ast.get(ast.get(o.expression).target).name.to_lowercase()
                    ),
                ),
                vec![o.value.clone()],
            ),
            X::ProjectSQLRelationExists(_) => (("exists", "exists".to_owned()), vec![]),
            X::ProjectSQLAny(o) => (("exists", "exists".to_owned()), vec![o.predicate.clone()]),
            X::ProjectSQLRelationScalar(_) => (("scalar", "scalar".to_owned()), vec![]),
            X::ProjectSQLRelationMembership(o) => (
                (
                    "relation_membership",
                    if ast.get(o.expression).negated {
                        "not_in"
                    } else {
                        "in"
                    }
                    .to_owned(),
                ),
                vec![o.value.clone()],
            ),
            _ => return super::fail("COMPILED_RETAINED_EXPRESSION_DOMAIN"),
        };
        let ok = record.address.kind == "operation"
            && *record.get("operator")? == Value::Tuple(vec![s(expected.0), s(&expected.1)])
            && length(record.get("operands")?)? == inputs.len();
        need(ok, "RETAINED_EXPRESSION")?;
        let block_read = match &original {
            X::ProjectSQLRelationExists(o) => Some(o.r#use.clone()),
            X::ProjectSQLRelationScalar(o) => Some(o.r#use.clone()),
            X::ProjectSQLRelationMembership(o) => Some(o.r#use.clone()),
            X::ProjectSQLAny(o) => Some(o.r#use.clone()),
            _ => None,
        };
        let any = matches!(original, X::ProjectSQLAny(_));
        if let Some(read) = &block_read {
            // The one block use of this read names the actual plan edge's consumer, producer
            // terminal and read column.
            let edge = self.block_uses.get(&k(read)).cloned();
            let mut described = Vec::new();
            for r in records.values() {
                if r.address.kind == "expression_block_use" && r.get("operation")? == address {
                    described.push(r);
                }
            }
            let ok = match &edge {
                Some(edge) if !self.read_edges.contains(&k(read)) && described.len() == 1 => {
                    let mut consumers: Vec<&Value> = Vec::new();
                    for r#use in uses {
                        let consumer = at(records, r#use)?.get("consumer")?;
                        if !consumers.contains(&consumer) {
                            consumers.push(consumer);
                        }
                    }
                    let one = described[0].get("consumer")?;
                    consumers == [one]
                        && *described[0].get("producer")?
                            == self
                                .terminals
                                .get(&k(&edge.producer))
                                .cloned()
                                .unwrap_or(Value::None)
                        && *described[0].get("column")?
                            == edge.edge.column.map_or(Value::None, Value::Int)
                }
                _ => false,
            };
            need(ok, "RETAINED_BLOCK_READ")?;
            // A capturing let's records name the reading body's ports of each captured input,
            // in line order.
            let block = a(&described[0].address);
            let mut actual = Vec::new();
            for r in records.values() {
                if r.address.kind == "capture_use" && *r.get("read")? == block {
                    actual.push(r.values.clone());
                }
            }
            let mut expected = Vec::new();
            for capture in
                (self.plan.captures.iter()).filter(|c| Arc::ptr_eq(&c.read, original_ref))
            {
                let mut ports = Vec::new();
                for reference in &capture.ports {
                    ports.push(self.port(Some(reference))?);
                }
                expected.push(vec![
                    block.clone(),
                    Value::Int(capture.edge.capture.ordinal),
                    Value::Tuple(ports),
                ]);
            }
            need(actual == expected, "RETAINED_CAPTURE")?;
            self.read_edges.insert(k(read));
            if any {
                self.any_inputs.insert(k(read), block);
            }
        }
        let operands = items(record.get("operands")?)?.into_owned();
        let mut result = Ok(());
        for (child, reference) in operands.iter().zip(&inputs) {
            result = self.expression(child, reference, uses);
            if result.is_err() {
                break;
            }
        }
        if any && let Some(read) = &block_read {
            self.any_inputs.remove(&k(read));
        }
        result?;
        strict(operands.len(), inputs.len())
    }

    /// py: line 8466
    fn outputs(&self, record: &Record) -> R<Vec<&'a Record>> {
        let mut result = Vec::new();
        for address in items(record.get("outputs")?)?.iter() {
            result.push(at(self.records, address)?);
        }
        let mut ok = true;
        for (i, p) in result.iter().enumerate() {
            ok = p.address.kind == "port"
                && *p.get("owner")? == a(&record.address)
                && *p.get("ordinal")? == Value::Int(i as i64);
            if !ok {
                break;
            }
        }
        need(ok, "RETAINED_OUTPUTS")?;
        Ok(result)
    }

    /// py: line 8478
    fn uses(&self, record: &Record, producers: &[Value]) -> R<Vec<Value>> {
        let mut actual = Vec::new();
        for r in self.records.values() {
            if r.address.kind == "use" && *r.get("consumer")? == a(&record.address) {
                actual.push(r);
            }
        }
        need(actual.len() == producers.len(), "RETAINED_USES")?;
        for (i, (r#use, producer)) in actual.iter().zip(producers).enumerate() {
            let expected: Vec<Value> = (self.owned_ports(producer)?.iter())
                .map(|p| a(&p.address))
                .collect();
            let ok = *r#use.get("ordinal")? == Value::Int(i as i64)
                && r#use.get("producer")? == producer
                && *r#use.get("ports")? == Value::Tuple(expected);
            need(ok, "RETAINED_USE_INPUT")?;
        }
        Ok(actual.iter().map(|r| a(&r.address)).collect())
    }

    /// The sources loop (py 8496-8592).
    fn sources(&mut self) -> R<()> {
        use pietto_emit::_project::project_sql_emission_contract::source_family;
        use pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport as F;
        let plan = self.plan;
        for source in &plan.sources {
            let record = self.unit(&source.r#ref)?;
            let family = source_family(self.ast, source).map_or(Value::None, s);
            let ok = record.address.kind == "source"
                && *record.get("family")? == family
                && *record.get("namespace")? == Value::None
                && *record.get("name")? == Value::None;
            need(ok, "RETAINED_SOURCE")?;
            self.owner(record.get("declaration")?, &source.source.owner())?;
            let fields: Vec<_> = (plan.source_ports.iter())
                .filter(|p| Arc::ptr_eq(&p.owner, &source.r#ref))
                .collect();
            let described_ports = self.owned_ports(&a(&record.address))?;
            let record_fields = items(record.get("fields")?)?.into_owned();
            need(
                fields.len() == record_fields.len() && record_fields.len() == described_ports.len(),
                "RETAINED_SOURCE_FIELDS",
            )?;
            for (i, ((original, address), described)) in fields
                .iter()
                .zip(&record_fields)
                .zip(&described_ports)
                .enumerate()
            {
                let field = at(self.records, address)?;
                let logical = field_logical(&original.field);
                let ok = field.address.kind == "field"
                    && *field.get("source")? == a(&record.address)
                    && *field.get("ordinal")? == Value::Int(i as i64)
                    && *field.get("label")? == s(&original.field.evidence.name)
                    && *field.get("logical")? == logical
                    && *field.get("column")? == Value::None
                    && *field.get("physical")? == Value::None;
                need(ok, "RETAINED_SOURCE_FIELD")?;
                let ok =
                    described.get("source")? == address && *described.get("logical")? == logical;
                need(ok, "RETAINED_SOURCE_PORT")?;
                self.ports.insert(k(&original.r#ref), a(&described.address));
            }
            let definition = (self.source_defs.get(&k(&source.r#ref)).cloned())
                .ok_or(SchemaError::Python("KeyError"))?;
            for (original, described) in definition.exports.iter().zip(&described_ports) {
                self.ports.insert(k(&original.r#ref), a(&described.address));
            }
            strict(definition.exports.len(), described_ports.len())?;
            let mut original_keys = Vec::new();
            let mut seen_supports = HashSet::new();
            for unique in &definition.entry.active_properties().relational.keys {
                for evidence in &unique.supports {
                    let F::CandidateKeyFact(evidence) = evidence else {
                        return super::fail("COMPILED_RETAINED_KEY_AUTHORITY");
                    };
                    for support in &evidence.supports {
                        if seen_supports.insert(Arc::as_ptr(support) as usize) {
                            original_keys.push(support.clone());
                        }
                    }
                }
            }
            let mut actual_keys = Vec::new();
            for r in self.records.values() {
                if r.address.kind == "source_unique" && *r.get("source")? == a(&record.address) {
                    actual_keys.push(r);
                }
            }
            need(
                actual_keys.len() == original_keys.len(),
                "RETAINED_KEY_INVENTORY",
            )?;
            for (actual, original) in actual_keys.iter().zip(&original_keys) {
                self.owner(actual.get("shape")?, &original.declaration.shape_occurrence)?;
                let ok = *actual.get("position")?
                    == Value::Int(original.identity.declaration.shape_item_position)
                    && *actual.get("fields")? == {
                        let mut fields = Vec::new();
                        for d in &original.determinants {
                            let position =
                                usize::try_from(d.source_field_identity().field_position)
                                    .map_err(|_| SchemaError::Python("IndexError"))?;
                            let port = (described_ports.get(position))
                                .ok_or(SchemaError::Python("IndexError"))?;
                            fields.push(a(&port.address));
                        }
                        Value::Tuple(fields)
                    }
                    && [
                        actual.get("null_policy")?,
                        actual.get("origin")?,
                        actual.get("trust")?,
                        actual.get("enforcement")?,
                    ] == [
                        &s(original.null_policy.value()),
                        &s(original.origin.value()),
                        &s(original.trust.value()),
                        &s(original.enforcement.value()),
                    ];
                need(ok, "RETAINED_KEY")?;
            }
            self.terminals.insert(k(&source.r#ref), a(&record.address));
        }
        Ok(())
    }

    /// One definition of the definitions loop (py 8594-9131).
    fn definition(&mut self, definition: &Arc<ProjectSQLDefinition>, inline: bool) -> R<()> {
        let plan = self.plan;
        let mine = |reference: &Arc<Ref>| Arc::ptr_eq(reference, &definition.r#ref);
        let unnests: Vec<_> = plan
            .unnests
            .iter()
            .filter(|u| mine(&u.definition))
            .collect();
        if !unnests.is_empty() {
            need(unnests.len() == 1, "RETAINED_UNNEST")?;
            let original = unnests[0];
            let mut matches = Vec::new();
            for r in self.records.values() {
                if r.address.kind == "unnest"
                    && nth(r.get("layout")?, 2)? == a(self.reference(&original.join)?)
                    && *r.get("position")? == Value::Int(original.r#ref.position)
                {
                    matches.push(r);
                }
            }
            need(matches.len() == 1, "RETAINED_UNNEST")?;
            let record = matches[0];
            self.owner(record.get("owner")?, &definition.entry.owner())?;
            let described_outputs = self.outputs(record)?;
            need(
                definition.exports.len() == described_outputs.len(),
                "RETAINED_UNNEST_OUTPUTS",
            )?;
            for (original_port, described) in definition.exports.iter().zip(&described_outputs) {
                need(
                    *described.get("logical")? == field_logical(&original_port.field),
                    "RETAINED_UNNEST_OUTPUT",
                )?;
                self.ports
                    .insert(k(&original_port.r#ref), a(&described.address));
            }
            self.terminals
                .insert(k(&definition.r#ref), a(&record.address));
            return Ok(());
        }
        // A capturing let is FROM, WHERE and SELECT rows only, all inline.
        let ok = !inline
            || (!((plan.set_bodies.iter()).any(|v| mine(&v.definition))
                || (plan.joins.iter()).any(|j| mine(&j.definition))
                || (plan.result_boundaries.iter()).any(|b| mine(&b.definition)))
                && (plan.blocks.iter())
                    .filter(|b| mine(&b.definition))
                    .all(|b| !matches!(b.kind.value(), "aggregate" | "window")));
        need(ok, "RETAINED_INLINE")?;
        let mut previous: Option<Value> = None;
        let sets: Vec<_> = plan
            .set_bodies
            .iter()
            .filter(|v| mine(&v.definition))
            .collect();
        if let Some(original) = sets.first() {
            let record = self.unit(&original.r#ref)?;
            self.owner(record.get("owner")?, &definition.entry.owner())?;
            let mut operands = Vec::new();
            for reference in &original.operands {
                operands.push(
                    (plan.set_operands.iter())
                        .find(|o| Arc::ptr_eq(&o.r#ref, reference))
                        .ok_or(SchemaError::Python("StopIteration"))?,
                );
            }
            let mut producers = Vec::new();
            for operand in &operands {
                producers.push(self.terminal(&operand.producer)?);
            }
            let input_uses = self.uses(record, &producers)?;
            let ok = record.address.kind == "set"
                && *record.get("kind")? == s(original.kind.value())
                && *record.get("quantifier")? == s(original.quantifier.value())
                && *record.get("operands")? == Value::Tuple(input_uses.clone());
            need(ok, "RETAINED_SET")?;
            let outputs = self.outputs(record)?;
            for (original_port, described) in definition.exports.iter().zip(&outputs) {
                need(
                    *described.get("logical")? == field_logical(&original_port.field),
                    "RETAINED_SET_OUTPUT",
                )?;
                let value = at(self.records, described.get("source")?)?;
                let ok = value.address.kind == "set_value"
                    && *value.get("owner")? == a(&record.address)
                    && length(value.get("inputs")?)? == input_uses.len();
                need(ok, "RETAINED_SET_VALUE")?;
                let inputs = items(value.get("inputs")?)?.into_owned();
                for (address, r#use) in inputs.iter().zip(&input_uses) {
                    let actual = at(self.records, address)?;
                    let ok = actual.address.kind == "read"
                        && actual.get("use")? == r#use
                        && *actual.get("port")? == {
                            let ports = at(self.records, r#use)?.get("ports")?;
                            index(ports, described.get("ordinal")?)?
                        };
                    need(ok, "RETAINED_SET_INPUT")?;
                }
                strict(inputs.len(), input_uses.len())?;
                self.ports
                    .insert(k(&original_port.r#ref), a(&described.address));
            }
            strict(definition.exports.len(), outputs.len())?;
            self.terminals
                .insert(k(&definition.r#ref), a(&record.address));
            return Ok(());
        }
        for join in plan.joins.iter().filter(|j| mine(&j.definition)) {
            let record = self.unit(&join.r#ref)?;
            self.owner(record.get("owner")?, &definition.entry.owner())?;
            let mut originals = Vec::new();
            for reference in [&join.inputs.0, &join.inputs.1] {
                originals.push(
                    (plan.join_inputs.iter())
                        .find(|i| Arc::ptr_eq(&i.r#ref, reference))
                        .ok_or(SchemaError::Python("StopIteration"))?,
                );
            }
            let mut parents = Vec::new();
            for input in &originals {
                parents.push(match (&input.predecessor, &input.producer) {
                    (Some(predecessor), _) => a(self.reference(predecessor)?),
                    (None, Some(producer)) => self.terminal(producer)?,
                    (None, None) => return raise("KeyError"),
                });
            }
            let input_uses = self.uses(record, &parents)?;
            let ok = record.address.kind == "join"
                && *record.get("kind")? == s(join.kind.value())
                && *record.get("ordinal")? == Value::Int(join.position)
                && *record.get("inputs")? == Value::Tuple(input_uses.clone());
            need(ok, "RETAINED_JOIN")?;
            for (original, r#use) in originals.iter().zip(&input_uses) {
                let ports = items(at(self.records, r#use)?.get("ports")?)?.into_owned();
                for (reference, address) in original.ports.iter().zip(&ports) {
                    self.ports.insert(k(reference), address.clone());
                }
                strict(original.ports.len(), ports.len())?;
            }
            let expected: Vec<_> = (plan.relationship_matches.iter())
                .filter(|e| Arc::ptr_eq(&e.join, &join.r#ref))
                .collect();
            let equalities = items(record.get("equalities")?)?.into_owned();
            need(
                expected.len() == equalities.len(),
                "RETAINED_JOIN_EQUALITIES",
            )?;
            for (original, address) in expected.iter().zip(&equalities) {
                let equality = at(self.records, address)?;
                self.read(equality.get("left")?, Some(&original.left), &input_uses)?;
                self.read(equality.get("right")?, Some(&original.right), &input_uses)?;
            }
            let predicate = record.get("predicate")?.clone();
            need(
                join.on.is_none() == (predicate == Value::None),
                "RETAINED_JOIN_PREDICATE",
            )?;
            if let Some(on) = &join.on {
                self.expression(&predicate, on, &input_uses)?;
            }
            let outputs = self.outputs(record)?;
            for (reference, described) in join.outputs.iter().zip(&outputs) {
                let original = (plan.join_ports.iter())
                    .find(|p| Arc::ptr_eq(&p.r#ref, reference))
                    .ok_or(SchemaError::Python("StopIteration"))?;
                need(
                    *described.get("logical")? == joined_logical(&original.field),
                    "RETAINED_JOIN_OUTPUT",
                )?;
                if _hidden_unnest_port(self.records, described)? {
                    let port = (self.ports.get(&k(&original.source)).cloned())
                        .ok_or(SchemaError::Python("KeyError"))?;
                    need(*described.get("source")? == port, "RETAINED_UNNEST_HIDDEN")?;
                    self.ports.insert(k(reference), a(&described.address));
                    continue;
                }
                let value = at(self.records, described.get("source")?)?;
                let ok = value.address.kind == "join_value"
                    && *value.get("owner")? == a(&record.address);
                need(ok, "RETAINED_JOIN_VALUE")?;
                self.read(value.get("input")?, Some(&original.source), &input_uses)?;
                self.ports.insert(k(reference), a(&described.address));
            }
            strict(join.outputs.len(), outputs.len())?;
            previous = Some(a(&record.address));
        }
        let mut previous = match previous {
            Some(previous) => previous,
            None => {
                let inputs: Vec<_> = plan
                    .input_uses
                    .iter()
                    .filter(|u| mine(&u.consumer))
                    .collect();
                need(inputs.len() == 1, "RETAINED_INPUT")?;
                self.terminal(&inputs[0].producer)?
            }
        };
        for block in plan.blocks.iter().filter(|b| mine(&b.definition)) {
            previous = self.block(definition, block, &previous, inline)?;
        }
        let boundaries: Vec<_> = (plan.result_boundaries.iter())
            .filter(|b| mine(&b.definition))
            .cloned()
            .collect();
        if !boundaries.is_empty() {
            previous = self.results(definition, &boundaries, &previous)?;
        }
        self.terminals
            .insert(k(&definition.r#ref), previous.clone());
        let outputs = self.outputs(at(self.records, &previous)?)?;
        for (original, described) in definition.exports.iter().zip(&outputs) {
            self.ports.insert(k(&original.r#ref), a(&described.address));
        }
        strict(definition.exports.len(), outputs.len())
    }

    /// One block of a definition (py 8742-9035): its record address.
    fn block(
        &mut self,
        definition: &ProjectSQLDefinition,
        block: &Arc<ProjectSQLSelectBlock>,
        previous: &Value,
        inline: bool,
    ) -> R<Value> {
        use pietto_emit::_project::project_sql_emission_aggregation::function_name;
        use pietto_plan::_project::project_sql_plan_aggregation::aggregate_call;
        let plan = self.plan;
        let ast = self.ast;
        let record = self.unit(&block.r#ref)?;
        self.owner(record.get("owner")?, &definition.entry.owner())?;
        let input_uses = self.uses(record, std::slice::from_ref(previous))?;
        need(record.get("input")? == previous, "RETAINED_BLOCK_INPUT")?;
        let incoming = items(at(self.records, &input_uses[0])?.get("ports")?)?.into_owned();
        for (reference, address) in block.inputs.iter().zip(&incoming) {
            self.ports.insert(k(reference), address.clone());
        }
        strict(block.inputs.len(), incoming.len())?;
        let actual_outputs = self.outputs(record)?;
        need(
            actual_outputs.len() == block.exports.len(),
            "RETAINED_BLOCK_OUTPUTS",
        )?;
        let in_block = |reference: &Arc<Ref>| Arc::ptr_eq(reference, &block.r#ref);
        match block.kind.value() {
            "aggregate" => {
                let original = (plan.aggregations.iter())
                    .find(|g| in_block(&g.block))
                    .ok_or(SchemaError::Python("StopIteration"))?;
                let ok = record.address.kind == "aggregate"
                    && *record.get("mode")? == s(original.mode.value());
                need(ok, "RETAINED_AGGREGATE")?;
                let keys: Vec<_> = (plan.group_keys.iter())
                    .filter(|g| Arc::ptr_eq(&g.aggregation, &original.r#ref))
                    .collect();
                let aggregates: Vec<_> = (plan.aggregates.iter())
                    .filter(|v| Arc::ptr_eq(&v.aggregation, &original.r#ref))
                    .collect();
                let record_keys = items(record.get("keys")?)?.into_owned();
                let ok = record_keys.len() == keys.len()
                    && length(record.get("values")?)? == aggregates.len();
                need(ok, "RETAINED_AGGREGATE_INVENTORY")?;
                for (group, address) in keys.iter().zip(&record_keys) {
                    self.read(address, Some(&group.input), &input_uses)?;
                }
                let values = items(record.get("values")?)?.into_owned();
                for (item, address) in aggregates.iter().zip(&values) {
                    let value = at(self.records, address)?;
                    let function = function_name(ast, &item.source).map_or(Value::None, |f| s(&f));
                    let ok = value.address.kind == "aggregate_value"
                        && *value.get("function")? == function
                        && length(value.get("arguments")?)? == item.arguments.len()
                        && length(value.get("order_by")?)? == item.order_by.len();
                    need(ok, "RETAINED_AGGREGATE_VALUE")?;
                    let arguments = items(value.get("arguments")?)?.into_owned();
                    for (address, reference) in arguments.iter().zip(&item.arguments) {
                        self.expression(address, reference, &input_uses)?;
                    }
                    strict(arguments.len(), item.arguments.len())?;
                    let order_by = items(value.get("order_by")?)?.into_owned();
                    for (position, (address, reference)) in
                        order_by.iter().zip(&item.order_by).enumerate()
                    {
                        let order = at(self.records, address)?;
                        let call = aggregate_call(ast, &item.source);
                        let authored = (ast.get(call).aggregate_order_by.get(position))
                            .ok_or(SchemaError::Python("IndexError"))?;
                        let direction = ast.get(*authored).direction.clone();
                        need(
                            *order.get("direction")? == s(direction.as_deref().unwrap_or("asc")),
                            "RETAINED_AGGREGATE_ORDER",
                        )?;
                        self.expression(order.get("value")?, reference, &input_uses)?;
                    }
                    strict(order_by.len(), item.order_by.len())?;
                }
            }
            "window" => {
                need(record.address.kind == "window", "RETAINED_WINDOW")?;
                let windows: Vec<_> = plan.windows.iter().filter(|w| in_block(&w.block)).collect();
                let values = items(record.get("values")?)?.into_owned();
                need(
                    values.len() == block.inputs.len() + windows.len(),
                    "RETAINED_WINDOW_INVENTORY",
                )?;
                // Full policy/argument correspondence is checked below after the same original
                // pre-window inputs have been established.
                let rest = &values[block.inputs.len()..];
                for (original, address) in windows.iter().zip(rest) {
                    self.window(record, original, address, &input_uses)?;
                }
                strict(windows.len(), rest.len())?;
            }
            _ => {
                let ok = record.address.kind == "row"
                    && *record.get("stage")? == s(block.kind.value())
                    && (*unit_position(record)? == Value::None) == inline;
                need(ok, "RETAINED_ROW")?;
                let mut projections = HashMap::new();
                for p in plan.projections.iter().filter(|p| in_block(&p.block)) {
                    projections.insert(k(&p.export), p.expression.clone());
                }
                let mut carried = HashMap::new();
                for p in plan
                    .aggregate_projections
                    .iter()
                    .filter(|p| in_block(&p.block))
                {
                    carried.insert(k(&p.export), p.input.clone());
                }
                for p in plan
                    .window_projections
                    .iter()
                    .filter(|p| in_block(&p.block))
                {
                    carried.insert(k(&p.export), p.input.clone());
                }
                let mut lets = HashMap::new();
                for p in &plan.let_values {
                    if in_block(let_block(&p.site)) {
                        lets.insert(k(&p.port), p.expression.clone());
                    }
                }
                for (reference, described) in block.exports.iter().zip(&actual_outputs) {
                    let value = described.get("source")?;
                    if let Some(expression) = projections.get(&k(reference)) {
                        self.expression(value, expression, &input_uses)?;
                    } else if let Some(expression) = lets.get(&k(reference)) {
                        self.expression(value, expression, &input_uses)?;
                    } else if let Some(input) = carried.get(&k(reference)) {
                        self.read(value, Some(input), &input_uses)?;
                    } else {
                        let alias = (self.aliases.get(&k(reference)).cloned())
                            .ok_or(SchemaError::Python("KeyError"))?;
                        self.read(value, Some(&alias), &input_uses)?;
                    }
                }
                let filters: Vec<_> = (plan.filters.iter())
                    .filter(|f| in_block(filter_block(&f.site)))
                    .collect();
                let predicate = record.get("predicate")?.clone();
                need(
                    filters.len() <= 1 && filters.is_empty() == (predicate == Value::None),
                    "RETAINED_FILTER",
                )?;
                if let Some(filter) = filters.first() {
                    self.expression(&predicate, &filter.predicate, &input_uses)?;
                }
            }
        }
        for (reference, described) in block.exports.iter().zip(&actual_outputs) {
            self.ports.insert(k(reference), a(&described.address));
        }
        Ok(a(&record.address))
    }

    /// One window value of a window block (py 8812-8955).
    fn window(
        &mut self,
        record: &Record,
        original: &pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindow,
        address: &Value,
        input_uses: &[Value],
    ) -> R<()> {
        use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as F;
        let plan = self.plan;
        let ast = self.ast;
        let value = at(self.records, address)?;
        let ok = value.address.kind == "window_value"
            && *value.get("function")? == s(&original.function.name)
            && *value.get("selected")? == Value::Bool(original.selected.is_some());
        need(ok, "RETAINED_WINDOW_VALUE")?;
        let policy = (plan.window_policies.iter())
            .find(|p| Arc::ptr_eq(&p.r#ref, &original.policy))
            .cloned()
            .ok_or(SchemaError::Python("StopIteration"))?;
        let specification = at(self.records, value.get("specification")?)?;
        let original_uses: Vec<_> = (plan.window_uses.iter())
            .filter(|u| Arc::ptr_eq(&u.window, &original.r#ref))
            .cloned()
            .collect();
        let partition_uses: Vec<_> = (original_uses.iter())
            .filter(|u| u.role.value() == "window_partition")
            .collect();
        let order_uses: Vec<_> = (original_uses.iter())
            .filter(|u| u.role.value() == "window_order")
            .collect();
        let partition = items(specification.get("partition")?)?.into_owned();
        need(
            partition.len() == partition_uses.len()
                && length(specification.get("ordering")?)? == order_uses.len(),
            "RETAINED_WINDOW_INPUTS",
        )?;
        let ordering = items(specification.get("ordering")?)?.into_owned();
        for (address, item) in partition.iter().zip(&partition_uses) {
            self.read(address, item.input.as_ref(), input_uses)?;
        }
        for (triple, item) in ordering.iter().zip(&order_uses) {
            let [address, direction, nulls] = &*items(triple)? else {
                return raise("ValueError");
            };
            self.read(address, item.input.as_ref(), input_uses)?;
            let expected = (usize::try_from(item.role_position).ok())
                .and_then(|p| policy.orders.get(p))
                .ok_or(SchemaError::Python("IndexError"))?;
            need(
                *direction == s(&expected.effective_direction) && *nulls == Value::None,
                "RETAINED_WINDOW_ORDER",
            )?;
        }
        let resolved = match &policy.specification.frame {
            F::ValidatedFrame(frame) => frame.resolved.clone(),
            F::ValidatedFrameNotApplicable(frame) => frame.resolved.clone(),
        };
        let mut frame = Value::None;
        if let Some(unit) = resolved.unit {
            let (Some(start), Some(end)) = (resolved.start, resolved.end) else {
                return super::fail("COMPILED_RETAINED_WINDOW_FRAME");
            };
            let mut bounds = Vec::new();
            for bound in [start, end] {
                let bound = ast.get(bound);
                let offset = match bound.offset {
                    None => Value::None,
                    Some(offset) => (self.literal_addresses.get(&offset.raw().index()).cloned())
                        .ok_or(SchemaError::Python("KeyError"))?,
                };
                bounds.push(Value::Tuple(vec![s(bound.kind.value()), offset]));
            }
            let end = bounds.pop().unwrap_or(Value::None);
            let start = bounds.pop().unwrap_or(Value::None);
            frame = Value::Tuple(vec![
                s(unit.value()),
                start,
                end,
                resolved
                    .exclusion
                    .as_ref()
                    .map_or(Value::None, |e| s(e.value())),
            ]);
        }
        need(
            *specification.get("frame")? == frame,
            "RETAINED_WINDOW_FRAME",
        )?;
        let named = specification.get("named")?;
        need(
            (*named == Value::None) == policy.named_use.is_none(),
            "RETAINED_WINDOW_NAMED",
        )?;
        if *named != Value::None {
            need(
                super::contains(record.get("definitions")?, named)?,
                "RETAINED_WINDOW_NAMED",
            )?;
            let definition_spec = at(self.records, at(self.records, named)?.get("specification")?)?;
            let ports = |values: &Value| -> R<Vec<Value>> {
                let mut found = Vec::new();
                for address in items(values)?.iter() {
                    found.push(at(self.records, address)?.get("port")?.clone());
                }
                Ok(found)
            };
            let triples = |values: &Value| -> R<Vec<Vec<Value>>> {
                let mut found = Vec::new();
                for triple in items(values)?.iter() {
                    let [address, direction, nulls] = &*items(triple)? else {
                        return raise("ValueError");
                    };
                    found.push(vec![
                        at(self.records, address)?.get("port")?.clone(),
                        direction.clone(),
                        nulls.clone(),
                    ]);
                }
                Ok(found)
            };
            let ok = *definition_spec.get("named")? == Value::None
                && *definition_spec.get("frame")? == frame
                && ports(definition_spec.get("partition")?)?
                    == ports(specification.get("partition")?)?
                && triples(definition_spec.get("ordering")?)?
                    == triples(specification.get("ordering")?)?;
            need(ok, "RETAINED_WINDOW_NAMED_INPUTS")?;
        }
        let arguments: Vec<_> = (plan.window_arguments.iter())
            .filter(|w| Arc::ptr_eq(&w.window, &original.r#ref))
            .collect();
        let described = items(value.get("arguments")?)?.into_owned();
        need(
            arguments.len() == described.len(),
            "RETAINED_WINDOW_ARGUMENTS",
        )?;
        for (argument, pair) in arguments.iter().zip(&described) {
            let [role, address] = &*items(pair)? else {
                return raise("ValueError");
            };
            need(
                *role == s(argument.role.value()),
                "RETAINED_WINDOW_ARGUMENT_ROLE",
            )?;
            match &argument.r#use {
                None => {
                    let literal = (self
                        .literal_addresses
                        .get(&argument.expression.raw().index()))
                    .ok_or(SchemaError::Python("KeyError"))?;
                    need(address == literal, "RETAINED_WINDOW_ARGUMENT_LITERAL")?;
                }
                Some(reference) => {
                    let r#use = (original_uses.iter())
                        .find(|u| Arc::ptr_eq(&u.r#ref, reference))
                        .ok_or(SchemaError::Python("StopIteration"))?;
                    self.read(address, r#use.input.as_ref(), input_uses)?;
                }
            }
        }
        Ok(())
    }

    /// The result boundaries of a definition (py 9036-9126): their record address.
    fn results(
        &mut self,
        definition: &ProjectSQLDefinition,
        boundaries: &[Arc<
            pietto_plan::_project::project_sql_plan_results::ProjectSQLResultBoundary,
        >],
        previous: &Value,
    ) -> R<Value> {
        use pietto_emit::_project::project_sql_emission_results::_same_order_expression;
        let plan = self.plan;
        let ast = self.ast;
        let record = self.unit(&boundaries[0].r#ref)?;
        self.owner(record.get("owner")?, &definition.entry.owner())?;
        let mut all = true;
        for boundary in boundaries {
            if *self.reference(&boundary.r#ref)? != record.address {
                all = false;
                break;
            }
        }
        need(all, "RETAINED_RESULT_BOUNDARIES")?;
        let input_uses = self.uses(record, std::slice::from_ref(previous))?;
        let ok = record.address.kind == "result"
            && record.get("input")? == previous
            && *record.get("distinct")?
                == Value::Bool(boundaries.iter().any(|b| b.kind.value() == "distinct"));
        need(ok, "RETAINED_RESULT")?;
        let incoming = items(at(self.records, &input_uses[0])?.get("ports")?)?.into_owned();
        for boundary in boundaries {
            for references in [&boundary.inputs, &boundary.outputs] {
                for (reference, address) in references.iter().zip(&incoming) {
                    self.ports.insert(k(reference), address.clone());
                }
                strict(references.len(), incoming.len())?;
            }
        }
        let within =
            |reference: &Arc<Ref>| boundaries.iter().any(|b| Arc::ptr_eq(&b.r#ref, reference));
        let mut order_items = Vec::new();
        for order in plan.orders.iter().filter(|o| within(&o.boundary)) {
            for reference in &order.items {
                order_items.push(
                    (plan.order_items.iter())
                        .find(|i| Arc::ptr_eq(&i.r#ref, reference))
                        .cloned()
                        .ok_or(SchemaError::Python("StopIteration"))?,
                );
            }
        }
        let ordering = items(record.get("ordering")?)?.into_owned();
        need(
            ordering.len() == order_items.len(),
            "RETAINED_ORDER_INVENTORY",
        )?;
        for (pair, item) in ordering.iter().zip(&order_items) {
            use pietto_emit::_project::project_sql_emission_results::{
                bound_int_key, compiled_order_key,
            };
            let operation = compiled_order_key(pair)?;
            let [address, direction, ..] = &*items(pair)? else {
                return raise("ValueError");
            };
            let ordered = (plan.order_expressions.iter())
                .find(|e| Arc::ptr_eq(&e.r#ref, &item.expression))
                .cloned()
                .ok_or(SchemaError::Python("StopIteration"))?;
            let order = (plan.orders.iter())
                .find(|o| Arc::ptr_eq(&o.r#ref, &item.ordering))
                .cloned()
                .ok_or(SchemaError::Python("StopIteration"))?;
            let authored = s(item.source.direction.value());
            if let Some(operation) = operation {
                let Some((expected, usage)) = bound_int_key(ast, plan, item) else {
                    return super::fail("COMPILED_RETAINED_ORDER");
                };
                need(
                    expected == operation
                        && *direction == authored
                        && Arc::ptr_eq(&usage.scope, &order.boundary),
                    "RETAINED_ORDER",
                )?;
                self.read(address, Some(&usage.ports[0]), &input_uses)?;
            } else if let Some(input) = &ordered.r#use {
                let original_use = (plan.order_uses.iter())
                    .find(|u| Arc::ptr_eq(&u.r#ref, input))
                    .cloned()
                    .ok_or(SchemaError::Python("StopIteration"))?;
                need(
                    original_use.ports.len() == 1
                        && original_use.requirement.is_none()
                        && *direction == authored,
                    "RETAINED_ORDER",
                )?;
                self.read(address, Some(&original_use.ports[0]), &input_uses)?;
            } else {
                let mut matches = Vec::new();
                for projection in &plan.projections {
                    let value = (self.expressions.get(&k(&projection.expression)))
                        .ok_or(SchemaError::Python("KeyError"))?;
                    match _same_order_expression(ast, value.expression(), ordered.expression) {
                        Ok(false) => (),
                        Ok(true) => matches.push(projection.clone()),
                        Err(_) => need(false, "RETAINED_ORDER")?,
                    }
                }
                let boundary: Vec<_> = (plan.result_boundaries.iter())
                    .filter(|b| Arc::ptr_eq(&b.r#ref, &order.boundary))
                    .collect();
                let result_ports: HashMap<usize, _> = (plan.result_ports.iter())
                    .map(|p| (k(&p.r#ref), p.clone()))
                    .collect();
                let terminal_source = |mut reference: Arc<Ref>| {
                    while let Some(port) = result_ports.get(&k(&reference)) {
                        reference = port.source.clone();
                    }
                    reference
                };
                let inputs: Vec<_> = match (boundary.as_slice(), matches.as_slice()) {
                    ([boundary], [projection]) => (boundary.inputs.iter())
                        .filter(|v| Arc::ptr_eq(&terminal_source((*v).clone()), &projection.r#ref))
                        .cloned()
                        .collect(),
                    _ => Vec::new(),
                };
                need(
                    !ordered.operands.is_empty() && inputs.len() == 1 && *direction == authored,
                    "RETAINED_ORDER",
                )?;
                self.read(address, Some(&inputs[0]), &input_uses)?;
            }
        }
        strict(ordering.len(), order_items.len())?;
        let limits: Vec<_> = plan
            .result_limits
            .iter()
            .filter(|v| within(&v.boundary))
            .collect();
        need(
            limits.len() <= 1
                && *record.get("limit")?
                    == (limits.first().and_then(|l| l.value)).map_or(Value::None, Value::Int),
            "RETAINED_RESULT_LIMIT",
        )?;
        for (i, described) in self.outputs(record)?.iter().enumerate() {
            let value = at(self.records, described.get("source")?)?;
            let ok = value.address.kind == "read"
                && *value.get("use")? == input_uses[0]
                && *value.get("port")? == nth(at(self.records, &input_uses[0])?.get("ports")?, i)?;
            need(ok, "RETAINED_RESULT_PROJECTION")?;
        }
        Ok(a(&record.address))
    }
}

/// `value[index]` for an int index (negative from the end).
fn index(value: &Value, position: &Value) -> R<Value> {
    let Value::Int(i) = position else {
        return raise("TypeError");
    };
    let n = length(value)? as i64;
    let i = if *i < 0 { i + n } else { *i };
    if i < 0 {
        return raise("IndexError");
    }
    nth(value, i as usize)
}

/// `site.block` of a let value's site.
fn let_block(site: &pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite) -> &Arc<Ref> {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite as S;
    match site {
        S::ProjectSQLExpressionSite(site) => &site.block,
        S::ProjectSQLJoinedSite(site) => &site.block,
    }
}

/// `site.block` of a filter's site.
fn filter_block(
    site: &pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2,
) -> &Arc<Ref> {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as S;
    match site {
        S::ProjectSQLExpressionSite(site) => &site.block,
        S::ProjectSQLJoinedSite(site) => &site.block,
        S::ProjectSQLAggregateSite(site) => &site.block,
        S::ProjectSQLQualifySite(site) => &site.block,
    }
}

/// py: `_project/project_compiled_verification.py:8081`: compare retained inputs to the actual
/// source plan, without its exporter. `references` is `_LogicalExport.references`: each exported
/// plan ref's unit, keyed by the ref's `Arc` pointer.
pub fn verify_logical_export(
    description: &Description,
    ast: &Ast,
    checked: &ProjectSQLPlanVerification,
    references: &IndexMap<usize, Address>,
) -> R<()> {
    use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as P;
    let plan = match &checked.plan {
        P::ProjectSQLPlan(plan) if checked.verified() => plan.clone(),
        _ => return super::fail("COMPILED_RETAINED_PLAN"),
    };
    let all: Vec<&Record> = description.records().collect();
    let records: Records = all
        .iter()
        .map(|r| (r.address.clone(), (*r).clone()))
        .collect();
    need(records.len() == all.len(), "RETAINED_RECORD_INVENTORY")?;
    let expected_refs: Vec<Arc<Ref>> = (plan.sources.iter().map(|v| v.r#ref.clone()))
        .chain(plan.joins.iter().map(|v| v.r#ref.clone()))
        .chain(plan.blocks.iter().map(|v| v.r#ref.clone()))
        .chain(plan.set_bodies.iter().map(|v| v.r#ref.clone()))
        .chain(plan.result_boundaries.iter().map(|v| v.r#ref.clone()))
        .collect();
    let expected_keys: HashSet<usize> = expected_refs.iter().map(k).collect();
    let actual_keys: HashSet<usize> = references.keys().copied().collect();
    need(expected_keys == actual_keys, "RETAINED_PLAN_INVENTORY")?;
    let units: HashSet<&Address> = (records.keys())
        .filter(|a| RELATIONS.contains(&a.kind.as_str()))
        .collect();
    let result_owners: HashSet<usize> = (plan.result_boundaries.iter())
        .map(|b| k(&b.definition))
        .collect();
    let values: HashSet<&Address> = references.values().collect();
    need(
        values == units
            && units.len()
                == plan.sources.len()
                    + plan.joins.len()
                    + plan.blocks.len()
                    + plan.set_bodies.len()
                    + result_owners.len(),
        "RETAINED_UNIT_INVENTORY",
    )?;
    for reference in &expected_refs {
        let address = references
            .get(&k(reference))
            .ok_or(SchemaError::Python("KeyError"))?;
        need(
            Arc::ptr_eq(&reference.scope, &plan.scope) && records.contains_key(address),
            "RETAINED_PLAN_SCOPE",
        )?;
    }
    let mut check = Logical {
        ast,
        plan: &plan,
        records: &records,
        references,
        ports: HashMap::new(),
        aliases: HashMap::new(),
        expressions: (plan.expressions.iter())
            .map(|e| (k(e.r#ref()), e.clone()))
            .collect(),
        block_uses: (plan.expression_block_uses.iter())
            .map(|u| (k(&u.r#ref), u.clone()))
            .collect(),
        read_edges: HashSet::new(),
        terminals: HashMap::new(),
        source_defs: (plan.bindings.definitions.iter())
            .map(|d| (k(&d.r#ref), d.clone()))
            .collect(),
        captures: (plan.captures.iter())
            .map(|c| (k(&c.r#ref), c.clone()))
            .collect(),
        plan_blocks: (plan.blocks.iter())
            .map(|b| (k(&b.r#ref), b.clone()))
            .collect(),
        any_inputs: HashMap::new(),
        predicate_values: HashMap::new(),
        literal_addresses: HashMap::new(),
    };
    let sites: Vec<&Record> = records
        .values()
        .filter(|r| r.address.kind == "site")
        .collect();
    let literal_records: Vec<&Record> = (records.values())
        .filter(|r| matches!(r.address.kind.as_str(), "literal" | "null_literal"))
        .collect();
    need(
        sites.len() == plan.literal_sites.len()
            && plan.literal_sites.len() == literal_records.len(),
        "RETAINED_LITERAL_INVENTORY",
    )?;
    {
        use pietto_ast::ast_nodes::Expr as E;
        for (ordinal, ((site, literal), original)) in sites
            .iter()
            .zip(&literal_records)
            .zip(&plan.literal_sites)
            .enumerate()
        {
            let position = &original.position;
            check.owner(site.get("owner")?, &position.owner)?;
            let ok = *site.get("role")? == s(position.role.value())
                && *site.get("ordinal")? == Value::Int(ordinal as i64)
                && *literal.get("site")? == a(&site.address)
                && *site.get("disposition")? == s(original.disposition.value());
            need(ok, "RETAINED_LITERAL_SITE")?;
            let ancestry = site.get("ancestry")?;
            let mut expected = Vec::new();
            for (parent, ordinal) in &position.ancestry {
                let name = match parent {
                    E::UnaryExpr(_) => "unary",
                    E::BinaryExpr(_) => "binary",
                    E::ComparisonExpr(_) => "comparison",
                    E::IsNullExpr(_) => "null_test",
                    E::BetweenExpr(_) => "between",
                    E::CallExpr(_) => "call",
                    E::ConditionalExpr(_) => "conditional",
                    E::MembershipExpr(_) => "membership",
                    E::RelationMembershipExpr(_) => "relation_membership",
                    E::AnyExpr(_) => "exists",
                    E::CastExpr(_) => "cast",
                    E::GeneratorExpr(_) => "generator",
                    _ => return raise("KeyError"),
                };
                expected.push(Value::Tuple(vec![s(name), Value::Int(*ordinal)]));
            }
            let ok = *ancestry == Value::Tuple(expected)
                && *site.get("reason")?
                    == original
                        .reason
                        .as_ref()
                        .map_or(Value::None, |r| s(r.value()));
            need(ok, "RETAINED_LITERAL_ANCESTRY")?;
            let ok = match literal_matches(literal, &ast.get(position.literal).value)? {
                None => literal.address.kind == "null_literal",
                Some(ok) => ok,
            };
            need(ok, "RETAINED_LITERAL_VALUE")?;
            let index = position.literal.raw().index();
            if position.role
                == pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralRole::Frame
            {
                check
                    .literal_addresses
                    .entry(index)
                    .or_insert_with(|| a(&literal.address));
            } else {
                check.literal_addresses.insert(index, a(&literal.address));
            }
        }
        strict(sites.len(), plan.literal_sites.len())?;
    }
    for p in &plan.input_ports {
        if let Some(producer) = &p.producer_port {
            check.aliases.insert(k(&p.r#ref), producer.clone());
        }
    }
    for p in &plan.stage_ports {
        check.aliases.insert(k(&p.r#ref), p.source.clone());
    }
    for p in &plan.result_ports {
        check.aliases.insert(k(&p.r#ref), p.source.clone());
    }
    for p in &plan.join_ports {
        check.aliases.insert(k(&p.r#ref), p.source.clone());
    }
    check.sources()?;
    let captured: HashSet<usize> = plan.captures.iter().map(|c| k(&c.inner)).collect();
    for definition in &plan.bindings.definitions {
        if check.terminals.contains_key(&k(&definition.r#ref)) {
            continue;
        }
        check.definition(definition, captured.contains(&k(&definition.r#ref)))?;
    }
    let edges: HashSet<usize> = check.block_uses.keys().copied().collect();
    let described = (records.values())
        .filter(|r| r.address.kind == "expression_block_use")
        .count();
    need(
        check.read_edges == edges && described == check.block_uses.len(),
        "RETAINED_BLOCK_READ_INVENTORY",
    )?;
    let entry = at(&records, &a(&description.query))?;
    let selected = (plan.bindings.definitions.iter())
        .find(|d| Arc::ptr_eq(&d.entry.owner(), &checked.selected_owner))
        .ok_or(SchemaError::Python("StopIteration"))?;
    let ok = *entry.get("terminal")? == check.terminal(&selected.r#ref)?
        && *entry.get("exports")? == {
            let mut exports = Vec::new();
            for port in &selected.exports {
                exports.push(
                    (check.ports.get(&k(&port.r#ref)).cloned())
                        .ok_or(SchemaError::Python("KeyError"))?,
                );
            }
            Value::Tuple(exports)
        };
    need(ok, "RETAINED_TERMINAL")?;
    verify_any_export(&records, ast, &plan, Some(&check.predicate_values))?;
    verify_predicate_export(&records, ast, &plan, &check.predicate_values)?;
    let expected_requests: Vec<_> = (checked.completed.single_match_requests.iter())
        .filter(|r| {
            (plan.bindings.definitions.iter()).any(|d| Arc::ptr_eq(&r.owner, &d.entry.owner()))
        })
        .collect();
    let requests = items(entry.get("requests")?)?.into_owned();
    need(
        requests.len() == expected_requests.len(),
        "RETAINED_REQUESTS",
    )?;
    let input_by_ref: HashMap<usize, _> = (plan.join_inputs.iter())
        .map(|i| (k(&i.r#ref), i.clone()))
        .collect();
    let mut identities: IndexMap<usize, Value> = IndexMap::new();
    for (address, original) in requests.iter().zip(&expected_requests) {
        let record = at(&records, address)?;
        check.owner(record.get("owner")?, &original.owner)?;
        let obligations: Vec<_> = (plan.single_matches.iter())
            .filter(|o| Arc::ptr_eq(&o.request, original))
            .collect();
        need(!obligations.is_empty(), "RETAINED_REQUEST_PLAN")?;
        let mut expected_pairs = Vec::new();
        for (left, right) in &obligations[0].input_pairs {
            let mut pair = Vec::new();
            for reference in [left, right] {
                let input = input_by_ref
                    .get(&k(reference))
                    .ok_or(SchemaError::Python("KeyError"))?;
                let join = check.unit(&input.join)?;
                let position = usize::try_from(input.ordinal)
                    .map_err(|_| SchemaError::Python("IndexError"))?;
                pair.push(nth(join.get("inputs")?, position)?);
            }
            expected_pairs.push(Value::Tuple(pair));
        }
        let ok = *record.get("pairs")? == Value::Tuple(expected_pairs)
            && *record.get("scope")? == s(original.scope.value())
            && *record.get("unit")? == s(original.unit.value());
        need(ok, "RETAINED_REQUEST_INPUTS")?;
        let identity = Arc::as_ptr(original) as usize;
        if let Some(previous) = identities.get(&identity) {
            need(previous == address, "RETAINED_REQUEST_ALIAS")?;
        }
        identities.insert(identity, address.clone());
    }
    strict(requests.len(), expected_requests.len())?;
    let distinct: Vec<&Value> = identities.values().fold(Vec::new(), |mut seen, v| {
        if !seen.contains(&v) {
            seen.push(v);
        }
        seen
    });
    need(distinct.len() == identities.len(), "RETAINED_REQUEST_MERGE")?;
    Ok(())
}
