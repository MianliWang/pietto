//! The facts of the stored data that one statement relies on: its shapes declare them, and the
//! compiler cannot prove them.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::HashSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, CallExpr, CollectRelationExpr, Expr, Id, LimitClause, UniqueDef, WindowExpr,
};
use pietto_plan::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef, ProjectSQLPort};
use pietto_plan::_project::project_sql_plan_aggregation::{GroupKey, aggregate_call};
use pietto_plan::_project::project_sql_plan_reads::{collated_values, read_values, relied_values};
use pietto_plan::_project::project_sql_plan_results::{KeyPlace, key_place};
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as PlanOr;
use pietto_project_core::_project::model::{
    ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability,
};
use pietto_project_core::_project::module_catalog::{
    ProjectDeclarationOccurrence, RelationReadExpression, occ_def_raw,
};
use pietto_project_core::_project::ordered_value_facts::ordered_value_proofs;
use pietto_project_core::_project::project_join_conditions::asof_key;
use pietto_project_core::_project::project_once::model_reads;
use pietto_project_core::_project::project_reliances::fan_out_keys;
use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessEvidence;
use pietto_project_core::_project::project_total_order::{
    ProjectOrderProof, ProjectOrderSite, project_order_proofs,
};
use pietto_semantic::semantic::premises::{PremiseRole, Reliance, SourceKey, rely};
use pietto_semantic::semantic::total_order::{OrderBindings, OrderSite};
use pyvalue::PyError;

use crate::_project::project_sql_emission_contract::{PreparedEmission, value_error};
use crate::_project::project_sqlite_emission::{SQLiteArtifact, sum_bound_keys};
use crate::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;

/// A fact of the rows of one source.
#[derive(Clone, PartialEq)]
pub enum Premise {
    /// The field of this source port holds no NULL.
    NonNull(Arc<ProjectSQLPort>),
    /// No two rows hold the same values, none of them NULL, in the fields of this key.
    Unique(Id<UniqueDef>),
    /// The Text column of this source port has the collation that the contract declares.
    Collation(Arc<ProjectSQLPort>),
}

/// What a statement relies on, for each source of its plan, in the plan's order: the fields by
/// position, then the keys as its shape declares them, then the collations by position.
pub type StatementPremises = Vec<Vec<Reliance<Premise>>>;

/// Recheck the statement's order proofs once the plan has assigned its slots.
/// An agreement upstream of a LIMIT may reach it through several relations.
pub(super) fn bound_order_proofs(
    ast: &Ast,
    plan: &ProjectSQLPlan,
) -> Option<Vec<ProjectOrderProof>> {
    let completed = &plan.scope.completed;
    if plan.literal_slots.is_empty() || completed.roots.order_proofs.is_empty() {
        return None;
    }
    let owners: HashSet<_> = (plan.bindings.definitions.iter())
        .map(|item| occ_def_raw(&item.entry.owner().definition))
        .collect();
    let read = |proof: &ProjectOrderProof| owners.contains(&occ_def_raw(&proof.owner.definition));
    if !completed.roots.order_proofs.iter().any(read) {
        return None;
    }
    let slots = (plan.literal_slots.iter())
        .map(|slot| Expr::LiteralExpr(slot.site.position.literal))
        .collect();
    let selected = (plan.order_items.iter())
        .filter(|item| item.projected())
        .filter_map(|item| match key_place(ast, &item.source, false) {
            Some(KeyPlace::Selected(place)) => Some((item.source.item, place)),
            _ => None,
        })
        .collect();
    let mut proofs = project_order_proofs(
        ast,
        &completed.semantic_result,
        &completed.effective_outputs,
        &completed.diagnostics,
        Some(&OrderBindings { slots, selected }),
    );
    proofs.retain(read);
    Some(proofs)
}

/// The plan of a checked statement.
fn plan_of(checked: &ProjectSQLPlanVerification) -> Option<&ProjectSQLPlan> {
    match &checked.plan {
        PlanOr::ProjectSQLPlan(plan) => Some(plan),
        PlanOr::ProjectSQLPlanUnavailable(_) => None,
    }
}

/// The plan and the premises of the statement of `outcome`, whose plan `ast` holds; `None` only
/// where it has no statement.
///
/// # Errors
/// As [`statement_premises`], and a `ValueError` for a statement whose premises are not found.
pub(super) fn outcome_premises<'a>(
    ast: &Ast,
    outcome: &'a Outcome,
) -> Option<Result<(&'a ProjectSQLPlan, StatementPremises), PyError>> {
    let found = match outcome {
        Outcome::EmissionOutcome(found) => (found.artifact.as_ref()?.base())
            .map(|base| &base.request)
            .and_then(|request| plan_of(&request.verification).zip(request_premises(request))),
        Outcome::DuckDBEmission(found, _) => plan_of(&found.artifact.as_ref()?.checked)
            .map(|plan| (plan, statement_premises(ast, plan, &read_values(plan), &[]))),
        Outcome::Warehouse(_) => return None,
        Outcome::SQLiteEmission(found) => {
            let artifact = found.artifact.as_ref()?;
            (artifact.plan().zip(sum_bound_keys(artifact))).map(|(plan, bounds)| {
                let reads = read_values(plan);
                (plan, statement_premises(ast, plan, &reads, &bounds))
            })
        }
    };
    let lost = || value_error("The premises of a statement cannot be found.");
    Some(
        found
            .ok_or_else(lost)
            .and_then(|(plan, premises)| Ok((plan, premises?))),
    )
}

/// The premises of a prepared PostgreSQL or MySQL statement; `None` where it has no plan.
///
/// # Errors
/// As [`statement_premises`].
pub fn request_premises(request: &PreparedEmission) -> Option<Result<StatementPremises, PyError>> {
    let plan = plan_of(&request.verification)?;
    let reads = relied_values(plan);
    Some(
        statement_premises(&request.arena, plan, &reads, &[]).map(|mut premises| {
            rely_on_collations(&request.arena, plan, &reads, &mut premises);
            premises
        }),
    )
}

/// Add the collations that a contract declares of the Text fields that the statement compares,
/// sorts or groups. The contract alone says what they are, and a database may hold others.
fn rely_on_collations(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    reads: &HashSet<Arc<ProjectSQLPlanRef>>,
    premises: &mut StatementPremises,
) {
    let used = collated_values(ast, plan, reads);
    let roles = [PremiseRole::Compare, PremiseRole::Order, PremiseRole::Group];
    for (source, found) in plan.sources.iter().zip(premises) {
        for port in (plan.source_ports.iter())
            .filter(|port| Arc::ptr_eq(&port.owner, &source.r#ref) && is_text(&port.field.evidence))
        {
            for (_, role) in (used.iter().zip(roles)).filter(|(used, _)| used.contains(&port.r#ref))
            {
                rely(found, Premise::Collation(port.clone()), role);
            }
        }
    }
}

fn is_text(field: &ProjectRowField) -> bool {
    let found = &field.resolved_type;
    found.kind == ProjectResolvedTypeKind::Builtin && found.name == "Text"
}

/// The evidence of each key of the source `owner` that `premises` hold. A proof takes the first
/// declared key that fits, which may be wider than each candidate key of the source.
pub fn relied_evidence(
    plan: &ProjectSQLPlan,
    premises: &StatementPremises,
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> Vec<Arc<ProjectRowUniquenessEvidence>> {
    let relational = &plan.scope.completed.verification.root.base_relational;
    let facts: Vec<_> = (plan.sources.iter().zip(premises))
        .filter(|(binding, _)| Arc::ptr_eq(&binding.source.owner(), owner))
        .flat_map(|(_, facts)| facts)
        .collect();
    (relational.origins.value_fds.row_keys.evidence().into_iter())
        .filter(|evidence| {
            let key = Premise::Unique(evidence.declaration.unique);
            Arc::ptr_eq(&evidence.source_shape_resolution.reference.owner, owner)
                && facts.iter().any(|fact| fact.subject == key)
        })
        .collect()
}

/// The premises of the statement of `plan`, which `reads` these values, and whose target bounds a sum
/// by the keys `sum_bounds`.
///
/// # Errors
/// A `ValueError` for a proof that the plan does not hold.
fn statement_premises(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    reads: &HashSet<Arc<ProjectSQLPlanRef>>,
    sum_bounds: &[SourceKey],
) -> Result<StatementPremises, PyError> {
    let missing = || value_error("A statement relies on no key of another plan.");
    let mut keys: Vec<Reliance<SourceKey>> = Vec::new();
    let mut relied = |found: &[SourceKey], role| {
        for key in found {
            rely(&mut keys, *key, role);
        }
    };
    let calls: HashSet<Id<CallExpr>> = (plan.aggregates.iter())
        .filter(|aggregate| reads.contains(&aggregate.r#ref))
        .map(|aggregate| aggregate_call(ast, &aggregate.source))
        .collect();
    let windows: HashSet<Id<WindowExpr>> = (plan.windows.iter())
        .filter(|window| reads.contains(&window.r#ref))
        .map(|window| window.authored)
        .collect();
    let outputs = &plan.scope.completed.effective_outputs;
    // A path of a model that reaches one row by a key shows each row once by it, without an aggregate.
    let has_paths = (plan.blocks.iter()).any(|block| {
        let reads = model_reads(&outputs.base, &block.selected.owner());
        !reads.queries.is_empty()
    });
    if !calls.is_empty() || !windows.is_empty() || has_paths {
        let owners: HashSet<_> = (plan.blocks.iter())
            .map(|block| occ_def_raw(&block.selected.owner().definition))
            .collect();
        let read = |site: &Expr| match site {
            Expr::CallExpr(call) => calls.contains(call),
            Expr::WindowExpr(window) => windows.contains(window),
            _ => false,
        };
        for entry in (outputs.owners.iter().zip(&outputs.entries))
            .filter(|(owner, _)| owners.contains(&occ_def_raw(&owner.definition)))
            .filter_map(|(_, entry)| entry.concrete())
        {
            for (key, role) in fan_out_keys(ast, &outputs.base, &entry, &read)? {
                relied(&[key], role);
            }
        }
    }
    for join in (plan.joins.iter()).filter(|join| reads.contains(&join.r#ref)) {
        let condition = &join.source.condition;
        if ast.get(condition.r#use.clause).asof {
            let (r#use, references) = (&condition.r#use, &condition.references);
            let key = asof_key(ast, r#use, &condition.environment, references);
            relied(&[key.map_err(|_| missing())?], PremiseRole::Asof);
        }
    }
    if (plan.aggregates.iter()).any(|aggregate| !aggregate.order_by.is_empty()) {
        let completed = &plan.scope.completed;
        let (result, outputs) = (&completed.semantic_result, &completed.effective_outputs);
        for proof in ordered_value_proofs(ast, result, outputs, &[]) {
            if calls.contains(&proof.call) {
                relied(
                    &[proof.key.map_err(|_| missing())?],
                    PremiseRole::OrderedValue,
                );
            }
        }
    }
    // Two collected lists are one key by their rows in order. A GROUP BY over a JOIN has no list
    // as a key.
    let grouped = (plan.group_keys.iter())
        .filter(|key| reads.contains(&key.aggregation))
        .filter_map(|key| match &key.source {
            GroupKey::ProjectGroupKeyFact(fact) => Some(&fact.input_field),
            _ => None,
        });
    let distinct = (plan.distincts.iter())
        .filter(|distinct| reads.contains(&distinct.r#ref))
        .flat_map(|distinct| distinct.source.fields.iter().map(|field| &field.field));
    for field in grouped.chain(distinct) {
        if let Some(list) = &field.resolved_type.nested {
            relied(
                &[list.unique_order.ok_or_else(missing)?],
                PremiseRole::CollectOrder,
            );
        }
    }
    let limits: HashSet<Id<LimitClause>> = (plan.result_limits.iter())
        .filter(|limit| reads.contains(&limit.boundary))
        .map(|limit| limit.clause)
        .collect();
    let collects: HashSet<Id<CollectRelationExpr>> = (plan.collects.iter())
        .filter(|collect| reads.contains(&collect.export))
        .filter_map(|collect| match collect.fact.read.read.expression {
            RelationReadExpression::CollectRelationExpr(call) => Some(call),
            _ => None,
        })
        .collect();
    let bound = bound_order_proofs(ast, plan);
    let proofs = bound
        .as_ref()
        .unwrap_or(&plan.scope.completed.roots.order_proofs);
    for proof in proofs {
        let (read, role) = match proof.site {
            ProjectOrderSite::Relation(OrderSite::Limit(clause)) => {
                (limits.contains(&clause), PremiseRole::TotalOrder)
            }
            ProjectOrderSite::Relation(OrderSite::Window(window)) => {
                (windows.contains(&window), PremiseRole::TotalOrder)
            }
            ProjectOrderSite::Relation(OrderSite::Aggregate(call)) => {
                (calls.contains(&call), PremiseRole::TotalOrder)
            }
            ProjectOrderSite::Collect(call) => {
                (collects.contains(&call), PremiseRole::CollectOrder)
            }
        };
        if read {
            relied(proof.keys.as_ref().map_err(|_| missing())?, role);
        }
    }
    relied(sum_bounds, PremiseRole::SumBound);

    let mut premises = StatementPremises::new();
    for source in &plan.sources {
        // A key bounds the number of rows only where its own fields hold no NULL.
        let bounding: Vec<_> = (source.source.active_properties.relational.keys.iter())
            .filter(|key| key.relied.keys().iter().any(|key| sum_bounds.contains(key)))
            .flat_map(|key| key.determinants.iter().flat_map(|class| &class.members))
            .collect();
        let mut found: Vec<Reliance<Premise>> = Vec::new();
        for port in (plan.source_ports.iter()).filter(|port| {
            Arc::ptr_eq(&port.owner, &source.r#ref)
                && port.field.effective_nullability == ProjectRowFieldNullability::NonNull
        }) {
            let subject = Premise::NonNull(port.clone());
            if reads.contains(&port.r#ref) {
                rely(&mut found, subject.clone(), PremiseRole::Read);
            }
            if bounding.iter().any(|field| Arc::ptr_eq(field, &port.field)) {
                rely(&mut found, subject, PremiseRole::SumBound);
            }
        }
        let mut unique = Vec::new();
        keys.retain(|key| {
            let own = key.subject.0 == source.declaration;
            if own {
                unique.push(key.clone());
            }
            !own
        });
        unique.sort_by_key(|key| {
            let span = &ast.get(key.subject.1).span;
            (span.line, span.column)
        });
        found.extend(unique.into_iter().map(|key| Reliance {
            subject: Premise::Unique(key.subject.1),
            roles: key.roles,
        }));
        premises.push(found);
    }
    if keys.is_empty() {
        Ok(premises)
    } else {
        Err(missing())
    }
}

/// The keys on which the statement of `plan` relies, for each source of the plan: each key as the
/// positions of its fields among the source's ports, in the key's order. Each read of a declaration
/// has all of its keys, whichever read a proof is about.
///
/// # Errors
/// As [`statement_premises`].
pub(super) fn relied_keys(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    sum_bounds: &[SourceKey],
) -> Result<Vec<Vec<Vec<usize>>>, PyError> {
    let premises = statement_premises(ast, plan, &read_values(plan), sum_bounds)?;
    let mut relied = Vec::new();
    for source in &plan.sources {
        let ports: Vec<_> = (plan.source_ports.iter())
            .filter(|port| Arc::ptr_eq(&port.owner, &source.r#ref))
            .collect();
        let own = (plan.sources.iter().zip(&premises))
            .filter(|(other, _)| other.declaration == source.declaration)
            .flat_map(|(_, facts)| facts);
        let mut keys = Vec::new();
        for fact in own {
            let Premise::Unique(key) = &fact.subject else {
                continue;
            };
            let positions = (ast.get(*key).field_names.iter())
                .map(|name| ports.iter().position(|port| port.identity.name == *name))
                .collect::<Option<Vec<_>>>();
            keys.push(positions.ok_or_else(|| value_error("A key names no field of its source."))?);
        }
        relied.push(keys);
    }
    Ok(relied)
}

/// [`relied_keys`] of the statement of `artifact`.
///
/// # Errors
/// As [`relied_keys`], and a `ValueError` for an artifact whose plan or sums do not verify.
pub fn sqlite_relied_keys(artifact: &SQLiteArtifact) -> Result<Vec<Vec<Vec<usize>>>, PyError> {
    let (plan, bounds) = (artifact.plan().zip(sum_bound_keys(artifact)))
        .ok_or_else(|| value_error("BINDING_ARTIFACT"))?;
    relied_keys(&artifact.arena, plan, &bounds)
}

#[cfg(test)]
mod tests {
    use pietto_ast::ast_nodes::Ast;

    use super::{Arc, Outcome, outcome_premises};
    use crate::_project::project_sql_emission::{
        EmissionArtifact, EmissionArtifactMethods, EmissionOutcome,
    };

    /// An artifact that does not say what it was made from.
    struct Unread;
    impl EmissionArtifact for Unread {}
    impl EmissionArtifactMethods for Unread {}

    /// Its document must never stand for the checks of the statement that it holds.
    #[test]
    fn a_statement_whose_premises_are_not_found_is_no_missing_statement() {
        let outcome = |artifact| {
            Outcome::EmissionOutcome(Arc::new(EmissionOutcome {
                status: "VERIFIED".to_owned(),
                diagnostics: Vec::new(),
                artifact,
                blockers: Vec::new(),
                cli_errors: Vec::new(),
                family: None,
                written: Default::default(),
                changed: Default::default(),
            }))
        };
        let ast = Ast::new();
        assert!(outcome_premises(&ast, &outcome(None)).is_none());
        let lost = outcome(Some(Arc::new(Unread)));
        assert!(matches!(outcome_premises(&ast, &lost), Some(Err(_))));
    }
}
