//! Mirror of `pietto._project.project_sql_plan_nested` (`src/pietto/_project/project_sql_plan_nested.py`, 360 lines; Pietto 191f0eed).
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

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, CollectRelationExpr, Id};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::module_semantic_fact_preservation::{
    ProjectModuleCollectReadFact, ProjectModuleUnnestOccurrenceFact,
};
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;

use crate::_project::project_sql_plan::{
    ProjectSQLOriginProvenance, ProjectSQLPlan, ProjectSQLPlanRef, ProjectSQLPlanRefKind as K,
    ProjectSQLPort, ProjectSQLProjection, Raised, entry_owner,
};
use crate::_project::project_sql_plan_results::{ProjectSQLOrder, ProjectSQLResultLimit};
use crate::py::{
    ProjectSQLCollectOrProjectSQLUnnest, ProjectSQLProjectionOrProjectSQLAggregateProjection,
};

/// py: `_project/project_sql_plan_nested.py:42`
pub struct ProjectSQLCollect {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub block: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub export: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub r#use: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub producer: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub children: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub captures: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub semantic: std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
    pub fact: std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact>,
}
impl PartialEq for ProjectSQLCollect {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLCollect {}
impl std::hash::Hash for ProjectSQLCollect {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_nested.py:68`
pub struct ProjectSQLUnnest {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub join: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub input: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub definition: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub source: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub collect: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub outputs: Vec<std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>>,
    pub semantic: std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleUnnestOccurrenceFact>,
}
impl PartialEq for ProjectSQLUnnest {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLUnnest {}
impl std::hash::Hash for ProjectSQLUnnest {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_plan_nested.py:90`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLCollectionDemandKind {
    /// `COLLECT`
    Collect,
    /// `COLLECT_ORDER`
    CollectOrder,
    /// `COLLECT_EXPORT`
    CollectExport,
    /// `UNNEST_ROWS`
    UnnestRows,
    /// `UNNEST_SOURCE`
    UnnestSource,
}
impl ProjectSQLCollectionDemandKind {
    pub const ALL: &'static [Self] = &[
        Self::Collect,
        Self::CollectOrder,
        Self::CollectExport,
        Self::UnnestRows,
        Self::UnnestSource,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Collect => "collect_completed_bag_per_parent_row",
            Self::CollectOrder => "collect_element_order_from_producer_order",
            Self::CollectExport => "collect_container_and_child_fields",
            Self::UnnestRows => "unnest_child_rows_and_left_placeholder",
            Self::UnnestSource => "unnest_source_field_and_children",
        }
    }
}
impl PartialOrd for ProjectSQLCollectionDemandKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLCollectionDemandKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_sql_plan_nested.py:99`
pub struct ProjectSQLCollectionDemand {
    pub r#ref: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub subject: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
    pub kind: crate::_project::project_sql_plan_nested::ProjectSQLCollectionDemandKind,
    pub witness: crate::py::ProjectSQLCollectOrProjectSQLUnnest,
    pub origin: std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>,
}
impl PartialEq for ProjectSQLCollectionDemand {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLCollectionDemand {}
impl std::hash::Hash for ProjectSQLCollectionDemand {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

type Ref = Arc<ProjectSQLPlanRef>;

/// py: `_project/project_sql_plan_nested.py:121`
/// The one Collect read fact of `expression` in `owner`'s semantic facts, the single
/// authority of its value (D-S04-4).
pub fn collect_read(
    ast: &Ast,
    completed: &Arc<ProjectConcreteCompletedSemanticResult>,
    owner: &Arc<ProjectDeclarationOccurrence>,
    expression: Id<CollectRelationExpr>,
) -> Result<Arc<ProjectModuleCollectReadFact>, Raised> {
    let facts = completed.completion.plan.semantic_facts.find_owner(owner);
    let matches: Vec<_> = facts
        .iter()
        .flat_map(|fact| fact.collect_reads.iter())
        .filter(|item| item.expression(ast) == expression)
        .collect();
    if facts.len() != 1 || matches.len() != 1 {
        return Err(Raised::value_error(
            "A Collect read requires its one read fact.",
        ));
    }
    Ok(matches[0].clone())
}

/// py: `_project/project_sql_plan_nested.py:141`
/// The one input fact of the Unnest occurrence `owner` (D-S05-7).
pub fn unnest_occurrence(
    completed: &Arc<ProjectConcreteCompletedSemanticResult>,
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> Result<Arc<ProjectModuleUnnestOccurrenceFact>, Raised> {
    let facts = completed.completion.plan.semantic_facts.find_owner(owner);
    match (&owner.unnest, &facts[..]) {
        (Some(_), [fact]) => match &fact.unnest_occurrence {
            Some(occurrence) if occurrence.nested_type.is_some() => Ok(occurrence.clone()),
            _ => Err(Raised::value_error(
                "An Unnest requires its one typed input fact.",
            )),
        },
        _ => Err(Raised::value_error(
            "An Unnest requires its one typed input fact.",
        )),
    }
}

/// py: `_project/project_sql_plan_nested.py:158`
/// The producer's own ORDER: its items are the element order (D71.03).
pub fn collect_order(
    plan: &ProjectSQLPlan,
    collect: &ProjectSQLCollect,
) -> Result<Arc<ProjectSQLOrder>, Raised> {
    let owner = _producer_owner(plan, collect)?;
    let matches: Vec<_> = plan
        .orders
        .iter()
        .filter(|order| Arc::ptr_eq(&order.source.owner, &owner))
        .collect();
    match matches[..] {
        [order] => Ok(order.clone()),
        _ => Err(Raised::value_error(
            "A Collect read requires its producer's one ORDER.",
        )),
    }
}

/// py: `_project/project_sql_plan_nested.py:168`
/// The producer's own LIMIT, if any; it applies per parent row.
pub fn collect_limit(
    plan: &ProjectSQLPlan,
    collect: &ProjectSQLCollect,
) -> Result<Option<Arc<ProjectSQLResultLimit>>, Raised> {
    let boundaries: HashSet<&Ref> = plan
        .result_boundaries
        .iter()
        .filter(|boundary| Arc::ptr_eq(&boundary.definition, &collect.producer))
        .map(|boundary| &boundary.r#ref)
        .collect();
    let matches: Vec<_> = plan
        .result_limits
        .iter()
        .filter(|limit| boundaries.contains(&limit.boundary))
        .collect();
    if matches.len() > 1 {
        return Err(Raised::value_error(
            "A Collect producer has at most one LIMIT.",
        ));
    }
    Ok(matches.first().map(|limit| (*limit).clone()))
}

/// py: `_project/project_sql_plan_nested.py:185`
/// The unique Collect authority reachable from one nested port.
pub fn collect_of(plan: &ProjectSQLPlan, port: &Ref) -> Result<Arc<ProjectSQLCollect>, Raised> {
    let edges = _index(
        plan.input_ports
            .iter()
            .map(|value| (value.r#ref.clone(), value.producer_port.clone()))
            .chain(
                plan.join_ports
                    .iter()
                    .map(|value| (value.r#ref.clone(), Some(value.source.clone()))),
            )
            .chain(
                plan.stage_ports
                    .iter()
                    .map(|value| (value.r#ref.clone(), Some(value.source.clone()))),
            )
            .chain(
                plan.result_ports
                    .iter()
                    .map(|value| (value.r#ref.clone(), Some(value.source.clone()))),
            )
            .chain(
                plan.result_exports
                    .iter()
                    .map(|value| (value.r#ref.clone(), Some(value.port.clone()))),
            ),
    );
    let by_export = _index(
        plan.collects
            .iter()
            .map(|value| (value.export.clone(), value.clone())),
    );
    let by_ref = _index(
        plan.collects
            .iter()
            .map(|value| (value.r#ref.clone(), value.clone())),
    );
    let projections = _index(
        plan.projections
            .iter()
            .map(|value| (value.export.clone(), value.clone())),
    );
    let projected = _index(
        plan.projections
            .iter()
            .map(|value| (value.r#ref.clone(), value.clone())),
    );
    // A nested GROUP BY key (D73.05) is carried by its aggregate projection from its group
    // key's own input port.
    let keyed = _index(
        plan.aggregate_projections
            .iter()
            .map(|value| (value.export.clone(), value.input.clone())),
    );
    let keys = _index(
        plan.group_keys
            .iter()
            .map(|value| (value.r#ref.clone(), value.input.clone())),
    );
    let mut seen: HashSet<Ref> = HashSet::new();
    let mut current = Some(port.clone());
    while let Some(here) = current {
        if !seen.insert(here.clone()) {
            return Err(Raised::value_error("Port lineage does not end."));
        }
        if here.kind == K::Collect
            && let Some(collect) = _one(&by_ref, &here)?
        {
            return Ok(collect);
        }
        current = match here.kind {
            K::Export => {
                let projection = _one(&projections, &here)?;
                if let Some(collect) = _one(&by_export, &here)? {
                    if projection.is_some() {
                        return Err(Raised::value_error("Port carries no one Collect read."));
                    }
                    return Ok(collect);
                }
                match projection {
                    None => _one(&keyed, &here)?,
                    Some(projection) => _carried_source(plan, &projection),
                }
            }
            K::GroupKey => _one(&keys, &here)?,
            K::Projection => match _one(&projected, &here)? {
                None => None,
                Some(projection) => _carried_source(plan, &projection),
            },
            K::InputPort | K::JoinPort | K::StagePort | K::ResultPort | K::ResultExport => {
                _one(&edges, &here)?.flatten()
            }
            _ => None,
        };
    }
    Err(Raised::value_error("Port carries no one Collect read."))
}

/// py: `_project/project_sql_plan_nested.py:245`
pub fn _index<T>(pairs: impl IntoIterator<Item = (Ref, T)>) -> IndexMap<Ref, Vec<T>> {
    let mut found: IndexMap<Ref, Vec<T>> = IndexMap::new();
    for (r#ref, value) in pairs {
        found.entry(r#ref).or_default().push(value);
    }
    found
}

/// py: `_project/project_sql_plan_nested.py:254`
pub fn _one<T: Clone>(found: &IndexMap<Ref, Vec<T>>, r#ref: &Ref) -> Result<Option<T>, Raised> {
    match found.get(r#ref).map_or(&[][..], Vec::as_slice) {
        [] => Ok(None),
        [value] => Ok(Some(value.clone())),
        _ => Err(Raised::value_error("Port carries no one Collect read.")),
    }
}

/// py: `_project/project_sql_plan_nested.py:263`
/// Nested projections, in plan order, whose field is a carried container: the plain
/// projections, then the aggregate projections of nested GROUP BY keys (D73.05).
pub fn carried_projections(
    plan: &ProjectSQLPlan,
) -> Vec<ProjectSQLProjectionOrProjectSQLAggregateProjection> {
    let exports: HashMap<&Ref, &Arc<ProjectSQLPort>> = plan
        .all_exports
        .iter()
        .map(|value| (&value.r#ref, value))
        .collect();
    let carried = |export: &Ref| {
        exports
            .get(export)
            .is_some_and(|port| port.field.evidence.resolved_type.nested.is_some())
    };
    plan.projections
        .iter()
        .filter(|value| carried(&value.export))
        .map(|value| ProjectSQLProjectionOrProjectSQLAggregateProjection::ProjectSQLProjection(value.clone()))
        .chain(plan.aggregate_projections.iter().filter(|value| carried(&value.export)).map(|value| {
            ProjectSQLProjectionOrProjectSQLAggregateProjection::ProjectSQLAggregateProjection(value.clone())
        }))
        .collect()
}

/// py: `_project/project_sql_plan_nested.py:279`
/// The declaration whose SELECT item carries one nested projection (neither projection kind
/// has a `site`, so it is always the semantic SELECT fact's owner).
pub fn carried_owner(
    projection: &ProjectSQLProjectionOrProjectSQLAggregateProjection,
) -> Arc<ProjectDeclarationOccurrence> {
    match projection {
        ProjectSQLProjectionOrProjectSQLAggregateProjection::ProjectSQLProjection(value) => {
            value.semantic.owner.clone()
        }
        ProjectSQLProjectionOrProjectSQLAggregateProjection::ProjectSQLAggregateProjection(
            value,
        ) => value.semantic.owner.clone(),
    }
}

/// py: `_project/project_sql_plan_nested.py:288`
pub fn _carried_source(plan: &ProjectSQLPlan, projection: &ProjectSQLProjection) -> Option<Ref> {
    if let Some(port) = projection
        .source_port
        .as_ref()
        .or(projection.input_port.as_ref())
    {
        return Some(port.clone());
    }
    let position = projection.expression.position;
    let expression = usize::try_from(position)
        .ok()
        .and_then(|p| plan.expressions.get(p))?;
    if Arc::ptr_eq(expression.r#ref(), &projection.expression) {
        expression.port().cloned()
    } else {
        None
    }
}

/// py: `_project/project_sql_plan_nested.py:304`
/// The COLLECT or UNNEST origin's antecedents and the demands it carries, each with its
/// subject and provenance; shared with the independent check.
pub fn origin_parts(
    witness: &ProjectSQLCollectOrProjectSQLUnnest,
) -> (
    Vec<Ref>,
    Vec<(
        ProjectSQLCollectionDemandKind,
        Ref,
        ProjectSQLOriginProvenance,
    )>,
) {
    use ProjectSQLCollectionDemandKind as D;
    use ProjectSQLOriginProvenance as P;
    match witness {
        ProjectSQLCollectOrProjectSQLUnnest::ProjectSQLUnnest(witness) => (
            vec![
                witness.join.clone(),
                witness.input.clone(),
                witness.definition.clone(),
                witness.source.clone(),
                witness.collect.clone(),
            ],
            vec![
                (D::UnnestRows, witness.r#ref.clone(), P::Membership),
                (D::UnnestSource, witness.r#ref.clone(), P::TypeProof),
            ],
        ),
        ProjectSQLCollectOrProjectSQLUnnest::ProjectSQLCollect(witness) => (
            [
                witness.block.clone(),
                witness.r#use.clone(),
                witness.producer.clone(),
            ]
            .into_iter()
            .chain(witness.captures.iter().cloned())
            .collect(),
            vec![
                (D::Collect, witness.r#ref.clone(), P::Membership),
                (D::CollectOrder, witness.r#ref.clone(), P::Membership),
                (D::CollectExport, witness.export.clone(), P::TypeProof),
            ],
        ),
    }
}

/// py: `_project/project_sql_plan_nested.py:352`
pub fn _producer_owner(
    plan: &ProjectSQLPlan,
    collect: &ProjectSQLCollect,
) -> Result<Arc<ProjectDeclarationOccurrence>, Raised> {
    let matches: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .filter(|definition| Arc::ptr_eq(&definition.r#ref, &collect.producer))
        .map(|definition| entry_owner(&definition.entry))
        .collect();
    match &matches[..] {
        [owner] => Ok(owner.clone()),
        _ => Err(Raised::value_error(
            "A Collect read requires its one producer definition.",
        )),
    }
}
