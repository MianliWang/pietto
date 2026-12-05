//! Mirror of `pietto._project.project_sql_plan_inspection` (`src/pietto/_project/project_sql_plan_inspection.py`, 840 lines; Pietto 191f0eed).
//!
//! Python properties that return a plan tuple return a slice of it here; a
//! `raise ValueError` is `Err(Raised)`.
#![allow(clippy::should_implement_trait)] // Python names kept (RS-6)
#![allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity): interior mutability never moves a key

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;

use crate::_project::project_sql_plan::{
    _binding_contexts, ProjectSQLBindings, ProjectSQLBlockContext, ProjectSQLBoundary,
    ProjectSQLDefinition, ProjectSQLDemand, ProjectSQLInputUse, ProjectSQLOrigin, ProjectSQLPlan,
    ProjectSQLPlanRef, ProjectSQLPlanScope, ProjectSQLPort, ProjectSQLProjection,
    ProjectSQLSelectBlock, ProjectSQLSourceBinding, ProjectSQLSymbol, Raised,
};
use crate::_project::project_sql_plan_aggregation as aggregation;
use crate::_project::project_sql_plan_expressions as row;
use crate::_project::project_sql_plan_joins as joining;
use crate::_project::project_sql_plan_literals as literals;
use crate::_project::project_sql_plan_requirements as requirements;
use crate::_project::project_sql_plan_results as results;
use crate::_project::project_sql_plan_sets as sets;
use crate::_project::project_sql_plan_source_maps as source_maps;
use crate::_project::project_sql_plan_target_assessment as targets;
use crate::_project::project_sql_plan_verification::{
    ProjectSQLBindingVerification, ProjectSQLPlanVerification, verify_project_sql_bindings,
    verify_project_sql_plan,
};
use crate::_project::project_sql_plan_windows as windows;
use crate::py::{
    ProjectSQLBindingsOrProjectSQLPlanUnavailable, ProjectSQLLiteralOrProjectSQLFixedLiteralValue,
    ProjectSQLPlanOrProjectSQLPlanUnavailable, ProjectSQLPortOrProjectSQLResultPort,
};

type Ref = Arc<ProjectSQLPlanRef>;

/// One member of `result_stages`: the SET bodies of a definition, else its
/// SELECT blocks followed by its result boundaries.
#[derive(Clone)]
pub enum ProjectSQLResultStage {
    ProjectSQLSetBody(Arc<sets::ProjectSQLSetBody>),
    ProjectSQLSelectBlock(Arc<ProjectSQLSelectBlock>),
    ProjectSQLResultBoundary(Arc<results::ProjectSQLResultBoundary>),
}

/// The exactly-one match of a `matches = tuple(...); if len(matches) != 1: raise`.
fn exactly_one<T: Clone>(mut matches: impl Iterator<Item = T>, message: &str) -> Result<T, Raised> {
    match (matches.next(), matches.next()) {
        (Some(only), None) => Ok(only),
        _ => Err(Raised::value_error(message)),
    }
}

/// `plan.symbols[len(plan.bindings.symbols):]`: the symbols the plan adds.
fn plan_symbols(plan: &ProjectSQLPlan) -> &[Arc<ProjectSQLSymbol>] {
    plan.symbols
        .get(plan.bindings.symbols.len()..)
        .unwrap_or(&[])
}

/// py: `_project/project_sql_plan_inspection.py:49`
pub struct ProjectSQLPlanInspection {
    pub verification: Arc<ProjectSQLPlanVerification>,
    pub plan: Arc<ProjectSQLPlan>,
    pub _contexts: IndexMap<Ref, Arc<ProjectSQLBlockContext>>,
    pub _stages: IndexMap<Ref, Arc<row::ProjectSQLStageContext>>,
    pub _expressions: IndexMap<Ref, row::ProjectSQLExpression>,
    pub _matches: IndexMap<Ref, Arc<joining::ProjectSQLMatchContext>>,
    pub _terminals: IndexMap<Ref, ProjectSQLPortOrProjectSQLResultPort>,
}
impl PartialEq for ProjectSQLPlanInspection {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLPlanInspection {}
impl std::hash::Hash for ProjectSQLPlanInspection {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLPlanInspection {
    /// py: lines 49-185 (the dataclass `__init__` and its `__post_init__`).
    pub fn new(ast: &Ast, verification: Arc<ProjectSQLPlanVerification>) -> Result<Self, Raised> {
        let refused =
            || Raised::value_error("Runtime inspection requires an exact VERIFIED ProjectSQLPlan.");
        let ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) = &verification.plan
        else {
            return Err(refused());
        };
        let plan = plan.clone();
        if !verification.verified()
            || !verify_project_sql_plan(
                ast,
                &verification.plan,
                &verification.completed,
                &verification.analysis_bundle,
                &verification.selected_owner,
                verification.literal_policy,
                verification.envelope.as_ref(),
            )?
            .verified()
            || !verification
                .envelope
                .as_ref()
                .is_some_and(|envelope| Arc::ptr_eq(envelope, &plan.fixed_envelope))
            || verification.literal_policy != plan.literal_policy
        {
            return Err(refused());
        }
        let key_error = || Raised::new("KeyError", "");
        let terminals = results::terminal_index(&plan)?;
        let contexts = _binding_contexts(&plan.bindings)?;
        let mut ports: IndexMap<Ref, Vec<_>> = plan
            .blocks
            .iter()
            .map(|b| (b.r#ref.clone(), Vec::new()))
            .collect();
        let mut symbols: IndexMap<Ref, Vec<_>> = plan
            .blocks
            .iter()
            .map(|b| (b.r#ref.clone(), Vec::new()))
            .collect();
        for port in &plan.stage_ports {
            ports
                .get_mut(&port.block)
                .ok_or_else(key_error)?
                .push(port.clone());
        }
        for symbol in plan_symbols(&plan) {
            if let Some(bucket) = symbols.get_mut(&symbol.scope) {
                bucket.push(symbol.clone());
            }
        }
        let mut stages = IndexMap::new();
        for block in &plan.blocks {
            let context = row::ProjectSQLStageContext::new(
                block.r#ref.clone(),
                ports[&block.r#ref].clone(),
                symbols[&block.r#ref].clone(),
            )?;
            stages.insert(block.r#ref.clone(), Arc::new(context));
        }
        let expressions = plan
            .expressions
            .iter()
            .map(|e| (e.r#ref().clone(), e.clone()))
            .collect();
        let mut match_ports: IndexMap<Ref, Vec<_>> = plan
            .joins
            .iter()
            .map(|j| (j.r#ref.clone(), Vec::new()))
            .collect();
        let mut match_symbols: IndexMap<Ref, Vec<_>> = plan
            .joins
            .iter()
            .map(|j| (j.r#ref.clone(), Vec::new()))
            .collect();
        let mut subjects = HashSet::new();
        for port in &plan.join_ports {
            if port.kind == joining::ProjectSQLJoinPortKind::Match {
                match_ports
                    .get_mut(&port.block)
                    .ok_or_else(key_error)?
                    .push(port.clone());
                subjects.insert(port.r#ref.clone());
            }
        }
        for symbol in &plan.symbols {
            if subjects.contains(&symbol.subject) {
                match_symbols
                    .get_mut(&symbol.scope)
                    .ok_or_else(key_error)?
                    .push(symbol.clone());
            }
        }
        let mut matches = IndexMap::new();
        for join in &plan.joins {
            let context = joining::ProjectSQLMatchContext::new(
                join.r#ref.clone(),
                match_ports[&join.r#ref].clone(),
                match_symbols[&join.r#ref].clone(),
            )?;
            matches.insert(join.r#ref.clone(), Arc::new(context));
        }
        Ok(Self {
            verification,
            plan,
            _contexts: contexts,
            _stages: stages,
            _expressions: expressions,
            _matches: matches,
            _terminals: terminals,
        })
    }
    /// py: line 68
    pub fn portable(
        &self,
        ast: &Ast,
        assessment: Option<&Arc<targets::ProjectSQLTargetAssessmentVerification>>,
    ) -> Result<Arc<crate::_project::project_sql_plan_portable::ProjectSQLPlanPortable>, Raised>
    {
        crate::_project::project_sql_plan_portable::build_project_sql_plan_portable(
            ast,
            &self.verification,
            None,
            None,
            assessment,
        )
        .map_err(Raised::from)
    }
    /// py: line 75
    pub fn requirements(
        &self,
        ast: &Ast,
    ) -> Result<Arc<requirements::ProjectSQLRequirementInspection>, Raised> {
        let report = requirements::build_project_sql_requirement_report(ast, &self.verification)?;
        let checked =
            requirements::verify_project_sql_requirement_report(ast, &report, &self.verification)?;
        requirements::inspect_project_sql_requirement_report(ast, &checked)
    }
    /// py: line 82
    pub fn source_map(
        &self,
        ast: &Ast,
    ) -> Result<Arc<source_maps::ProjectSQLSourceMapInspection>, Raised> {
        let product = source_maps::build_project_sql_source_map(ast, &self.verification)?;
        let checked =
            source_maps::verify_project_sql_source_map(ast, &product, &self.verification)?;
        source_maps::inspect_project_sql_source_map(ast, &checked)
    }
    /// py: line 87
    pub fn target_assessment(
        &self,
        ast: &Ast,
        request: &Arc<targets::ProjectSQLTargetRequest>,
        report_verification: Option<&Arc<requirements::ProjectSQLRequirementVerification>>,
    ) -> Result<Arc<targets::ProjectSQLTargetAssessmentInspection>, Raised> {
        let product = targets::build_project_sql_target_assessment(
            ast,
            &self.verification,
            request,
            report_verification,
        )?;
        let checked = targets::verify_project_sql_target_assessment(
            ast,
            &product,
            &self.verification,
            request,
        )?;
        targets::inspect_project_sql_target_assessment(ast, &checked)
    }
    /// py: line 187
    pub fn expression_sites(&self) -> &[row::ProjectSQLSite] {
        &self.plan.expression_sites
    }
    /// py: line 191
    pub fn result_boundaries(&self) -> &[Arc<results::ProjectSQLResultBoundary>] {
        &self.plan.result_boundaries
    }
    /// py: line 195
    pub fn result_ports(&self) -> &[Arc<results::ProjectSQLResultPort>] {
        &self.plan.result_ports
    }
    /// py: line 199
    pub fn distincts(&self) -> &[Arc<results::ProjectSQLDistinct>] {
        &self.plan.distincts
    }
    /// py: line 203
    pub fn quotient_fields(&self) -> &[Arc<results::ProjectSQLQuotientField>] {
        &self.plan.quotient_fields
    }
    /// py: line 207
    pub fn orders(&self) -> &[Arc<results::ProjectSQLOrder>] {
        &self.plan.orders
    }
    /// py: line 211
    pub fn order_items(&self) -> &[Arc<results::ProjectSQLOrderItem>] {
        &self.plan.order_items
    }
    /// py: line 215
    pub fn order_uses(&self) -> &[Arc<results::ProjectSQLOrderUse>] {
        &self.plan.order_uses
    }
    /// py: line 219
    pub fn order_expressions(&self) -> &[Arc<results::ProjectSQLOrderExpression>] {
        &self.plan.order_expressions
    }
    /// py: line 223
    pub fn hidden_order_requirements(&self) -> &[Arc<results::ProjectSQLHiddenOrderRequirement>] {
        &self.plan.hidden_order_requirements
    }
    /// py: line 229
    pub fn limits(&self) -> &[Arc<results::ProjectSQLResultLimit>] {
        &self.plan.result_limits
    }
    /// py: line 233
    pub fn result_exports(&self) -> &[Arc<results::ProjectSQLResultExport>] {
        &self.plan.result_exports
    }
    /// py: line 236
    pub fn result_stages(&self, definition: &Ref) -> Result<Vec<ProjectSQLResultStage>, Raised> {
        self.context(definition)?;
        let bodies: Vec<_> = self
            .plan
            .set_bodies
            .iter()
            .filter(|body| Arc::ptr_eq(&body.definition, definition))
            .map(|body| ProjectSQLResultStage::ProjectSQLSetBody(body.clone()))
            .collect();
        if !bodies.is_empty() {
            return Ok(bodies);
        }
        let blocks = self
            .blocks()
            .iter()
            .filter(|block| Arc::ptr_eq(&block.definition, definition))
            .map(|block| ProjectSQLResultStage::ProjectSQLSelectBlock(block.clone()));
        let boundaries = self
            .result_boundaries()
            .iter()
            .filter(|boundary| Arc::ptr_eq(&boundary.definition, definition))
            .map(|boundary| ProjectSQLResultStage::ProjectSQLResultBoundary(boundary.clone()));
        Ok(blocks.chain(boundaries).collect())
    }
    /// py: line 252
    pub fn terminal_exports(
        &self,
        definition: &Ref,
    ) -> Result<Vec<ProjectSQLPortOrProjectSQLResultPort>, Raised> {
        let context = self.context(definition)?;
        context
            .definition
            .exports
            .iter()
            .map(|canonical| {
                self._terminals
                    .get(&canonical.r#ref)
                    .cloned()
                    .ok_or_else(|| Raised::new("KeyError", ""))
            })
            .collect()
    }
    /// py: line 261
    pub fn input_terminals(
        &self,
        r#use: &Ref,
    ) -> Result<Vec<ProjectSQLPortOrProjectSQLResultPort>, Raised> {
        let matched = exactly_one(
            self.input_uses()
                .iter()
                .filter(|item| Arc::ptr_eq(&item.r#ref, r#use)),
            "Input use does not belong to this plan.",
        )?;
        self.terminal_exports(&matched.producer)
    }
    /// py: line 270
    pub fn set_bodies(&self) -> &[Arc<sets::ProjectSQLSetBody>] {
        &self.plan.set_bodies
    }
    /// py: line 274
    pub fn set_operands(&self) -> &[Arc<sets::ProjectSQLSetOperand>] {
        &self.plan.set_operands
    }
    /// py: line 278
    pub fn set_inputs(&self) -> &[Arc<sets::ProjectSQLSetInput>] {
        &self.plan.set_inputs
    }
    /// py: line 282
    pub fn set_columns(&self) -> &[Arc<sets::ProjectSQLSetColumn>] {
        &self.plan.set_columns
    }
    /// py: line 285
    pub fn set_body(&self, r#ref: &Ref) -> Result<Arc<sets::ProjectSQLSetBody>, Raised> {
        exactly_one(
            self.set_bodies()
                .iter()
                .filter(|body| Arc::ptr_eq(&body.r#ref, r#ref)),
            "SET body does not belong to this plan.",
        )
        .cloned()
    }
    /// py: line 291
    pub fn operands_for_set(
        &self,
        r#ref: &Ref,
    ) -> Result<Vec<Arc<sets::ProjectSQLSetOperand>>, Raised> {
        self.set_body(r#ref)?;
        Ok(self
            .set_operands()
            .iter()
            .filter(|operand| Arc::ptr_eq(&operand.body, r#ref))
            .cloned()
            .collect())
    }
    /// py: line 297
    pub fn fields_for_set_operand(
        &self,
        r#ref: &Ref,
    ) -> Result<Vec<Arc<sets::ProjectSQLSetInput>>, Raised> {
        if !self
            .set_operands()
            .iter()
            .any(|operand| Arc::ptr_eq(&operand.r#ref, r#ref))
        {
            return Err(Raised::value_error(
                "SET operand does not belong to this plan.",
            ));
        }
        Ok(self
            .set_inputs()
            .iter()
            .filter(|field| Arc::ptr_eq(&field.operand, r#ref))
            .cloned()
            .collect())
    }
    /// py: line 304
    pub fn set_requirements(
        &self,
        ast: &Ast,
        r#ref: &Ref,
    ) -> Result<Vec<Arc<sets::ProjectSQLSetDemand>>, Raised> {
        let body = self.set_body(r#ref)?;
        let context = sets::origin_context(&self.plan);
        let mut found = Vec::new();
        for demand in self.demands() {
            if let ProjectSQLDemand::ProjectSQLSetDemand(demand) = demand
                && Arc::ptr_eq(
                    &sets::origin_parts(ast, &demand.witness, &context)?.0,
                    &body.definition,
                )
            {
                found.push(demand.clone());
            }
        }
        Ok(found)
    }
    /// py: line 316
    pub fn result_port(
        &self,
        scope: &Ref,
        reference: &Ref,
    ) -> Result<Arc<results::ProjectSQLResultPort>, Raised> {
        exactly_one(
            self.result_ports().iter().filter(|port| {
                Arc::ptr_eq(&port.r#ref, reference) && Arc::ptr_eq(&port.boundary, scope)
            }),
            "Result port is outside this exact result scope.",
        )
        .cloned()
    }
    /// py: line 328
    pub fn order_uses_for(
        &self,
        item: &Ref,
    ) -> Result<Vec<Arc<results::ProjectSQLOrderUse>>, Raised> {
        if !self
            .order_items()
            .iter()
            .any(|value| Arc::ptr_eq(&value.r#ref, item))
        {
            return Err(Raised::value_error(
                "ORDER item reference does not belong to this plan.",
            ));
        }
        Ok(self
            .order_uses()
            .iter()
            .filter(|r#use| Arc::ptr_eq(&r#use.item, item))
            .cloned()
            .collect())
    }
    /// py: line 335
    pub fn hidden_order_requirement(
        &self,
        reference: &Ref,
    ) -> Result<Arc<results::ProjectSQLHiddenOrderRequirement>, Raised> {
        exactly_one(
            self.hidden_order_requirements()
                .iter()
                .filter(|requirement| Arc::ptr_eq(&requirement.r#ref, reference)),
            "Hidden ORDER requirement does not belong to this plan.",
        )
        .cloned()
    }
    /// py: line 347
    pub fn result_requirements(
        &self,
        definition: &Ref,
    ) -> Result<Vec<Arc<results::ProjectSQLResultDemand>>, Raised> {
        self.context(definition)?;
        let context = results::origin_context(&self.plan);
        let mut found = Vec::new();
        for demand in self.demands() {
            if let ProjectSQLDemand::ProjectSQLResultDemand(demand) = demand
                && Arc::ptr_eq(
                    &results::origin_parts(&demand.witness, &context)?.0,
                    definition,
                )
            {
                found.push(demand.clone());
            }
        }
        Ok(found)
    }
    /// py: line 360
    pub fn expressions(&self) -> &[row::ProjectSQLExpression] {
        &self.plan.expressions
    }
    /// py: line 364
    pub fn operands(&self) -> &[Arc<row::ProjectSQLExpressionOperand>] {
        &self.plan.operands
    }
    /// py: line 368
    pub fn stage_ports(&self) -> &[Arc<row::ProjectSQLStagePort>] {
        &self.plan.stage_ports
    }
    /// py: line 372
    pub fn let_values(&self) -> &[Arc<row::ProjectSQLLetValue>] {
        &self.plan.let_values
    }
    /// py: line 376
    pub fn filters(&self) -> &[Arc<row::ProjectSQLFilter>] {
        &self.plan.filters
    }
    /// py: line 379
    pub fn stage_context(&self, r#ref: &Ref) -> Result<Arc<row::ProjectSQLStageContext>, Raised> {
        match self._stages.get(r#ref) {
            Some(context) if Arc::ptr_eq(&context.block, r#ref) => Ok(context.clone()),
            _ => Err(Raised::value_error(
                "SELECT-block reference does not belong to this plan.",
            )),
        }
    }
    /// py: line 385
    pub fn expression(&self, r#ref: &Ref) -> Result<row::ProjectSQLExpression, Raised> {
        match self._expressions.get(r#ref) {
            Some(expression) if Arc::ptr_eq(expression.r#ref(), r#ref) => Ok(expression.clone()),
            _ => Err(Raised::value_error(
                "Expression reference does not belong to this plan.",
            )),
        }
    }
    /// py: line 392
    pub fn literal_policy(&self) -> literals::ProjectSQLLiteralPolicy {
        self.plan.literal_policy
    }
    /// py: line 396
    pub fn literal_sites(&self) -> &[Arc<literals::ProjectSQLLiteralSite>] {
        &self.plan.literal_sites
    }
    /// py: line 400
    pub fn literal_slots(&self) -> &[Arc<literals::ProjectSQLLiteralSlot>] {
        &self.plan.literal_slots
    }
    /// py: line 404
    pub fn fixed_envelope(&self) -> &Arc<literals::ProjectSQLFixedEnvelope> {
        &self.plan.fixed_envelope
    }
    /// py: line 408
    pub fn bind_uses(&self) -> &[Arc<literals::ProjectSQLBindUse>] {
        &self.plan.bind_uses
    }
    /// py: line 411
    pub fn literal_site(
        &self,
        r#ref: &Ref,
    ) -> Result<Arc<literals::ProjectSQLLiteralSite>, Raised> {
        exactly_one(
            self.literal_sites()
                .iter()
                .filter(|site| Arc::ptr_eq(&site.r#ref, r#ref)),
            "Literal site does not belong to this plan.",
        )
        .cloned()
    }
    /// py: line 417
    pub fn fixed_value(
        &self,
        slot: &Ref,
    ) -> Result<Arc<literals::ProjectSQLFixedLiteralValue>, Raised> {
        exactly_one(
            self.fixed_envelope()
                .values
                .iter()
                .filter(|value| Arc::ptr_eq(&value.slot.r#ref, slot)),
            "Fixed slot does not belong to this plan.",
        )
        .cloned()
    }
    /// py: line 427: consume the expression's actual transport; a bind cannot fall back.
    pub fn literal_value(
        &self,
        expression: &Ref,
    ) -> Result<ProjectSQLLiteralOrProjectSQLFixedLiteralValue, Raised> {
        match self.expression(expression)? {
            row::ProjectSQLExpression::ProjectSQLLiteral(value) => {
                Ok(ProjectSQLLiteralOrProjectSQLFixedLiteralValue::ProjectSQLLiteral(value))
            }
            row::ProjectSQLExpression::ProjectSQLBoundLiteral(value) => Ok(
                ProjectSQLLiteralOrProjectSQLFixedLiteralValue::ProjectSQLFixedLiteralValue(
                    self.fixed_value(&value.r#use.slot.r#ref)?,
                ),
            ),
            _ => Err(Raised::value_error(
                "Expression is not a literal transport.",
            )),
        }
    }
    /// py: line 438
    pub fn uses_for_slot(
        &self,
        slot: &Ref,
    ) -> Result<Vec<Arc<literals::ProjectSQLBindUse>>, Raised> {
        self.fixed_value(slot)?;
        Ok(self
            .bind_uses()
            .iter()
            .filter(|r#use| Arc::ptr_eq(&r#use.slot.r#ref, slot))
            .cloned()
            .collect())
    }
    /// py: line 444
    pub fn literal_requirements(
        &self,
        slot: &Ref,
    ) -> Result<Vec<Arc<literals::ProjectSQLLiteralDemand>>, Raised> {
        self.fixed_value(slot)?;
        Ok(self
            .demands()
            .iter()
            .filter_map(|demand| match demand {
                ProjectSQLDemand::ProjectSQLLiteralDemand(demand)
                    if Arc::ptr_eq(&demand.r#use.slot.r#ref, slot) =>
                {
                    Some(demand.clone())
                }
                _ => None,
            })
            .collect())
    }
    /// py: line 455
    pub fn expressions_for_site(
        &self,
        r#ref: &Ref,
    ) -> Result<Vec<row::ProjectSQLExpression>, Raised> {
        if !self
            .expression_sites()
            .iter()
            .any(|site| Arc::ptr_eq(site.r#ref(), r#ref))
        {
            return Err(Raised::value_error(
                "Expression-site reference does not belong to this plan.",
            ));
        }
        Ok(self
            .expressions()
            .iter()
            .filter(|e| Arc::ptr_eq(e.site().r#ref(), r#ref))
            .cloned()
            .collect())
    }
    /// py: line 462: the reference expressions (stage, joined, match, aggregate
    /// result and window reads) that read the port `ref`.
    pub fn uses_of(&self, r#ref: &Ref) -> Result<Vec<row::ProjectSQLExpression>, Raised> {
        use row::ProjectSQLExpression as E;
        if !self
            .stage_ports()
            .iter()
            .any(|port| Arc::ptr_eq(&port.r#ref, r#ref))
            && !self
                .join_ports()
                .iter()
                .any(|port| Arc::ptr_eq(&port.r#ref, r#ref))
        {
            return Err(Raised::value_error(
                "Stage-port reference does not belong to this plan.",
            ));
        }
        Ok(self
            .expressions()
            .iter()
            .filter(|e| {
                let port = match e {
                    E::ProjectSQLReference(v) => &v.port,
                    E::ProjectSQLJoinedReference(v) => &v.port,
                    E::ProjectSQLMatchReference(v) => &v.port,
                    E::ProjectSQLResultReference(v) => &v.port,
                    E::ProjectSQLWindowReference(v) => &v.port,
                    _ => return false,
                };
                Arc::ptr_eq(port, r#ref)
            })
            .cloned()
            .collect())
    }
    /// py: line 489
    pub fn windows(&self) -> &[Arc<windows::ProjectSQLWindow>] {
        &self.plan.windows
    }
    /// py: line 493
    pub fn window_uses(&self) -> &[Arc<windows::ProjectSQLWindowUse>] {
        &self.plan.window_uses
    }
    /// py: line 497
    pub fn window_arguments(&self) -> &[Arc<windows::ProjectSQLWindowArgument>] {
        &self.plan.window_arguments
    }
    /// py: line 501
    pub fn window_policies(&self) -> &[Arc<windows::ProjectSQLWindowPolicy>] {
        &self.plan.window_policies
    }
    /// py: line 505
    pub fn window_projections(&self) -> &[Arc<windows::ProjectSQLWindowProjection>] {
        &self.plan.window_projections
    }
    /// py: line 509
    pub fn qualify_sites(&self) -> Vec<Arc<windows::ProjectSQLQualifySite>> {
        self.expression_sites()
            .iter()
            .filter_map(|site| match site {
                row::ProjectSQLSite::ProjectSQLQualifySite(site) => Some(site.clone()),
                _ => None,
            })
            .collect()
    }
    /// py: line 516
    pub fn window(&self, r#ref: &Ref) -> Result<Arc<windows::ProjectSQLWindow>, Raised> {
        exactly_one(
            self.windows()
                .iter()
                .filter(|value| Arc::ptr_eq(&value.r#ref, r#ref)),
            "Window reference does not belong to this plan.",
        )
        .cloned()
    }
    /// py: line 522
    pub fn inputs_for_window(
        &self,
        r#ref: &Ref,
    ) -> Result<Vec<Arc<windows::ProjectSQLWindowUse>>, Raised> {
        self.window(r#ref)?;
        Ok(self
            .window_uses()
            .iter()
            .filter(|r#use| Arc::ptr_eq(&r#use.window, r#ref))
            .cloned()
            .collect())
    }
    /// py: line 528
    pub fn arguments_for_window(
        &self,
        r#ref: &Ref,
    ) -> Result<Vec<Arc<windows::ProjectSQLWindowArgument>>, Raised> {
        self.window(r#ref)?;
        Ok(self
            .window_arguments()
            .iter()
            .filter(|argument| Arc::ptr_eq(&argument.window, r#ref))
            .cloned()
            .collect())
    }
    /// py: line 536; `next()` over no policy raises StopIteration.
    pub fn policy_for_window(
        &self,
        r#ref: &Ref,
    ) -> Result<Arc<windows::ProjectSQLWindowPolicy>, Raised> {
        let value = self.window(r#ref)?;
        self.window_policies()
            .iter()
            .find(|policy| Arc::ptr_eq(&policy.r#ref, &value.policy))
            .cloned()
            .ok_or_else(|| Raised::new("StopIteration", ""))
    }
    /// py: line 544
    pub fn window_requirements(
        &self,
        r#ref: &Ref,
    ) -> Result<Vec<Arc<windows::ProjectSQLWindowDemand>>, Raised> {
        let value = self.window(r#ref)?;
        let mut subjects = vec![value.r#ref.clone()];
        subjects.extend(value.uses.iter().cloned());
        subjects.extend(value.arguments.iter().cloned());
        subjects.push(value.policy.clone());
        subjects.extend(
            self.window_projections()
                .iter()
                .filter(|projection| Arc::ptr_eq(&projection.window, r#ref))
                .map(|projection| projection.r#ref.clone()),
        );
        Ok(self
            .demands()
            .iter()
            .filter_map(|demand| match demand {
                ProjectSQLDemand::ProjectSQLWindowDemand(demand)
                    if subjects
                        .iter()
                        .any(|subject| Arc::ptr_eq(&demand.subject, subject)) =>
                {
                    Some(demand.clone())
                }
                _ => None,
            })
            .collect())
    }
    /// py: line 566
    pub fn joins(&self) -> &[Arc<joining::ProjectSQLJoin>] {
        &self.plan.joins
    }
    /// py: line 570
    pub fn join_inputs(&self) -> &[Arc<joining::ProjectSQLJoinInput>] {
        &self.plan.join_inputs
    }
    /// py: line 574
    pub fn join_ports(&self) -> &[Arc<joining::ProjectSQLJoinPort>] {
        &self.plan.join_ports
    }
    /// py: line 578
    pub fn relationship_matches(&self) -> &[Arc<joining::ProjectSQLRelationshipMatch>] {
        &self.plan.relationship_matches
    }
    /// py: line 582
    pub fn join_tails(&self) -> &[Arc<joining::ProjectSQLJoinTail>] {
        &self.plan.join_tails
    }
    /// py: line 586
    pub fn single_matches(&self) -> &[Arc<joining::ProjectSQLSingleMatch>] {
        &self.plan.single_matches
    }
    /// py: line 590
    pub fn single_match_proofs(&self) -> &[Arc<joining::ProjectSQLSingleMatchProof>] {
        &self.plan.single_match_proofs
    }
    /// py: line 593
    pub fn match_context(
        &self,
        r#ref: &Ref,
    ) -> Result<Arc<joining::ProjectSQLMatchContext>, Raised> {
        match self._matches.get(r#ref) {
            Some(context) if Arc::ptr_eq(&context.join, r#ref) => Ok(context.clone()),
            _ => Err(Raised::value_error(
                "JOIN reference does not belong to this plan.",
            )),
        }
    }
    /// py: line 599
    pub fn join_outputs(
        &self,
        r#ref: &Ref,
    ) -> Result<Vec<Arc<joining::ProjectSQLJoinPort>>, Raised> {
        self.match_context(r#ref)?;
        Ok(self
            .join_ports()
            .iter()
            .filter(|port| {
                Arc::ptr_eq(&port.block, r#ref)
                    && port.kind == joining::ProjectSQLJoinPortKind::Output
            })
            .cloned()
            .collect())
    }
    /// py: line 609
    pub fn obligations_for_join(
        &self,
        r#ref: &Ref,
    ) -> Result<Vec<Arc<joining::ProjectSQLSingleMatch>>, Raised> {
        self.match_context(r#ref)?;
        Ok(self
            .single_matches()
            .iter()
            .filter(|value| value.joins.iter().any(|join| Arc::ptr_eq(join, r#ref)))
            .cloned()
            .collect())
    }
    /// py: line 620
    pub fn aggregations(&self) -> &[Arc<aggregation::ProjectSQLAggregation>] {
        &self.plan.aggregations
    }
    /// py: line 624
    pub fn group_keys(&self) -> &[Arc<aggregation::ProjectSQLGroupKey>] {
        &self.plan.group_keys
    }
    /// py: line 628
    pub fn aggregates(&self) -> &[Arc<aggregation::ProjectSQLAggregate>] {
        &self.plan.aggregates
    }
    /// py: line 632
    pub fn aggregate_projections(&self) -> &[Arc<aggregation::ProjectSQLAggregateProjection>] {
        &self.plan.aggregate_projections
    }
    /// py: line 638
    pub fn aggregate_risks(&self) -> &[Arc<aggregation::ProjectSQLAggregateRisk>] {
        &self.plan.aggregate_risks
    }
    /// py: line 641
    pub fn aggregation(
        &self,
        r#ref: &Ref,
    ) -> Result<Arc<aggregation::ProjectSQLAggregation>, Raised> {
        exactly_one(
            self.aggregations()
                .iter()
                .filter(|a| Arc::ptr_eq(&a.r#ref, r#ref)),
            "Aggregation reference does not belong to this plan.",
        )
        .cloned()
    }
    /// py: line 647
    pub fn arguments_for_aggregate(
        &self,
        r#ref: &Ref,
    ) -> Result<Vec<row::ProjectSQLExpression>, Raised> {
        let value = exactly_one(
            self.aggregates()
                .iter()
                .filter(|a| Arc::ptr_eq(&a.r#ref, r#ref)),
            "Aggregate reference does not belong to this plan.",
        )?;
        value
            .arguments
            .iter()
            .map(|argument| self.expression(argument))
            .collect()
    }
    /// py: line 656
    pub fn satisfying_uses(
        &self,
        r#ref: &Ref,
    ) -> Result<Vec<Arc<aggregation::ProjectSQLResultReference>>, Raised> {
        self.aggregation(r#ref)?;
        Ok(self
            .expressions()
            .iter()
            .filter_map(|e| match e {
                row::ProjectSQLExpression::ProjectSQLResultReference(e)
                    if Arc::ptr_eq(&e.site.aggregation, r#ref) =>
                {
                    Some(e.clone())
                }
                _ => None,
            })
            .collect())
    }
    /// py: line 667
    pub fn aggregate_requirements(
        &self,
        r#ref: &Ref,
    ) -> Result<Vec<Arc<aggregation::ProjectSQLAggregateDemand>>, Raised> {
        use aggregation::Witness as W;
        self.aggregation(r#ref)?;
        Ok(self
            .demands()
            .iter()
            .filter_map(|demand| {
                let ProjectSQLDemand::ProjectSQLAggregateDemand(d) = demand else {
                    return None;
                };
                // `d.witness.ref is ref or getattr(d.witness, "aggregation", None) is ref`
                let (own, parent) = match &d.witness {
                    W::ProjectSQLAggregation(w) => (&w.r#ref, None),
                    W::ProjectSQLGroupKey(w) => (&w.r#ref, Some(&w.aggregation)),
                    W::ProjectSQLAggregate(w) => (&w.r#ref, Some(&w.aggregation)),
                    W::ProjectSQLAggregateProjection(w) => (&w.r#ref, Some(&w.aggregation)),
                    W::ProjectSQLAggregateRisk(w) => (&w.r#ref, Some(&w.aggregation)),
                };
                (Arc::ptr_eq(own, r#ref) || parent.is_some_and(|parent| Arc::ptr_eq(parent, r#ref)))
                    .then(|| d.clone())
            })
            .collect())
    }
    /// py: line 679
    pub fn selected_owner(&self) -> &Arc<ProjectDeclarationOccurrence> {
        &self.plan.scope.selected_owner
    }
    /// py: line 683
    pub fn scope(&self) -> &Arc<ProjectSQLPlanScope> {
        &self.plan.scope
    }
    /// py: line 687
    pub fn sources(&self) -> &[Arc<ProjectSQLSourceBinding>] {
        &self.plan.sources
    }
    /// py: line 691
    pub fn blocks(&self) -> &[Arc<ProjectSQLSelectBlock>] {
        &self.plan.blocks
    }
    /// py: line 695
    pub fn input_uses(&self) -> &[Arc<ProjectSQLInputUse>] {
        &self.plan.input_uses
    }
    /// py: line 699
    pub fn source_ports(&self) -> &[Arc<ProjectSQLPort>] {
        &self.plan.source_ports
    }
    /// py: line 703
    pub fn input_ports(&self) -> &[Arc<ProjectSQLPort>] {
        &self.plan.input_ports
    }
    /// py: line 707
    pub fn exports(&self) -> &[Arc<ProjectSQLPort>] {
        &self.plan.exports
    }
    /// py: line 711
    pub fn projections(&self) -> &[Arc<ProjectSQLProjection>] {
        &self.plan.projections
    }
    /// py: line 715
    pub fn origins(&self) -> &[Arc<ProjectSQLOrigin>] {
        &self.plan.origins
    }
    /// py: line 719
    pub fn demands(&self) -> &[ProjectSQLDemand] {
        &self.plan.demands
    }
    /// py: line 723
    pub fn definitions(&self) -> &[Arc<ProjectSQLDefinition>] {
        &self.plan.bindings.definitions
    }
    /// py: line 727
    pub fn all_exports(&self) -> &[Arc<ProjectSQLPort>] {
        &self.plan.all_exports
    }
    /// py: line 731; `next()` over no selected definition raises StopIteration.
    pub fn intermediate_exports(&self) -> Result<Vec<Arc<ProjectSQLPort>>, Raised> {
        let selected = self
            .definitions()
            .iter()
            .find(|d| {
                Arc::ptr_eq(
                    &crate::_project::project_sql_plan::entry_owner(&d.entry),
                    self.selected_owner(),
                )
            })
            .map(|d| d.r#ref.clone())
            .ok_or_else(|| Raised::new("StopIteration", ""))?;
        Ok(self
            .all_exports()
            .iter()
            .filter(|p| !Arc::ptr_eq(&p.owner, &selected))
            .cloned()
            .collect())
    }
    /// py: line 738
    pub fn symbols(&self) -> &[Arc<ProjectSQLSymbol>] {
        &self.plan.symbols
    }
    /// py: line 742
    pub fn boundaries(&self) -> &[Arc<ProjectSQLBoundary>] {
        &self.plan.boundaries
    }
    /// py: line 745
    pub fn context(&self, scope: &Ref) -> Result<Arc<ProjectSQLBlockContext>, Raised> {
        match self._contexts.get(scope) {
            Some(context) if Arc::ptr_eq(&context.definition.r#ref, scope) => Ok(context.clone()),
            _ => Err(Raised::value_error(
                "Definition reference does not belong to this plan.",
            )),
        }
    }
    /// py: line 751
    pub fn projections_for_input(
        &self,
        r#ref: &Ref,
    ) -> Result<Vec<Arc<ProjectSQLProjection>>, Raised> {
        if !self
            .input_ports()
            .iter()
            .any(|port| Arc::ptr_eq(&port.r#ref, r#ref))
        {
            return Err(Raised::value_error(
                "Input-port reference does not belong to this plan.",
            ));
        }
        Ok(self
            .projections()
            .iter()
            .filter(|p| {
                p.input_port
                    .as_ref()
                    .is_some_and(|port| Arc::ptr_eq(port, r#ref))
            })
            .cloned()
            .collect())
    }
}

/// py: `_project/project_sql_plan_inspection.py:760`
pub fn inspect_project_sql_plan(
    ast: &Ast,
    verification: &Arc<ProjectSQLPlanVerification>,
) -> Result<Arc<ProjectSQLPlanInspection>, Raised> {
    ProjectSQLPlanInspection::new(ast, verification.clone()).map(Arc::new)
}

/// py: `_project/project_sql_plan_inspection.py:767`
pub struct ProjectSQLBindingInspection {
    pub verification: Arc<ProjectSQLBindingVerification>,
    pub bindings: Arc<ProjectSQLBindings>,
    pub _contexts: IndexMap<Ref, Arc<ProjectSQLBlockContext>>,
}
impl PartialEq for ProjectSQLBindingInspection {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLBindingInspection {}
impl std::hash::Hash for ProjectSQLBindingInspection {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLBindingInspection {
    /// py: lines 767-788 (the dataclass `__init__` and its `__post_init__`).
    pub fn new(
        ast: &Ast,
        verification: Arc<ProjectSQLBindingVerification>,
    ) -> Result<Self, Raised> {
        let refused =
            || Raised::value_error("Binding inspection requires exact VERIFIED bindings.");
        let ProjectSQLBindingsOrProjectSQLPlanUnavailable::ProjectSQLBindings(bindings) =
            &verification.bindings
        else {
            return Err(refused());
        };
        if !verification.verified()
            || !verify_project_sql_bindings(
                ast,
                &verification.bindings,
                &verification.completed,
                &verification.analysis_bundle,
                &verification.selected_owner,
            )?
            .verified()
        {
            return Err(refused());
        }
        let bindings = bindings.clone();
        let contexts = _binding_contexts(&bindings)?;
        Ok(Self {
            verification,
            bindings,
            _contexts: contexts,
        })
    }
    /// py: line 790
    pub fn definitions(&self) -> &[Arc<ProjectSQLDefinition>] {
        &self.bindings.definitions
    }
    /// py: line 794
    pub fn input_uses(&self) -> &[Arc<ProjectSQLInputUse>] {
        &self.bindings.input_uses
    }
    /// py: line 798
    pub fn sources(&self) -> &[Arc<ProjectSQLSourceBinding>] {
        &self.bindings.sources
    }
    /// py: line 802
    pub fn symbols(&self) -> &[Arc<ProjectSQLSymbol>] {
        &self.bindings.symbols
    }
    /// py: line 806
    pub fn origins(&self) -> &[Arc<ProjectSQLOrigin>] {
        &self.bindings.origins
    }
    /// py: line 810
    pub fn demands(&self) -> &[ProjectSQLDemand] {
        &self.bindings.demands
    }
    /// py: line 814
    pub fn all_exports(&self) -> &[Arc<ProjectSQLPort>] {
        &self.bindings.all_exports
    }
    /// py: line 818
    pub fn source_ports(&self) -> &[Arc<ProjectSQLPort>] {
        &self.bindings.source_ports
    }
    /// py: line 822
    pub fn input_ports(&self) -> &[Arc<ProjectSQLPort>] {
        &self.bindings.input_ports
    }
    /// py: line 826
    pub fn boundaries(&self) -> &[Arc<ProjectSQLBoundary>] {
        &self.bindings.boundaries
    }
    /// py: line 829
    pub fn context(&self, scope: &Ref) -> Result<Arc<ProjectSQLBlockContext>, Raised> {
        match self._contexts.get(scope) {
            Some(context) if Arc::ptr_eq(&context.definition.r#ref, scope) => Ok(context.clone()),
            _ => Err(Raised::value_error(
                "Definition reference does not belong to these bindings.",
            )),
        }
    }
}

/// py: `_project/project_sql_plan_inspection.py:837`
pub fn inspect_project_sql_bindings(
    ast: &Ast,
    verification: &Arc<ProjectSQLBindingVerification>,
) -> Result<Arc<ProjectSQLBindingInspection>, Raised> {
    ProjectSQLBindingInspection::new(ast, verification.clone()).map(Arc::new)
}
