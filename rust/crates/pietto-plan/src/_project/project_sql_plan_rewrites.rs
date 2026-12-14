//! Rewrite rule sets (Phase88 88A; PL.161 P88 1A and 2A): the rewriter, which certifies each
//! site whose premises the supplied facts prove, and the independent check, which re-reads every
//! certificate at its cited refs and never searches. Only `--rewrite-rules v1` runs them, on a
//! PostgreSQL statement whose default emission is VERIFIED (`pietto-emit`'s
//! `realize_project_sql_rewritten`). Neither builds an FD closure, a row equivalence, a
//! single-match proof, a QBIR or a provenance marker (`forge_tests.rs`).

use std::collections::HashSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::project_ir_properties::{
    ProjectIRDeterminismEvidence, ProjectIREffectCatalogOperation, ProjectIRErrorBehaviorEvidence,
    effect_catalog_v1,
};
use pietto_project_core::_project::project_ir_relational_properties::{
    ProjectIRFactProvenance, ProjectIROutputCandidateKey, ProjectIROutputRelationalProperties,
};
use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength;
use pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry;

use crate::_project::project_sql_plan::{
    ProjectSQLExpressionBlockUse, ProjectSQLPlan, ProjectSQLPlanRef, ProjectSQLPlanRefKind,
};
use crate::_project::project_sql_plan_expressions::{
    ProjectSQLExpression, ProjectSQLExpressionRole,
};
use crate::_project::project_sql_plan_results::ProjectSQLDistinct;

/// A rule-set version that `--rewrite-rules` names. v1 is fixed: a new rule comes as `v2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLRewriteRuleSet {
    V1,
}

impl ProjectSQLRewriteRuleSet {
    pub fn value(self) -> &'static str {
        match self {
            Self::V1 => "v1",
        }
    }

    /// The registered rules, in their published order.
    pub fn registered(self) -> &'static [ProjectSQLRewriteRegistration] {
        match self {
            Self::V1 => V1,
        }
    }
}

/// A rule id that PL.161 approved for v1. A rule rewrites only once its slice registers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLRewriteRule {
    /// A top-level `x not in r` over an uncorrelated `r` to the guarded NOT EXISTS triple.
    R1,
    /// A `select distinct` over input already distinct to a plain SELECT.
    R3,
}

impl ProjectSQLRewriteRule {
    pub fn value(self) -> &'static str {
        match self {
            Self::R1 => "R1",
            Self::R3 => "R3",
        }
    }
}

/// A fact a certificate cites; the check re-reads it at its ref.
#[derive(Clone)]
pub enum ProjectSQLRewriteEvidence {
    /// A plan node whose structure a premise reads (an expression, a filter, an expression
    /// block use or a DISTINCT).
    Plan(Arc<ProjectSQLPlanRef>),
    /// A plan expression and its catalog v1 operation, which is deterministic and
    /// `cannot_error`.
    Effect(Arc<ProjectSQLPlanRef>, ProjectIREffectCatalogOperation),
    /// An output key of a DISTINCT's input (`distinct_input`), at its position among that
    /// input's keys, whose provenance marker holds in every database state.
    Key(
        Arc<ProjectSQLPlanRef>,
        usize,
        Arc<ProjectIROutputCandidateKey>,
    ),
}

/// One application and its certificate: the rule, the rule set, the matched occurrences (the
/// rewritten site first) and the evidence its premises rest on, all refs into one plan.
#[derive(Clone)]
pub struct ProjectSQLRewriteRecord {
    pub rule: ProjectSQLRewriteRule,
    pub rule_set: ProjectSQLRewriteRuleSet,
    pub occurrences: Vec<Arc<ProjectSQLPlanRef>>,
    pub evidence: Vec<ProjectSQLRewriteEvidence>,
}

impl ProjectSQLRewriteRecord {
    /// The rewritten site.
    pub fn site(&self) -> Option<&Arc<ProjectSQLPlanRef>> {
        self.occurrences.first()
    }
}

/// The rewriter's records for one statement, in its visiting order.
pub struct ProjectSQLRewrite {
    pub rule_set: ProjectSQLRewriteRuleSet,
    pub records: Vec<Arc<ProjectSQLRewriteRecord>>,
}

impl ProjectSQLRewrite {
    /// `site` is the site of a record of `rule`: its renderer writes the rule's form there.
    pub fn rewrites(&self, rule: ProjectSQLRewriteRule, site: &Arc<ProjectSQLPlanRef>) -> bool {
        (self.records.iter()).any(|record| {
            record.rule == rule && record.site().is_some_and(|s| Arc::ptr_eq(s, site))
        })
    }
}

/// Why the check refused a certificate; its caller reports an internal error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectSQLRewriteRefusal {
    /// A rule-set version other than the rewrite's.
    Version,
    /// A rule that the rule set does not register.
    Rule,
    /// A cited ref that is not this plan's, or of a kind that no rule cites.
    Foreign,
    /// No occurrence, or a site that another record already rewrites.
    Occurrence,
    /// An operation that is not the cited expression's, or not deterministic and
    /// `cannot_error` in catalog v1.
    Effect,
    /// A cited key whose provenance marker is Declared or Unknown, not every state.
    Provenance,
    /// A premise of the rule that does not hold at the cited refs.
    Premise,
}

/// A rule's matcher: its certificates over one plan, in plan order.
pub type ProjectSQLRewriteCertify = fn(&Ast, &ProjectSQLPlan) -> Vec<ProjectSQLRewriteRecord>;

/// A rule's own premise check of one certificate, after the shared checks.
pub type ProjectSQLRewriteCheck =
    fn(&Ast, &ProjectSQLPlan, &ProjectSQLRewriteRecord) -> Result<(), ProjectSQLRewriteRefusal>;

/// A registered rule: its id, its matcher and its premise check.
pub struct ProjectSQLRewriteRegistration {
    pub rule: ProjectSQLRewriteRule,
    pub certify: ProjectSQLRewriteCertify,
    pub check: ProjectSQLRewriteCheck,
}

/// v1's rules in their published order (`docs/language.md`).
const V1: &[ProjectSQLRewriteRegistration] = &[
    ProjectSQLRewriteRegistration {
        rule: ProjectSQLRewriteRule::R1,
        certify: certify_not_in,
        check: check_not_in,
    },
    ProjectSQLRewriteRegistration {
        rule: ProjectSQLRewriteRule::R3,
        certify: certify_distinct,
        check: check_distinct,
    },
];

/// Both rules can change evaluation order, even outside the rewritten expression:
/// a field can name an inlined computation, a sibling filter may run earlier, and
/// DISTINCT can force a projection before LIMIT. Check the whole statement once
/// per pass. Ordinary operands have their own entries. ORDER BY has a separate set.
fn evaluation_safe(ast: &Ast, plan: &ProjectSQLPlan) -> bool {
    use super::project_sql_plan_target_mapping::_aggregate_function;
    use ProjectSQLExpression as E;
    use pietto_ast::ast_nodes::Expr;

    plan.windows.is_empty()
        && plan.collects.is_empty()
        && plan.unnests.is_empty()
        && plan.set_bodies.is_empty()
        && plan.values_bodies.is_empty()
        && plan
            .aggregates
            .iter()
            .all(|a| _aggregate_function(&a.source) == "count")
        && plan
            .order_expressions
            .iter()
            .all(|o| matches!(o.expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_)))
        && plan.expressions.iter().all(|e| match e {
            E::ProjectSQLReference(_)
            | E::ProjectSQLJoinedReference(_)
            | E::ProjectSQLMatchReference(_)
            | E::ProjectSQLResultReference(_)
            | E::ProjectSQLLiteral(_)
            | E::ProjectSQLBoundLiteral(_)
            | E::ProjectSQLParameterRead(_)
            | E::ProjectSQLIsNull(_)
            | E::ProjectSQLRelationMembership(_) => true,
            E::ProjectSQLBinary(b) => {
                matches!(ast.get(b.expression).operator.as_str(), "and" | "or")
            }
            E::ProjectSQLComparison(c) => matches!(
                ast.get(c.expression).operator.as_str(),
                "==" | "!=" | "<" | "<=" | ">" | ">="
            ),
            E::ProjectSQLUnary(u) => {
                let unary = ast.get(u.expression);
                matches!(unary.operator.as_str(), "not" | "+")
                    || (unary.operator == "-" && matches!(unary.operand, Expr::LiteralExpr(_)))
            }
            _ => false,
        })
}

/// The rewriter: each registered rule's certificates in turn, each in plan order. A site is
/// rewritten at most once: a later certificate for a site already taken is dropped.
pub fn rewrite_project_sql_plan(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    rule_set: ProjectSQLRewriteRuleSet,
) -> Arc<ProjectSQLRewrite> {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("project_sql_plan_rewrites.rewrite_project_sql_plan");
    if !evaluation_safe(ast, plan) {
        return Arc::new(ProjectSQLRewrite {
            rule_set,
            records: Vec::new(),
        });
    }
    let mut sites = HashSet::new();
    let mut records = Vec::new();
    for registration in rule_set.registered() {
        for record in (registration.certify)(ast, plan) {
            // A certificate without a site is kept, so that the check refuses it.
            if record
                .site()
                .is_none_or(|site| sites.insert(Arc::as_ptr(site)))
            {
                records.push(Arc::new(record));
            }
        }
    }
    Arc::new(ProjectSQLRewrite { rule_set, records })
}

/// The independent check of every certificate in `rewrite` against `plan`. Each cited ref is
/// re-read at its kind and position; nothing is searched for another proof.
pub fn check_project_sql_rewrite(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    rewrite: &ProjectSQLRewrite,
) -> Result<(), ProjectSQLRewriteRefusal> {
    use ProjectSQLRewriteRefusal as No;
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("project_sql_plan_rewrites.check_project_sql_rewrite");
    let mut sites = HashSet::new();
    for record in &rewrite.records {
        if record.rule_set != rewrite.rule_set {
            return Err(No::Version);
        }
        let site = record.site().ok_or(No::Occurrence)?;
        if !sites.insert(Arc::as_ptr(site)) {
            return Err(No::Occurrence);
        }
        for occurrence in &record.occurrences {
            cited(plan, occurrence)?;
        }
        for evidence in &record.evidence {
            match evidence {
                ProjectSQLRewriteEvidence::Plan(r) => cited(plan, r)?,
                ProjectSQLRewriteEvidence::Effect(r, operation) => {
                    if effect_operation(cited_expression(plan, r)?) != Some(*operation)
                        || !proven_effect(*operation)
                    {
                        return Err(No::Effect);
                    }
                }
                ProjectSQLRewriteEvidence::Key(r, position, key) => {
                    let own = distinct_input(plan, cited_distinct(plan, r)?)
                        .and_then(|input| input.keys.get(*position));
                    if !own.is_some_and(|own| Arc::ptr_eq(own, key)) {
                        return Err(No::Foreign);
                    }
                    if key.provenance != ProjectIRFactProvenance::EveryState {
                        return Err(No::Provenance);
                    }
                }
            }
        }
    }
    if !rewrite.records.is_empty() && !evaluation_safe(ast, plan) {
        return Err(No::Premise);
    }
    // Each rule's own premises, once every certificate's shared shape holds.
    for record in &rewrite.records {
        let registration = (rewrite.rule_set.registered().iter())
            .find(|registration| registration.rule == record.rule)
            .ok_or(No::Rule)?;
        (registration.check)(ast, plan, record)?;
    }
    Ok(())
}

/// The catalog v1 operation of a plan expression: a field read or a literal written inline. A
/// placeholder (a bound literal or a header parameter read) and every other expression are
/// outside the catalog, so a premise that needs their effect is Unknown.
pub fn effect_operation(
    expression: &ProjectSQLExpression,
) -> Option<ProjectIREffectCatalogOperation> {
    match expression {
        ProjectSQLExpression::ProjectSQLReference(_) => {
            Some(ProjectIREffectCatalogOperation::FieldRead)
        }
        ProjectSQLExpression::ProjectSQLLiteral(_) => {
            Some(ProjectIREffectCatalogOperation::InlineLiteral)
        }
        _ => None,
    }
}

/// Catalog v1 holds `operation` as deterministic and `cannot_error`.
pub fn proven_effect(operation: ProjectIREffectCatalogOperation) -> bool {
    effect_catalog_v1(operation).is_some_and(|entry| {
        entry.determinism == ProjectIRDeterminismEvidence::Deterministic
            && entry.error_behavior == ProjectIRErrorBehaviorEvidence::CannotError
    })
}

/// `r` is this plan's own ref, read at its kind and position, of a kind that a rule cites.
pub fn cited(
    plan: &ProjectSQLPlan,
    r: &Arc<ProjectSQLPlanRef>,
) -> Result<(), ProjectSQLRewriteRefusal> {
    let own = usize::try_from(r.position)
        .ok()
        .and_then(|position| match r.kind {
            ProjectSQLPlanRefKind::Expression => plan
                .expressions
                .get(position)
                .map(ProjectSQLExpression::r#ref),
            ProjectSQLPlanRefKind::Filter => plan.filters.get(position).map(|item| &item.r#ref),
            ProjectSQLPlanRefKind::ExpressionBlockUse => plan
                .expression_block_uses
                .get(position)
                .map(|item| &item.r#ref),
            ProjectSQLPlanRefKind::Distinct => plan.distincts.get(position).map(|item| &item.r#ref),
            _ => None,
        });
    if own.is_some_and(|own| Arc::ptr_eq(own, r)) {
        Ok(())
    } else {
        Err(ProjectSQLRewriteRefusal::Foreign)
    }
}

/// The plan expression that `r` cites.
pub fn cited_expression<'p>(
    plan: &'p ProjectSQLPlan,
    r: &Arc<ProjectSQLPlanRef>,
) -> Result<&'p ProjectSQLExpression, ProjectSQLRewriteRefusal> {
    if r.kind != ProjectSQLPlanRefKind::Expression {
        return Err(ProjectSQLRewriteRefusal::Foreign);
    }
    cited(plan, r)?;
    Ok(&plan.expressions[usize::try_from(r.position).expect("a cited position")])
}

/// R1's matcher: in plan order, each `x not in r` that is a top-level conjunct of a WHERE
/// filter (the predicate itself or under `and` nodes only), whose `x` is in catalog v1 (a field
/// read or a literal written inline, never a placeholder) and whose `r` is safe to read early
/// and repeatedly (`safe_repeated_read`). Its certificate: the membership (the site), the filter and the
/// `and` nodes from the predicate down; the evidence `x`'s catalog operation and the block use.
fn certify_not_in(ast: &Ast, plan: &ProjectSQLPlan) -> Vec<ProjectSQLRewriteRecord> {
    fn conjuncts(
        ast: &Ast,
        plan: &ProjectSQLPlan,
        node: &Arc<ProjectSQLPlanRef>,
        path: &mut Vec<Arc<ProjectSQLPlanRef>>,
        found: &mut Vec<Vec<Arc<ProjectSQLPlanRef>>>,
    ) {
        match cited_expression(plan, node) {
            Ok(ProjectSQLExpression::ProjectSQLBinary(binary))
                if ast.get(binary.expression).operator == "and" =>
            {
                path.push(node.clone());
                conjuncts(ast, plan, &binary.left, path, found);
                conjuncts(ast, plan, &binary.right, path, found);
                path.pop();
            }
            Ok(ProjectSQLExpression::ProjectSQLRelationMembership(_)) => {
                found.push(
                    std::iter::once(node.clone())
                        .chain(path.iter().cloned())
                        .collect(),
                );
            }
            _ => {}
        }
    }
    let mut records = Vec::new();
    for filter in &plan.filters {
        let mut found = Vec::new();
        conjuncts(ast, plan, &filter.predicate, &mut Vec::new(), &mut found);
        for mut chain in found {
            let site = chain.remove(0);
            let Ok(ProjectSQLExpression::ProjectSQLRelationMembership(membership)) =
                cited_expression(plan, &site)
            else {
                continue;
            };
            let operation = cited_expression(plan, &membership.value)
                .ok()
                .and_then(effect_operation)
                .filter(|operation| proven_effect(*operation));
            let (Some(operation), Some(read)) = (operation, cited_use(plan, &membership.r#use))
            else {
                continue;
            };
            if ast.get(membership.expression).negated
                && membership.site.role() == ProjectSQLExpressionRole::Where
                && safe_repeated_read(plan, read)
            {
                let occurrences = [site, filter.r#ref.clone()]
                    .into_iter()
                    .chain(chain)
                    .collect();
                records.push(ProjectSQLRewriteRecord {
                    rule: ProjectSQLRewriteRule::R1,
                    rule_set: ProjectSQLRewriteRuleSet::V1,
                    occurrences,
                    evidence: vec![
                        ProjectSQLRewriteEvidence::Effect(membership.value.clone(), operation),
                        ProjectSQLRewriteEvidence::Plan(membership.r#use.clone()),
                    ],
                });
            }
        }
    }
    records
}

/// R1's premise check of one certificate, re-read at its refs: the site is a negated membership
/// at a WHERE site; the cited filter's predicate reaches it through exactly the cited `and`
/// nodes; the evidence is the membership's own value and block use, in that order; and the
/// block use's producer is safe to read early and repeatedly.
fn check_not_in(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    record: &ProjectSQLRewriteRecord,
) -> Result<(), ProjectSQLRewriteRefusal> {
    use ProjectSQLRewriteRefusal::Premise;
    let [site, filter, ands @ ..] = record.occurrences.as_slice() else {
        return Err(Premise);
    };
    let ProjectSQLExpression::ProjectSQLRelationMembership(membership) =
        cited_expression(plan, site)?
    else {
        return Err(Premise);
    };
    if !ast.get(membership.expression).negated
        || membership.site.role() != ProjectSQLExpressionRole::Where
        || filter.kind != ProjectSQLPlanRefKind::Filter
    {
        return Err(Premise);
    }
    let filter = (usize::try_from(filter.position).ok())
        .and_then(|position| plan.filters.get(position))
        .ok_or(Premise)?;
    let mut at = &filter.predicate;
    for (index, node) in ands.iter().enumerate() {
        let next = ands.get(index + 1).unwrap_or(site);
        match cited_expression(plan, node)? {
            ProjectSQLExpression::ProjectSQLBinary(binary)
                if Arc::ptr_eq(at, node)
                    && ast.get(binary.expression).operator == "and"
                    && (Arc::ptr_eq(&binary.left, next) || Arc::ptr_eq(&binary.right, next)) =>
            {
                at = next;
            }
            _ => return Err(Premise),
        }
    }
    let [
        ProjectSQLRewriteEvidence::Effect(value, _),
        ProjectSQLRewriteEvidence::Plan(read),
    ] = record.evidence.as_slice()
    else {
        return Err(Premise);
    };
    match cited_use(plan, read) {
        Some(read)
            if Arc::ptr_eq(at, site)
                && Arc::ptr_eq(value, &membership.value)
                && Arc::ptr_eq(&read.r#ref, &membership.r#use)
                && safe_repeated_read(plan, read) =>
        {
            Ok(())
        }
        _ => Err(Premise),
    }
}

/// The expression block use that `r` cites, read at its position.
fn cited_use<'p>(
    plan: &'p ProjectSQLPlan,
    r: &Arc<ProjectSQLPlanRef>,
) -> Option<&'p Arc<ProjectSQLExpressionBlockUse>> {
    let item = plan
        .expression_block_uses
        .get(usize::try_from(r.position).ok()?)?;
    (r.kind == ProjectSQLPlanRefKind::ExpressionBlockUse && Arc::ptr_eq(&item.r#ref, r))
        .then_some(item)
}

/// PostgreSQL may evaluate R1's NULL guard before it reads any outer rows. Trace the
/// producer back to a single source. Only ordinary row stages whose expressions are all
/// deterministic and cannot raise are safe here. Other operators (including ORDER keys,
/// which have a separate expression collection) need their own proof.
fn safe_repeated_read(plan: &ProjectSQLPlan, read: &ProjectSQLExpressionBlockUse) -> bool {
    use crate::_project::project_sql_plan::_owner_key;
    use crate::_project::project_sql_plan_expressions::ProjectSQLStageKind as Stage;
    let mut owners = HashSet::new();
    let mut definition = &read.producer;
    while !plan
        .sources
        .iter()
        .any(|s| Arc::ptr_eq(&s.r#ref, definition))
    {
        let Some(item) = usize::try_from(definition.position)
            .ok()
            .and_then(|i| plan.bindings.definitions.get(i))
            .filter(|d| Arc::ptr_eq(&d.r#ref, definition))
        else {
            return false;
        };
        let here = |r: &Arc<ProjectSQLPlanRef>| Arc::ptr_eq(r, definition);
        if matches!(
            item.entry,
            ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedSetOperationOutput(_)
                | ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedValuesOutput(_)
        ) || !owners.insert(_owner_key(&item.entry.owner()))
            || plan.captures.iter().any(|c| here(&c.inner))
            || plan.expression_block_uses.iter().any(|u| here(&u.consumer))
            || plan.joins.iter().any(|j| here(&j.definition))
            || plan.result_boundaries.iter().any(|b| here(&b.definition))
            || plan.blocks.iter().any(|b| {
                here(&b.definition)
                    && !matches!(b.kind, Stage::Projection | Stage::Let | Stage::Where)
            })
        {
            return false;
        }
        let mut inputs = plan.input_uses.iter().filter(|u| here(&u.consumer));
        let (Some(input), None) = (inputs.next(), inputs.next()) else {
            return false;
        };
        definition = &input.producer;
    }
    plan.expressions.iter().all(|e| {
        !owners.contains(&_owner_key(e.site().owner()))
            || effect_operation(e).is_some_and(proven_effect)
    })
}

/// The DISTINCT that `r` cites.
pub fn cited_distinct<'p>(
    plan: &'p ProjectSQLPlan,
    r: &Arc<ProjectSQLPlanRef>,
) -> Result<&'p ProjectSQLDistinct, ProjectSQLRewriteRefusal> {
    if r.kind != ProjectSQLPlanRefKind::Distinct {
        return Err(ProjectSQLRewriteRefusal::Foreign);
    }
    cited(plan, r)?;
    Ok(&plan.distincts[usize::try_from(r.position).expect("a cited position")])
}

/// The relational properties of the rows that `distinct` compares: its query block's row
/// output that feeds the DISTINCT (`ProjectIRDistinctComparison.input_output`), re-read through
/// its result boundary and definition among the block's operator outputs; never computed.
pub fn distinct_input<'p>(
    plan: &'p ProjectSQLPlan,
    distinct: &ProjectSQLDistinct,
) -> Option<&'p Arc<ProjectIROutputRelationalProperties>> {
    fn own<'p, T>(
        items: &'p [Arc<T>],
        r: &Arc<ProjectSQLPlanRef>,
        r#ref: impl Fn(&T) -> &Arc<ProjectSQLPlanRef>,
    ) -> Option<&'p Arc<T>> {
        let item = items.get(usize::try_from(r.position).ok()?)?;
        Arc::ptr_eq(r#ref(item), r).then_some(item)
    }
    let boundary = own(&plan.result_boundaries, &distinct.boundary, |b| &b.r#ref)?;
    let definition = own(&plan.bindings.definitions, &boundary.definition, |d| {
        &d.r#ref
    })?;
    let ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) =
        &definition.entry
    else {
        return None;
    };
    let input = &distinct.comparison.input_output;
    let position = (entry.row_outputs.iter()).position(|output| Arc::ptr_eq(output, input))?;
    Some(&entry.row_properties.get(position)?.relational)
}

/// R3's premise on one key of `distinct`'s input: unique in every database state (the marker
/// EveryState: a GROUP BY, a DISTINCT, an output of at most one row, and their images), with
/// NULLs equal as DISTINCT compares them (Strict), and over fields that the DISTINCT compares:
/// it compares every field of its input, and each of the key's value classes has a member
/// among them. Then no two input rows are equal, so the DISTINCT removes nothing.
pub fn distinct_key(
    input: &ProjectIROutputRelationalProperties,
    distinct: &ProjectSQLDistinct,
    key: &ProjectIROutputCandidateKey,
) -> bool {
    let compared = 0..i64::try_from(distinct.fields.len()).expect("a field count");
    key.provenance == ProjectIRFactProvenance::EveryState
        && key.strength == ProjectRowUniquenessStrength::Strict
        && input.fields.len() == distinct.fields.len()
        && (input.fields.iter()).all(|field| compared.contains(&field.field_position))
        && (key.determinants.iter()).all(|class| {
            (class.members.iter()).any(|member| compared.contains(&member.field_position))
        })
}

/// R3's matcher: in plan order, each DISTINCT whose input has a key that meets `distinct_key`;
/// its certificate cites the first such key of the input, never a key that the DISTINCT itself
/// gives (its own row key belongs to its output, not its input).
fn certify_distinct(_ast: &Ast, plan: &ProjectSQLPlan) -> Vec<ProjectSQLRewriteRecord> {
    (plan.distincts.iter())
        .filter_map(|distinct| {
            let input = distinct_input(plan, distinct)?;
            let (position, key) = (input.keys.iter().enumerate())
                .find(|(_, key)| distinct_key(input, distinct, key))?;
            Some(ProjectSQLRewriteRecord {
                rule: ProjectSQLRewriteRule::R3,
                rule_set: ProjectSQLRewriteRuleSet::V1,
                occurrences: vec![distinct.r#ref.clone()],
                evidence: vec![ProjectSQLRewriteEvidence::Key(
                    distinct.r#ref.clone(),
                    position,
                    key.clone(),
                )],
            })
        })
        .collect()
}

/// R3's premise check of one certificate: its site is a DISTINCT and its one evidence a key of
/// that DISTINCT's input (the shared check re-read it there with its marker) that meets
/// `distinct_key`.
fn check_distinct(
    _ast: &Ast,
    plan: &ProjectSQLPlan,
    record: &ProjectSQLRewriteRecord,
) -> Result<(), ProjectSQLRewriteRefusal> {
    use ProjectSQLRewriteRefusal::Premise;
    let ([site], [ProjectSQLRewriteEvidence::Key(cited, _, key)]) =
        (record.occurrences.as_slice(), record.evidence.as_slice())
    else {
        return Err(Premise);
    };
    let distinct = cited_distinct(plan, site).map_err(|_| Premise)?;
    let input = distinct_input(plan, distinct).ok_or(Premise)?;
    if Arc::ptr_eq(cited, site) && distinct_key(input, distinct, key) {
        Ok(())
    } else {
        Err(Premise)
    }
}
