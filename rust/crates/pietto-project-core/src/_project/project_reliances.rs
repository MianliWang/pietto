//! The declared keys that a project's proofs rely on: facts of the stored data that the compiler
//! cannot prove.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind as Kind, Definition, Expr};
use pietto_diag::errors::Diagnostic;
use pietto_semantic::py::span;
use pietto_semantic::semantic::member_reads::call_key;
use pietto_semantic::semantic::premises::{PremiseRole, Reliance, Relied, SourceKey, rely};
use pyvalue::PyError;

use crate::_project::module_catalog::{ProjectDeclarationOccurrence, occ_def_raw};
use crate::_project::ordered_value_facts::ordered_value_proofs;
use crate::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use crate::_project::project_completion::ProjectCompletion;
use crate::_project::project_final_outputs::{
    ProjectConcreteEffectiveOutputEntry as Entry, ProjectEffectiveOutputCompletionEntry,
    ProjectFinalOutputRoot,
};
use crate::_project::project_grain::{
    _factor_mask, ProjectGrainDependencyFact, ProjectGrainFactorIdentity,
};
use crate::_project::project_ir_relational_properties::{
    ProjectIROutputCandidateKey, ProjectIROutputDeterminationResult,
    ProjectIROutputDeterminationStatus,
};
use crate::_project::project_join_conditions::asof_key;
use crate::_project::project_joined_aggregation::{
    ProjectConcreteJoinedAggregation, ProjectJoinedAggregateGrainLinkage,
    ProjectJoinedGroupProtection, argument_values, conditional_factors, orphan_free_dependencies,
    value_factors, value_of_inputs,
};
use crate::_project::project_once::{Reader, model_reads};
use crate::_project::project_row_keys::ProjectCandidateKeyFact;
use crate::_project::project_total_order::ProjectOrderSite;
use crate::_project::project_value_fds::Mask;
use crate::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;

/// The first declaration of a source's key.
#[must_use]
pub fn declared(key: &ProjectCandidateKeyFact) -> Relied {
    let declaration =
        key.supports
            .first()
            .and_then(|evidence| match evidence.source_semantic.owner.definition {
                OccDef::Definition(Definition::SourceDef(source)) => {
                    Some((source, evidence.declaration.unique))
                }
                _ => None,
            });
    declaration.map(Relied::from).unwrap_or_default()
}

/// Of keys that prove one fact alike, the first that rests on the fewest declarations.
#[must_use]
pub fn least(keys: &[Arc<ProjectIROutputCandidateKey>]) -> Option<Relied> {
    (keys.iter().map(|key| &key.relied))
        .min_by_key(|relied| relied.keys().len())
        .cloned()
}

/// The declared keys by which each aggregate and aggregate window of `entry` that is in `read`
/// reads each stored row once, the tables and queries that `entry` reads included, and those by which
/// a path of a model reaches one row; each with what it serves.
///
/// # Errors
/// What deriving the aggregate's own dependencies raises.
pub fn fan_out_keys(
    ast: &Ast,
    completion: &ProjectCompletion,
    entry: &Entry,
    read: &dyn Fn(&Expr) -> bool,
) -> Result<Vec<(SourceKey, PremiseRole)>, PyError> {
    Ok(fan_out(ast, completion, entry, read)?.0)
}

/// The keys of [`fan_out_keys`], and the errors of [`fan_out`].
pub type FanOut = (Vec<(SourceKey, PremiseRole)>, Vec<Arc<Diagnostic>>);

/// These keys, and the error of each aggregate and window that reads a stored row more than once.
///
/// # Errors
/// As [`fan_out_keys`].
pub fn fan_out(
    ast: &Ast,
    completion: &ProjectCompletion,
    entry: &Entry,
    read: &dyn Fn(&Expr) -> bool,
) -> Result<FanOut, PyError> {
    let mut proofs: IndexMap<Expr, Vec<SourceKey>> = IndexMap::new();
    // A group whose key is None in rows that an outer JOIN keeps without their input holds one of
    // each other input of one row, and each row whose key is None: of both the factors know nothing.
    let (mut doubted, mut full) = (HashSet::new(), false);
    let aggregation = joined_aggregation(entry);
    if let Some(aggregation) = aggregation {
        let kinds = outer_joins(ast, aggregation);
        let outer = !kinds.is_empty();
        full = kinds.contains(&Kind::Full);
        for linkage in &aggregation.grain_linkages {
            let site = Expr::CallExpr(linkage.aggregate.call);
            if !linkage.read_once && read(&site) {
                let keys = _linkage_keys(ast, linkage, &aggregation.group_protections)?;
                proofs.insert(site, keys.keys().to_vec());
                if outer && !aggregation.group_protections.is_empty() {
                    doubted.insert(site);
                }
            }
        }
    }
    let owner = occ_def_raw(&entry.owner().definition);
    let own = |site: Expr, value: Option<(Expr, &BTreeSet<usize>)>| {
        let Some((value, places)) = value else {
            return proofs.get(&site).cloned();
        };
        let (linkages, protections) =
            aggregation.map(|found| (&found.grain_linkages, &found.group_protections))?;
        let linkage =
            (linkages.iter()).find(|linkage| Expr::CallExpr(linkage.aggregate.call) == site)?;
        // An error in this evidence proves nothing.
        let keys = _value_keys(ast, linkage, protections, value, places).ok()??;
        Some(keys.keys().to_vec())
    };
    let mut answers =
        (completion.reads()).answers(ast, completion, Reader::Output(entry), read, &own);
    if !doubted.is_empty() && completion.reads().has_doubtful_keys(ast, owner, full) {
        let again = (completion.reads()).answers(
            ast,
            completion,
            Reader::Output(entry),
            &|site| doubted.contains(site),
            &|_, _| None,
        );
        for (site, answer) in again.into_iter().filter(|(_, answer)| answer.is_err()) {
            if let Some((_, own)) = answers.iter_mut().find(|(other, _)| *other == site) {
                *own = answer;
            }
        }
    }
    let mut refusals = Vec::new();
    let measures = model_reads(completion, &entry.owner());
    let mut answered = HashSet::new();
    for (site, answer) in answers {
        match answer {
            Ok(proof) => {
                // Replace the preliminary JOIN proof once. Each grouping set can
                // rely on a different key for the same aggregate.
                let keys = proofs.entry(site).or_default();
                if answered.insert(site) {
                    keys.clear();
                }
                keys.extend(&proof.keys);
            }
            Err(_) if (completion.reads()).waits(ast, owner, &measures, site) => {}
            Err(repeats) => {
                let refused = completion.reads().refused(ast, owner, site, &repeats);
                refusals.extend(refused.map(|found| found.diagnostic(ast, site, "PIE-S2333")));
            }
        }
    }
    let mut keys = Vec::new();
    for (site, found) in proofs {
        let role = measures.role_of(call_key(span(ast, site.raw())));
        keys.extend(found.into_iter().map(|key| (key, role)));
    }
    let paths = completion.reads().path_keys(ast, completion, entry);
    keys.extend(paths.into_iter().map(|key| (key, PremiseRole::Measure)));
    Ok((keys, refusals))
}

/// The JOINs of `aggregation` that can keep a row without one of its inputs.
fn outer_joins(ast: &Ast, aggregation: &ProjectConcreteJoinedAggregation) -> Vec<Kind> {
    let rows = aggregation.input_filter.joined_semantics.row_source();
    (rows.region.joins.iter())
        .map(|join| ast.get(join.condition.r#use.clause).kind)
        .filter(|kind| matches!(kind, Kind::Left | Kind::Right | Kind::Full))
        .collect()
}

fn joined_aggregation(entry: &Entry) -> Option<&Arc<ProjectConcreteJoinedAggregation>> {
    let Entry::ProjectCompletedEffectiveOutput(output) = entry else {
        return None;
    };
    match &output.root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
            Some(&root.window_stage.input_aggregation)
        }
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_) => None,
    }
}

/// The declared keys that the proofs of one table or query rest on.
pub type RelationKeys = (Arc<ProjectDeclarationOccurrence>, Vec<Reliance<SourceKey>>);

/// The declared keys that the check's proofs of each table and query rest on, whatever its target
/// and whoever reads it: of its aggregates, its asof JOINs, its `first` and `last`
/// and the other orders that its rows depend on. A proof that fails is an error of its relation and
/// rests on nothing.
///
/// # Errors
/// As [`fan_out_keys`].
pub fn relation_keys(
    ast: &Ast,
    completed: &ProjectConcreteCompletedSemanticResult,
) -> Result<Vec<RelationKeys>, PyError> {
    let mut found = Vec::new();
    let outputs = &completed.effective_outputs;
    for entry in
        (outputs.entries.iter()).filter_map(ProjectEffectiveOutputCompletionEntry::concrete)
    {
        let mut keys = Vec::new();
        for (key, role) in fan_out_keys(ast, &outputs.base, &entry, &|_| true)? {
            rely(&mut keys, key, role);
        }
        if let Some(aggregation) = joined_aggregation(&entry) {
            let rows = aggregation.input_filter.joined_semantics.row_source();
            for condition in rows.region.joins.iter().map(|join| &join.condition) {
                let (r#use, references) = (&condition.r#use, &condition.references);
                if ast.get(r#use.clause).asof
                    && let Ok(key) = asof_key(ast, r#use, &condition.environment, references)
                {
                    rely(&mut keys, key, PremiseRole::Asof);
                }
            }
        }
        if !keys.is_empty() {
            found.push((entry.owner(), keys));
        }
    }
    for proof in &completed.roots.order_proofs {
        let role = match proof.site {
            ProjectOrderSite::Relation(_) => PremiseRole::TotalOrder,
            ProjectOrderSite::Collect(_) => PremiseRole::CollectOrder,
        };
        let mut keys = Vec::new();
        for key in proof.keys.iter().flatten() {
            rely(&mut keys, *key, role);
        }
        found.push((Arc::clone(&proof.owner), keys));
    }
    for proof in ordered_value_proofs(
        ast,
        &completed.semantic_result,
        &completed.effective_outputs,
        &[],
    ) {
        if let Ok(key) = proof.key {
            let reliance = Reliance {
                subject: key,
                roles: vec![PremiseRole::OrderedValue],
            };
            found.push((proof.owner, vec![reliance]));
        }
    }
    Ok(found)
}

/// The keys of one aggregate's proof: the dependencies that lead from its argument to the whole
/// JOIN, the first ready one each time, and a GROUP BY's own key only where no dependency leads.
fn _linkage_keys(
    ast: &Ast,
    linkage: &ProjectJoinedAggregateGrainLinkage,
    protections: &[Arc<ProjectJoinedGroupProtection>],
) -> Result<Relied, PyError> {
    // Each value of a conditional argument is proved by itself.
    if let Some(values) = argument_values(ast, &linkage.aggregate, true)? {
        let mut relied = Relied::default();
        for value in values {
            let factors = value_factors(&linkage.final_grain, &value.reads)?;
            relied = relied.and(&_factor_keys(
                linkage,
                protections,
                &factors,
                &value.dependencies,
            )?);
        }
        return Ok(relied);
    }
    let own = orphan_free_dependencies(ast, &linkage.aggregate)?;
    _factor_keys(linkage, protections, &linkage.argument_factors, &own)
}

/// The keys by which the aggregate of `linkage` reads each row once where `value`, its argument or a
/// branch of it, reads the inputs at `places` alone, if it does.
fn _value_keys(
    ast: &Ast,
    linkage: &ProjectJoinedAggregateGrainLinkage,
    protections: &[Arc<ProjectJoinedGroupProtection>],
    value: Expr,
    places: &BTreeSet<usize>,
) -> Result<Option<Relied>, PyError> {
    let Some(value) = value_of_inputs(ast, &linkage.aggregate, value, places)? else {
        return Ok(None);
    };
    let grain = &linkage.final_grain;
    let index = &linkage.multifact_region.evidence()?.grain_index;
    let protected = &linkage.group_protection_factors;
    let judged = conditional_factors(index, grain, std::slice::from_ref(&value), protected)?;
    if judged.len() != grain.active.len() {
        return Ok(None);
    }
    let factors = value_factors(grain, &value.reads)?;
    _factor_keys(linkage, protections, &factors, &value.dependencies).map(Some)
}

/// The keys that lead from the factors of one aggregated value to the whole JOIN.
fn _factor_keys(
    linkage: &ProjectJoinedAggregateGrainLinkage,
    protections: &[Arc<ProjectJoinedGroupProtection>],
    argument: &[ProjectGrainFactorIdentity],
    own: &[Arc<ProjectGrainDependencyFact>],
) -> Result<Relied, PyError> {
    let index = &linkage.multifact_region.evidence()?.grain_index;
    let goal = _factor_mask(&index.positions, &linkage.final_grain.active)?;
    let argument = _factor_mask(&index.positions, argument)?;
    if argument.covers(&goal) {
        return Ok(Relied::default());
    }
    let index = index.with_facts(own)?;
    let mut reached = argument.clone();
    // What each step read, what it added and the keys it rests on.
    let mut steps: Vec<(Mask, Mask, Relied)> = Vec::new();
    let mut protections = protections.iter();
    while !reached.covers(&goal) {
        let ready = (index.rules.iter())
            .find(|rule| reached.covers(&rule.lhs_mask) && !reached.covers(&rule.rhs_mask));
        let (read, added, keys) = match ready {
            Some(rule) => (
                rule.lhs_mask.clone(),
                rule.rhs_mask.clone(),
                rule.fact.relied.clone(),
            ),
            None => {
                let Some(protection) = protections.next() else {
                    // The aggregate is refused: it relies on nothing.
                    return Ok(Relied::default());
                };
                (
                    argument.clone(),
                    _factor_mask(&index.positions, &protection.protected_factors)?,
                    _protection_keys(protection),
                )
            }
        };
        let added = added.and_not(&reached);
        reached = reached.or(&added);
        steps.push((read, added, keys));
    }
    Ok(_used(steps, goal))
}

/// The keys of the steps that lead to `needed`.
fn _used(steps: Vec<(Mask, Mask, Relied)>, mut needed: Mask) -> Relied {
    let mut used = Vec::new();
    for (read, added, keys) in steps.into_iter().rev() {
        if !added.and(&needed).is_zero() {
            needed = needed.or(&read);
            used.push(keys);
        }
    }
    (used.iter().rev()).fold(Relied::default(), |relied, keys| relied.and(keys))
}

/// The keys by which GROUP BY keys name one row of their input.
fn _protection_keys(protection: &ProjectJoinedGroupProtection) -> Relied {
    (protection.strict_keys.iter())
        .zip(&protection.determinations)
        .filter(|(_, proof)| proof.status == ProjectIROutputDeterminationStatus::Proven)
        .map(|(key, proof)| determination_keys(proof).and(&key.relied))
        .min_by_key(|relied| relied.keys().len())
        .unwrap_or_default()
}

/// The declared keys by which a proven determination leads from its seed to what it asks for.
fn determination_keys(proof: &ProjectIROutputDeterminationResult) -> Relied {
    let mut needed = proof.requested.classes.clone();
    let mut used = Vec::new();
    for step in proof.closure.witness.iter().rev() {
        if (step.derived.iter()).any(|class| needed.iter().any(|item| Arc::ptr_eq(item, class))) {
            needed.extend(step.fact.determinants.iter().cloned());
            used.push(&step.fact.relied);
        }
    }
    (used.iter().rev()).fold(Relied::default(), |relied, keys| relied.and(keys))
}
