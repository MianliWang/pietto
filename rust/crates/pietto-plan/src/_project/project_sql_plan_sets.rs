//! Mirror of `pietto._project.project_sql_plan_sets` (`src/pietto/_project/project_sql_plan_sets.py`, 279 lines; Pietto 191f0eed).
#![allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity): interior mutability never moves a key
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::HashMap;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Id, NodeId, SetOperationKind, SetRelationDef};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652;
use pietto_qbir::_project::project_query_block_ir::{
    ProjectIRConcreteQueryBlockEntry, ProjectIRSetOperandInput,
};

use crate::_project::project_sql_plan::{
    ProjectSQLDefinition, ProjectSQLInputUse, ProjectSQLOriginProvenance, ProjectSQLPlan,
    ProjectSQLPlanRef, ProjectSQLPlanRefKind as K, Raised, strict_zip,
};
use crate::_project::project_sql_plan_results::{
    ProjectSQLResultPort, ProjectSQLResultPortKey, ProjectSQLResultPortRole, ResultAllocator,
};
use crate::py::{ProjectRowFieldOrValueType, ProjectSQLPortOrProjectSQLResultPort};

/// py: `_project/project_sql_plan_sets.py:42`
pub struct ProjectSQLSetBody {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub source: std::sync::Arc<
        pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedSetOperationOutput,
    >,
    pub operation:
        std::sync::Arc<pietto_project_core::_project::project_set_operations::ProjectSetOperation>,
    pub kind: pietto_ast::ast_nodes::SetOperationKind,
    pub quantifier: pietto_ast::ast_nodes::SetOperationQuantifier,
    pub multiplicity:
        pietto_project_core::_project::project_set_operations::ProjectSetMultiplicityLaw,
    pub requires_equivalence: bool,
    pub full_row_unique: bool,
    pub fold: String,
    pub operands: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub columns: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub outputs: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub row_domain: std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedRowDomain,
    >,
    pub properties: std::sync::Arc<
        pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
    >,
    pub uniqueness: Option<
        std::sync::Arc<
            pietto_project_core::_project::project_final_outputs::ProjectSetFullRowUniqueness,
        >,
    >,
}
impl PartialEq for ProjectSQLSetBody {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLSetBody {}
impl std::hash::Hash for ProjectSQLSetBody {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_sets.py:62`
pub struct ProjectSQLSetOperand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub body: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub source:
        std::sync::Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRSetOperandInput>,
    pub r#use: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLInputUse>,
    pub producer: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub fields: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
}
impl PartialEq for ProjectSQLSetOperand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLSetOperand {}
impl std::hash::Hash for ProjectSQLSetOperand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_sets.py:73`
pub struct ProjectSQLSetInput {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub operand: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub binding: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>,
    pub terminal: crate::py::ProjectSQLPortOrProjectSQLResultPort,
    pub evidence: std::sync::Arc<
        pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceField,
    >,
}
impl PartialEq for ProjectSQLSetInput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLSetInput {}
impl std::hash::Hash for ProjectSQLSetInput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_sets.py:83`
pub struct ProjectSQLSetColumn {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub body: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub source: std::sync::Arc<pietto_project_core::_project::project_set_operations::ProjectSetColumn>,
    pub semantic: std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutputField>,
    pub field: std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>,
    pub inputs: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub value_inputs: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub output: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLSetColumn {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLSetColumn {}
impl std::hash::Hash for ProjectSQLSetColumn {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_sets.py:97`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Witness {
    ProjectSQLSetBody(std::sync::Arc<crate::_project::project_sql_plan_sets::ProjectSQLSetBody>),
    ProjectSQLSetOperand(
        std::sync::Arc<crate::_project::project_sql_plan_sets::ProjectSQLSetOperand>,
    ),
    ProjectSQLSetInput(std::sync::Arc<crate::_project::project_sql_plan_sets::ProjectSQLSetInput>),
    ProjectSQLSetColumn(
        std::sync::Arc<crate::_project::project_sql_plan_sets::ProjectSQLSetColumn>,
    ),
}

/// py: `_project/project_sql_plan_sets.py:102`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLSetDemandKind {
    /// `OPERATION`
    Operation,
    /// `PROPERTIES`
    Properties,
    /// `COMPARISON`
    Comparison,
    /// `OPERAND`
    Operand,
    /// `INPUT`
    Input,
    /// `COLUMN`
    Column,
}
impl ProjectSQLSetDemandKind {
    pub const ALL: &'static [Self] = &[
        Self::Operation,
        Self::Properties,
        Self::Comparison,
        Self::Operand,
        Self::Input,
        Self::Column,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Operation => "set_operation_quantifier_multiplicity_and_membership",
            Self::Properties => "set_properties_and_row_domain",
            Self::Comparison => "set_whole_row_equivalence",
            Self::Operand => "set_operand_membership",
            Self::Input => "set_input_type_null_and_representation",
            Self::Column => "set_positional_column_and_value_sources",
        }
    }
}
impl PartialOrd for ProjectSQLSetDemandKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLSetDemandKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_sets.py:112`
pub struct ProjectSQLSetDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub kind: crate::_project::project_sql_plan_sets::ProjectSQLSetDemandKind,
    pub witness: crate::_project::project_sql_plan_sets::Witness,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLSetDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLSetDemand {}
impl std::hash::Hash for ProjectSQLSetDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

type Ref = Arc<ProjectSQLPlanRef>;

/// The `SetRelationDef` an occurrence authors, if it is one.
fn set_definition(owner: &ProjectDeclarationOccurrence) -> Option<Id<SetRelationDef>> {
    match &owner.definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SetRelationDef(id)) => {
            Some(*id)
        }
        _ => None,
    }
}

/// The builder's outputs: the body, its operands, inputs, columns and output ports.
pub type SetBodyParts = (
    Arc<ProjectSQLSetBody>,
    Vec<Arc<ProjectSQLSetOperand>>,
    Vec<Arc<ProjectSQLSetInput>>,
    Vec<Arc<ProjectSQLSetColumn>>,
    Vec<Arc<ProjectSQLResultPort>>,
);

/// py: `_project/project_sql_plan_sets.py:120`
/// `uses` maps each operand image (by identity, Python's `id(image)`) to its input use;
/// `terminals` maps a producer port to its terminal port.
pub fn build_body(
    ast: &Ast,
    definition: &ProjectSQLDefinition,
    uses: &HashMap<*const ProjectIRSetOperandInput, Arc<ProjectSQLInputUse>>,
    terminals: &HashMap<Ref, ProjectSQLPortOrProjectSQLResultPort>,
    alloc: &mut dyn ResultAllocator,
) -> Result<SetBodyParts, Raised> {
    #[cfg(test)]
    pietto_semantic::forge_counters::hit("project_sql_plan_sets.build_body");
    let ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedSetOperationOutput(entry) =
        &definition.entry
    else {
        return Err(Raised::new("AssertionError", ""));
    };
    let semantic = &entry.semantic_entry;
    let operation = &semantic.root;
    let authored = set_definition(&operation.owner)
        .map(|id| ast.get(ast.get(id).body))
        .filter(|body| body.quantifier.is_some())
        .ok_or_else(|| Raised::value_error("SET body lost its original explicit quantifier"))?;
    let quantifier = authored.quantifier.expect("checked above");
    let body_ref = alloc.r#ref(K::SetBody);
    let (mut operands, mut inputs, mut columns, mut outputs) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (i, image) in entry.operands.iter().enumerate() {
        let r#use = uses
            .get(&Arc::as_ptr(image))
            .ok_or_else(|| Raised::new("KeyError", ""))?;
        let operand_ref = alloc.r#ref(K::SetOperand);
        let mut local_inputs = Vec::new();
        strict_zip(&[r#use.ports.len(), image.source.fields.len()])?;
        for (j, (binding, evidence)) in r#use.ports.iter().zip(&image.source.fields).enumerate() {
            let producer = binding
                .producer_port
                .as_ref()
                .ok_or_else(|| Raised::new("AssertionError", ""))?;
            let terminal = terminals
                .get(producer)
                .ok_or_else(|| Raised::new("KeyError", ""))?;
            let value = Arc::new(ProjectSQLSetInput {
                r#ref: alloc.r#ref(K::SetInput),
                operand: operand_ref.clone(),
                position: j as i64,
                binding: binding.clone(),
                terminal: terminal.clone(),
                evidence: evidence.clone(),
            });
            local_inputs.push(value.r#ref.clone());
            inputs.push(value);
        }
        operands.push(Arc::new(ProjectSQLSetOperand {
            r#ref: operand_ref,
            body: body_ref.clone(),
            position: i as i64,
            source: image.clone(),
            r#use: r#use.clone(),
            producer: r#use.producer.clone(),
            fields: local_inputs,
        }));
    }
    strict_zip(&[
        operation.columns.len(),
        semantic.fields.len(),
        definition.exports.len(),
    ])?;
    for (i, ((source, field), canonical)) in operation
        .columns
        .iter()
        .zip(&semantic.fields)
        .zip(&definition.exports)
        .enumerate()
    {
        let column_ref = alloc.r#ref(K::SetColumn);
        let output = alloc.port(
            &definition.r#ref,
            &body_ref,
            ProjectSQLResultPortRole::Output,
            i as i64,
            &column_ref,
            Some(canonical.clone()),
            ProjectSQLResultPortKey::SetField(field.clone()),
            ProjectRowFieldOrValueType::ProjectRowField(field.field.clone()),
        );
        let positions: Vec<Ref> = operands
            .iter()
            .map(|operand| {
                operand
                    .fields
                    .get(i)
                    .cloned()
                    .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))
            })
            .collect::<Result<_, _>>()?;
        let value_inputs = if authored.kind == SetOperationKind::Except {
            positions[..positions.len().min(1)].to_vec()
        } else {
            positions.clone()
        };
        columns.push(Arc::new(ProjectSQLSetColumn {
            r#ref: column_ref,
            body: body_ref.clone(),
            position: i as i64,
            source: source.clone(),
            semantic: field.clone(),
            field: canonical.field.clone(),
            inputs: positions,
            value_inputs,
            output: output.r#ref.clone(),
        }));
        outputs.push(output);
    }
    let body = Arc::new(ProjectSQLSetBody {
        r#ref: body_ref,
        definition: definition.r#ref.clone(),
        source: entry.clone(),
        operation: operation.clone(),
        kind: authored.kind,
        quantifier,
        multiplicity: operation.multiplicity,
        requires_equivalence: operation.requires_equivalence,
        full_row_unique: operation.full_row_unique,
        fold: "source_order_left_fold".to_owned(),
        operands: operands
            .iter()
            .map(|operand| operand.r#ref.clone())
            .collect(),
        columns: columns.iter().map(|column| column.r#ref.clone()).collect(),
        outputs: outputs.iter().map(|output| output.r#ref.clone()).collect(),
        row_domain: semantic.row_domain.clone(),
        properties: entry.active_properties.clone(),
        uniqueness: semantic.uniqueness.clone(),
    });
    Ok((body, operands, inputs, columns, outputs))
}

/// `origin_context(plan)`: the SET bodies and operands by ref.
pub type SetOriginContext = (
    HashMap<Ref, Arc<ProjectSQLSetBody>>,
    HashMap<Ref, Arc<ProjectSQLSetOperand>>,
);

/// py: `_project/project_sql_plan_sets.py:219`
pub fn origin_context(plan: &ProjectSQLPlan) -> SetOriginContext {
    (
        plan.set_bodies
            .iter()
            .map(|body| (body.r#ref.clone(), body.clone()))
            .collect(),
        plan.set_operands
            .iter()
            .map(|operand| (operand.r#ref.clone(), operand.clone()))
            .collect(),
    )
}

/// py: `_project/project_sql_plan_sets.py:226`
/// Read original sites and explicit edges; no allocation or semantic analysis.
pub fn origin_parts(
    ast: &Ast,
    witness: &Witness,
    context: &SetOriginContext,
) -> Result<
    (
        Ref,
        NodeId,
        Vec<Ref>,
        ProjectSQLOriginProvenance,
        Vec<ProjectSQLSetDemandKind>,
    ),
    Raised,
> {
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLSetDemandKind as D;
    let (bodies, operands) = context;
    let key_error = || Raised::new("KeyError", "");
    let operand_node =
        |operand: &ProjectSQLSetOperand| operand.source.source.resolution.reference.operand.raw();
    match witness {
        Witness::ProjectSQLSetBody(witness) => {
            let definition = set_definition(&witness.operation.owner)
                .ok_or_else(|| Raised::value_error("SET origin requires its authored body"))?;
            let mut kinds = vec![D::Operation, D::Properties];
            if witness.requires_equivalence {
                kinds.push(D::Comparison);
            }
            Ok((
                witness.definition.clone(),
                ast.get(definition).body.raw(),
                witness
                    .operands
                    .iter()
                    .chain(&witness.outputs)
                    .cloned()
                    .collect(),
                P::Membership,
                kinds,
            ))
        }
        Witness::ProjectSQLSetOperand(witness) => {
            let body = bodies.get(&witness.body).ok_or_else(key_error)?;
            Ok((
                body.definition.clone(),
                operand_node(witness),
                [witness.r#use.r#ref.clone(), witness.producer.clone()]
                    .into_iter()
                    .chain(witness.fields.iter().cloned())
                    .collect(),
                P::Membership,
                vec![D::Operand],
            ))
        }
        Witness::ProjectSQLSetInput(witness) => {
            let operand = operands.get(&witness.operand).ok_or_else(key_error)?;
            let body = bodies.get(&operand.body).ok_or_else(key_error)?;
            let provenance = if body.kind == SetOperationKind::Except && operand.position > 0 {
                P::Membership
            } else {
                P::Value
            };
            let terminal = match &witness.terminal {
                ProjectSQLPortOrProjectSQLResultPort::ProjectSQLPort(port) => port.r#ref.clone(),
                ProjectSQLPortOrProjectSQLResultPort::ProjectSQLResultPort(port) => {
                    port.r#ref.clone()
                }
            };
            Ok((
                body.definition.clone(),
                operand_node(operand),
                vec![
                    witness.operand.clone(),
                    witness.binding.r#ref.clone(),
                    terminal,
                ],
                provenance,
                vec![D::Input],
            ))
        }
        Witness::ProjectSQLSetColumn(witness) => {
            let body = bodies.get(&witness.body).ok_or_else(key_error)?;
            let definition = set_definition(&body.operation.owner)
                .ok_or_else(|| Raised::new("AttributeError", "'body'"))?;
            Ok((
                body.definition.clone(),
                ast.get(definition).body.raw(),
                std::iter::once(witness.body.clone())
                    .chain(witness.inputs.iter().cloned())
                    .chain(std::iter::once(witness.output.clone()))
                    .collect(),
                P::Value,
                vec![D::Column],
            ))
        }
    }
}
