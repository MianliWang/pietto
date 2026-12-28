//! Reconstruct origin and demand positions from operator witnesses.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{
    _OriginSpec, _origin_matches, _ref, _same, Arc, Ast, NodeId, ProjectDeclarationOccurrence,
    ProjectSQLOriginEvidence, ProjectSQLOriginProvenance, ProjectSQLOriginRole, ProjectSQLPlan,
    ProjectSQLPlanRef, ProjectSQLPlanRefKind, ProjectSQLPlanScopeOrProjectSQLPlanRef,
    ProjectSQLPlanVerificationIssue, Raised, entry_owner, evidence_id, id, key, occ_def_raw,
    window_of,
};

use crate::_project::{
    project_sql_plan::ProjectSQLDemand, project_sql_plan_aggregation as aggregation,
    project_sql_plan_joins as joins, project_sql_plan_nested as nested,
    project_sql_plan_results as results, project_sql_plan_sets as sets,
    project_sql_plan_values as values, project_sql_plan_windows as windows,
};

/// `id(demand)`.
pub(super) fn demand_id(demand: &crate::_project::project_sql_plan::ProjectSQLDemand) -> usize {
    union_id!(demand; crate::_project::project_sql_plan::ProjectSQLDemand {
        ProjectSQLLiteralDemand, ProjectSQLSetDemand, ProjectSQLValuesDemand,
        ProjectSQLResultDemand, ProjectSQLSourceRealizationDemand,
        ProjectSQLExportRepresentationDemand, ProjectSQLExpressionDemand,
        ProjectSQLStageValueDemand, ProjectSQLFilterDemand, ProjectSQLScopeDemand,
        ProjectSQLJoinDemand, ProjectSQLAggregateDemand, ProjectSQLWindowDemand,
        ProjectSQLCollectionDemand,
    })
}

/// A filter's site as the general site union.
pub(super) fn filter_site(
    site: &crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2,
) -> crate::_project::project_sql_plan_expressions::ProjectSQLSite {
    as_site!(site; crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 {
        ProjectSQLExpressionSite, ProjectSQLJoinedSite, ProjectSQLAggregateSite,
        ProjectSQLQualifySite,
    })
}

/// The fields every witness demand class shares, as one family's `type(demand) is ...` arm reads
/// them (`witness` as its `id()`).
struct DemandView<'a, K> {
    r#ref: &'a Arc<ProjectSQLPlanRef>,
    subject: &'a Arc<ProjectSQLPlanRef>,
    kind: K,
    witness: usize,
    origin: &'a Arc<ProjectSQLPlanRef>,
}

// An origin and its demand identify the same shared witness. Read both
// through one exhaustive match per family. Borrow the three plan references
// while validating the demand, retaining the concrete kind for comparison.
macro_rules! witness_family {
    ($identity:ident, $view:ident, $variant:ident, $kind:ty,
     $witness:path { $($member:ident),+ $(,)? }) => {
        pub(super) fn $identity(witness: &$witness) -> usize {
            union_id!(witness; $witness { $($member),+ })
        }

        fn $view(demand: &ProjectSQLDemand) -> Option<DemandView<'_, $kind>> {
            let ProjectSQLDemand::$variant(d) = demand else { return None };
            Some(DemandView {
                r#ref: &d.r#ref,
                subject: &d.subject,
                kind: d.kind,
                witness: $identity(&d.witness),
                origin: &d.origin,
            })
        }
    };
}

witness_family! {
    join_witness_id, join_demand,
    ProjectSQLJoinDemand, joins::ProjectSQLJoinDemandKind,
    joins::ProjectSQLJoinWitness {
        ProjectSQLJoin, ProjectSQLJoinInput, ProjectSQLJoinPort, ProjectSQLRelationshipMatch,
        ProjectSQLJoinTail, ProjectSQLSingleMatch, ProjectSQLSingleMatchProof,
    }
}
witness_family! {
    aggregate_witness_id, aggregate_demand,
    ProjectSQLAggregateDemand, aggregation::ProjectSQLAggregateDemandKind,
    aggregation::Witness {
        ProjectSQLAggregation, ProjectSQLGroupKey, ProjectSQLAggregate,
        ProjectSQLAggregateProjection, ProjectSQLAggregateRisk,
    }
}
witness_family! {
    window_witness_id, window_demand,
    ProjectSQLWindowDemand, windows::ProjectSQLWindowDemandKind,
    windows::Witness {
        ProjectSQLWindow, ProjectSQLWindowUse, ProjectSQLWindowArgument,
        ProjectSQLWindowPolicy, ProjectSQLWindowProjection,
    }
}
witness_family! {
    result_witness_id, result_demand,
    ProjectSQLResultDemand, results::ProjectSQLResultDemandKind,
    results::Witness {
        ProjectSQLResultBoundary, ProjectSQLResultPort, ProjectSQLDistinct,
        ProjectSQLQuotientField, ProjectSQLOrder, ProjectSQLOrderItem,
        ProjectSQLOrderExpression, ProjectSQLOrderUse, ProjectSQLHiddenOrderRequirement,
        ProjectSQLResultLimit, ProjectSQLResultExport,
    }
}
witness_family! {
    set_witness_id, set_demand,
    ProjectSQLSetDemand, sets::ProjectSQLSetDemandKind,
    sets::Witness {
        ProjectSQLSetBody, ProjectSQLSetOperand, ProjectSQLSetInput, ProjectSQLSetColumn,
    }
}
witness_family! {
    values_witness_id, values_demand,
    ProjectSQLValuesDemand, values::ProjectSQLValuesDemandKind,
    values::Witness {
        ProjectSQLValuesBody, ProjectSQLValuesColumn,
    }
}
witness_family! {
    collection_witness_id, collection_demand,
    ProjectSQLCollectionDemand, nested::ProjectSQLCollectionDemandKind,
    crate::py::ProjectSQLCollectOrProjectSQLUnnest {
        ProjectSQLCollect, ProjectSQLUnnest,
    }
}

/// One witness's origin, its demand and the demand's origin, read first as Python reads
/// them (`origin, demand_origin = plan.origins[i:i + 2]; demand = plan.demands[j]`), then
/// checked in its order; `Some(issue)` stops the family. `spec` is the witness's own origin.
fn paired_witness<K: PartialEq>(
    plan: &ProjectSQLPlan,
    origin_position: usize,
    demand_position: usize,
    spec: _OriginSpec,
    kind: K,
    view: fn(&ProjectSQLDemand) -> Option<DemandView<'_, K>>,
) -> Result<Option<ProjectSQLPlanVerificationIssue>, Raised> {
    use ProjectSQLPlanVerificationIssue as Issue;
    let [origin, demand_origin] = window_of(&plan.origins, origin_position, 2) else {
        return Err(Raised::value_error(
            "not enough values to unpack (expected 2)",
        ));
    };
    let demand = at(&plan.demands, demand_position)?;
    if !_origin_matches(origin, &spec, &plan.scope, origin_position) {
        return Ok(Some(Issue::Origins));
    }
    let Some(demand) = view(demand).filter(|d| {
        _ref(
            d.r#ref,
            &plan.scope,
            ProjectSQLPlanRefKind::Demand,
            demand_position,
        ) && id(d.subject) == spec.subject
            && d.kind == kind
            && d.witness == spec.evidence
            && Arc::ptr_eq(d.origin, &demand_origin.r#ref)
    }) else {
        return Ok(Some(Issue::Demands));
    };
    let demand_spec = _OriginSpec {
        subject: id(demand.r#ref),
        role: ProjectSQLOriginRole::Demand,
        antecedents: vec![id(&origin.r#ref)],
        ..spec
    };
    if !_origin_matches(
        demand_origin,
        &demand_spec,
        &plan.scope,
        origin_position + 1,
    ) {
        return Ok(Some(Issue::Origins));
    }
    Ok(None)
}

/// py: `_project/project_sql_plan_verification.py:4264`
pub fn _join_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    origin_start: usize,
    demand_start: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan_joins::{
        ProjectSQLJoinDemandKind as Kind, ProjectSQLJoinPortKind, ProjectSQLJoinWitness as W,
    };
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLOriginRole as R;
    use std::collections::HashMap;
    let missing = || Raised::new("KeyError", "");
    let joins: HashMap<usize, _> = plan.joins.iter().map(|j| (id(&j.r#ref), j)).collect();
    let ports: HashMap<usize, _> = plan.join_ports.iter().map(|p| (id(&p.r#ref), p)).collect();
    let obligations: HashMap<usize, _> = plan
        .single_matches
        .iter()
        .map(|v| (id(&v.r#ref), v))
        .collect();
    let join_of = |r: &Arc<ProjectSQLPlanRef>| joins.get(&id(r)).copied().ok_or_else(missing);
    let witnesses: Vec<W> = (plan.joins.iter().cloned().map(W::ProjectSQLJoin))
        .chain(plan.join_inputs.iter().cloned().map(W::ProjectSQLJoinInput))
        .chain(plan.join_ports.iter().cloned().map(W::ProjectSQLJoinPort))
        .chain(plan.join_tails.iter().cloned().map(W::ProjectSQLJoinTail))
        .chain(
            plan.single_matches
                .iter()
                .cloned()
                .map(W::ProjectSQLSingleMatch),
        )
        .chain(
            plan.single_match_proofs
                .iter()
                .cloned()
                .map(W::ProjectSQLSingleMatchProof),
        )
        .collect();
    let ids = |refs: &[&Arc<ProjectSQLPlanRef>]| refs.iter().map(|r| id(r)).collect::<Vec<_>>();
    for (i, witness) in witnesses.iter().enumerate() {
        // (subject, kind, role, provenance, owner, cause, antecedents)
        let (subject, kind, role, provenance, owner, cause, antecedents) = match witness {
            W::ProjectSQLJoin(w) => {
                let r#use = &w.source.condition.r#use;
                let mut antecedents: Vec<usize> = w.equalities.iter().map(id).collect();
                antecedents.splice(0..0, [id(&w.inputs.0), id(&w.inputs.1)]);
                antecedents.extend(w.on.as_ref().map(id));
                (
                    &w.r#ref,
                    Kind::JoinRows,
                    R::Join,
                    P::Membership,
                    id(&r#use.owner),
                    r#use.clause.raw(),
                    antecedents,
                )
            }
            W::ProjectSQLJoinInput(w) => {
                let r#use = &join_of(&w.join)?.source.condition.r#use;
                let antecedent = match &w.producer {
                    Some(producer) => Some(id(producer)),
                    None => w.predecessor.as_ref().map(id),
                };
                // `(None,)` names no plan ref; 0 is no address.
                let antecedents = vec![antecedent.unwrap_or(0)];
                (
                    &w.r#ref,
                    Kind::MatchInput,
                    R::JoinInput,
                    P::Membership,
                    id(&r#use.owner),
                    r#use.clause.raw(),
                    antecedents,
                )
            }
            W::ProjectSQLJoinPort(w) => {
                let matching = w.kind == ProjectSQLJoinPortKind::Match;
                let r#use = &join_of(&w.block)?.source.condition.r#use;
                let (kind, provenance, antecedents) = if matching {
                    (
                        Kind::MatchField,
                        P::Membership,
                        vec![id(&w.source), w.input.as_ref().map_or(0, id)],
                    )
                } else {
                    (Kind::OutputField, P::Value, ids(&[&w.source, &w.block]))
                };
                (
                    &w.r#ref,
                    kind,
                    R::JoinPort,
                    provenance,
                    id(&r#use.owner),
                    r#use.clause.raw(),
                    antecedents,
                )
            }
            W::ProjectSQLJoinTail(w) => {
                let owner = join_of(&w.join)?.source.condition.r#use.owner.clone();
                let mut antecedents = vec![id(&w.join)];
                antecedents.extend(w.ports.iter().map(id));
                (
                    &w.r#ref,
                    Kind::PostMatchScope,
                    R::JoinTail,
                    P::GeneratedStructure,
                    id(&owner),
                    occ_def_raw(&owner.definition),
                    antecedents,
                )
            }
            W::ProjectSQLSingleMatch(w) => {
                let antecedents = w.joins.iter().chain(&w.proofs).map(id).collect();
                (
                    &w.r#ref,
                    Kind::SingleMatch,
                    R::SingleMatch,
                    P::TypeProof,
                    id(&w.request.owner),
                    w.request.r#use.clause.raw(),
                    antecedents,
                )
            }
            W::ProjectSQLSingleMatchProof(w) => {
                let request = &obligations
                    .get(&id(&w.obligation))
                    .ok_or_else(missing)?
                    .request;
                let antecedents = w
                    .joins
                    .iter()
                    .chain(&w.producers)
                    .chain(&w.children)
                    .map(id)
                    .collect();
                (
                    &w.r#ref,
                    Kind::ProofContext,
                    R::SingleMatchProof,
                    P::TypeProof,
                    id(&request.owner),
                    request.r#use.clause.raw(),
                    antecedents,
                )
            }
            W::ProjectSQLRelationshipMatch(_) => unreachable!("not in the witness inventory"),
        };
        let evidence = join_witness_id(witness);
        let spec = _OriginSpec {
            subject: id(subject),
            role,
            provenance,
            owner,
            cause,
            evidence,
            antecedents,
        };
        if let Some(issue) = paired_witness(
            plan,
            origin_start + 2 * i,
            demand_start + i,
            spec,
            kind,
            join_demand,
        )? {
            return Ok(vec![issue]);
        }
    }
    let offset = origin_start + 2 * witnesses.len();
    let symbols: Vec<_> = plan
        .symbols
        .get(plan.bindings.symbols.len()..)
        .unwrap_or(&[])
        .iter()
        .filter(|s| ports.contains_key(&id(&s.subject)))
        .collect();
    for (i, symbol) in symbols.iter().enumerate() {
        let port = ports[&id(&symbol.subject)];
        let r#use = &join_of(&port.block)?.source.condition.r#use;
        let spec = _OriginSpec {
            subject: id(&symbol.r#ref),
            role: R::Symbol,
            provenance: P::GeneratedStructure,
            owner: id(&r#use.owner),
            cause: r#use.clause.raw(),
            evidence: id(port),
            antecedents: vec![id(&port.r#ref)],
        };
        if !_origin_matches(
            at(&plan.origins, offset + i)?,
            &spec,
            &plan.scope,
            offset + i,
        ) {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
        }
    }
    _aggregate_origins_and_demands(
        ast,
        plan,
        offset + symbols.len(),
        demand_start + witnesses.len(),
    )
}

/// An aggregate or window projection has one more origin for its export.
/// Resolve the field before reading the next origin to preserve error order.
fn projection_origin(
    plan: &ProjectSQLPlan,
    position: usize,
    exports: &std::collections::HashMap<usize, &Arc<super::ProjectSQLPort>>,
    export: &Arc<ProjectSQLPlanRef>,
    owner: usize,
    cause: NodeId,
    projection: &Arc<ProjectSQLPlanRef>,
) -> Result<bool, Raised> {
    let port = exports
        .get(&id(export))
        .ok_or_else(|| Raised::new("KeyError", ""))?;
    let spec = _OriginSpec {
        subject: id(export),
        role: ProjectSQLOriginRole::Export,
        provenance: ProjectSQLOriginProvenance::Value,
        owner,
        cause,
        evidence: id(&port.field),
        antecedents: vec![id(projection)],
    };
    Ok(_origin_matches(
        at(&plan.origins, position)?,
        &spec,
        &plan.scope,
        position,
    ))
}

/// py: `_project/project_sql_plan_verification.py:4414`
pub fn _aggregate_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan_aggregation::{
        Aggregate, GroupKey, ProjectSQLAggregateDemandKind as Kind, Witness as W,
    };
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLOriginRole as R;
    use std::collections::HashMap;
    let missing = || Raised::new("KeyError", "");
    let stages: HashMap<usize, _> = plan
        .aggregations
        .iter()
        .map(|a| (id(&a.r#ref), a))
        .collect();
    let blocks: HashMap<usize, _> = plan.blocks.iter().map(|b| (id(&b.r#ref), b)).collect();
    let exports: HashMap<usize, _> = plan.all_exports.iter().map(|p| (id(&p.r#ref), p)).collect();
    let witnesses = (plan
        .aggregations
        .iter()
        .cloned()
        .map(W::ProjectSQLAggregation))
    .chain(plan.group_keys.iter().cloned().map(W::ProjectSQLGroupKey))
    .chain(plan.aggregates.iter().cloned().map(W::ProjectSQLAggregate))
    .chain(
        plan.aggregate_projections
            .iter()
            .cloned()
            .map(W::ProjectSQLAggregateProjection),
    )
    .chain(
        plan.aggregate_risks
            .iter()
            .cloned()
            .map(W::ProjectSQLAggregateRisk),
    );
    for witness in witnesses {
        let stage = match &witness {
            W::ProjectSQLAggregation(w) => w.clone(),
            W::ProjectSQLGroupKey(w) => {
                (*stages.get(&id(&w.aggregation)).ok_or_else(missing)?).clone()
            }
            W::ProjectSQLAggregate(w) => {
                (*stages.get(&id(&w.aggregation)).ok_or_else(missing)?).clone()
            }
            W::ProjectSQLAggregateProjection(w) => {
                (*stages.get(&id(&w.aggregation)).ok_or_else(missing)?).clone()
            }
            W::ProjectSQLAggregateRisk(w) => {
                (*stages.get(&id(&w.aggregation)).ok_or_else(missing)?).clone()
            }
        };
        let owner = blocks
            .get(&id(&stage.block))
            .ok_or_else(missing)?
            .selected
            .owner();
        let (subject, kind, role, provenance, cause, antecedents) = match &witness {
            W::ProjectSQLAggregation(w) => (
                &w.r#ref,
                Kind::GroupingAndEmptyInput,
                R::Aggregation,
                P::Membership,
                occ_def_raw(&owner.definition),
                vec![id(&w.block)],
            ),
            W::ProjectSQLGroupKey(w) => {
                let item = match &w.source {
                    GroupKey::ProjectGroupKeyFact(s) => s.item,
                    GroupKey::ProjectComputedGroupKeyFact(s) => s.item,
                    GroupKey::ProjectJoinedGroupKeyOccurrence(s) => s.item,
                    GroupKey::ProjectJoinedComputedGroupKeyOccurrence(s) => s.item,
                };
                (
                    &w.r#ref,
                    Kind::GroupComparison,
                    R::GroupKey,
                    P::Value,
                    item.raw(),
                    vec![id(&w.aggregation), id(&w.input)],
                )
            }
            W::ProjectSQLAggregate(w) => {
                let item = match &w.source {
                    Aggregate::ProjectAggregateExpressionAnalysis(s) => s.item,
                    Aggregate::ProjectJoinedAggregateOccurrence(s) => s.item,
                };
                let antecedents = std::iter::once(&w.aggregation)
                    .chain(&w.arguments)
                    .chain(&w.order_by)
                    .map(id)
                    .collect();
                (
                    &w.r#ref,
                    Kind::AggregateOperation,
                    R::Aggregate,
                    P::Value,
                    item.raw(),
                    antecedents,
                )
            }
            W::ProjectSQLAggregateProjection(w) => (
                &w.r#ref,
                Kind::ResultProjection,
                R::AggregateProjection,
                P::Value,
                w.semantic.item.raw(),
                vec![id(&w.aggregation), id(&w.input)],
            ),
            W::ProjectSQLAggregateRisk(w) => (
                &w.r#ref,
                Kind::RetainedRisk,
                R::AggregateRisk,
                P::TypeProof,
                occ_def_raw(&owner.definition),
                vec![id(&w.aggregation)],
            ),
        };
        let evidence = aggregate_witness_id(&witness);
        let spec = _OriginSpec {
            subject: id(subject),
            role,
            provenance,
            owner: id(&owner),
            cause,
            evidence,
            antecedents,
        };
        if let Some(issue) = paired_witness(
            plan,
            origin_position,
            demand_position,
            spec,
            kind,
            aggregate_demand,
        )? {
            return Ok(vec![issue]);
        }
        origin_position += 2;
        demand_position += 1;
        if let W::ProjectSQLAggregateProjection(w) = &witness {
            if !projection_origin(
                plan,
                origin_position,
                &exports,
                &w.export,
                id(&owner),
                w.semantic.item.raw(),
                &w.r#ref,
            )? {
                return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
            }
            origin_position += 1;
        }
    }
    _window_origins_and_demands(ast, plan, origin_position, demand_position)
}

/// py: `_project/project_sql_plan_verification.py:4528`
pub fn _window_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan_windows::{
        ProjectSQLWindowDemandKind as Kind, Witness as W,
    };
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLOriginRole as R;
    use std::collections::HashMap;
    let missing = || Raised::new("KeyError", "");
    let values: HashMap<usize, _> = plan.windows.iter().map(|w| (id(&w.r#ref), w)).collect();
    let blocks: HashMap<usize, _> = plan.blocks.iter().map(|b| (id(&b.r#ref), b)).collect();
    let exports: HashMap<usize, _> = plan.all_exports.iter().map(|p| (id(&p.r#ref), p)).collect();
    let witnesses = (plan.windows.iter().cloned().map(W::ProjectSQLWindow))
        .chain(plan.window_uses.iter().cloned().map(W::ProjectSQLWindowUse))
        .chain(
            plan.window_arguments
                .iter()
                .cloned()
                .map(W::ProjectSQLWindowArgument),
        )
        .chain(
            plan.window_policies
                .iter()
                .cloned()
                .map(W::ProjectSQLWindowPolicy),
        )
        .chain(
            plan.window_projections
                .iter()
                .cloned()
                .map(W::ProjectSQLWindowProjection),
        );
    for witness in witnesses {
        let window_ref = match &witness {
            W::ProjectSQLWindow(_) => None,
            W::ProjectSQLWindowUse(w) => Some(&w.window),
            W::ProjectSQLWindowArgument(w) => Some(&w.window),
            W::ProjectSQLWindowPolicy(w) => Some(&w.window),
            W::ProjectSQLWindowProjection(w) => Some(&w.window),
        };
        let value = match (&witness, window_ref) {
            (W::ProjectSQLWindow(w), _) => w.clone(),
            (_, Some(r)) => (*values.get(&id(r)).ok_or_else(missing)?).clone(),
            _ => unreachable!("every other witness names its window"),
        };
        let owner = blocks
            .get(&id(&value.block))
            .ok_or_else(missing)?
            .selected
            .owner();
        let with = |first: &Arc<ProjectSQLPlanRef>, second: &Option<Arc<ProjectSQLPlanRef>>| {
            std::iter::once(id(first))
                .chain(second.as_ref().map(id))
                .collect::<Vec<_>>()
        };
        let (subject, kind, role, provenance, cause, antecedents) = match &witness {
            W::ProjectSQLWindow(w) => (
                &w.r#ref,
                Kind::InputBagAndResult,
                R::Window,
                P::Membership,
                w.authored.raw(),
                std::iter::once(&w.block).chain(&w.inputs).map(id).collect(),
            ),
            W::ProjectSQLWindowUse(w) => (
                &w.r#ref,
                Kind::InputUse,
                R::WindowUse,
                P::Value,
                w.expression.raw(),
                with(&w.window, &w.input),
            ),
            W::ProjectSQLWindowArgument(w) => (
                &w.r#ref,
                Kind::Argument,
                R::WindowArgument,
                P::Value,
                w.expression.raw(),
                with(&w.window, &w.r#use),
            ),
            W::ProjectSQLWindowPolicy(w) => (
                &w.r#ref,
                Kind::Policy,
                R::WindowPolicy,
                P::TypeProof,
                value.authored.raw(),
                vec![id(&w.window)],
            ),
            W::ProjectSQLWindowProjection(w) => (
                &w.r#ref,
                Kind::Projection,
                R::WindowProjection,
                P::Value,
                w.semantic.item.raw(),
                vec![id(&w.window), id(&w.input)],
            ),
        };
        let evidence = window_witness_id(&witness);
        let spec = _OriginSpec {
            subject: id(subject),
            role,
            provenance,
            owner: id(&owner),
            cause,
            evidence,
            antecedents,
        };
        if let Some(issue) = paired_witness(
            plan,
            origin_position,
            demand_position,
            spec,
            kind,
            window_demand,
        )? {
            return Ok(vec![issue]);
        }
        origin_position += 2;
        demand_position += 1;
        if let W::ProjectSQLWindowProjection(w) = &witness {
            if !projection_origin(
                plan,
                origin_position,
                &exports,
                &w.export,
                id(&owner),
                w.semantic.item.raw(),
                &w.r#ref,
            )? {
                return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
            }
            origin_position += 1;
        }
    }
    _result_origins_and_demands(ast, plan, origin_position, demand_position)
}

/// py: `_project/project_sql_plan_verification.py:5608`
pub fn _result_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan_results::{self as results, Witness as W};
    let context = results::origin_context(plan);
    fn witness_ref(w: &W) -> &Arc<ProjectSQLPlanRef> {
        match w {
            W::ProjectSQLResultBoundary(x) => &x.r#ref,
            W::ProjectSQLResultPort(x) => &x.r#ref,
            W::ProjectSQLDistinct(x) => &x.r#ref,
            W::ProjectSQLQuotientField(x) => &x.r#ref,
            W::ProjectSQLOrder(x) => &x.r#ref,
            W::ProjectSQLOrderItem(x) => &x.r#ref,
            W::ProjectSQLOrderExpression(x) => &x.r#ref,
            W::ProjectSQLOrderUse(x) => &x.r#ref,
            W::ProjectSQLHiddenOrderRequirement(x) => &x.r#ref,
            W::ProjectSQLResultLimit(x) => &x.r#ref,
            W::ProjectSQLResultExport(x) => &x.r#ref,
        }
    }
    let witnesses = (plan
        .result_boundaries
        .iter()
        .cloned()
        .map(W::ProjectSQLResultBoundary))
    .chain(
        plan.result_ports
            .iter()
            .cloned()
            .map(W::ProjectSQLResultPort),
    )
    .chain(plan.distincts.iter().cloned().map(W::ProjectSQLDistinct))
    .chain(
        plan.quotient_fields
            .iter()
            .cloned()
            .map(W::ProjectSQLQuotientField),
    )
    .chain(plan.orders.iter().cloned().map(W::ProjectSQLOrder))
    .chain(plan.order_items.iter().cloned().map(W::ProjectSQLOrderItem))
    .chain(
        plan.order_expressions
            .iter()
            .cloned()
            .map(W::ProjectSQLOrderExpression),
    )
    .chain(plan.order_uses.iter().cloned().map(W::ProjectSQLOrderUse))
    .chain(
        plan.hidden_order_requirements
            .iter()
            .cloned()
            .map(W::ProjectSQLHiddenOrderRequirement),
    )
    .chain(
        plan.result_limits
            .iter()
            .cloned()
            .map(W::ProjectSQLResultLimit),
    )
    .chain(
        plan.result_exports
            .iter()
            .cloned()
            .map(W::ProjectSQLResultExport),
    );
    for witness in witnesses {
        let (definition, cause, antecedents, kind, provenance) =
            results::origin_parts(&witness, &context)?;
        let owner = context
            .definitions
            .get(&definition)
            .ok_or_else(|| Raised::new("KeyError", ""))?;
        let r#ref = witness_ref(&witness);
        let spec = witness_spec(
            r#ref,
            role_of(r#ref)?,
            provenance,
            id(owner),
            cause,
            result_witness_id(&witness),
            &antecedents,
        );
        if let Some(issue) = paired_witness(
            plan,
            origin_position,
            demand_position,
            spec,
            kind,
            result_demand,
        )? {
            return Ok(vec![issue]);
        }
        origin_position += 2;
        demand_position += 1;
    }
    _set_origins_and_demands(ast, plan, origin_position, demand_position)
}

/// py: `_project/project_sql_plan_verification.py:6099`
pub fn _set_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan_sets::{self as sets, Witness as W};
    let context = sets::origin_context(plan);
    let owners = definition_owners(plan);
    let witnesses = (plan.set_bodies.iter().cloned().map(W::ProjectSQLSetBody))
        .chain(
            plan.set_operands
                .iter()
                .cloned()
                .map(W::ProjectSQLSetOperand),
        )
        .chain(plan.set_inputs.iter().cloned().map(W::ProjectSQLSetInput))
        .chain(plan.set_columns.iter().cloned().map(W::ProjectSQLSetColumn));
    for witness in witnesses {
        let (definition, cause, antecedents, provenance, kinds) =
            sets::origin_parts(ast, &witness, &context)?;
        let r#ref = match &witness {
            W::ProjectSQLSetBody(x) => &x.r#ref,
            W::ProjectSQLSetOperand(x) => &x.r#ref,
            W::ProjectSQLSetInput(x) => &x.r#ref,
            W::ProjectSQLSetColumn(x) => &x.r#ref,
        };
        let owner = id(key(&owners, &definition)?);
        let evidence = set_witness_id(&witness);
        let origin = at(&plan.origins, origin_position)?;
        let spec = witness_spec(
            r#ref,
            role_of(r#ref)?,
            provenance,
            owner,
            cause,
            evidence,
            &antecedents,
        );
        if !_origin_matches(origin, &spec, &plan.scope, origin_position) {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
        }
        origin_position += 1;
        for kind in kinds {
            let expected = WitnessDemand {
                subject: r#ref,
                kind,
                witness: evidence,
                provenance: ProjectSQLOriginProvenance::TypeProof,
                owner,
                cause,
                antecedents: vec![id(&origin.r#ref)],
            };
            if let Some(issue) = witness_demand(
                plan,
                &mut origin_position,
                &mut demand_position,
                set_demand,
                expected,
            )? {
                return Ok(vec![issue]);
            }
        }
    }
    _values_origins_and_demands(ast, plan, origin_position, demand_position)
}

/// `{definition.ref: definition.entry.owner}` over the plan's definitions.
fn definition_owners(
    plan: &ProjectSQLPlan,
) -> indexmap::IndexMap<Arc<ProjectSQLPlanRef>, Arc<ProjectDeclarationOccurrence>> {
    plan.bindings
        .definitions
        .iter()
        .map(|d| (d.r#ref.clone(), entry_owner(&d.entry)))
        .collect()
}

/// `values[i]`: past the end is Python's `IndexError`.
pub(super) fn at<T>(values: &[T], i: usize) -> Result<&T, Raised> {
    values
        .get(i)
        .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))
}

/// `ProjectSQLOriginRole(ref.kind.value)`: a witness ref's kind names its origin role.
fn role_of(r#ref: &ProjectSQLPlanRef) -> Result<ProjectSQLOriginRole, Raised> {
    let value = r#ref.kind.value();
    ProjectSQLOriginRole::ALL
        .iter()
        .copied()
        .find(|role| role.value() == value)
        .ok_or_else(|| {
            Raised::value_error(&format!("'{value}' is not a valid ProjectSQLOriginRole"))
        })
}

/// A witness's own origin spec.
fn witness_spec(
    r#ref: &Arc<ProjectSQLPlanRef>,
    role: ProjectSQLOriginRole,
    provenance: ProjectSQLOriginProvenance,
    owner: usize,
    cause: NodeId,
    evidence: usize,
    antecedents: &[Arc<ProjectSQLPlanRef>],
) -> _OriginSpec {
    _OriginSpec {
        subject: id(r#ref),
        role,
        provenance,
        owner,
        cause,
        evidence,
        antecedents: antecedents.iter().map(id).collect(),
    }
}

/// What one witness demand and its origin must be.
struct WitnessDemand<'a, K> {
    subject: &'a Arc<ProjectSQLPlanRef>,
    kind: K,
    witness: usize,
    provenance: ProjectSQLOriginProvenance,
    owner: usize,
    cause: NodeId,
    antecedents: Vec<usize>,
}

/// The demand at the cursors and its origin (the shared loop body of the set, VALUES and
/// nested families); `Some(issue)` stops the family.
fn witness_demand<K: PartialEq>(
    plan: &ProjectSQLPlan,
    origin_position: &mut usize,
    demand_position: &mut usize,
    set_demand: impl Fn(&crate::_project::project_sql_plan::ProjectSQLDemand) -> Option<DemandView<K>>,
    expected: WitnessDemand<'_, K>,
) -> Result<Option<ProjectSQLPlanVerificationIssue>, Raised> {
    use ProjectSQLPlanVerificationIssue as Issue;
    let demand = at(&plan.demands, *demand_position)?;
    let demand_origin = at(&plan.origins, *origin_position)?;
    let Some(demand) = set_demand(demand).filter(|d| {
        _ref(
            d.r#ref,
            &plan.scope,
            ProjectSQLPlanRefKind::Demand,
            *demand_position,
        ) && Arc::ptr_eq(d.subject, expected.subject)
            && d.kind == expected.kind
            && d.witness == expected.witness
            && Arc::ptr_eq(d.origin, &demand_origin.r#ref)
    }) else {
        return Ok(Some(Issue::Demands));
    };
    let spec = _OriginSpec {
        subject: id(demand.r#ref),
        role: ProjectSQLOriginRole::Demand,
        provenance: expected.provenance,
        owner: expected.owner,
        cause: expected.cause,
        evidence: expected.witness,
        antecedents: expected.antecedents,
    };
    if !_origin_matches(demand_origin, &spec, &plan.scope, *origin_position) {
        return Ok(Some(Issue::Origins));
    }
    *origin_position += 1;
    *demand_position += 1;
    Ok(None)
}

/// py: `_project/project_sql_plan_verification.py:6172`
pub fn _values_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan_values::{self as valuesplan, Witness as W};
    let bodies = plan
        .values_bodies
        .iter()
        .map(|body| (body.r#ref.clone(), body.clone()))
        .collect();
    let owners = definition_owners(plan);
    let witnesses = (plan
        .values_bodies
        .iter()
        .cloned()
        .map(W::ProjectSQLValuesBody))
    .chain(
        plan.values_columns
            .iter()
            .cloned()
            .map(W::ProjectSQLValuesColumn),
    );
    for witness in witnesses {
        let (definition, cause, antecedents, provenance, kinds) =
            valuesplan::origin_parts(ast, &witness, &bodies)?;
        let r#ref = match &witness {
            W::ProjectSQLValuesBody(x) => &x.r#ref,
            W::ProjectSQLValuesColumn(x) => &x.r#ref,
        };
        let owner = id(key(&owners, &definition)?);
        let evidence = values_witness_id(&witness);
        let origin = at(&plan.origins, origin_position)?;
        let spec = witness_spec(
            r#ref,
            role_of(r#ref)?,
            provenance,
            owner,
            cause,
            evidence,
            &antecedents,
        );
        if !_origin_matches(origin, &spec, &plan.scope, origin_position) {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
        }
        origin_position += 1;
        for kind in kinds {
            let expected = WitnessDemand {
                subject: r#ref,
                kind,
                witness: evidence,
                provenance: ProjectSQLOriginProvenance::TypeProof,
                owner,
                cause,
                antecedents: vec![id(&origin.r#ref)],
            };
            if let Some(issue) = witness_demand(
                plan,
                &mut origin_position,
                &mut demand_position,
                values_demand,
                expected,
            )? {
                return Ok(vec![issue]);
            }
        }
    }
    _nested_origins_and_demands(ast, plan, origin_position, demand_position)
}

/// py: `_project/project_sql_plan_verification.py:6240`
/// Each Collect read's origin, its export's and its three demands, then each Unnest's
/// origin and its two demands, after the VALUES family and before the literals.
pub fn _nested_origins_and_demands(
    _ast: &Ast,
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan_nested::{
        self as nested, ProjectSQLCollectionDemandKind as Kind,
    };
    use crate::py::{
        ProjectSQLCollectOrProjectSQLUnnest as Witness,
        ProjectSQLProjectionOrProjectSQLAggregateProjection as Projection,
    };
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLOriginRole as R;
    use ProjectSQLPlanVerificationIssue as Issue;
    let owners = definition_owners(plan);
    let blocks: indexmap::IndexMap<_, _> = plan.blocks.iter().map(|b| (&b.r#ref, b)).collect();
    let exports: indexmap::IndexMap<_, _> =
        plan.all_exports.iter().map(|p| (&p.r#ref, p)).collect();
    // `(found,) = (...)`: exactly one origin has the subject, else ValueError.
    let subject_origin = |subject: &Arc<ProjectSQLPlanRef>| -> Result<usize, Raised> {
        let mut found = plan.origins.iter().filter(|o| {
            matches!(&o.subject, ProjectSQLPlanScopeOrProjectSQLPlanRef::ProjectSQLPlanRef(s) if Arc::ptr_eq(s, subject))
        });
        match (found.next(), found.next()) {
            (Some(origin), None) => Ok(id(&origin.r#ref)),
            (None, _) => Err(Raised::value_error(
                "not enough values to unpack (expected 1, got 0)",
            )),
            (Some(_), Some(_)) => Err(Raised::value_error(
                "too many values to unpack (expected 1)",
            )),
        }
    };
    for value in &plan.collects {
        let block = key(&blocks, &&value.block)?;
        let owner = id(key(&owners, &block.definition)?);
        let cause = value.semantic.item.raw();
        let witness = id(value);
        let (antecedents, kinds) = nested::origin_parts(&Witness::ProjectSQLCollect(value.clone()));
        let original = at(&plan.origins, origin_position)?;
        let spec = witness_spec(
            &value.r#ref,
            R::Collect,
            P::Membership,
            owner,
            cause,
            witness,
            &antecedents,
        );
        if !_origin_matches(original, &spec, &plan.scope, origin_position) {
            return Ok(vec![Issue::Origins]);
        }
        let export_origin = at(&plan.origins, origin_position + 1)?;
        let export = key(&exports, &&value.export)?;
        let spec = _OriginSpec {
            subject: id(&value.export),
            role: R::Export,
            provenance: P::Value,
            owner,
            cause,
            evidence: id(&export.field),
            antecedents: vec![id(&value.r#ref)],
        };
        if !_origin_matches(export_origin, &spec, &plan.scope, origin_position + 1) {
            return Ok(vec![Issue::Origins]);
        }
        origin_position += 2;
        // Python builds `extra` for every kind before the first demand.
        let limit = nested::collect_limit(plan, value)?;
        let mut order = vec![
            id(&original.r#ref),
            subject_origin(&nested::collect_order(plan, value)?.r#ref)?,
        ];
        if let Some(limit) = &limit {
            order.push(subject_origin(&limit.r#ref)?);
        }
        for (kind, subject, provenance) in kinds {
            let antecedents = match kind {
                Kind::Collect => vec![id(&original.r#ref)],
                Kind::CollectOrder => order.clone(),
                Kind::CollectExport => vec![id(&export_origin.r#ref)],
                // `extra[kind]`: a Collect read has no Unnest demand.
                _ => return Err(Raised::new("KeyError", kind.value())),
            };
            let expected = WitnessDemand {
                subject: &subject,
                kind,
                witness,
                provenance,
                owner,
                cause,
                antecedents,
            };
            if let Some(issue) = witness_demand(
                plan,
                &mut origin_position,
                &mut demand_position,
                collection_demand,
                expected,
            )? {
                return Ok(vec![issue]);
            }
        }
    }
    for projection in nested::carried_projections(plan) {
        let (export, item) = match &projection {
            Projection::ProjectSQLProjection(p) => (&p.export, p.semantic.item),
            Projection::ProjectSQLAggregateProjection(p) => (&p.export, p.semantic.item),
        };
        let value = match nested::collect_of(plan, export) {
            Ok(value) => value,
            Err(raised) if raised.class == "ValueError" => return Ok(vec![Issue::Demands]),
            Err(raised) => return Err(raised),
        };
        let expected = WitnessDemand {
            subject: export,
            kind: Kind::CollectExport,
            witness: id(&value),
            provenance: P::TypeProof,
            owner: id(&nested::carried_owner(&projection)),
            cause: item.raw(),
            antecedents: plan
                .origins
                .iter()
                .filter(|o| {
                    o.role == R::Export
                        && matches!(&o.subject, ProjectSQLPlanScopeOrProjectSQLPlanRef::ProjectSQLPlanRef(s) if Arc::ptr_eq(s, export))
                })
                .map(|o| id(&o.r#ref))
                .collect(),
        };
        if let Some(issue) = witness_demand(
            plan,
            &mut origin_position,
            &mut demand_position,
            collection_demand,
            expected,
        )? {
            return Ok(vec![issue]);
        }
    }
    let joins: indexmap::IndexMap<_, _> = plan.joins.iter().map(|j| (&j.r#ref, j)).collect();
    for value in &plan.unnests {
        let condition = &key(&joins, &&value.join)?.source.condition;
        let owner = id(&condition.r#use.owner);
        let cause = condition.r#use.clause.raw();
        let witness = id(value);
        let (antecedents, kinds) = nested::origin_parts(&Witness::ProjectSQLUnnest(value.clone()));
        let original = at(&plan.origins, origin_position)?;
        let spec = witness_spec(
            &value.r#ref,
            R::Unnest,
            P::Membership,
            owner,
            cause,
            witness,
            &antecedents,
        );
        if !_origin_matches(original, &spec, &plan.scope, origin_position) {
            return Ok(vec![Issue::Origins]);
        }
        origin_position += 1;
        let source = vec![id(&original.r#ref), subject_origin(&value.collect)?];
        for (kind, subject, provenance) in kinds {
            let antecedents = match kind {
                Kind::UnnestRows => vec![id(&original.r#ref)],
                Kind::UnnestSource => source.clone(),
                // `extra[kind]`: an Unnest has no Collect demand.
                _ => return Err(Raised::new("KeyError", kind.value())),
            };
            let expected = WitnessDemand {
                subject: &subject,
                kind,
                witness,
                provenance,
                owner,
                cause,
                antecedents,
            };
            if let Some(issue) = witness_demand(
                plan,
                &mut origin_position,
                &mut demand_position,
                collection_demand,
                expected,
            )? {
                return Ok(vec![issue]);
            }
        }
    }
    _literal_origins_and_demands(plan, origin_position, demand_position)
}

/// py: `_project/project_sql_plan_verification.py:7038`
pub fn _literal_origins_and_demands(
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan::ProjectSQLDemand as D;
    use crate::_project::project_sql_plan_literals::{
        ProjectSQLLiteralRequirement, Witness, context_index, demand_contexts, origin_parts,
    };
    use ProjectSQLPlanVerificationIssue as Issue;
    let index_error = || Raised::new("IndexError", "tuple index out of range");
    let origin_at = |i: usize| plan.origins.get(i).ok_or_else(index_error);
    let witness_ref = |w: &Witness| match w {
        Witness::ProjectSQLLiteralSite(x) => x.r#ref.clone(),
        Witness::ProjectSQLLiteralSlot(x) => x.r#ref.clone(),
        Witness::ProjectSQLFixedLiteralValue(x) => x.r#ref.clone(),
        Witness::ProjectSQLBindUse(x) => x.r#ref.clone(),
    };
    let witnesses = plan
        .literal_sites
        .iter()
        .cloned()
        .map(Witness::ProjectSQLLiteralSite)
        .chain(
            plan.literal_slots
                .iter()
                .cloned()
                .map(Witness::ProjectSQLLiteralSlot),
        )
        .chain(
            plan.fixed_envelope
                .values
                .iter()
                .cloned()
                .map(Witness::ProjectSQLFixedLiteralValue),
        )
        .chain(
            plan.bind_uses
                .iter()
                .cloned()
                .map(Witness::ProjectSQLBindUse),
        );
    let mut original_refs = indexmap::IndexMap::new();
    for witness in witnesses {
        let (site, antecedents, provenance) = origin_parts(&witness);
        let r#ref = witness_ref(&witness);
        // `R(witness.ref.kind.value)`: each literal ref kind names its origin role.
        let role = ProjectSQLOriginRole::ALL
            .iter()
            .copied()
            .find(|role| role.value() == r#ref.kind.value())
            .ok_or_else(|| Raised::value_error("not a valid ProjectSQLOriginRole"))?;
        let original = origin_at(origin_position)?;
        let spec = _OriginSpec {
            subject: id(&r#ref),
            role,
            provenance,
            owner: id(&site.position.owner),
            cause: site.position.literal.raw(),
            evidence: evidence_id(&ProjectSQLOriginEvidence::Witness(witness)),
            antecedents: antecedents.iter().map(id).collect(),
        };
        if !_origin_matches(original, &spec, &plan.scope, origin_position) {
            return Ok(vec![Issue::Origins]);
        }
        original_refs.insert(r#ref, original.r#ref.clone());
        origin_position += 1;
    }
    if plan.bind_uses.len() != plan.fixed_envelope.values.len() {
        return Ok(vec![Issue::LiteralTransport]);
    }
    let contexts = context_index(plan);
    for (r#use, value) in plan.bind_uses.iter().zip(&plan.fixed_envelope.values) {
        let demand = plan.demands.get(demand_position).ok_or_else(index_error)?;
        let origin = origin_at(origin_position)?;
        let site = &r#use.slot.site;
        let D::ProjectSQLLiteralDemand(demand) = demand else {
            return Ok(vec![Issue::Demands]);
        };
        if !_ref(
            &demand.r#ref,
            &plan.scope,
            ProjectSQLPlanRefKind::Demand,
            demand_position,
        ) || !Arc::ptr_eq(&demand.subject, &r#use.r#ref)
            || !Arc::ptr_eq(&demand.r#use, r#use)
            || !Arc::ptr_eq(&demand.value, value)
            || !_same(&demand.contexts, &demand_contexts(site, &contexts)?)
            || demand.requirements != ProjectSQLLiteralRequirement::ALL
            || !Arc::ptr_eq(&demand.origin, &origin.r#ref)
        {
            return Ok(vec![Issue::Demands]);
        }
        let spec = _OriginSpec {
            subject: id(&demand.r#ref),
            role: ProjectSQLOriginRole::Demand,
            provenance: ProjectSQLOriginProvenance::TypeProof,
            owner: id(&site.position.owner),
            cause: site.position.literal.raw(),
            evidence: id(r#use),
            antecedents: vec![
                id(key(&original_refs, &r#use.r#ref)?),
                id(key(&original_refs, &r#use.slot.r#ref)?),
                id(key(&original_refs, &value.r#ref)?),
            ],
        };
        if !_origin_matches(origin, &spec, &plan.scope, origin_position) {
            return Ok(vec![Issue::Origins]);
        }
        origin_position += 1;
        demand_position += 1;
    }
    Ok(
        if origin_position == plan.origins.len() && demand_position == plan.demands.len() {
            vec![]
        } else {
            vec![Issue::Demands]
        },
    )
}
