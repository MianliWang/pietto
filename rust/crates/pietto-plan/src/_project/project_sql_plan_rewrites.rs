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

use crate::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef, ProjectSQLPlanRefKind};
use crate::_project::project_sql_plan_expressions::ProjectSQLExpression;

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

/// v1's rules in their published order (`docs/language.md`); R1 and R3 register with their
/// slices.
const V1: &[ProjectSQLRewriteRegistration] = &[];

/// The rewriter: each registered rule's certificates in turn, each in plan order. A site is
/// rewritten at most once: a later certificate for a site already taken is dropped.
pub fn rewrite_project_sql_plan(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    rule_set: ProjectSQLRewriteRuleSet,
) -> Arc<ProjectSQLRewrite> {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("project_sql_plan_rewrites.rewrite_project_sql_plan");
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
            }
        }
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
