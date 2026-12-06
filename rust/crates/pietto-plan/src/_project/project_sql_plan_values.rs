//! Mirror of `pietto._project.project_sql_plan_values` (`src/pietto/_project/project_sql_plan_values.py`, 184 lines; Pietto 191f0eed).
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

use pietto_ast::ast_nodes::{Ast, NodeId};
use pietto_project_core::py::ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root;
use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry;

use crate::_project::project_sql_plan::{
    ProjectSQLDefinition, ProjectSQLOriginProvenance, ProjectSQLPlanRef,
    ProjectSQLPlanRefKind as K, Raised, owner_definition, strict_zip,
};
use crate::_project::project_sql_plan_results::{
    ProjectSQLResultPort, ProjectSQLResultPortKey, ProjectSQLResultPortRole, ResultAllocator,
};
use crate::py::{
    ProjectRowFieldOrValueType, ProjectValuesRelationOrProjectTableFunctionRelation as Relation,
};

/// py: `_project/project_sql_plan_values.py:32`
pub struct ProjectSQLValuesBody {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub source: std::sync::Arc<
        pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedValuesOutput,
    >,
    pub relation: crate::py::ProjectValuesRelationOrProjectTableFunctionRelation,
    pub columns: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub outputs: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub rows: Vec<Vec<pietto_project_core::_project::project_values::ProjectValuesLiteral>>,
    pub properties: std::sync::Arc<
        pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
    >,
    pub function: Option<String>,
    pub arguments: Vec<i64>,
    pub row_count: Option<i64>,
}
impl PartialEq for ProjectSQLValuesBody {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLValuesBody {}
impl std::hash::Hash for ProjectSQLValuesBody {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_values.py:54`
pub struct ProjectSQLValuesColumn {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub body: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub position: i64,
    pub source: std::sync::Arc<pietto_project_core::_project::project_values::ProjectValuesColumn>,
    pub semantic: std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutputField>,
    pub field: std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>,
    pub output: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLValuesColumn {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLValuesColumn {}
impl std::hash::Hash for ProjectSQLValuesColumn {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_values.py:66`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Witness {
    ProjectSQLValuesBody(
        std::sync::Arc<crate::_project::project_sql_plan_values::ProjectSQLValuesBody>,
    ),
    ProjectSQLValuesColumn(
        std::sync::Arc<crate::_project::project_sql_plan_values::ProjectSQLValuesColumn>,
    ),
}

/// py: `_project/project_sql_plan_values.py:69`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLValuesDemandKind {
    /// `ROWS`
    Rows,
    /// `COLUMN`
    Column,
}
impl ProjectSQLValuesDemandKind {
    pub const ALL: &'static [Self] = &[Self::Rows, Self::Column];
    pub fn value(self) -> &'static str {
        match self {
            Self::Rows => "values_fixed_rows_within_static_bounds",
            Self::Column => "values_declared_column_type_and_nullability",
        }
    }
}
impl PartialOrd for ProjectSQLValuesDemandKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLValuesDemandKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_values.py:75`
pub struct ProjectSQLValuesDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub kind: crate::_project::project_sql_plan_values::ProjectSQLValuesDemandKind,
    pub witness: crate::_project::project_sql_plan_values::Witness,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLValuesDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLValuesDemand {}
impl std::hash::Hash for ProjectSQLValuesDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

type Ref = Arc<ProjectSQLPlanRef>;

/// py: `_project/project_sql_plan_values.py:83`
pub fn build_body(
    definition: &ProjectSQLDefinition,
    alloc: &mut dyn ResultAllocator,
) -> Result<
    (
        Arc<ProjectSQLValuesBody>,
        Vec<Arc<ProjectSQLValuesColumn>>,
        Vec<Arc<ProjectSQLResultPort>>,
    ),
    Raised,
> {
    let ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedValuesOutput(entry) = &definition.entry
    else {
        return Err(Raised::new("AssertionError", ""));
    };
    let semantic = &entry.semantic_entry;
    let lost = || Raised::value_error("VALUES body lost its authored typed relation");
    let owner = owner_definition(&entry.owner());
    // An Unnest's rows are its JOIN's (U1): results build it no body.
    let relation = match &semantic.root {
        Root::ProjectValuesRelation(r)
            if r.definition.raw() == owner && r.diagnostics.is_empty() =>
        {
            Relation::ProjectValuesRelation(r.clone())
        }
        Root::ProjectTableFunctionRelation(r)
            if r.definition.raw() == owner && r.diagnostics.is_empty() =>
        {
            Relation::ProjectTableFunctionRelation(r.clone())
        }
        _ => return Err(lost()),
    };
    let (function, arguments, row_count, columns_of) = match &relation {
        Relation::ProjectTableFunctionRelation(r) => {
            let signature = r
                .signature
                .as_ref()
                .ok_or_else(|| Raised::new("AssertionError", ""))?;
            (
                Some(signature.identity.clone()),
                r.arguments.clone(),
                Some(r.row_count),
                &r.columns,
            )
        }
        Relation::ProjectValuesRelation(r) => (None, Vec::new(), None, &r.columns),
    };
    let body_ref = alloc.r#ref(K::ValuesBody);
    strict_zip(&[
        columns_of.len(),
        semantic.fields.len(),
        definition.exports.len(),
    ])?;
    let (mut columns, mut outputs) = (Vec::new(), Vec::new());
    for (i, ((source, field), canonical)) in columns_of
        .iter()
        .zip(&semantic.fields)
        .zip(&definition.exports)
        .enumerate()
    {
        let column_ref = alloc.r#ref(K::ValuesColumn);
        let output = alloc.port(
            &definition.r#ref,
            &body_ref,
            ProjectSQLResultPortRole::Output,
            i as i64,
            &column_ref,
            Some(canonical.clone()),
            ProjectSQLResultPortKey::ValuesField(field.clone()),
            ProjectRowFieldOrValueType::ProjectRowField(field.field.clone()),
        );
        columns.push(Arc::new(ProjectSQLValuesColumn {
            r#ref: column_ref,
            body: body_ref.clone(),
            position: i as i64,
            source: source.clone(),
            semantic: field.clone(),
            field: canonical.field.clone(),
            output: output.r#ref.clone(),
        }));
        outputs.push(output);
    }
    let rows = match &relation {
        Relation::ProjectValuesRelation(r) => r.rows.clone(),
        Relation::ProjectTableFunctionRelation(_) => Vec::new(),
    };
    let body = Arc::new(ProjectSQLValuesBody {
        r#ref: body_ref,
        definition: definition.r#ref.clone(),
        source: entry.clone(),
        relation,
        columns: columns.iter().map(|column| column.r#ref.clone()).collect(),
        outputs: outputs.iter().map(|output| output.r#ref.clone()).collect(),
        rows,
        properties: entry.active_properties.clone(),
        function,
        arguments,
        row_count,
    });
    Ok((body, columns, outputs))
}

/// py: `_project/project_sql_plan_values.py:150`
/// The authored node a zero-input body's structure and columns answer to.
pub fn authored_cause(ast: &Ast, relation: &Relation) -> NodeId {
    match relation {
        Relation::ProjectValuesRelation(r) => ast.get(r.definition).body.raw(),
        Relation::ProjectTableFunctionRelation(r) => ast.get(r.definition).source.raw(),
    }
}

/// py: `_project/project_sql_plan_values.py:161`
/// Read the authored VALUES body and column; no allocation or analysis.
pub fn origin_parts(
    ast: &Ast,
    witness: &Witness,
    bodies: &HashMap<Ref, Arc<ProjectSQLValuesBody>>,
) -> Result<
    (
        Ref,
        NodeId,
        Vec<Ref>,
        ProjectSQLOriginProvenance,
        Vec<ProjectSQLValuesDemandKind>,
    ),
    Raised,
> {
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLValuesDemandKind as D;
    match witness {
        Witness::ProjectSQLValuesBody(witness) => Ok((
            witness.definition.clone(),
            authored_cause(ast, &witness.relation),
            witness
                .columns
                .iter()
                .chain(&witness.outputs)
                .cloned()
                .collect(),
            P::GeneratedStructure,
            vec![D::Rows],
        )),
        Witness::ProjectSQLValuesColumn(witness) => {
            let body = bodies
                .get(&witness.body)
                .ok_or_else(|| Raised::new("KeyError", ""))?;
            let cause = match &body.relation {
                Relation::ProjectValuesRelation(r) => {
                    let values = ast.get(ast.get(r.definition).body);
                    values.columns[witness.position as usize].raw()
                }
                relation => authored_cause(ast, relation),
            };
            Ok((
                body.definition.clone(),
                cause,
                vec![witness.body.clone(), witness.output.clone()],
                P::TypeProof,
                vec![D::Column],
            ))
        }
    }
}
