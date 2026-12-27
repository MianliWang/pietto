//! py: `_project/project_compiled_build.py:1951`: `_LogicalExport`, the build-only adapter over
//! an actual verified retained plan, without SQL. Python's dicts keyed by plan refs are keyed by
//! the refs' `Arc` pointers (the plan keeps every ref alive).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Expr};
use pietto_emit::_project::project_sql_emission::EmissionArtifactBase;
use pietto_emit::_project::project_sql_emission_aggregation::group_key_item;
use pietto_emit::_project::project_sql_emission_enums as enums;
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLDefinition, ProjectSQLPlan, ProjectSQLPlanRef, ProjectSQLPort,
};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression as X, ProjectSQLStagePort,
};
use pietto_plan::_project::project_sql_plan_joins::{ProjectSQLJoin, ProjectSQLJoinPort};
use pietto_plan::_project::project_sql_plan_results::ProjectSQLResultPort;
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as JoinedField;
use pietto_project_base::_project::project_compiled_schema::CompiledError;
use pietto_project_base::moved::_project::project_compiled_verification::RELATIONS;
use pietto_semantic::semantic::grouping_sets::{flag_places, is_flag};
use pietto_semantic::semantic::model::EffectiveNullability;

use super::cast_token;
use super::{
    _Export, _logical, Address, Description, MEMBER_KINDS, MEMBERS, R, Record, SchemaError, Value,
    addrs, at, fail, key, key_error, opt, s, tuple,
};
use crate::ports::ExecArtifactPort;

type Ref = ProjectSQLPlanRef;

fn k(reference: &Arc<Ref>) -> usize {
    key(reference)
}

/// `(field.evidence.resolved_type.name, field.effective_nullability.value)` and
/// `field.evidence.name` of a JOIN port's field.
fn joined_field(field: &JoinedField) -> (Value, String) {
    match field {
        JoinedField::ProjectIROutputFieldOccurrence(f) => (
            tuple(vec![
                s(enums::recorded_field(&f.evidence.resolved_type)),
                s(f.effective_nullability.value()),
            ]),
            f.evidence.name.clone(),
        ),
        JoinedField::ProjectIRJoinedRowField(f) => (
            tuple(vec![
                s(enums::recorded_field(&f.evidence.resolved_type)),
                s(f.effective_nullability.value()),
            ]),
            f.evidence.name.clone(),
        ),
    }
}

/// py: line 1951
pub struct _LogicalExport<'a, E: ExecArtifactPort> {
    base: _Export<'a, E>,
    checked: &'a ProjectSQLPlanVerification,
    plan: Arc<ProjectSQLPlan>,
    /// Each exported plan ref's unit (a source, JOIN, block or result boundary).
    pub references: IndexMap<usize, Address>,
    terminals: HashMap<usize, Address>,
    ports: HashMap<usize, Address>,
    aliases: HashMap<usize, Option<Arc<Ref>>>,
    expressions: HashMap<usize, X>,
    original_ports: HashMap<usize, Arc<ProjectSQLPort>>,
    stage_ports: HashMap<usize, Arc<ProjectSQLStagePort>>,
    result_ports: HashMap<usize, Arc<ProjectSQLResultPort>>,
    join_ports: HashMap<usize, Arc<ProjectSQLJoinPort>>,
    /// While an ANY predicate is exported: its block use and producer, by the ANY's use.
    any_inputs: HashMap<usize, (Address, Address)>,
    /// While a capturing let is exported: its reading body's use and the capture records of
    /// its read.
    logical_capture: Option<(
        Address,
        Vec<Arc<pietto_plan::_project::project_sql_plan::ProjectSQLCapture>>,
    )>,
}

impl<'a, E: ExecArtifactPort> _LogicalExport<'a, E> {
    /// py: line 1954
    pub fn new(
        ast: &'a Ast,
        artifact: &'a EmissionArtifactBase,
        exec: &'a E,
        compatibility: Vec<Value>,
        checked: &'a ProjectSQLPlanVerification,
    ) -> R<Self> {
        use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as P;
        let P::ProjectSQLPlan(plan) = &checked.plan else {
            return Err(SchemaError::Python("AttributeError"));
        };
        // No consumer reads a retained owner's Collect: guarded and R2 owners admit no nested
        // value (D71.05, D-S09-8).
        if !plan.collects.is_empty() {
            return fail("COMPILED_RETAINED_COLLECT");
        }
        let mut base = _Export::new(ast, artifact, exec, compatibility)?;
        base.plan = plan.clone();
        let original_ports = (plan.source_ports.iter())
            .chain(&plan.input_ports)
            .chain(&plan.all_exports)
            .map(|p| (k(&p.r#ref), p.clone()))
            .collect();
        Ok(Self {
            base,
            checked,
            plan: plan.clone(),
            references: IndexMap::new(),
            terminals: HashMap::new(),
            ports: HashMap::new(),
            aliases: HashMap::new(),
            expressions: (plan.expressions.iter())
                .map(|e| (k(e.r#ref()), e.clone()))
                .collect(),
            original_ports,
            stage_ports: (plan.stage_ports.iter())
                .map(|p| (k(&p.r#ref), p.clone()))
                .collect(),
            result_ports: (plan.result_ports.iter())
                .map(|p| (k(&p.r#ref), p.clone()))
                .collect(),
            join_ports: (plan.join_ports.iter())
                .map(|p| (k(&p.r#ref), p.clone()))
                .collect(),
            any_inputs: HashMap::new(),
            logical_capture: None,
        })
    }

    /// The identity maps `merge_retained_components` reads, with this owner's description.
    pub fn component(&self, description: Description) -> super::RetainedComponent {
        super::RetainedComponent {
            literals: self.base.literals.clone(),
            requests: self.base.requests.clone(),
            match_uses: self.base.match_uses.clone(),
            description: Arc::new(description),
        }
    }

    fn ast(&self) -> &'a Ast {
        self.base.ast
    }

    fn get(&self, address: &Address, name: &str) -> R<Value> {
        self.base.get(address, name)
    }

    fn use_ports(&self, address: &Address) -> R<Vec<Address>> {
        self.base.get_addrs(address, "ports")
    }

    /// The ports a unit owns: `p.get("owner") == producer` over the finished port records.
    fn owned_ports(&self, producer: &Address) -> R<Vec<Address>> {
        let mut found = Vec::new();
        for record in self.base.records.values().flatten() {
            if record.address.kind == "port"
                && matches!(record.get("owner")?, Value::Address(a) if a == producer)
            {
                found.push(record.address.clone());
            }
        }
        Ok(found)
    }

    /// `self.records[self.records[value].get("port")].get("logical")`.
    fn read_logical(&self, value: &Address) -> R<Value> {
        let port = self.base.get_addr(value, "port")?;
        self.get(&port, "logical")
    }

    /// py: line 1982
    fn port(&self, reference: Option<&Arc<Ref>>) -> R<Address> {
        let mut seen = HashSet::new();
        let mut current = reference.cloned();
        loop {
            let Some(reference) = current else {
                return fail("COMPILED_RETAINED_PORT");
            };
            let at = k(&reference);
            if let Some(port) = self.ports.get(&at) {
                return Ok(port.clone());
            }
            if !seen.insert(at) {
                return fail("COMPILED_RETAINED_PORT_CYCLE");
            }
            current = if let Some(next) = self.aliases.get(&at) {
                next.clone()
            } else if let Some(port) = self.stage_ports.get(&at) {
                Some(port.source.clone())
            } else if let Some(port) = self.result_ports.get(&at) {
                Some(port.source.clone())
            } else if let Some(port) = self.join_ports.get(&at) {
                Some(port.source.clone())
            } else if let Some(port) =
                (self.original_ports.get(&at)).filter(|p| p.producer_port.is_some())
            {
                port.producer_port.clone()
            } else {
                return fail("COMPILED_RETAINED_PORT");
            };
        }
    }

    /// py: line 2005
    fn read_port(&mut self, reference: Option<&Arc<Ref>>, uses: &[Address]) -> R<Address> {
        let port = self.port(reference)?;
        let mut matches = Vec::new();
        for r#use in uses {
            if self.use_ports(r#use)?.contains(&port) {
                matches.push(r#use.clone());
            }
        }
        if matches.len() != 1 {
            // Repeated producers require the original input-use occurrence.
            let original = reference.and_then(|r| self.join_ports.get(&k(r)));
            if let Some(input) = original.and_then(|o| o.input.as_ref())
                && let Some(r#use) = self.base.input_refs.get(&k(input))
                && matches.contains(r#use)
            {
                matches = vec![r#use.clone()];
            }
        }
        if matches.len() != 1 {
            return fail("COMPILED_RETAINED_USE");
        }
        self.base
            .add("read", vec![at(port), at(matches[0].clone()), s("value")])
    }

    /// py: line 2019
    fn expression(&mut self, reference: &Arc<Ref>, uses: &[Address]) -> R<Address> {
        let address = self.expression_value(reference, uses)?;
        self.base.predicate_values.insert(
            k(reference),
            (address.clone(), uses.iter().cloned().map(Some).collect()),
        );
        Ok(address)
    }

    /// `{r.get("consumer") for r in uses}` and the plan edges of a block read's use.
    fn block_edges(
        &self,
        read: &Arc<Ref>,
        uses: &[Address],
    ) -> R<(
        Vec<Arc<pietto_plan::_project::project_sql_plan::ProjectSQLExpressionBlockUse>>,
        Vec<Value>,
    )> {
        let edges = (self.plan.expression_block_uses.iter())
            .filter(|u| Arc::ptr_eq(&u.r#ref, read))
            .cloned()
            .collect();
        let mut consumers: Vec<Value> = Vec::new();
        for r#use in uses {
            let consumer = self.get(r#use, "consumer")?;
            if !consumers.contains(&consumer) {
                consumers.push(consumer);
            }
        }
        Ok((edges, consumers))
    }

    /// py: line 2024
    fn expression_value(&mut self, reference: &Arc<Ref>, uses: &[Address]) -> R<Address> {
        let ast = self.ast();
        let original = self
            .expressions
            .get(&k(reference))
            .cloned()
            .ok_or_else(key_error)?;
        let (role, name, children): (&str, String, Vec<Arc<Ref>>) = match &original {
            X::ProjectSQLLiteral(o) => {
                return (self.base.literals.get(&o.expression.raw().index()).cloned())
                    .ok_or_else(key_error);
            }
            X::ProjectSQLBoundLiteral(o) => {
                return (self.base.literals.get(&o.expression.raw().index()).cloned())
                    .ok_or_else(key_error);
            }
            X::ProjectSQLReference(_)
            | X::ProjectSQLJoinedReference(_)
            | X::ProjectSQLMatchReference(_)
            | X::ProjectSQLResultReference(_)
            | X::ProjectSQLWindowReference(_) => {
                return self.read_port(original.port(), uses);
            }
            X::ProjectSQLAnyReference(o) => {
                let Some(any) = &o.r#use else {
                    return self.read_port(o.port.as_ref(), uses);
                };
                let Some((block, producer)) = self.any_inputs.get(&k(any)).cloned() else {
                    return fail("COMPILED_RETAINED_ANY_SCOPE");
                };
                let ports = self.owned_ports(&producer)?;
                let port = o
                    .position
                    .and_then(|p| usize::try_from(p).ok())
                    .and_then(|p| ports.get(p).cloned());
                let Some(port) = port else {
                    return fail("COMPILED_RETAINED_ANY_PORT");
                };
                return self.base.add("read", vec![at(port), at(block), s("any")]);
            }
            X::ProjectSQLAny(o) => {
                let (edges, consumers) = self.block_edges(&o.r#use, uses)?;
                let producer = match (edges.as_slice(), consumers.as_slice()) {
                    ([edge], [consumer]) => self
                        .terminals
                        .get(&k(&edge.producer))
                        .map(|p| (p.clone(), consumer.clone())),
                    _ => None,
                };
                let Some((producer, consumer)) = producer else {
                    return fail("COMPILED_RETAINED_ANY_READ");
                };
                let block = self.base.reserve("expression_block_use");
                self.base.any_uses.insert(k(&o.r#use), block.clone());
                self.any_inputs
                    .insert(k(&o.r#use), (block.clone(), producer.clone()));
                let predicate = self.expression(&o.predicate, uses);
                self.any_inputs.remove(&k(&o.r#use));
                let predicate = predicate?;
                let operation = self.base.add(
                    "operation",
                    vec![
                        tuple(vec![s("exists"), s("exists")]),
                        tuple(vec![at(predicate)]),
                        _logical(&o.value_type),
                        Value::None,
                    ],
                )?;
                self.base.finish(
                    &block,
                    vec![at(operation.clone()), consumer, at(producer), Value::None],
                )?;
                return Ok(operation);
            }
            X::ProjectSQLUnary(o) => {
                let operator = ast.get(o.expression).operator.clone();
                if operator == "not" {
                    ("not", "not".to_owned(), vec![o.operand.clone()])
                } else {
                    ("unary", operator, vec![o.operand.clone()])
                }
            }
            X::ProjectSQLBinary(o) => (
                "binary",
                ast.get(o.expression).operator.clone(),
                vec![o.left.clone(), o.right.clone()],
            ),
            X::ProjectSQLComparison(o) => (
                "comparison",
                ast.get(o.expression).operator.clone(),
                vec![o.left.clone(), o.right.clone()],
            ),
            X::ProjectSQLIsNull(o) => (
                "null_test",
                if ast.get(o.expression).negated {
                    "is_not_null"
                } else {
                    "is_null"
                }
                .to_owned(),
                vec![o.value.clone()],
            ),
            X::ProjectSQLBetween(o) => (
                "between",
                "between".to_owned(),
                vec![o.value.clone(), o.lower.clone(), o.upper.clone()],
            ),
            X::ProjectSQLScalarCall(o) => (
                "scalar_call",
                o.callee_symbol.name.clone(),
                o.arguments.clone(),
            ),
            X::ProjectSQLConditional(o) => (
                "conditional",
                "if_else".to_owned(),
                vec![
                    o.when_true.clone(),
                    o.condition.clone(),
                    o.when_false.clone(),
                ],
            ),
            X::ProjectSQLMembership(o) => (
                "membership",
                if ast.get(o.expression).negated {
                    "not_in"
                } else {
                    "in"
                }
                .to_owned(),
                std::iter::once(o.value.clone())
                    .chain(o.options.iter().cloned())
                    .collect(),
            ),
            X::ProjectSQLCast(o) => (
                "cast",
                {
                    let value = self.expressions.get(&k(&o.value)).ok_or_else(key_error)?;
                    cast_token(ast, o, &value.value_type().resolved_type.name)?
                },
                vec![o.value.clone()],
            ),
            X::ProjectSQLRelationExists(_) => ("exists", "exists".to_owned(), vec![]),
            X::ProjectSQLRelationScalar(_) => ("scalar", "scalar".to_owned(), vec![]),
            X::ProjectSQLRelationMembership(o) => (
                "relation_membership",
                if ast.get(o.expression).negated {
                    "not_in"
                } else {
                    "in"
                }
                .to_owned(),
                vec![o.value.clone()],
            ),
            X::ProjectSQLCapturedField(o) => return self.logical_captured_read(o),
            _ => return fail("COMPILED_RETAINED_EXPRESSION"),
        };
        let block_read = match &original {
            X::ProjectSQLRelationExists(o) => Some(o.r#use.clone()),
            X::ProjectSQLRelationScalar(o) => Some(o.r#use.clone()),
            X::ProjectSQLRelationMembership(o) => Some(o.r#use.clone()),
            _ => None,
        };
        let captures = match &block_read {
            Some(read) => self.logical_capturing_let(reference, read, uses)?,
            None => Vec::new(),
        };
        let mut operands = Vec::new();
        for child in &children {
            operands.push(at(self.expression(child, uses)?));
        }
        let operation = self.base.add(
            "operation",
            vec![
                tuple(vec![s(role), s(&name)]),
                tuple(operands),
                _logical(original.value_type()),
                Value::None,
            ],
        )?;
        if let Some(read) = block_read {
            // The read's actual plan edge names its whole producer block and read column; the
            // consumer is the relation these uses enter.
            let (edges, consumers) = self.block_edges(&read, uses)?;
            let found = match (edges.as_slice(), consumers.as_slice()) {
                ([edge], [consumer]) => (self.terminals.get(&k(&edge.producer)))
                    .map(|p| (p.clone(), consumer.clone(), edge.edge.column)),
                _ => None,
            };
            let Some((producer, consumer, column)) = found else {
                return fail("COMPILED_RETAINED_BLOCK_READ");
            };
            let block = self.base.add(
                "expression_block_use",
                vec![
                    at(operation.clone()),
                    consumer,
                    at(producer),
                    opt(column, Value::Int),
                ],
            )?;
            for capture in captures {
                let mut ports = Vec::new();
                for reference in &capture.ports {
                    ports.push(at(self.port(Some(reference))?));
                }
                self.base.add(
                    "capture_use",
                    vec![
                        at(block.clone()),
                        Value::Int(capture.edge.capture.ordinal),
                        tuple(ports),
                    ],
                )?;
            }
        }
        Ok(operation)
    }

    /// py: line 2218: the capture lines of a block read of a capturing let, whose units are
    /// exported here, inline, over the reading body's one use.
    fn logical_capturing_let(
        &mut self,
        reference: &Arc<Ref>,
        read: &Arc<Ref>,
        uses: &[Address],
    ) -> R<Vec<Arc<pietto_plan::_project::project_sql_plan::ProjectSQLCapture>>> {
        let captures: Vec<_> = (self.plan.captures.iter())
            .filter(|c| Arc::ptr_eq(&c.read, reference))
            .cloned()
            .collect();
        if captures.is_empty() {
            return Ok(captures);
        }
        let reads: Vec<_> = (self.plan.expression_block_uses.iter())
            .filter(|u| Arc::ptr_eq(&u.r#ref, read))
            .collect();
        let definitions: Vec<_> = (self.plan.bindings.definitions.iter())
            .filter(|d| reads.len() == 1 && Arc::ptr_eq(&d.r#ref, &reads[0].producer))
            .cloned()
            .collect();
        if uses.len() != 1
            || definitions.len() != 1
            || self.terminals.contains_key(&k(&definitions[0].r#ref))
        {
            return fail("COMPILED_RETAINED_CAPTURE");
        }
        let previous = self
            .logical_capture
            .replace((uses[0].clone(), captures.clone()));
        let result = self.logical_definition(&definitions[0], true);
        self.logical_capture = previous;
        result?;
        Ok(captures)
    }

    /// py: line 2245: a captured field: the reading body's input port, through its use.
    fn logical_captured_read(
        &mut self,
        original: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLCapturedField,
    ) -> R<Address> {
        let Some((r#use, captures)) = self.logical_capture.clone() else {
            return fail("COMPILED_RETAINED_CAPTURE");
        };
        let matches: Vec<_> = (captures.iter())
            .filter(|c| Arc::ptr_eq(&c.r#ref, &original.capture))
            .collect();
        let index = match matches.as_slice() {
            [capture] => (capture.edge.fields.iter()).position(|f| *f == original.position),
            _ => None,
        };
        let Some(index) = index else {
            return fail("COMPILED_RETAINED_CAPTURE");
        };
        let reference = (matches[0].ports.get(index)).ok_or(SchemaError::Python("IndexError"))?;
        let port = self.port(Some(reference))?;
        if !self.use_ports(&r#use)?.contains(&port) {
            return fail("COMPILED_RETAINED_CAPTURE");
        }
        self.base
            .add("read", vec![at(port), at(r#use), s("capture")])
    }

    /// py: line 2259
    fn inputs(&mut self, address: &Address, producers: &[Address]) -> R<Vec<Address>> {
        let mut uses = Vec::new();
        for (i, producer) in producers.iter().enumerate() {
            let ports = self.owned_ports(producer)?;
            uses.push(self.base.add(
                "use",
                vec![
                    at(address.clone()),
                    at(producer.clone()),
                    Value::Int(i as i64),
                    addrs(&ports),
                ],
            )?);
        }
        Ok(uses)
    }

    /// py: line 2277
    fn layout(&self, address: &Address, count: usize) -> Vec<Value> {
        let relations = (self.base.records.keys())
            .filter(|a| a.kind != "source" && RELATIONS.contains(&a.kind.as_str()))
            .count() as i64;
        vec![
            s(&format!("r{}{}", address.kind, address.position)),
            tuple((0..count).map(|i| s(&format!("c{i}"))).collect()),
            s("s0"),
            Value::Bool(false),
            Value::Int(relations - 1),
        ]
    }

    /// A JOIN's or set's layout: one scope per input use.
    fn scoped_layout(&self, address: &Address, count: usize, uses: usize) -> Value {
        let mut layout = self.layout(address, count);
        layout[2] = tuple((0..uses).map(|i| s(&format!("s{i}"))).collect());
        tuple(layout)
    }

    fn definition_declaration(&mut self, definition: &ProjectSQLDefinition) -> R<Address> {
        self.base.declaration(&definition.entry.owner())
    }

    /// py: line 2286
    fn source_inputs(&mut self) -> R<()> {
        use pietto_emit::_project::project_sql_emission_contract::{
            _logical_evidence, source_family,
        };
        use pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport as F;
        let ast = self.ast();
        let plan = self.plan.clone();
        for source in &plan.sources {
            let address = self.base.reserve("source");
            self.terminals.insert(k(&source.r#ref), address.clone());
            self.references.insert(k(&source.r#ref), address.clone());
            let (mut fields, mut ports) = (Vec::new(), Vec::new());
            let originals =
                (plan.source_ports.iter()).filter(|p| Arc::ptr_eq(&p.owner, &source.r#ref));
            for (i, port) in originals.enumerate() {
                let field = &port.field;
                let name = enums::recorded_field(&field.evidence.resolved_type);
                let logical = tuple(vec![s(name), s(field.effective_nullability.value())]);
                let types = (self.checked.completed.semantic_result)
                    .module_type_source_resolutions
                    .as_ref();
                let (_, _, decimal, _) = _logical_evidence(ast, field, types);
                if decimal.is_none() && name == "Decimal" {
                    // `self.checked.sources`: a plan verification has no `sources`.
                    return Err(SchemaError::Python("AttributeError"));
                }
                let described = self.base.add(
                    "field",
                    vec![
                        at(address.clone()),
                        Value::Int(i as i64),
                        s(&field.evidence.name),
                        Value::None,
                        logical.clone(),
                        Value::None,
                        opt(decimal, |d| {
                            tuple(vec![Value::Int(d.precision), Value::Int(d.scale)])
                        }),
                        if matches!(name, "Timestamp" | "UUID") {
                            s(name)
                        } else {
                            Value::None
                        },
                    ],
                )?;
                fields.push(described.clone());
                self.base.field_refs.insert(key(field), described.clone());
                let mapped = self.base.add(
                    "port",
                    vec![
                        at(address.clone()),
                        Value::Int(i as i64),
                        s(&field.evidence.name),
                        at(described),
                        logical,
                    ],
                )?;
                self.ports.insert(k(&port.r#ref), mapped.clone());
                ports.push(mapped);
            }
            let declaration = self.base.declaration(&source.source.owner())?;
            self.base.finish(
                &address,
                vec![
                    at(declaration),
                    Value::None,
                    Value::None,
                    addrs(&fields),
                    opt(source_family(ast, source), s),
                ],
            )?;
            let definition = (plan.bindings.definitions.iter())
                .find(|d| Arc::ptr_eq(&d.r#ref, &source.r#ref))
                .cloned()
                .ok_or(SchemaError::Python("StopIteration"))?;
            if definition.exports.len() != ports.len() {
                return Err(SchemaError::Python("ValueError"));
            }
            for (old, mapped) in definition.exports.iter().zip(&ports) {
                self.ports.insert(k(&old.r#ref), mapped.clone());
            }
            let mut seen = HashSet::new();
            for unique in &definition.entry.active_properties().relational.keys {
                for fact in &unique.supports {
                    let F::CandidateKeyFact(fact) = fact else {
                        return Err(SchemaError::Python("AttributeError"));
                    };
                    for support in &fact.supports {
                        if !seen.insert(key(support)) {
                            continue;
                        }
                        let shape = self
                            .base
                            .declaration(&support.declaration.shape_occurrence)?;
                        let determinants: Vec<Address> = (support.determinants.iter())
                            .map(|d| {
                                usize::try_from(d.source_field_identity().field_position)
                                    .ok()
                                    .and_then(|i| ports.get(i).cloned())
                                    .ok_or(SchemaError::Python("IndexError"))
                            })
                            .collect::<R<_>>()?;
                        self.base.add(
                            "source_unique",
                            vec![
                                at(address.clone()),
                                at(shape),
                                Value::Int(support.identity.declaration.shape_item_position),
                                addrs(&determinants),
                                s(support.null_policy.value()),
                                s(support.origin.value()),
                                s(support.trust.value()),
                                s(support.enforcement.value()),
                            ],
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    /// py: line 2372
    fn logical_join(
        &mut self,
        definition: &ProjectSQLDefinition,
        join: &Arc<ProjectSQLJoin>,
    ) -> R<Address> {
        let plan = self.plan.clone();
        let address = self.base.reserve("join");
        let mut originals = Vec::new();
        for reference in [&join.inputs.0, &join.inputs.1] {
            originals.push(
                (plan.join_inputs.iter())
                    .find(|i| Arc::ptr_eq(&i.r#ref, reference))
                    .cloned()
                    .ok_or(SchemaError::Python("StopIteration"))?,
            );
        }
        let mut found = Vec::new();
        for input in &originals {
            found.push(match &input.predecessor {
                Some(predecessor) => {
                    Some((self.references.get(&k(predecessor)).cloned()).ok_or_else(key_error)?)
                }
                None => (input.producer.as_ref()).and_then(|p| self.terminals.get(&k(p)).cloned()),
            });
        }
        // A capturing let read LATERAL is not a retained input yet.
        let Some(producers) = found.into_iter().collect::<Option<Vec<_>>>() else {
            return fail("COMPILED_RETAINED_CAPTURE");
        };
        let uses = self.inputs(&address, &producers)?;
        for (original, r#use) in originals.iter().zip(&uses) {
            self.base
                .input_refs
                .insert(k(&original.r#ref), r#use.clone());
            let ports = self.use_ports(r#use)?;
            if original.ports.len() != ports.len() {
                return Err(SchemaError::Python("ValueError"));
            }
            for (reference, port) in original.ports.iter().zip(ports) {
                self.ports.insert(k(reference), port);
            }
        }
        let mut equalities = Vec::new();
        for equality in &plan.relationship_matches {
            if !Arc::ptr_eq(&equality.join, &join.r#ref) {
                continue;
            }
            let left = self.read_port(Some(&equality.left), &uses)?;
            let right = self.read_port(Some(&equality.right), &uses)?;
            equalities.push(self.base.add(
                "join_equality",
                vec![at(address.clone()), at(left), at(right)],
            )?);
        }
        let predicate = match &join.on {
            None => Value::None,
            Some(on) => at(self.expression(on, &uses)?),
        };
        let mut outputs = Vec::new();
        for (i, reference) in join.outputs.iter().enumerate() {
            let original = (self.join_ports.get(&k(reference)).cloned()).ok_or_else(key_error)?;
            let read = self.read_port(Some(&original.source), &uses)?;
            let (logical, name) = joined_field(&original.field);
            let value = self.base.add(
                "join_value",
                vec![at(address.clone()), at(read), logical.clone()],
            )?;
            let port = self.base.add(
                "port",
                vec![
                    at(address.clone()),
                    Value::Int(i as i64),
                    s(&name),
                    at(value),
                    logical,
                ],
            )?;
            self.ports.insert(k(reference), port.clone());
            outputs.push(port);
        }
        let (law, positions) = super::join_law(self.ast(), join)?;
        let layout = self.scoped_layout(&address, outputs.len(), uses.len());
        let declaration = self.definition_declaration(definition)?;
        self.base.finish(
            &address,
            vec![
                at(declaration),
                Value::Int(join.position),
                s(join.kind.value()),
                s(law),
                tuple(positions.into_iter().map(Value::Int).collect()),
                addrs(&uses),
                addrs(&equalities),
                predicate,
                addrs(&outputs),
                layout,
            ],
        )?;
        self.references.insert(k(&join.r#ref), address.clone());
        self.base.join_refs.insert(k(&join.r#ref), address.clone());
        Ok(address)
    }

    /// py: line 2454
    fn logical_set(
        &mut self,
        definition: &ProjectSQLDefinition,
        original: &pietto_plan::_project::project_sql_plan_sets::ProjectSQLSetBody,
    ) -> R<Address> {
        let plan = self.plan.clone();
        let address = self.base.reserve("set");
        let find = |reference: &Arc<Ref>| {
            (plan.set_operands.iter())
                .find(|o| Arc::ptr_eq(&o.r#ref, reference))
                .cloned()
                .ok_or(SchemaError::Python("StopIteration"))
        };
        let operands = original.operands.iter().map(find).collect::<R<Vec<_>>>()?;
        let mut producers = Vec::new();
        for operand in &operands {
            producers
                .push((self.terminals.get(&k(&operand.producer)).cloned()).ok_or_else(key_error)?);
        }
        let uses = self.inputs(&address, &producers)?;
        let find = |reference: &Arc<Ref>| {
            (plan.set_columns.iter())
                .find(|c| Arc::ptr_eq(&c.r#ref, reference))
                .cloned()
                .ok_or(SchemaError::Python("StopIteration"))
        };
        let columns = original.columns.iter().map(find).collect::<R<Vec<_>>>()?;
        let mut ports = Vec::new();
        for column in columns {
            let position = usize::try_from(column.position).map_err(|_| key_error())?;
            let mut values = Vec::new();
            for r#use in &uses {
                let port = (self.use_ports(r#use)?.get(position).cloned())
                    .ok_or(SchemaError::Python("IndexError"))?;
                values.push(
                    self.base
                        .add("read", vec![at(port), at(r#use.clone()), s("value")])?,
                );
            }
            let field = &column.field;
            let logical = tuple(vec![
                s(enums::recorded_field(&field.evidence.resolved_type)),
                s(field.effective_nullability.value()),
            ]);
            let value = self.base.add(
                "set_value",
                vec![at(address.clone()), addrs(&values), logical.clone()],
            )?;
            let export = (definition.exports.get(position).cloned())
                .ok_or(SchemaError::Python("IndexError"))?;
            let port = self.base.add(
                "port",
                vec![
                    at(address.clone()),
                    Value::Int(column.position),
                    s(&export.identity.name),
                    at(value),
                    logical,
                ],
            )?;
            ports.push(port.clone());
            self.ports.insert(k(&column.output), port.clone());
            self.ports.insert(k(&export.r#ref), port);
        }
        let layout = self.scoped_layout(&address, ports.len(), uses.len());
        let declaration = self.definition_declaration(definition)?;
        self.base.finish(
            &address,
            vec![
                at(declaration),
                s(original.kind.value()),
                s(original.quantifier.value()),
                addrs(&uses),
                addrs(&ports),
                layout,
            ],
        )?;
        self.references.insert(k(&original.r#ref), address.clone());
        Ok(address)
    }

    /// py: line 2508
    fn logical_aggregate(
        &mut self,
        definition: &ProjectSQLDefinition,
        block: &pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock,
        previous: &Address,
    ) -> R<Address> {
        use pietto_emit::_project::project_sql_emission_aggregation::function_name;
        use pietto_plan::_project::project_sql_plan_aggregation::aggregate_call;
        use pietto_plan::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 as A;
        let ast = self.ast();
        let plan = self.plan.clone();
        let original = (plan.aggregations.iter())
            .find(|a| Arc::ptr_eq(&a.block, &block.r#ref))
            .cloned()
            .ok_or(SchemaError::Python("StopIteration"))?;
        let address = self.base.reserve("aggregate");
        let [r#use] =
            <[Address; 1]>::try_from(self.inputs(&address, std::slice::from_ref(previous))?)
                .map_err(|_| SchemaError::Python("ValueError"))?;
        let uses = [r#use.clone()];
        let incoming = self.use_ports(&r#use)?;
        if block.inputs.len() != incoming.len() {
            return Err(SchemaError::Python("ValueError"));
        }
        for (reference, port) in block.inputs.iter().zip(incoming) {
            self.ports.insert(k(reference), port);
        }
        let (mut keys, mut values, mut ports) = (Vec::new(), Vec::new(), Vec::new());
        for group in
            (plan.group_keys.iter()).filter(|g| Arc::ptr_eq(&g.aggregation, &original.r#ref))
        {
            let value = self.read_port(Some(&group.input), &uses)?;
            let mut logical = self.read_logical(&value)?;
            if original.totals(keys.len())
                && let Value::Tuple(logical) = &mut logical
                && let [_, nullability] = &mut logical[..]
            {
                // None in the rows that total the key.
                *nullability = s(EffectiveNullability::Nullable.value());
            }
            keys.push(value.clone());
            let port = self.base.add(
                "port",
                vec![
                    at(address.clone()),
                    Value::Int(ports.len() as i64),
                    s(&format!("c{}", ports.len())),
                    at(value),
                    logical,
                ],
            )?;
            ports.push(port.clone());
            self.ports.insert(k(&group.result), port);
        }
        for item in
            (plan.aggregates.iter()).filter(|a| Arc::ptr_eq(&a.aggregation, &original.r#ref))
        {
            let function = function_name(ast, &item.source);
            let mut arguments = Vec::new();
            for argument in &item.arguments {
                arguments.push(at(self.expression(argument, &uses)?));
            }
            let authored = &ast
                .get(aggregate_call(ast, &item.source))
                .aggregate_order_by;
            let mut order_by = Vec::new();
            for (position, order) in item.order_by.iter().enumerate() {
                let value = self.expression(order, &uses)?;
                let item = (authored.get(position)).ok_or(SchemaError::Python("IndexError"))?;
                let item = ast.get(*item);
                order_by.push(self.base.add(
                    "aggregate_order",
                    vec![
                        at(value),
                        s(item.direction.as_deref().unwrap_or("asc")),
                        s(item.null_order().value()),
                    ],
                )?);
            }
            let logical = _logical(&item.value_type);
            let value = self.base.add(
                "aggregate_value",
                vec![
                    opt(function.as_deref(), s),
                    tuple(arguments),
                    addrs(&order_by),
                    logical.clone(),
                ],
            )?;
            values.push(value.clone());
            let port = self.base.add(
                "port",
                vec![
                    at(address.clone()),
                    Value::Int(ports.len() as i64),
                    s(&format!("c{}", ports.len())),
                    at(value),
                    logical,
                ],
            )?;
            ports.push(port.clone());
            self.ports.insert(k(&item.result), port);
        }
        if block.exports.len() != ports.len() {
            return Err(SchemaError::Python("ValueError"));
        }
        for (reference, port) in block.exports.iter().zip(&ports) {
            self.ports.insert(k(reference), port.clone());
        }
        // Every concrete joined aggregation's region is a current multi-fact region in Rust.
        let law = match &original.authority.source {
            A::ProjectConcreteJoinedAggregation(_) => s("current"),
            _ => Value::None,
        };
        let declaration = self.definition_declaration(definition)?;
        let layout = tuple(self.layout(&address, ports.len()));
        self.base.finish(
            &address,
            vec![
                at(declaration),
                at(r#use),
                at(previous.clone()),
                s(original.mode.value()),
                law,
                addrs(&keys),
                addrs(&values),
                addrs(&ports),
                layout,
            ],
        )?;
        let items: Vec<_> = (plan.group_keys.iter())
            .filter(|g| Arc::ptr_eq(&g.aggregation, &original.r#ref))
            .map(|group| group_key_item(&group.source))
            .collect();
        let flags = (plan.aggregates.iter())
            .filter(|a| Arc::ptr_eq(&a.aggregation, &original.r#ref))
            .map(|item| {
                let call = aggregate_call(ast, &item.source);
                if is_flag(ast, Expr::CallExpr(call)) {
                    let places = flag_places(ast, &items, call);
                    places.ok_or(SchemaError::from(CompiledError::new("COMPILED_FLAG")))
                } else {
                    Ok(Vec::new())
                }
            })
            .collect::<R<Vec<_>>>()?;
        (self.base).grouping_sets(&address, &original.sets, values.iter().zip(&flags))?;
        self.references.insert(k(&block.r#ref), address.clone());
        Ok(address)
    }

    /// py: line 2588
    fn logical_window(
        &mut self,
        definition: &ProjectSQLDefinition,
        block: &pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock,
        previous: &Address,
    ) -> R<Address> {
        use pietto_emit::_project::project_sql_emission_windows::function_identity;
        use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as F;
        let ast = self.ast();
        let plan = self.plan.clone();
        let address = self.base.reserve("window");
        let [r#use] =
            <[Address; 1]>::try_from(self.inputs(&address, std::slice::from_ref(previous))?)
                .map_err(|_| SchemaError::Python("ValueError"))?;
        let uses = [r#use.clone()];
        let incoming = self.use_ports(&r#use)?;
        if block.inputs.len() != incoming.len() {
            return Err(SchemaError::Python("ValueError"));
        }
        for (reference, port) in block.inputs.iter().zip(&incoming) {
            self.ports.insert(k(reference), port.clone());
        }
        let (mut values, mut ports, mut definitions) = (Vec::new(), Vec::new(), Vec::new());
        let mut named: Vec<(Value, Address)> = Vec::new();
        for old in &incoming {
            let value = self
                .base
                .add("read", vec![at(old.clone()), at(r#use.clone()), s("value")])?;
            let logical = self.get(old, "logical")?;
            ports.push(self.base.add(
                "port",
                vec![
                    at(address.clone()),
                    Value::Int(ports.len() as i64),
                    s(&format!("c{}", ports.len())),
                    at(value.clone()),
                    logical,
                ],
            )?);
            values.push(value);
        }
        for original in (plan.windows.iter()).filter(|w| Arc::ptr_eq(&w.block, &block.r#ref)) {
            let policy = (plan.window_policies.iter())
                .find(|p| Arc::ptr_eq(&p.r#ref, &original.policy))
                .cloned()
                .ok_or(SchemaError::Python("StopIteration"))?;
            let actual: Vec<_> = (plan.window_uses.iter())
                .filter(|u| Arc::ptr_eq(&u.window, &original.r#ref))
                .cloned()
                .collect();
            let mut partitions = Vec::new();
            for item in actual
                .iter()
                .filter(|u| u.role.value() == "window_partition")
            {
                partitions.push(self.read_port(item.input.as_ref(), &uses)?);
            }
            let mut orders = Vec::new();
            for item in actual.iter().filter(|u| u.role.value() == "window_order") {
                let value = self.read_port(item.input.as_ref(), &uses)?;
                let binding = (usize::try_from(item.role_position).ok())
                    .and_then(|p| policy.orders.get(p))
                    .ok_or(SchemaError::Python("IndexError"))?;
                let nulls = ast.get(binding.order_item).null_order().value();
                orders.push((value, binding.effective_direction.clone(), nulls));
            }
            let resolved = match &policy.specification.frame {
                F::ValidatedFrame(frame) => frame.resolved.clone(),
                F::ValidatedFrameNotApplicable(frame) => frame.resolved.clone(),
            };
            let frame = match resolved.unit {
                None => Value::None,
                Some(unit) => {
                    let attribute = || SchemaError::Python("AttributeError");
                    let mut bounds = Vec::new();
                    for bound in [resolved.start, resolved.end] {
                        let bound = ast.get(bound.ok_or_else(attribute)?);
                        let offset = match bound.offset {
                            None => Value::None,
                            Some(offset) => at((self.base.literals.get(&offset.raw().index()))
                                .cloned()
                                .ok_or_else(key_error)?),
                        };
                        bounds.push(tuple(vec![s(bound.kind.value()), offset]));
                    }
                    let [start, end] = <[Value; 2]>::try_from(bounds).map_err(|_| attribute())?;
                    tuple(vec![
                        s(unit.value()),
                        start,
                        end,
                        opt(resolved.exclusion.as_ref(), |e| s(e.value())),
                    ])
                }
            };
            let partition_values = addrs(&partitions);
            let order_values = tuple(
                (orders.iter())
                    .map(|(v, d, nulls)| tuple(vec![at(v.clone()), s(d), s(nulls)]))
                    .collect(),
            );
            let mut named_ref = Value::None;
            if let Some(named_use) = &policy.named_use {
                let declared = named_use.composed.base.target_declaration.raw().index();
                let mut partition_ports = Vec::new();
                for value in &partitions {
                    partition_ports.push(self.get(value, "port")?);
                }
                let mut order_ports = Vec::new();
                for (value, direction, nulls) in &orders {
                    order_ports.push(tuple(vec![
                        self.get(value, "port")?,
                        s(direction),
                        s(nulls),
                    ]));
                }
                let key = tuple(vec![
                    Value::Int(declared as i64),
                    tuple(partition_ports),
                    tuple(order_ports),
                    frame.clone(),
                ]);
                let found = (named.iter())
                    .find(|(k, _)| *k == key)
                    .map(|(_, a)| a.clone());
                let found = match found {
                    Some(found) => found,
                    None => {
                        let spec = self.base.add(
                            "window_spec",
                            vec![
                                partition_values.clone(),
                                order_values.clone(),
                                frame.clone(),
                                Value::None,
                            ],
                        )?;
                        let defined = self.base.add(
                            "window_definition",
                            vec![
                                Value::Int(definitions.len() as i64),
                                s(&format!("w{}", definitions.len())),
                                at(spec),
                            ],
                        )?;
                        definitions.push(defined.clone());
                        named.push((key, defined.clone()));
                        defined
                    }
                };
                named_ref = at(found);
            }
            let specification = self.base.add(
                "window_spec",
                vec![partition_values, order_values, frame, named_ref],
            )?;
            let mut arguments = Vec::new();
            for argument in
                (plan.window_arguments.iter()).filter(|a| Arc::ptr_eq(&a.window, &original.r#ref))
            {
                if argument.parameter.is_some() {
                    // A retained declaration carries no header parameter.
                    return fail("COMPILED_EXPORT_SCALAR");
                }
                let value = match &argument.r#use {
                    None => (self.base.literals.get(&argument.expression.raw().index()))
                        .cloned()
                        .ok_or_else(key_error)?,
                    Some(reference) => {
                        let input = (actual.iter())
                            .find(|u| Arc::ptr_eq(&u.r#ref, reference))
                            .cloned()
                            .ok_or(SchemaError::Python("StopIteration"))?;
                        self.read_port(input.input.as_ref(), &uses)?
                    }
                };
                arguments.push(tuple(vec![s(argument.role.value()), at(value)]));
            }
            let logical = _logical(&original.value_type);
            let value = self.base.add(
                "window_value",
                vec![
                    opt(function_identity(ast, original), |f| s(&f)),
                    tuple(arguments),
                    at(specification),
                    addrs(&incoming),
                    Value::Bool(original.selected.is_some()),
                    logical.clone(),
                ],
            )?;
            let port = self.base.add(
                "port",
                vec![
                    at(address.clone()),
                    Value::Int(ports.len() as i64),
                    s(&format!("c{}", ports.len())),
                    at(value.clone()),
                    logical,
                ],
            )?;
            ports.push(port.clone());
            values.push(value);
            self.ports.insert(k(&original.result), port);
        }
        if block.exports.len() != ports.len() {
            return Err(SchemaError::Python("ValueError"));
        }
        for (reference, port) in block.exports.iter().zip(&ports) {
            self.ports.insert(k(reference), port.clone());
        }
        let declaration = self.definition_declaration(definition)?;
        let layout = tuple(self.layout(&address, ports.len()));
        self.base.finish(
            &address,
            vec![
                at(declaration),
                at(r#use),
                at(previous.clone()),
                addrs(&definitions),
                addrs(&values),
                addrs(&ports),
                layout,
            ],
        )?;
        self.references.insert(k(&block.r#ref), address.clone());
        Ok(address)
    }

    /// py: line 2718
    fn logical_results(
        &mut self,
        definition: &ProjectSQLDefinition,
        boundaries: &[Arc<
            pietto_plan::_project::project_sql_plan_results::ProjectSQLResultBoundary,
        >],
        previous: &Address,
    ) -> R<Address> {
        let ast = self.ast();
        let plan = self.plan.clone();
        // An ORDER BY without DISTINCT carries its keys beside the projection; a retained result
        // has no form for such a hidden key yet.
        for boundary in boundaries {
            for reference in &boundary.inputs {
                let port = self.result_ports.get(&k(reference)).ok_or_else(key_error)?;
                if port.canonical.is_none() {
                    return fail("COMPILED_RETAINED_ORDER");
                }
            }
        }
        let address = self.base.reserve("result");
        let [r#use] =
            <[Address; 1]>::try_from(self.inputs(&address, std::slice::from_ref(previous))?)
                .map_err(|_| SchemaError::Python("ValueError"))?;
        let uses = [r#use.clone()];
        let incoming = self.use_ports(&r#use)?;
        for boundary in boundaries {
            for references in [&boundary.inputs, &boundary.outputs] {
                if references.len() != incoming.len() {
                    return Err(SchemaError::Python("ValueError"));
                }
                for (reference, port) in references.iter().zip(&incoming) {
                    self.ports.insert(k(reference), port.clone());
                }
            }
        }
        let within =
            |reference: &Arc<Ref>| boundaries.iter().any(|b| Arc::ptr_eq(&b.r#ref, reference));
        let mut ordering = Vec::new();
        for order in &plan.orders {
            if !within(&order.boundary) {
                continue;
            }
            for reference in &order.items {
                let item = (plan.order_items.iter())
                    .find(|i| Arc::ptr_eq(&i.r#ref, reference))
                    .cloned()
                    .ok_or(SchemaError::Python("StopIteration"))?;
                let expression = (plan.order_expressions.iter())
                    .find(|e| Arc::ptr_eq(&e.r#ref, &item.expression))
                    .cloned()
                    .ok_or(SchemaError::Python("StopIteration"))?;
                let order_port = if let Some(input) = &expression.r#use {
                    let input = (plan.order_uses.iter())
                        .find(|u| Arc::ptr_eq(&u.r#ref, input))
                        .cloned()
                        .ok_or(SchemaError::Python("StopIteration"))?;
                    if input.requirement.is_some() || input.ports.len() != 1 {
                        return fail("COMPILED_RETAINED_ORDER");
                    }
                    input.ports[0].clone()
                } else if item.projected() {
                    item.value.clone()
                } else {
                    return fail("COMPILED_RETAINED_ORDER");
                };
                let read = self.read_port(Some(&order_port), &uses)?;
                ordering.push(tuple(vec![
                    at(read),
                    s(item.source.direction.value()),
                    s(ast.get(item.source.item).null_order().value()),
                ]));
            }
        }
        let (mut values, mut ports) = (Vec::new(), Vec::new());
        if definition.exports.len() != incoming.len() {
            return Err(SchemaError::Python("ValueError"));
        }
        for (i, (original, source)) in definition.exports.iter().zip(&incoming).enumerate() {
            let value = self.base.add(
                "read",
                vec![at(source.clone()), at(r#use.clone()), s("value")],
            )?;
            let logical = self.get(source, "logical")?;
            let port = self.base.add(
                "port",
                vec![
                    at(address.clone()),
                    Value::Int(i as i64),
                    s(&original.identity.name),
                    at(value.clone()),
                    logical,
                ],
            )?;
            values.push(value);
            ports.push(port.clone());
            self.ports.insert(k(&original.r#ref), port);
        }
        let limits: Vec<_> = (plan.result_limits.iter())
            .filter(|v| within(&v.boundary))
            .cloned()
            .collect();
        if limits.len() > 1 {
            return fail("COMPILED_RETAINED_LIMIT");
        }
        let (limit, literal) = match limits.first() {
            None => (Value::None, Value::None),
            // A retained declaration has no header, so no parameter's LIMIT.
            Some(limit) => {
                let literal = limit.literal().ok_or_else(key_error)?;
                let literal = self.base.literals.get(&literal.raw().index());
                (
                    Value::Int(limit.value.ok_or_else(key_error)?),
                    at(literal.cloned().ok_or_else(key_error)?),
                )
            }
        };
        let declaration = self.definition_declaration(definition)?;
        let layout = tuple(self.layout(&address, ports.len()));
        self.base.finish(
            &address,
            vec![
                at(declaration),
                at(previous.clone()),
                addrs(&values),
                Value::Bool(boundaries.iter().any(|b| b.kind.value() == "distinct")),
                tuple(ordering),
                limit,
                literal,
                addrs(&ports),
                layout,
            ],
        )?;
        for boundary in boundaries {
            self.references.insert(k(&boundary.r#ref), address.clone());
        }
        Ok(address)
    }

    /// py: line 2825: one definition's units; an inline let's units have no unit position.
    fn logical_definition(&mut self, definition: &ProjectSQLDefinition, inline: bool) -> R<()> {
        let plan = self.plan.clone();
        let mine = |reference: &Arc<Ref>| Arc::ptr_eq(reference, &definition.r#ref);
        if inline
            && ((plan.set_bodies.iter()).any(|v| mine(&v.definition))
                || (plan.joins.iter()).any(|j| mine(&j.definition))
                || (plan.blocks.iter()).any(|b| {
                    mine(&b.definition) && matches!(b.kind.value(), "aggregate" | "window")
                })
                || (plan.result_boundaries.iter()).any(|b| mine(&b.definition)))
        {
            return fail("COMPILED_RETAINED_CAPTURE");
        }
        let set_bodies: Vec<_> = (plan.set_bodies.iter())
            .filter(|v| mine(&v.definition))
            .cloned()
            .collect();
        if !set_bodies.is_empty() {
            if set_bodies.len() != 1 {
                return fail("COMPILED_RETAINED_SET");
            }
            let terminal = self.logical_set(definition, &set_bodies[0])?;
            self.terminals.insert(k(&definition.r#ref), terminal);
            return Ok(());
        }
        let mut previous = None;
        for join in plan.joins.iter().filter(|j| mine(&j.definition)) {
            previous = Some(self.logical_join(definition, join)?);
        }
        let mut previous = match previous {
            Some(previous) => previous,
            None => {
                let inputs: Vec<_> = (plan.input_uses.iter())
                    .filter(|u| mine(&u.consumer))
                    .collect();
                let [input] = inputs.as_slice() else {
                    return fail("COMPILED_RETAINED_INPUT");
                };
                let previous =
                    (self.terminals.get(&k(&input.producer)).cloned()).ok_or_else(key_error)?;
                for port in &input.ports {
                    self.aliases
                        .insert(k(&port.r#ref), port.producer_port.clone());
                }
                previous
            }
        };
        for block in plan.blocks.iter().filter(|b| mine(&b.definition)) {
            match block.kind.value() {
                "aggregate" => {
                    previous = self.logical_aggregate(definition, block, &previous)?;
                    continue;
                }
                "window" => {
                    previous = self.logical_window(definition, block, &previous)?;
                    continue;
                }
                _ => {}
            }
            let address = self.base.reserve("row");
            let uses = self.inputs(&address, &[previous.clone()])?;
            let incoming = self.use_ports(&uses[0])?;
            if block.inputs.len() != incoming.len() {
                return Err(SchemaError::Python("ValueError"));
            }
            for (reference, port) in block.inputs.iter().zip(incoming) {
                self.ports.insert(k(reference), port);
            }
            let in_block = |reference: &Arc<Ref>| Arc::ptr_eq(reference, &block.r#ref);
            // Later entries win, as in a dict display.
            let mut projection = HashMap::new();
            for p in plan.projections.iter().filter(|p| in_block(&p.block)) {
                projection.insert(k(&p.export), p.expression.clone());
            }
            let mut result_projections = HashMap::new();
            for p in plan
                .aggregate_projections
                .iter()
                .filter(|p| in_block(&p.block))
            {
                result_projections.insert(k(&p.export), p.input.clone());
            }
            for p in plan
                .window_projections
                .iter()
                .filter(|p| in_block(&p.block))
            {
                result_projections.insert(k(&p.export), p.input.clone());
            }
            let mut lets = HashMap::new();
            for p in &plan.let_values {
                if in_block(site_block(&p.site)) {
                    lets.insert(k(&p.port), p.expression.clone());
                }
            }
            let (mut values, mut ports) = (Vec::new(), Vec::new());
            for (i, reference) in block.exports.iter().enumerate() {
                let (value, logical, label) =
                    if let Some(expression) = projection.get(&k(reference)) {
                        let value = self.expression(expression, &uses)?;
                        let logical = self.expression_logical(expression)?;
                        (value, logical, self.original_label(reference)?)
                    } else if let Some(input) = result_projections.get(&k(reference)) {
                        let value = self.read_port(Some(input), &uses)?;
                        let logical = self.read_logical(&value)?;
                        (value, logical, self.original_label(reference)?)
                    } else if let Some(expression) = lets.get(&k(reference)) {
                        let value = self.expression(expression, &uses)?;
                        let logical = self.expression_logical(expression)?;
                        (value, logical, format!("c{i}"))
                    } else {
                        let source = (self.stage_ports.get(&k(reference)))
                            .ok_or_else(key_error)?
                            .source
                            .clone();
                        let value = self.read_port(Some(&source), &uses)?;
                        let logical = self.read_logical(&value)?;
                        (value, logical, format!("c{i}"))
                    };
                values.push(value.clone());
                let port = self.base.add(
                    "port",
                    vec![
                        at(address.clone()),
                        Value::Int(i as i64),
                        s(&label),
                        at(value),
                        logical,
                    ],
                )?;
                ports.push(port.clone());
                self.ports.insert(k(reference), port);
            }
            let filter = (plan.filters.iter())
                .find(|f| in_block(filter_block(&f.site)))
                .map(|f| f.predicate.clone());
            let predicate = match filter {
                None => Value::None,
                Some(predicate) => at(self.expression(&predicate, &uses)?),
            };
            let declaration = self.definition_declaration(definition)?;
            let layout = if inline {
                tuple(vec![
                    Value::None,
                    tuple(vec![]),
                    s("s0"),
                    Value::Bool(false),
                    Value::None,
                ])
            } else {
                tuple(self.layout(&address, ports.len()))
            };
            self.base.finish(
                &address,
                vec![
                    at(declaration),
                    at(uses[0].clone()),
                    at(previous.clone()),
                    s(block.kind.value()),
                    addrs(&values),
                    predicate,
                    addrs(&ports),
                    layout,
                ],
            )?;
            self.references.insert(k(&block.r#ref), address.clone());
            previous = address;
        }
        let boundaries: Vec<_> = (plan.result_boundaries.iter())
            .filter(|b| mine(&b.definition))
            .cloned()
            .collect();
        if !boundaries.is_empty() {
            previous = self.logical_results(definition, &boundaries, &previous)?;
        }
        self.terminals
            .insert(k(&definition.r#ref), previous.clone());
        let finals = self.owned_ports(&previous)?;
        if definition.exports.len() != finals.len() {
            return Err(SchemaError::Python("ValueError"));
        }
        for (old, port) in definition.exports.iter().zip(finals) {
            self.ports.insert(k(&old.r#ref), port);
        }
        Ok(())
    }

    /// `self.original_ports[reference].identity.name`.
    fn original_label(&self, reference: &Arc<Ref>) -> R<String> {
        let port = self
            .original_ports
            .get(&k(reference))
            .ok_or_else(key_error)?;
        Ok(port.identity.name.clone())
    }

    /// `_logical(self.expressions[reference].value_type)`.
    fn expression_logical(&self, reference: &Arc<Ref>) -> R<Value> {
        let expression = self.expressions.get(&k(reference)).ok_or_else(key_error)?;
        Ok(_logical(expression.value_type()))
    }

    /// py: line 2949
    pub fn run(&mut self) -> R<Description> {
        let plan = self.plan.clone();
        self.source_inputs()?;
        self.base.literal_records()?;
        // A capturing let is exported at its single read, inline.
        let captured: HashSet<usize> = plan.captures.iter().map(|c| k(&c.inner)).collect();
        for definition in &plan.bindings.definitions {
            let at = k(&definition.r#ref);
            if !self.terminals.contains_key(&at) && !captured.contains(&at) {
                self.logical_definition(definition, false)?;
            }
        }
        self.base.any_records()?;
        self.base.predicate_records()?;
        let selected = (plan.bindings.definitions.iter())
            .find(|d| Arc::ptr_eq(&d.entry.owner(), &self.checked.selected_owner))
            .cloned()
            .ok_or(SchemaError::Python("StopIteration"))?;
        let terminal = (self.terminals.get(&k(&selected.r#ref)).cloned()).ok_or_else(key_error)?;
        let mut ports = Vec::new();
        for port in &selected.exports {
            ports.push(
                self.ports
                    .get(&k(&port.r#ref))
                    .cloned()
                    .ok_or_else(key_error)?,
            );
        }
        let requests = self.base.request_records()?;
        let declaration = self.definition_declaration(&selected)?;
        let query = self.base.add(
            "entry",
            vec![
                at(declaration),
                at(terminal),
                addrs(&ports),
                addrs(&requests),
                tuple(vec![]),
            ],
        )?;
        let mut records: Vec<Arc<Record>> = Vec::new();
        for record in self.base.records.values() {
            // `r.address` of an unfinished record.
            let record = record.clone();
            records.push(Arc::new(
                record.ok_or(SchemaError::Python("AttributeError"))?,
            ));
        }
        let members = MEMBERS
            .iter()
            .map(|name| {
                let kinds = &MEMBER_KINDS[*name];
                (
                    (*name).to_owned(),
                    (records.iter())
                        .filter(|r| kinds.contains(r.address.kind.as_str()))
                        .cloned()
                        .collect(),
                )
            })
            .collect();
        Ok(Description {
            compatibility: self.base.compatibility.clone(),
            query,
            members,
        })
    }
}

/// `site.block` of a let value's or filter's site.
fn site_block(site: &pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite) -> &Arc<Ref> {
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
