//! Generated from the Python `_ADAPTERS`, `_ENUMS` and `RECORD_RULES` and the crates' mirrors
//! until the Python's removal, and kept by hand since: a new record class or field needs its
//! impl here.

#![cfg_attr(rustfmt, rustfmt_skip)]
#![allow(clippy::too_many_lines)]

use pietto_observe::_project::project_sql_plan_portable_schema::{Field, Value};

use super::{Enc, Encoder, Portable, R};

impl Enc for pietto_ir::ir::model::SymbolNamespace { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::module_relation_resolution::ProjectExpressionBlockPosition { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan::ProjectSQLPlanRefKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan::ProjectSQLBoundaryReason { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan::ProjectSQLSymbolNamespace { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_expressions::ProjectSQLStageKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan::ProjectSQLOriginRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan::ProjectSQLOriginProvenance { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::model::ProjectRowFieldNullability { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_expressions::ProjectSQLExpressionRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_expressions::ProjectSQLStagePortKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_literals::ProjectSQLLiteralRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_literals::ProjectSQLLiteralDisposition { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_literals::ProjectSQLLiteralReason { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_literals::ProjectSQLLiteralRequirement { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_results::ProjectSQLResultKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_results::ProjectSQLResultPortRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_results::ProjectSQLResultDemandKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::ast_nodes::SetOperationKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::ast_nodes::SetOperationQuantifier { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_set_operations::ProjectSetMultiplicityLaw { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_sets::ProjectSQLSetDemandKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_joins::ProjectSQLJoinPortKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::ast_nodes::AuthoredJoinKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_joins::ProjectSQLJoinRows { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_joins::ProjectSQLJoinDemandKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateEmptyInput { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateDemandKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::window_semantics::WindowDependencyRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_windows::ProjectSQLWindowArgumentRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::RankingAdvancePolicy { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::DistributionWindowPolicy { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_windows::ProjectSQLWindowDemandKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_requirements::ProjectSQLDemandFamily { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_requirements::ProjectSQLDemandLinkKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_single_match::ProjectSingleMatchState { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_requirements::ProjectSQLRealizationPosture { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_requirements::ProjectSQLAggregateEvidenceKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_requirements::ProjectSQLReportTargetPosture { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_source_maps::ProjectSQLPositionAvailability { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_source_maps::ProjectSQLSourceNature { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_source_maps::ProjectSQLSourceAssociationKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_source_maps::ProjectSQLSourceEndpointKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::ast_nodes::ModuleDeclarationKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::module_carrier::ProjectCompilationMode { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::model::ProjectSymbolNamespace { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::model::ProjectSymbolKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::model::ProjectModuleRowFieldKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::model::ProjectRowResultRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::model::EffectiveNullability { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::model::ValueTypeKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::model::ProjectResolvedTypeKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::let_scope_facts::ProjectLetScopeFactsStatus { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::let_scope_facts::ProjectLetScopeFactsReason { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleFactOccurrenceRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWhereReferenceRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::ast_nodes::Nullability { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::model::TypeKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::module_attribution::ProjectModuleDependencyKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::module_attribution::ProjectModuleReferenceRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_joined_row_filter::ProjectSQLPredicateTruth { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorExtensionKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowMultiplicity { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_final_outputs::ProjectNoJoinScalarStatus { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_final_outputs::ProjectCompletedRowDomainKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_final_outputs::ProjectRelationOrderDirection { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceReason { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_grain::ProjectGrainOriginKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputDeterminationStatus { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_grain::ProjectGrainBasisState { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_ir_properties::ProjectIRDeterminismEvidence { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_ir_properties::ProjectIRErrorBehaviorEvidence { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_ir_properties::ProjectIRSideEffectEvidence { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_ir_properties::ProjectIREvaluationCountEvidence { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_grain::ProjectGrainFactorKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleOrderReferenceRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::module_resolution::ProjectModuleTypeReferenceRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_row_keys::ProjectUniqueNullPolicy { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_row_keys::ProjectConstraintEvidenceOrigin { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_row_keys::ProjectConstraintEvidenceTrust { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_row_keys::ProjectConstraintEnforcementPosture { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_row_keys::ProjectRelationshipConstraintScopeKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_final_outputs::ProjectNoJoinQualifyKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadinessStatus { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadinessReason { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::ast_nodes::WindowUseKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::window_identity::WindowFunctionRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_input_analysis::WindowInputOriginKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_joined_qualify::_ProjectQualifyPredicateNonConcreteReason { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_input_analysis::WindowInputScopeKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::row_dependency_graph::ProjectRowDependencyNodeKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::WindowComponentOrigin { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::WindowFunctionFramePolicyKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::WindowFrameApplicability { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::ast_nodes::NullOrder { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::ast_nodes::WindowFrameUnit { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::WindowFrameExclusion { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::WindowNullTreatment { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::WindowNthDirection { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::WindowFrameEmptinessClassification { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::FrameValueFunctionKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::NavigationDirection { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::ast_nodes::WindowFrameBoundKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::ast_nodes::AuthoredWindowFrameKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::ast_nodes::AuthoredWindowFrameExclusion { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::ast_nodes::WindowNullTreatmentKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_target_mapping::PropositionKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_target_assessment::AspectOutcome { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_target_assessment::AssessmentPosture { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_target_assessment::TargetInputIssue { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_target_mapping::MappingGap { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::capability_facts::CapabilityReasonCode { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::capability_facts::CapabilityDomain { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::capability_facts::CapabilitySupport { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::capability_facts::CapabilityEvidenceSource { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::capability_profiles::CapabilityProfileTargetKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::capability_profiles::CapabilityProfileSchemaVersion { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::capability_profiles::CapabilityProfileKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::capability_facts::CapabilityDispositionKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_diag::errors::Severity { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_join_conditions::ProjectJoinConditionState { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_scalar_namespaces::ProjectScalarNamespaceStage { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowFilterKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_single_match::ProjectSingleMatchScope { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_single_match::ProjectSingleMatchUnit { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_relationship_uses::ProjectJoinUseState { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_joined_qualify::ProjectJoinedQualifyStageKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingStatus { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_join_conditions::ProjectJoinReferenceState { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedStageOutputRole { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_multifact::ProjectMultiFactMultiplicityRisk { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_multifact::ProjectMultiFactRequirement { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_multifact::ProjectMultiFactStructuralAlignment { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::NamedWindowComponentKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::QueryBlockKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::WindowExpressionStage { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_completion::ProjectEffectiveOutputTerminalReason { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_ir_relational_properties::ProjectIRGrainComparisonStatus { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_multifact::ProjectCommonGrainStatus { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::window_semantics::WindowResultAvailabilityKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::nullability_formulas::NullabilityFormulaKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_ir_relational_properties::ProjectIRGrainDirectionStatus { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_ir_properties::ProjectIRProvidedPropertySlot { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_ir_properties::ProjectIRPropertyAvailability { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_multifact::ProjectActualGrainAuthorityKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_join_conditions::ProjectRelationshipMinimumBound { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_join_conditions::ProjectRelationshipMaximumBound { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_single_match::ProjectSingleMatchProofKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_join_conditions::ProjectRelationshipConditionScope { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_ast::ast_nodes::WindowNthDirectionKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionBlockerKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_capability::_project::extension_catalog_availability::ExtensionCatalogSelectionOutcome { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::ExtensionCatalogEntryFamily { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_capability::_project::extension_catalog_availability::ExtensionCatalogAvailabilityOwner { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::ExtensionCatalogSchemaVersion { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::ExtensionCatalogTypeReferenceKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::PostgreSQLOperatorArity { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::ExtensionCatalogDeclarationTypeUseKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::ExtensionCatalogUnmodeledReason { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::ExtensionCatalogMatchability { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::ExtensionCatalogExposure { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::PostgreSQLNullCallBehavior { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::PostgreSQLVolatility { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::PostgreSQLParallelSafety { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::PostgreSQLAggregateKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::PostgreSQLCastContext { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::PostgreSQLCastMethod { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_semantic::semantic::extension_catalog::ExtensionCatalogCompletenessClaimKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::module_exports::ProjectModuleExportEntryOrigin { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::module_exports::ProjectImportedBindingCandidateProof { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowInputBindingKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowStageKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_joined_windows::ProjectWindowComputationSiteKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Portable for pietto_project_core::_project::existence_values::ProjectAnyRowBinding {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::existence_values::ProjectAnyRowBinding" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_any_row_binding") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("resolution", &self.resolution)?, e.field("origin", &self.origin)?]) }
}
impl Portable for pietto_project_core::_project::existence_values::ProjectAnyInput {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::existence_values::ProjectAnyInput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_any_input") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("binding", &self.binding)?, e.field("schema", &self.schema)?]) }
}
impl Portable for pietto_project_core::_project::existence_values::ProjectAnyField {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::existence_values::ProjectAnyField" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_any_field") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("binding", &self.binding)?, e.field("source_field", &self.source_field)?]) }
}
impl Portable for pietto_project_core::_project::existence_values::ProjectAnyLetValue {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::existence_values::ProjectAnyLetValue" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_any_let_value") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("binding", &self.binding)?, e.field("expression", &self.expression)?, e.field("value_type", &self.value_type)?, e.field("authority", &self.authority)?]) }
}
impl Portable for pietto_project_core::_project::existence_values::ProjectAnyReference {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::existence_values::ProjectAnyReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_any_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("candidates", &self.candidates)?, e.field("target", &(super::any_reference_target(self)))?]) }
}
impl Portable for pietto_project_core::_project::existence_values::ProjectAnyValue {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::existence_values::ProjectAnyValue" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_any_value") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("input", &self.input)?, e.field("context", &self.context)?, e.field("expression", &self.expression)?, e.field("fields", &self.fields)?, e.field("references", &self.references)?, e.field("nested", &self.nested)?, e.field("value_type", &self.value_type)?, e.field("value_types", &self.value_types)?, e.field("diagnostics", &self.diagnostics)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLAny {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLAny" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_any") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("use", &self.r#use)?, e.field("predicate", &self.predicate)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLAnyReference {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLAnyReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_any_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("reference", &self.reference)?, e.field("use", &self.r#use)?, e.field("position", &self.position)?, e.field("port", &self.port)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLPlanScope {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLPlanScope" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_plan_scope") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("selected_owner", &self.selected_owner)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLPlanRef {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLPlanRef" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_plan_ref") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("scope", &self.scope)?, e.field("kind", &self.kind)?, e.field("position", &self.position)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLPort {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLPort" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_port") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("owner", &self.owner)?, e.field("field", &self.field)?, e.field("identity", &self.identity)?, e.field("producer_port", &self.producer_port)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLDefinition {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLDefinition" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_definition") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("entry", &self.entry)?, e.field("exports", &self.exports)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLSourceBinding {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLSourceBinding" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_source_binding") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("source", &self.source)?, e.field("module", &self.module)?, e.field("declaration", &self.declaration)?, e.field("connector", &self.connector)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLInputUse {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLInputUse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_input_use") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("producer", &self.producer)?, e.field("consumer", &self.consumer)?, e.field("edge", &self.edge)?, e.field("dependency", &self.dependency)?, e.field("binding", &self.binding)?, e.field("origin_path", &self.origin_path)?, e.field("ports", &self.ports)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLBoundary {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLBoundary" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_boundary") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("use", &self.r#use)?, e.field("reason", &self.reason)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLExpressionBlockUse {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLExpressionBlockUse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_expression_block_use") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("producer", &self.producer)?, e.field("consumer", &self.consumer)?, e.field("edge", &self.edge)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLSymbol {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLSymbol" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_symbol") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("scope", &self.scope)?, e.field("namespace", &self.namespace)?, e.field("position", &self.position)?, e.field("subject", &self.subject)?, e.field("label", &self.label)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLSelectBlock {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLSelectBlock" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_select_block") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("definition", &self.definition)?, e.field("position", &self.position)?, e.field("kind", &self.kind)?, e.field("predecessor", &self.predecessor)?, e.field("inputs", &self.inputs)?, e.field("exports", &self.exports)?, e.field("selected", &self.selected)?, e.field("operators", &self.operators)?, e.field("boundary", &self.boundary)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLProjection {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLProjection" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_projection") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("block", &self.block)?, e.field("input_use", &self.input_use)?, e.field("source_port", &self.source_port)?, e.field("input_port", &self.input_port)?, e.field("export", &self.export)?, e.field("semantic", &self.semantic)?, e.field("symbol", &self.symbol)?, e.field("expression", &self.expression)?, e.field("site", &self.site)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLOrigin {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLOrigin" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_origin") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("subject", &self.subject)?, e.field("role", &self.role)?, e.field("provenance", &self.provenance)?, e.field("owner", &self.owner)?, e.field("cause", &self.cause)?, e.field("evidence", &self.evidence)?, e.field("antecedents", &self.antecedents)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLSourceRealizationDemand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLSourceRealizationDemand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_source_realization_demand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("subject", &self.subject)?, e.field("source", &self.source)?, e.field("origin", &self.origin)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLExportRepresentationDemand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLExportRepresentationDemand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_export_representation_demand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("subject", &self.subject)?, e.field("field", &self.field)?, e.field("logical_type", &self.logical_type)?, e.field("nullability", &self.nullability)?, e.field("origin", &self.origin)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLBindings {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLBindings" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_bindings") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("scope", &self.scope)?, e.field("definitions", &self.definitions)?, e.field("sources", &self.sources)?, e.field("input_uses", &self.input_uses)?, e.field("source_ports", &self.source_ports)?, e.field("input_ports", &self.input_ports)?, e.field("all_exports", &self.all_exports)?, e.field("boundaries", &self.boundaries)?, e.field("expression_block_uses", &self.expression_block_uses)?, e.field("symbols", &self.symbols)?, e.field("origins", &self.origins)?, e.field("demands", &self.demands)?]) }
}
impl Portable for crate::_project::project_sql_plan::ProjectSQLPlan {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLPlan" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; super::kind_project_sql_plan(self, e) }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { Ok(match kind { "project_sql_plan" => vec![e.field("literal_policy", &self.literal_policy)?, e.field("literal_sites", &self.literal_sites)?, e.field("literal_slots", &self.literal_slots)?, e.field("bind_uses", &self.bind_uses)?, e.field("fixed_envelope", &self.fixed_envelope)?, e.field("scope", &self.scope)?, e.field("bindings", &self.bindings)?, e.field("sources", &self.sources)?, e.field("blocks", &self.blocks)?, e.field("input_uses", &self.input_uses)?, e.field("source_ports", &self.source_ports)?, e.field("input_ports", &self.input_ports)?, e.field("all_exports", &self.all_exports)?, e.field("exports", &self.exports)?, e.field("projections", &self.projections)?, e.field("boundaries", &self.boundaries)?, e.field("expression_block_uses", &self.expression_block_uses)?, e.field("symbols", &self.symbols)?, e.field("origins", &self.origins)?, e.field("demands", &self.demands)?, e.field("expression_sites", &self.expression_sites)?, e.field("expressions", &self.expressions)?, e.field("operands", &self.operands)?, e.field("stage_ports", &self.stage_ports)?, e.field("let_values", &self.let_values)?, e.field("filters", &self.filters)?, e.field("joins", &self.joins)?, e.field("join_inputs", &self.join_inputs)?, e.field("join_ports", &self.join_ports)?, e.field("relationship_matches", &self.relationship_matches)?, e.field("join_tails", &self.join_tails)?, e.field("single_matches", &self.single_matches)?, e.field("single_match_proofs", &self.single_match_proofs)?, e.field("aggregations", &self.aggregations)?, e.field("group_keys", &self.group_keys)?, e.field("aggregates", &self.aggregates)?, e.field("aggregate_projections", &self.aggregate_projections)?, e.field("aggregate_risks", &self.aggregate_risks)?, e.field("windows", &self.windows)?, e.field("window_uses", &self.window_uses)?, e.field("window_arguments", &self.window_arguments)?, e.field("window_policies", &self.window_policies)?, e.field("window_projections", &self.window_projections)?, e.field("result_boundaries", &self.result_boundaries)?, e.field("result_ports", &self.result_ports)?, e.field("distincts", &self.distincts)?, e.field("quotient_fields", &self.quotient_fields)?, e.field("orders", &self.orders)?, e.field("order_items", &self.order_items)?, e.field("order_expressions", &self.order_expressions)?, e.field("order_uses", &self.order_uses)?, e.field("hidden_order_requirements", &self.hidden_order_requirements)?, e.field("result_limits", &self.result_limits)?, e.field("result_exports", &self.result_exports)?, e.field("set_bodies", &self.set_bodies)?, e.field("set_operands", &self.set_operands)?, e.field("set_inputs", &self.set_inputs)?, e.field("set_columns", &self.set_columns)?], "project_sql_plan_with_scalar_any" => vec![e.field("literal_policy", &self.literal_policy)?, e.field("literal_sites", &self.literal_sites)?, e.field("literal_slots", &self.literal_slots)?, e.field("bind_uses", &self.bind_uses)?, e.field("fixed_envelope", &self.fixed_envelope)?, e.field("scope", &self.scope)?, e.field("bindings", &self.bindings)?, e.field("sources", &self.sources)?, e.field("blocks", &self.blocks)?, e.field("input_uses", &self.input_uses)?, e.field("source_ports", &self.source_ports)?, e.field("input_ports", &self.input_ports)?, e.field("all_exports", &self.all_exports)?, e.field("exports", &self.exports)?, e.field("projections", &self.projections)?, e.field("boundaries", &self.boundaries)?, e.field("expression_block_uses", &self.expression_block_uses)?, e.field("symbols", &self.symbols)?, e.field("origins", &self.origins)?, e.field("demands", &self.demands)?, e.field("expression_sites", &self.expression_sites)?, e.field("expressions", &self.expressions)?, e.field("operands", &self.operands)?, e.field("stage_ports", &self.stage_ports)?, e.field("let_values", &self.let_values)?, e.field("filters", &self.filters)?, e.field("joins", &self.joins)?, e.field("join_inputs", &self.join_inputs)?, e.field("join_ports", &self.join_ports)?, e.field("relationship_matches", &self.relationship_matches)?, e.field("join_tails", &self.join_tails)?, e.field("single_matches", &self.single_matches)?, e.field("single_match_proofs", &self.single_match_proofs)?, e.field("aggregations", &self.aggregations)?, e.field("group_keys", &self.group_keys)?, e.field("aggregates", &self.aggregates)?, e.field("aggregate_projections", &self.aggregate_projections)?, e.field("aggregate_risks", &self.aggregate_risks)?, e.field("windows", &self.windows)?, e.field("window_uses", &self.window_uses)?, e.field("window_arguments", &self.window_arguments)?, e.field("window_policies", &self.window_policies)?, e.field("window_projections", &self.window_projections)?, e.field("result_boundaries", &self.result_boundaries)?, e.field("result_ports", &self.result_ports)?, e.field("distincts", &self.distincts)?, e.field("quotient_fields", &self.quotient_fields)?, e.field("orders", &self.orders)?, e.field("order_items", &self.order_items)?, e.field("order_expressions", &self.order_expressions)?, e.field("order_uses", &self.order_uses)?, e.field("hidden_order_requirements", &self.hidden_order_requirements)?, e.field("result_limits", &self.result_limits)?, e.field("result_exports", &self.result_exports)?, e.field("set_bodies", &self.set_bodies)?, e.field("set_operands", &self.set_operands)?, e.field("set_inputs", &self.set_inputs)?, e.field("set_columns", &self.set_columns)?, e.field("existence_generators", &(self.existence_generators()))?, e.field("scalar_existence_generators", &(self.scalar_existence_generators()))?], "project_sql_plan_with_any" => vec![e.field("literal_policy", &self.literal_policy)?, e.field("literal_sites", &self.literal_sites)?, e.field("literal_slots", &self.literal_slots)?, e.field("bind_uses", &self.bind_uses)?, e.field("fixed_envelope", &self.fixed_envelope)?, e.field("scope", &self.scope)?, e.field("bindings", &self.bindings)?, e.field("sources", &self.sources)?, e.field("blocks", &self.blocks)?, e.field("input_uses", &self.input_uses)?, e.field("source_ports", &self.source_ports)?, e.field("input_ports", &self.input_ports)?, e.field("all_exports", &self.all_exports)?, e.field("exports", &self.exports)?, e.field("projections", &self.projections)?, e.field("boundaries", &self.boundaries)?, e.field("expression_block_uses", &self.expression_block_uses)?, e.field("symbols", &self.symbols)?, e.field("origins", &self.origins)?, e.field("demands", &self.demands)?, e.field("expression_sites", &self.expression_sites)?, e.field("expressions", &self.expressions)?, e.field("operands", &self.operands)?, e.field("stage_ports", &self.stage_ports)?, e.field("let_values", &self.let_values)?, e.field("filters", &self.filters)?, e.field("joins", &self.joins)?, e.field("join_inputs", &self.join_inputs)?, e.field("join_ports", &self.join_ports)?, e.field("relationship_matches", &self.relationship_matches)?, e.field("join_tails", &self.join_tails)?, e.field("single_matches", &self.single_matches)?, e.field("single_match_proofs", &self.single_match_proofs)?, e.field("aggregations", &self.aggregations)?, e.field("group_keys", &self.group_keys)?, e.field("aggregates", &self.aggregates)?, e.field("aggregate_projections", &self.aggregate_projections)?, e.field("aggregate_risks", &self.aggregate_risks)?, e.field("windows", &self.windows)?, e.field("window_uses", &self.window_uses)?, e.field("window_arguments", &self.window_arguments)?, e.field("window_policies", &self.window_policies)?, e.field("window_projections", &self.window_projections)?, e.field("result_boundaries", &self.result_boundaries)?, e.field("result_ports", &self.result_ports)?, e.field("distincts", &self.distincts)?, e.field("quotient_fields", &self.quotient_fields)?, e.field("orders", &self.orders)?, e.field("order_items", &self.order_items)?, e.field("order_expressions", &self.order_expressions)?, e.field("order_uses", &self.order_uses)?, e.field("hidden_order_requirements", &self.hidden_order_requirements)?, e.field("result_limits", &self.result_limits)?, e.field("result_exports", &self.result_exports)?, e.field("set_bodies", &self.set_bodies)?, e.field("set_operands", &self.set_operands)?, e.field("set_inputs", &self.set_inputs)?, e.field("set_columns", &self.set_columns)?, e.field("existence_generators", &(self.existence_generators()))?], _ => return Err(super::unsupported()) }) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLExpressionSite {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLExpressionSite" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_expression_site") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("owner", &self.owner)?, e.field("block", &self.block)?, e.field("role", &self.role)?, e.field("ordinal", &self.ordinal)?, e.field("occurrence", &self.occurrence)?, e.field("input_schema", &self.input_schema)?, e.field("let_scope", &self.let_scope)?, e.field("let_prefix", &self.let_prefix)?, e.field("evidence", &self.evidence)?, e.field("references", &self.references)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLJoinedSite {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLJoinedSite" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_joined_site") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("owner", &self.owner)?, e.field("block", &self.block)?, e.field("role", &self.role)?, e.field("ordinal", &self.ordinal)?, e.field("occurrence", &self.occurrence)?, e.field("namespace", &self.namespace)?, e.field("evidence", &self.evidence)?, e.field("references", &self.references)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLMatchSite {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLMatchSite" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_match_site") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("owner", &self.owner)?, e.field("block", &self.block)?, e.field("role", &self.role)?, e.field("ordinal", &self.ordinal)?, e.field("occurrence", &self.occurrence)?, e.field("evidence", &self.evidence)?, e.field("references", &self.references)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLLiteral {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLLiteral" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_literal") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLBoundLiteral {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLBoundLiteral" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_bound_literal") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("use", &self.r#use)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLReference {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("reference", &self.reference)?, e.field("port", &self.port)?, e.field("symbol", &self.symbol)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLJoinedReference {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLJoinedReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_joined_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("reference", &self.reference)?, e.field("port", &self.port)?, e.field("symbol", &self.symbol)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLMatchReference {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLMatchReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_match_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("reference", &self.reference)?, e.field("port", &self.port)?, e.field("symbol", &self.symbol)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLUnary {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLUnary" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_unary") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("operand", &self.operand)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLBinary {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLBinary" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_binary") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("left", &self.left)?, e.field("right", &self.right)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLComparison {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLComparison" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_comparison") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("left", &self.left)?, e.field("right", &self.right)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLIsNull {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLIsNull" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_is_null") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("value", &self.value)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLBetween {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLBetween" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_between") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("value", &self.value)?, e.field("lower", &self.lower)?, e.field("upper", &self.upper)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLConditional {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLConditional" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_conditional") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("when_true", &self.when_true)?, e.field("condition", &self.condition)?, e.field("when_false", &self.when_false)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLMembership {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLMembership" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_membership") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("value", &self.value)?, e.field("options", &self.options)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLRelationExists {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLRelationExists" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_relation_exists") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("use", &self.r#use)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLRelationScalar {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLRelationScalar" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_relation_scalar") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("use", &self.r#use)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLRelationMembership {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLRelationMembership" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_relation_membership") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("value", &self.value)?, e.field("use", &self.r#use)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLCast {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLCast" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_cast") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("value", &self.value)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLScalarCall {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLScalarCall" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_scalar_call") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("expression", &self.expression)?, e.field("callee_symbol", &self.callee_symbol)?, e.field("arguments", &self.arguments)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLExpressionOperand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLExpressionOperand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_expression_operand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("parent", &self.parent)?, e.field("position", &self.position)?, e.field("child", &self.child)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLStagePort {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLStagePort" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_stage_port") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("block", &self.block)?, e.field("kind", &self.kind)?, e.field("key", &self.key)?, e.field("source", &self.source)?, e.field("type_evidence", &self.type_evidence)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLLetValue {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLLetValue" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_let_value") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("expression", &self.expression)?, e.field("port", &self.port)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLFilter {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLFilter" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_filter") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("predicate", &self.predicate)?, e.field("retention_effects", &self.retention_effects)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLExpressionDemand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLExpressionDemand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_expression_demand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("subject", &self.subject)?, e.field("site", &self.site)?, e.field("expression", &self.expression)?, e.field("value_type", &self.value_type)?, e.field("operand_types", &self.operand_types)?, e.field("origin", &self.origin)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLStageValueDemand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLStageValueDemand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_stage_value_demand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("subject", &self.subject)?, e.field("block", &self.block)?, e.field("type_evidence", &self.type_evidence)?, e.field("origin", &self.origin)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLFilterDemand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLFilterDemand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_filter_demand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("subject", &self.subject)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("retention_effects", &self.retention_effects)?, e.field("origin", &self.origin)?]) }
}
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLScopeDemand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLScopeDemand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_scope_demand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("subject", &self.subject)?, e.field("predecessor", &self.predecessor)?, e.field("inputs", &self.inputs)?, e.field("exports", &self.exports)?, e.field("origin", &self.origin)?]) }
}
impl Portable for crate::_project::project_sql_plan_literals::ProjectSQLLiteralPosition {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_literals::ProjectSQLLiteralPosition" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_literal_position") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("definition", &self.definition)?, e.field("owner", &self.owner)?, e.field("context", &self.context)?, e.field("context_ref", &self.context_ref)?, e.field("role", &self.role)?, e.field("literal", &self.literal)?, e.field("ancestry", &self.ancestry)?, e.field("value_type", &self.value_type)?, e.field("evidence", &self.evidence)?, e.field("expression", &self.expression)?]) }
}
impl Portable for crate::_project::project_sql_plan_literals::ProjectSQLLiteralSite {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_literals::ProjectSQLLiteralSite" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_literal_site") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("position", &self.position)?, e.field("span", &self.span)?, e.field("disposition", &self.disposition)?, e.field("reason", &self.reason)?]) }
}
impl Portable for crate::_project::project_sql_plan_literals::ProjectSQLLiteralSlot {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_literals::ProjectSQLLiteralSlot" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_literal_slot") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("value_type", &self.value_type)?, e.field("tag", &self.tag)?]) }
}
impl Portable for crate::_project::project_sql_plan_literals::ProjectSQLFixedLiteralValue {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_literals::ProjectSQLFixedLiteralValue" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_fixed_literal_value") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("slot", &self.slot)?, e.field("tag", &self.tag)?, e.field("value", &self.value)?]) }
}
impl Portable for crate::_project::project_sql_plan_literals::ProjectSQLBindUse {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_literals::ProjectSQLBindUse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_bind_use") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("slot", &self.slot)?, e.field("expression", &self.expression)?]) }
}
impl Portable for crate::_project::project_sql_plan_literals::ProjectSQLFixedEnvelope {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_literals::ProjectSQLFixedEnvelope" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_fixed_envelope") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("scope", &self.scope)?, e.field("policy", &self.policy)?, e.field("slots", &self.slots)?, e.field("values", &self.values)?]) }
}
impl Portable for crate::_project::project_sql_plan_literals::ProjectSQLLiteralDemand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_literals::ProjectSQLLiteralDemand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_literal_demand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("subject", &self.subject)?, e.field("use", &self.r#use)?, e.field("value", &self.value)?, e.field("contexts", &self.contexts)?, e.field("requirements", &self.requirements)?, e.field("origin", &self.origin)?]) }
}
impl Portable for crate::_project::project_sql_plan_results::ProjectSQLResultBoundary {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_results::ProjectSQLResultBoundary" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_result_boundary") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("definition", &self.definition)?, e.field("position", &self.position)?, e.field("kind", &self.kind)?, e.field("predecessor", &self.predecessor)?, e.field("operator", &self.operator)?, e.field("inputs", &self.inputs)?, e.field("outputs", &self.outputs)?, e.field("properties", &self.properties)?]) }
}
impl Portable for crate::_project::project_sql_plan_results::ProjectSQLResultPort {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_results::ProjectSQLResultPort" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_result_port") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("definition", &self.definition)?, e.field("boundary", &self.boundary)?, e.field("role", &self.role)?, e.field("position", &self.position)?, e.field("source", &self.source)?, e.field("canonical", &self.canonical)?, e.field("key", &self.key)?, e.field("type_evidence", &self.type_evidence)?]) }
}
impl Portable for crate::_project::project_sql_plan_results::ProjectSQLDistinct {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_results::ProjectSQLDistinct" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_distinct") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("boundary", &self.boundary)?, e.field("source", &self.source)?, e.field("comparison", &self.comparison)?, e.field("fields", &self.fields)?, e.field("uniqueness", &self.uniqueness)?, e.field("input_domain", &self.input_domain)?, e.field("origin", &self.origin)?, e.field("global_input", &self.global_input)?]) }
}
impl Portable for crate::_project::project_sql_plan_results::ProjectSQLQuotientField {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_results::ProjectSQLQuotientField" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_quotient_field") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("distinct", &self.distinct)?, e.field("position", &self.position)?, e.field("canonical", &self.canonical)?, e.field("input", &self.input)?, e.field("output", &self.output)?, e.field("equivalence", &self.equivalence)?]) }
}
impl Portable for crate::_project::project_sql_plan_results::ProjectSQLOrder {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_results::ProjectSQLOrder" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_order") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("boundary", &self.boundary)?, e.field("source", &self.source)?, e.field("items", &self.items)?]) }
}
impl Portable for crate::_project::project_sql_plan_results::ProjectSQLOrderItem {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_results::ProjectSQLOrderItem" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_order_item") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("ordering", &self.ordering)?, e.field("position", &self.position)?, e.field("source", &self.source)?, e.field("uses", &self.uses)?, e.field("expression", &self.expression)?, e.field("value", &self.value)?, e.field("determination", &self.determination)?]) }
}
impl Portable for crate::_project::project_sql_plan_results::ProjectSQLOrderExpression {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_results::ProjectSQLOrderExpression" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_order_expression") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("item", &self.item)?, e.field("position", &self.position)?, e.field("expression", &self.expression)?, e.field("value_type", &self.value_type)?, e.field("operands", &self.operands)?, e.field("use", &self.r#use)?]) }
}
impl Portable for crate::_project::project_sql_plan_results::ProjectSQLOrderUse {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_results::ProjectSQLOrderUse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_order_use") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("item", &self.item)?, e.field("position", &self.position)?, e.field("source", &self.source)?, e.field("scope", &self.scope)?, e.field("ports", &self.ports)?, e.field("requirement", &self.requirement)?]) }
}
impl Portable for crate::_project::project_sql_plan_results::ProjectSQLHiddenOrderRequirement {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_results::ProjectSQLHiddenOrderRequirement" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_hidden_order_requirement") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("item", &self.item)?, e.field("scope", &self.scope)?, e.field("source", &self.source)?, e.field("proof", &self.proof)?, e.field("properties", &self.properties)?, e.field("determinants", &self.determinants)?, e.field("requested", &self.requested)?, e.field("input_images", &self.input_images)?, e.field("value_type", &self.value_type)?]) }
}
impl Portable for crate::_project::project_sql_plan_results::ProjectSQLResultLimit {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_results::ProjectSQLResultLimit" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_result_limit") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("boundary", &self.boundary)?, e.field("source", &self.source)?, e.field("clause", &self.clause)?, e.field("literal", &self.operand)?, e.field("value", &self.value)?, e.field("row_count_upper_bound", &self.row_count_upper_bound)?, e.field("maximum", &self.maximum)?]) }
}
impl Portable for crate::_project::project_sql_plan_results::ProjectSQLResultExport {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_results::ProjectSQLResultExport" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_result_export") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("definition", &self.definition)?, e.field("canonical", &self.canonical)?, e.field("port", &self.port)?]) }
}
impl Portable for crate::_project::project_sql_plan_results::ProjectSQLResultDemand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_results::ProjectSQLResultDemand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_result_demand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("subject", &self.subject)?, e.field("kind", &self.kind)?, e.field("witness", &self.witness)?, e.field("origin", &self.origin)?]) }
}
impl Portable for crate::_project::project_sql_plan_sets::ProjectSQLSetBody {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_sets::ProjectSQLSetBody" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_set_body") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("definition", &self.definition)?, e.field("source", &self.source)?, e.field("operation", &self.operation)?, e.field("kind", &self.kind)?, e.field("quantifier", &self.quantifier)?, e.field("multiplicity", &self.multiplicity)?, e.field("requires_equivalence", &self.requires_equivalence)?, e.field("full_row_unique", &self.full_row_unique)?, e.field("fold", &self.fold)?, e.field("operands", &self.operands)?, e.field("columns", &self.columns)?, e.field("outputs", &self.outputs)?, e.field("row_domain", &self.row_domain)?, e.field("properties", &self.properties)?, e.field("uniqueness", &self.uniqueness)?]) }
}
impl Portable for crate::_project::project_sql_plan_sets::ProjectSQLSetOperand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_sets::ProjectSQLSetOperand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_set_operand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("body", &self.body)?, e.field("position", &self.position)?, e.field("source", &self.source)?, e.field("use", &self.r#use)?, e.field("producer", &self.producer)?, e.field("fields", &self.fields)?]) }
}
impl Portable for crate::_project::project_sql_plan_sets::ProjectSQLSetInput {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_sets::ProjectSQLSetInput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_set_input") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("operand", &self.operand)?, e.field("position", &self.position)?, e.field("binding", &self.binding)?, e.field("terminal", &self.terminal)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for crate::_project::project_sql_plan_sets::ProjectSQLSetColumn {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_sets::ProjectSQLSetColumn" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_set_column") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("body", &self.body)?, e.field("position", &self.position)?, e.field("source", &self.source)?, e.field("semantic", &self.semantic)?, e.field("field", &self.field)?, e.field("inputs", &self.inputs)?, e.field("value_inputs", &self.value_inputs)?, e.field("output", &self.output)?]) }
}
impl Portable for crate::_project::project_sql_plan_sets::ProjectSQLSetDemand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_sets::ProjectSQLSetDemand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_set_demand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("subject", &self.subject)?, e.field("kind", &self.kind)?, e.field("witness", &self.witness)?, e.field("origin", &self.origin)?]) }
}
impl Portable for crate::_project::project_sql_plan_joins::ProjectSQLJoinInput {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_joins::ProjectSQLJoinInput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_join_input") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("join", &self.join)?, e.field("ordinal", &self.ordinal)?, e.field("source", &self.source)?, e.field("producer", &self.producer)?, e.field("predecessor", &self.predecessor)?, e.field("binding_use", &self.binding_use)?, e.field("ports", &self.ports)?]) }
}
impl Portable for crate::_project::project_sql_plan_joins::ProjectSQLJoinPort {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_joins::ProjectSQLJoinPort" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_join_port") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("block", &self.block)?, e.field("kind", &self.kind)?, e.field("position", &self.position)?, e.field("input", &self.input)?, e.field("source", &self.source)?, e.field("original", &self.original)?, e.field("field", &self.field)?, e.field("key", &self.key)?, e.field("nulling", &self.nulling)?]) }
}
impl Portable for crate::_project::project_sql_plan_joins::ProjectSQLRelationshipMatch {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_joins::ProjectSQLRelationshipMatch" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_relationship_match") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("join", &self.join)?, e.field("left", &self.left)?, e.field("right", &self.right)?, e.field("authored_operands", &self.authored_operands)?]) }
}
impl Portable for crate::_project::project_sql_plan_joins::ProjectSQLJoin {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_joins::ProjectSQLJoin" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_join") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("definition", &self.definition)?, e.field("position", &self.position)?, e.field("source", &self.source)?, e.field("kind", &self.kind)?, e.field("rows", &self.rows)?, e.field("inputs", &self.inputs)?, e.field("outputs", &self.outputs)?, e.field("equalities", &self.equalities)?, e.field("on", &self.on)?, e.field("site", &self.site)?, e.field("properties", &self.properties)?]) }
}
impl Portable for crate::_project::project_sql_plan_joins::ProjectSQLJoinTail {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_joins::ProjectSQLJoinTail" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_join_tail") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("definition", &self.definition)?, e.field("join", &self.join)?, e.field("source", &self.source)?, e.field("fields", &self.fields)?, e.field("ports", &self.ports)?]) }
}
impl Portable for crate::_project::project_sql_plan_joins::ProjectSQLSingleMatch {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_joins::ProjectSQLSingleMatch" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_single_match") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("source", &self.source)?, e.field("request", &self.request)?, e.field("assessment", &self.assessment)?, e.field("joins", &self.joins)?, e.field("input_pairs", &self.input_pairs)?, e.field("proofs", &self.proofs)?, e.field("diagnostic", &self.diagnostic)?, e.field("downstream_enforcement_required", &self.downstream_enforcement_required)?]) }
}
impl Portable for crate::_project::project_sql_plan_joins::ProjectSQLSingleMatchProof {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_joins::ProjectSQLSingleMatchProof" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_single_match_proof") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("obligation", &self.obligation)?, e.field("parent", &self.parent)?, e.field("source", &self.source)?, e.field("joins", &self.joins)?, e.field("producers", &self.producers)?, e.field("children", &self.children)?]) }
}
impl Portable for crate::_project::project_sql_plan_joins::ProjectSQLJoinDemand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_joins::ProjectSQLJoinDemand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_join_demand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("subject", &self.subject)?, e.field("kind", &self.kind)?, e.field("witness", &self.witness)?, e.field("origin", &self.origin)?]) }
}
impl Portable for crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_aggregation_authority") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source", &self.source)?, e.field("mode", &self.mode)?, e.field("context", &self.context)?, e.field("properties", &self.properties)?, e.field("keys", &self.keys)?, e.field("aggregates", &self.aggregates)?, e.field("key_references", &self.key_references)?, e.field("argument_references", &self.argument_references)?, e.field("output_keys", &self.output_keys)?, e.field("outputs", &self.outputs)?, e.field("risks", &self.risks)?, e.field("satisfying", &self.satisfying)?, e.field("satisfying_references", &self.satisfying_references)?]) }
}
impl Portable for crate::_project::project_sql_plan_aggregation::ProjectSQLAggregation {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_aggregation::ProjectSQLAggregation" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok(if self.sets.is_empty() { "project_sql_aggregation" } else { "project_sql_aggregation_of_sets" }) }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; let mut fields = vec![e.field("ref", &self.r#ref)?, e.field("block", &self.block)?, e.field("definition", &self.definition)?, e.field("authority", &self.authority)?, e.field("mode", &self.mode)?, e.field("keys", &self.keys)?, e.field("aggregates", &self.aggregates)?, e.field("inputs", &self.inputs)?, e.field("results", &self.results)?, e.field("empty_input", &self.empty_input)?]; if !self.sets.is_empty() { fields.push(e.field("sets", &self.sets)?); } Ok(fields) }
}
impl Portable for crate::_project::project_sql_plan_aggregation::ProjectSQLGroupKey {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_aggregation::ProjectSQLGroupKey" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_group_key") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("aggregation", &self.aggregation)?, e.field("position", &self.position)?, e.field("source", &self.source)?, e.field("reference", &self.reference)?, e.field("input", &self.input)?, e.field("result", &self.result)?]) }
}
impl Portable for crate::_project::project_sql_plan_aggregation::ProjectSQLAggregate {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_aggregation::ProjectSQLAggregate" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_aggregate") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("aggregation", &self.aggregation)?, e.field("position", &self.position)?, e.field("source", &self.source)?, e.field("arguments", &self.arguments)?, e.field("order_by", &self.order_by)?, e.field("result", &self.result)?, e.field("value_type", &self.value_type)?]) }
}
impl Portable for crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateSite {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateSite" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_aggregate_site") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("owner", &self.owner)?, e.field("block", &self.block)?, e.field("role", &self.role)?, e.field("ordinal", &self.ordinal)?, e.field("occurrence", &self.occurrence)?, e.field("expression", &self.expression)?, e.field("aggregation", &self.aggregation)?, e.field("authority", &self.authority)?, e.field("evidence", &self.evidence)?, e.field("references", &self.references)?]) }
}
impl Portable for crate::_project::project_sql_plan_aggregation::ProjectSQLResultReference {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_aggregation::ProjectSQLResultReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_result_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("expression", &self.expression)?, e.field("value_type", &self.value_type)?, e.field("reference", &self.reference)?, e.field("port", &self.port)?, e.field("symbol", &self.symbol)?]) }
}
impl Portable for crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateArgumentCall {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateArgumentCall" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_aggregate_argument_call") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("expression", &self.expression)?, e.field("value_type", &self.value_type)?, e.field("callee_symbol", &self.callee_symbol)?, e.field("arguments", &self.arguments)?]) }
}
impl Portable for crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateProjection {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateProjection" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_aggregate_projection") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("block", &self.block)?, e.field("aggregation", &self.aggregation)?, e.field("semantic", &self.semantic)?, e.field("source", &self.source)?, e.field("input", &self.input)?, e.field("export", &self.export)?]) }
}
impl Portable for crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateRisk {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateRisk" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_aggregate_risk") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("aggregation", &self.aggregation)?, e.field("source", &self.source)?]) }
}
impl Portable for crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateDemand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateDemand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_aggregate_demand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("kind", &self.kind)?, e.field("witness", &self.witness)?, e.field("subject", &self.subject)?, e.field("origin", &self.origin)?]) }
}
impl Portable for crate::_project::project_sql_plan_windows::ProjectSQLWindow {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_windows::ProjectSQLWindow" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_window") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("block", &self.block)?, e.field("definition", &self.definition)?, e.field("position", &self.position)?, e.field("source", &self.source)?, e.field("selected", &self.selected)?, e.field("authored", &self.authored)?, e.field("effective", &self.effective)?, e.field("function", &(super::WindowIdentity(&self.function, super::WindowOwner::Node(self.effective.raw()))))?, e.field("context", &self.context)?, e.field("inputs", &self.inputs)?, e.field("uses", &self.uses)?, e.field("arguments", &self.arguments)?, e.field("result", &self.result)?, e.field("value_type", &self.value_type)?, e.field("policy", &self.policy)?]) }
}
impl Portable for crate::_project::project_sql_plan_windows::ProjectSQLWindowUse {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_windows::ProjectSQLWindowUse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_window_use") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("window", &self.window)?, e.field("source", &self.source)?, e.field("role", &self.role)?, e.field("position", &self.position)?, e.field("role_position", &self.role_position)?, e.field("expression", &self.expression)?, e.field("input", &self.input)?, e.field("binding", &self.binding)?, e.field("value_type", &self.value_type)?]) }
}
impl Portable for crate::_project::project_sql_plan_windows::ProjectSQLWindowArgument {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_windows::ProjectSQLWindowArgument" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_window_argument") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("window", &self.window)?, e.field("position", &self.position)?, e.field("role", &self.role)?, e.field("expression", &self.expression)?, e.field("value_type", &self.value_type)?, e.field("use", &self.r#use)?]) }
}
impl Portable for crate::_project::project_sql_plan_windows::ProjectSQLWindowPolicy {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_windows::ProjectSQLWindowPolicy" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_window_policy") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("window", &self.window)?, e.field("specification", &self.specification)?, e.field("partitions", &self.partitions)?, e.field("orders", &self.orders)?, e.field("modifiers", &self.modifiers)?, e.field("named_use", &self.named_use)?, e.field("namespace", &self.namespace)?, e.field("ranking", &self.ranking)?, e.field("distribution", &self.distribution)?, e.field("bucket_count", &self.bucket_count)?, e.field("navigation", &self.navigation)?, e.field("frame_value", &self.frame_value)?, e.field("ir_operator", &self.ir_operator)?, e.field("ir_policy", &self.ir_policy)?, e.field("ir_effect", &self.ir_effect)?]) }
}
impl Portable for crate::_project::project_sql_plan_windows::ProjectSQLQualifySite {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_windows::ProjectSQLQualifySite" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_qualify_site") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("owner", &self.owner)?, e.field("block", &self.block)?, e.field("role", &self.role)?, e.field("ordinal", &self.ordinal)?, e.field("occurrence", &self.occurrence)?, e.field("evidence", &self.evidence)?, e.field("aggregate", &self.aggregate)?, e.field("references", &self.references)?]) }
}
impl Portable for crate::_project::project_sql_plan_windows::ProjectSQLWindowReference {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_windows::ProjectSQLWindowReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_window_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("site", &self.site)?, e.field("expression", &self.expression)?, e.field("value_type", &self.value_type)?, e.field("reference", &self.reference)?, e.field("port", &self.port)?, e.field("symbol", &self.symbol)?]) }
}
impl Portable for crate::_project::project_sql_plan_windows::ProjectSQLWindowProjection {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_windows::ProjectSQLWindowProjection" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_window_projection") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("window", &self.window)?, e.field("block", &self.block)?, e.field("semantic", &self.semantic)?, e.field("source", &self.source)?, e.field("input", &self.input)?, e.field("export", &self.export)?]) }
}
impl Portable for crate::_project::project_sql_plan_windows::ProjectSQLWindowDemand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_windows::ProjectSQLWindowDemand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_window_demand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("subject", &self.subject)?, e.field("kind", &self.kind)?, e.field("witness", &self.witness)?, e.field("origin", &self.origin)?]) }
}
impl Portable for crate::_project::project_sql_plan_requirements::ProjectSQLDemandScope {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_requirements::ProjectSQLDemandScope" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_demand_scope") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("definition", &self.definition)?, e.field("stages", &self.stages)?, e.field("input_uses", &self.input_uses)?]) }
}
impl Portable for crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_demand_entry") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("ref", &self.r#ref)?, e.field("demand", &self.demand)?, e.field("family", &self.family)?, e.field("subkind", &self.subkind)?, e.field("subject", &self.subject)?, e.field("scope", &self.scope)?, e.field("origin", &self.origin)?]) }
}
impl Portable for crate::_project::project_sql_plan_requirements::ProjectSQLDemandLink {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_requirements::ProjectSQLDemandLink" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_demand_link") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("kind", &self.kind)?, e.field("source", &self.source)?, e.field("target", &self.target)?]) }
}
impl Portable for crate::_project::project_sql_plan_requirements::ProjectSQLSingleMatchReport {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_requirements::ProjectSQLSingleMatchReport" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_single_match_report") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("original", &self.original)?, e.field("entry", &self.entry)?, e.field("proof_entries", &self.proof_entries)?, e.field("state", &self.state)?, e.field("enforcement_required", &self.enforcement_required)?, e.field("diagnostic", &self.diagnostic)?]) }
}
impl Portable for crate::_project::project_sql_plan_requirements::ProjectSQLHiddenOrderReport {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_requirements::ProjectSQLHiddenOrderReport" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_hidden_order_report") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("original", &self.original)?, e.field("entry", &self.entry)?, e.field("posture", &self.posture)?]) }
}
impl Portable for crate::_project::project_sql_plan_requirements::ProjectSQLAggregateEvidenceReport {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_requirements::ProjectSQLAggregateEvidenceReport" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_aggregate_evidence_report") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("original", &self.original)?, e.field("entry", &self.entry)?, e.field("kind", &self.kind)?]) }
}
impl Portable for crate::_project::project_sql_plan_requirements::ProjectSQLDemandFamilyReport {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_requirements::ProjectSQLDemandFamilyReport" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_demand_family_report") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("family", &self.family)?, e.field("entries", &self.entries)?]) }
}
impl Portable for crate::_project::project_sql_plan_requirements::ProjectSQLRequirementSummary {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_requirements::ProjectSQLRequirementSummary" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_requirement_summary") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("demand_count", &self.demand_count)?, super::summary_families(self, e)?, e.field("original_proved", &self.original_proved)?, e.field("enforcement_required", &self.enforcement_required)?, e.field("pending_realizations", &self.pending_realizations)?, e.field("aggregate_evidence", &self.aggregate_evidence)?, e.field("target", &self.target)?]) }
}
impl Portable for crate::_project::project_sql_plan_requirements::ProjectSQLRequirementReport {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_requirements::ProjectSQLRequirementReport" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_requirement_report") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("plan", &self.plan)?, e.field("selected_owner", &self.selected_owner)?, e.field("literal_policy", &self.literal_policy)?, e.field("envelope", &self.envelope)?, e.field("diagnostics", &self.diagnostics)?, e.field("input_uses", &self.input_uses)?, e.field("entries", &self.entries)?, e.field("links", &self.links)?, e.field("single_matches", &self.single_matches)?, e.field("hidden_realizations", &self.hidden_realizations)?, e.field("aggregate_evidence", &self.aggregate_evidence)?, e.field("summary", &self.summary)?]) }
}
impl Portable for crate::_project::project_sql_plan_source_maps::ProjectSQLSourcePosition {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_source_maps::ProjectSQLSourcePosition" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_source_position") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("original", &(super::PositionOriginal(self)))?, e.field("path", &self.path)?, e.field("line", &self.line)?, e.field("column", &self.column)?, e.field("end_line", &self.end_line)?, e.field("end_column", &self.end_column)?, e.field("availability", &self.availability)?]) }
}
impl Portable for crate::_project::project_sql_plan_source_maps::ProjectSQLMappedSource {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_source_maps::ProjectSQLMappedSource" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_mapped_source") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("module", &self.module)?]) }
}
impl Portable for crate::_project::project_sql_plan_source_maps::ProjectSQLSourceSite {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_source_maps::ProjectSQLSourceSite" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_source_site") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("source", &self.source)?, e.field("occurrence", &self.occurrence)?, e.field("container", &self.container)?, e.field("declaration", &self.declaration)?, e.field("location", &self.location)?]) }
}
impl Portable for crate::_project::project_sql_plan_source_maps::ProjectSQLSourceMapEntry {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_source_maps::ProjectSQLSourceMapEntry" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_source_map_entry") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("original", &self.original)?, e.field("nature", &self.nature)?, e.field("generated_reason", &self.generated_reason)?, e.field("consuming_definition", &self.consuming_definition)?]) }
}
impl Portable for crate::_project::project_sql_plan_source_maps::ProjectSQLSourceAssociation {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_source_maps::ProjectSQLSourceAssociation" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_source_association") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("entry", &self.entry)?, e.field("site", &self.site)?, e.field("kind", &self.kind)?, e.field("observed", &self.observed)?, e.field("evidence", &self.evidence)?, e.field("path", &self.path)?, e.field("hop", &self.hop)?]) }
}
impl Portable for crate::_project::project_sql_plan_source_maps::ProjectSQLLegacySourcePosition {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_source_maps::ProjectSQLLegacySourcePosition" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_legacy_source_position") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("entry", &self.entry)?, e.field("field", &self.field)?, e.field("location", &self.location)?]) }
}
impl Portable for crate::_project::project_sql_plan_source_maps::ProjectSQLMappedSubject {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_source_maps::ProjectSQLMappedSubject" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_mapped_subject") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("origins", &self.origins)?]) }
}
impl Portable for crate::_project::project_sql_plan_source_maps::ProjectSQLSourceLink {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_source_maps::ProjectSQLSourceLink" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_source_link") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("ordinal", &self.ordinal)?, e.field("origin", &self.origin)?, e.field("kind", &self.kind)?, e.field("target", &self.target)?]) }
}
impl Portable for crate::_project::project_sql_plan_source_maps::ProjectSQLSourceMap {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_source_maps::ProjectSQLSourceMap" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_source_map") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("plan", &self.plan)?, e.field("literal_policy", &self.literal_policy)?, e.field("envelope", &self.envelope)?, e.field("diagnostics", &self.diagnostics)?, e.field("sources", &self.sources)?, e.field("sites", &self.sites)?, e.field("entries", &self.entries)?, e.field("subjects", &self.subjects)?, e.field("associations", &self.associations)?, e.field("legacy_positions", &self.legacy_positions)?, e.field("links", &self.links)?]) }
}
impl Portable for pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_declaration_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("module_position", &self.module_position)?, e.field("declaration_position", &self.declaration_position)?, e.field("let_position", &self.let_position)?, e.field("definition", &self.definition)?]) }
}
impl Portable for pietto_ast::ast_nodes::Span {
    fn type_key(&self) -> &'static str { "pietto_ast::ast_nodes::Span" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("span") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("path", &self.path)?, e.field("line", &self.line)?, e.field("column", &self.column)?, e.field("end_line", &self.end_line)?, e.field("end_column", &self.end_column)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRReusedEffectiveOutput {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRReusedEffectiveOutput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_reused_effective_output") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &(&self.semantic_entry.owner))?, e.field("semantic_entry", &self.semantic_entry)?, e.field("operators", &(&self.semantic_entry.fragment.logical_stage.operators))?]) }
}
impl Portable for pietto_project_core::_project::project_completion::ProjectExistingEffectiveOutput {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_completion::ProjectExistingEffectiveOutput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_existing_effective_output") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?]) }
}
impl Portable for pietto_project_core::_project::module_carrier::ProjectLogicalModule {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_carrier::ProjectLogicalModule" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_logical_module") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("compilation_mode", &self.compilation_mode)?, e.field("path", &self.path)?, e.field("position", &self.position)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRExpressionBlockUse {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRExpressionBlockUse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_expression_block_use") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("use", &self.r#use)?, e.field("consumer", &self.consumer)?, e.field("producer", &self.producer)?, e.field("output", &self.output)?, e.field("column", &self.column)?]) }
}
impl Portable for pietto_project_core::_project::project_completion::ProjectExpressionBlockUse {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_completion::ProjectExpressionBlockUse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_expression_block_use") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("consumer", &self.consumer)?, e.field("target", &self.target)?, e.field("ordinal", &self.ordinal)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_project_core::_project::module_relation_resolution::ProjectResolvedExpressionBlockRead {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_relation_resolution::ProjectResolvedExpressionBlockRead" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_resolved_expression_block_read") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("read", &self.read)?, e.field("target_symbol", &self.target_symbol)?]) }
}
impl Portable for pietto_project_core::_project::module_relation_resolution::ProjectExpressionBlockRead {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_relation_resolution::ProjectExpressionBlockRead" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_expression_block_read") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("expression", &self.expression)?, e.field("position", &self.position)?, e.field("container_ordinal", &self.container_ordinal)?, e.field("ordinal", &self.ordinal)?]) }
}
impl Portable for pietto_ir::ir::model::SymbolId {
    fn type_key(&self) -> &'static str { "pietto_ir::ir::model::SymbolId" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("ir_symbol_id") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("namespace", &self.namespace)?, e.field("name", &self.name)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_composition::ProjectIRCrossRelationEdge {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_composition::ProjectIRCrossRelationEdge" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_cross_relation_edge") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("producer", &self.producer)?, e.field("consumer", &self.consumer)?, e.field("input_slot", &self.input_slot)?, e.field("use", &self.r#use)?]) }
}
impl Portable for pietto_project_core::_project::project_completion::ProjectCompletionDependency {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_completion::ProjectCompletionDependency" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_completion_dependency") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("consumer", &self.consumer)?, e.field("target", &self.target)?, e.field("dependency_ordinal", &self.dependency_ordinal)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_project_core::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_resolved_module_relation_symbol") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("local_name", &self.local_name)?, e.field("target_occurrence", &self.target_occurrence)?, e.field("local_occurrence", &self.local_occurrence)?, e.field("imported_binding", &self.imported_binding)?]) }
}
impl Portable for pietto_project_core::_project::module_attribution::ProjectModuleOriginPath {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_attribution::ProjectModuleOriginPath" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_origin_path") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("namespace", &self.namespace)?, e.field("declaration_kind", &self.declaration_kind)?, e.field("local_name", &self.local_name)?, e.field("target_occurrence", &self.target_occurrence)?, e.field("local_occurrence", &self.local_occurrence)?, e.field("import_occurrence", &self.import_occurrence)?, e.field("hops", &self.hops)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_output_field_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("field_position", &self.field_position)?, e.field("evidence", &self.evidence)?, e.field("effective_nullability", &self.effective_nullability)?]) }
}
impl Portable for pietto_project_core::_project::model::ProjectModuleRowFieldIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::model::ProjectModuleRowFieldIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_row_field_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("kind", &self.kind)?, e.field("field_position", &self.field_position)?, e.field("name", &self.name)?]) }
}
impl Portable for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_select_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("selected_output_ordinal", &self.selected_output_ordinal)?, e.field("item", &self.item)?, e.field("output_name", &self.output_name)?, e.field("field", &self.field)?, e.field("aggregate_result_fact", &self.aggregate_result_fact)?, e.field("references", &self.references)?]) }
}
impl Portable for pietto_project_core::_project::model::ProjectRowField {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::model::ProjectRowField" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_row_field") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("name", &self.name)?, e.field("resolved_type", &self.resolved_type)?, e.field("nullability", &self.nullability)?, e.field("field_def", &self.field_def)?, e.field("result_role", &self.result_role)?]) }
}
impl Portable for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectExpressionFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectExpressionFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_select_expression_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("selection", &self.selection)?]) }
}
impl Portable for pietto_semantic::semantic::model::ValueType {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::model::ValueType" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("value_type") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("resolved_type", &self.resolved_type)?, e.field("nullability", &self.nullability)?, e.field("kind", &self.kind)?]) }
}
impl Portable for pietto_project_core::_project::model::ProjectResolvedType {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::model::ProjectResolvedType" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_resolved_type") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("name", &self.name)?, e.field("kind", &self.kind)?, e.field("symbol", &self.symbol)?]) }
}
impl Portable for pietto_project_core::_project::model::ProjectRowSchema {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::model::ProjectRowSchema" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_row_schema") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("fields", &self.fields)?, e.field("is_unknown", &self.is_unknown)?]) }
}
impl Portable for pietto_project_core::_project::let_scope_facts::ProjectRelationLetScopeFacts {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::let_scope_facts::ProjectRelationLetScopeFacts" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; super::kind_project_relation_let_scope_facts(self, e) }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { Ok(match kind { "project_relation_let_scope_facts" => vec![e.field("status", &self.status)?, e.field("reason", &self.reason)?, e.field("clause", &self.clause)?, e.field("bindings", &self.bindings)?, e.field("definition", &self.definition)?], "project_any_let_scope_facts" => vec![e.field("status", &self.status)?, e.field("reason", &self.reason)?, e.field("clause", &self.clause)?, e.field("bindings", &self.bindings)?, e.field("definition", &self.definition)?, e.field("existence_values", &self.existence_values)?], _ => return Err(super::unsupported()) }) }
}
/// The ORDER BY item that a reference of an order value stands in. Such a reference keeps its own
/// record, which states the item.
fn order_reference_item(ast: &pietto_ast::ast_nodes::Ast, fact: &pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact) -> Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>> {
    use pietto_project_core::py::TableDefOrQueryDef as D;
    let clause = match crate::_project::project_sql_plan_windows::relation_definition(&fact.owner.definition)? { D::TableDef(id) => ast.get(id).order_by_clause, D::QueryDef(id) => ast.get(id).order_by_clause }?;
    ast.get(clause).items.get(usize::try_from(fact.container_ordinal).ok()?).copied()
}
impl Portable for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok(if matches!(self.role, pietto_project_core::py::Role::ProjectModuleOrderReferenceRole(_)) { "project_module_order_reference_fact" } else { "project_module_expression_reference_fact" }) }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { Ok(match kind { "project_module_order_reference_fact" => { let item = order_reference_item(e.ast, self).ok_or_else(super::unsupported)?; vec![e.field("owner", &self.owner)?, e.field("item", &item)?, e.field("container_ordinal", &self.container_ordinal)?, e.field("dependency_ordinal", &self.dependency_ordinal)?, e.field("expression", &self.expression)?, e.field("local_name", &self.local_name)?, e.field("input_field", &self.input_field)?, e.field("let_candidates", &self.let_candidates)?, e.field("status", &self.status)?, e.field("role", &self.role)?] } _ => vec![e.field("owner", &self.owner)?, e.field("role", &self.role)?, e.field("container_ordinal", &self.container_ordinal)?, e.field("dependency_ordinal", &self.dependency_ordinal)?, e.field("expression", &self.expression)?, e.field("local_name", &self.local_name)?, e.field("input_field", &self.input_field)?, e.field("let_candidates", &self.let_candidates)?, e.field("selected_output_candidates", &self.selected_output_candidates)?, e.field("status", &self.status)?] }) }
}
impl Portable for pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_logical_operator_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("node", &self.node)?, e.field("kind", &self.kind)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_concrete_single_relation_fragment") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("subject", &self.subject)?]) }
}
impl Portable for pietto_project_core::_project::project_ir::ProjectIRInputSlotOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIRInputSlotOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_input_slot_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("input_ordinal", &self.input_ordinal)?]) }
}
impl Portable for pietto_project_core::_project::project_ir::ProjectIRUseOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIRUseOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_use_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("role", &self.role)?, e.field("source_order", &self.source_order)?, e.field("anchor", &self.anchor)?]) }
}
impl Portable for pietto_project_core::_project::module_relation_resolution::ProjectResolvedModuleRelationReference {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_relation_resolution::ProjectResolvedModuleRelationReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_resolved_module_relation_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("reference", &self.reference)?, e.field("target_symbol", &self.target_symbol)?]) }
}
impl Portable for pietto_project_core::_project::model::ProjectDeclarationOccurrenceIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::model::ProjectDeclarationOccurrenceIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_declaration_occurrence_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("module_position", &self.module_position)?, e.field("declaration_position", &self.declaration_position)?, e.field("let_position", &self.let_position)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_relation_row_output") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("occurrence", &self.occurrence)?]) }
}
impl Portable for pietto_semantic::semantic::model::ResolvedType {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::model::ResolvedType" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("resolved_type") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("name", &self.name)?, e.field("kind", &self.kind)?, e.field("definition", &self.definition)?]) }
}
impl Portable for pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_plan_node_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("ref", &self.r#ref)?, e.field("anchor", &self.anchor)?]) }
}
impl Portable for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_relation_semantic_facts") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?]) }
}
impl Portable for pietto_project_core::_project::project_ir::ProjectIRConcreteRelationSubject {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIRConcreteRelationSubject" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_concrete_relation_subject") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("anchor", &self.anchor)?]) }
}
impl Portable for pietto_project_core::_project::project_ir::ProjectIRResolvedRelationAnchor {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIRResolvedRelationAnchor" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_resolved_relation_anchor") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("dependency", &self.dependency)?, e.field("reference", &self.reference)?, e.field("target", &self.target)?]) }
}
impl Portable for pietto_project_core::_project::module_relation_resolution::ProjectModuleRelationReference {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_relation_resolution::ProjectModuleRelationReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_relation_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("from_clause", &self.from_clause)?]) }
}
impl Portable for pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_output_value_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("anchor", &self.anchor)?]) }
}
impl Portable for pietto_project_core::_project::project_ir::ProjectIRRelationAnchor {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIRRelationAnchor" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_relation_anchor") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?]) }
}
impl Portable for pietto_project_core::_project::module_attribution::ProjectModuleDependencyFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_attribution::ProjectModuleDependencyFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_dependency_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("reference", &self.reference)?, e.field("target_declaration", &self.target_declaration)?, e.field("target_row_field", &self.target_row_field)?, e.field("origin_path", &self.origin_path)?]) }
}
impl Portable for pietto_project_core::_project::module_attribution::ProjectModuleReferenceOccurrenceIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_attribution::ProjectModuleReferenceOccurrenceIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_reference_occurrence_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("role", &self.role)?, e.field("member_position", &self.member_position)?]) }
}
impl Portable for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleLetBindingFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleLetBindingFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_let_binding_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("binding_ordinal", &self.binding_ordinal)?, e.field("binding", &self.binding)?, e.field("scope_facts", &self.scope_facts)?, e.field("value_type", &self.value_type)?, e.field("references", &self.references)?]) }
}
impl Portable for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWhereFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWhereFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_where_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("clause", &self.clause)?, e.field("input_schema", &self.input_schema)?, e.field("let_scope", &self.let_scope)?, e.field("references", &self.references)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_row_retention_effect") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("truth", &self.truth)?, e.field("retain_row", &self.retain_row)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedQueryBlockOutput {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedQueryBlockOutput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_completed_query_block_output") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &(&self.semantic_entry.owner))?, e.field("semantic_entry", &self.semantic_entry)?, e.field("operators", &self.operators)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRelationInputEdge {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRelationInputEdge" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_query_block_relation_input_edge") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("dependency", &self.dependency)?, e.field("producer", &self.producer)?, e.field("consumer", &self.consumer)?, e.field("input_slot", &self.input_slot)?, e.field("use", &self.r#use)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRSetOperandInput {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRSetOperandInput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_set_operand_input") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source", &self.source)?, e.field("producer", &self.producer)?, e.field("use", &self.r#use)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedSetOperationOutput {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedSetOperationOutput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_completed_set_operation_output") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &(&self.semantic_entry.root.owner))?, e.field("semantic_entry", &self.semantic_entry)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_query_block_operator_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("node", &self.node)?, e.field("kind", &self.kind)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_query_block_result_properties") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("relational", &self.relational)?, e.field("multiplicity", &self.multiplicity)?, e.field("ordering", &self.ordering)?, e.field("cardinality", &self.cardinality)?, e.field("effect", &self.effect)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRDistinctComparison {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRDistinctComparison" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_distinct_comparison") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("semantic", &self.semantic)?, e.field("input_output", &self.input_output)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_query_block_row_output") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("occurrence", &self.occurrence)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectNoJoinScalarExpression {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectNoJoinScalarExpression" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; super::kind_project_no_join_scalar_expression(self, e) }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { Ok(match kind { "project_no_join_scalar_expression" => vec![e.field("owner", &self.owner)?, e.field("expression", &self.expression)?, e.field("status", &self.status)?, e.field("value_type", &self.value_type)?], "project_any_no_join_scalar_expression" => vec![e.field("owner", &self.owner)?, e.field("expression", &self.expression)?, e.field("status", &self.status)?, e.field("value_type", &self.value_type)?, e.field("predicate_expression", &self.predicate_expression)?, e.field("normalized_expression", &(self.normalized_expression(e.ast)))?, e.field("existence_values", &self.existence_values)?], "project_predicate_no_join_scalar_expression" => vec![e.field("owner", &self.owner)?, e.field("expression", &self.expression)?, e.field("status", &self.status)?, e.field("value_type", &self.value_type)?, e.field("predicate_expression", &self.predicate_expression)?, e.field("normalized_expression", &(self.normalized_expression(e.ast)))?], _ => return Err(super::unsupported()) }) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutputField {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutputField" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_completed_set_output_field") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source", &self.source)?, e.field("output_position", &self.output_position)?, e.field("owner", &self.owner)?, e.field("output_name", &self.output_name)?, e.field("identity", &self.identity)?, e.field("field", &self.field)?, e.field("type_sources", &(self.type_sources()))?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectDistinct {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectDistinct" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_distinct") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("clause", &self.clause)?, e.field("fields", &self.fields)?, e.field("equivalence", &self.equivalence)?, e.field("input_domain", &self.input_domain)?, e.field("global_input", &self.global_input)?, e.field("origin", &self.origin)?, e.field("uniqueness", &self.uniqueness)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectDistinctFullRowUniqueness {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectDistinctFullRowUniqueness" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_distinct_full_row_uniqueness") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("distinct", &self.distinct)?, e.field("nulls_equal", &self.nulls_equal)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectCompletedRowDomain {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectCompletedRowDomain" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_completed_row_domain") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("distinct", &self.distinct)?, e.field("set_origin", &self.set_origin)?, e.field("preserved", &self.preserved)?, e.field("grouped_basis", &self.grouped_basis)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectRelationOrdering {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectRelationOrdering" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_relation_ordering") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("clause", &self.clause)?, e.field("items", &self.items)?, e.field("inputs", &self.inputs)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectRelationOrderItem {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectRelationOrderItem" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_relation_order_item") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("clause", &self.clause)?, e.field("source_ordinal", &self.source_ordinal)?, e.field("item", &self.item)?, e.field("expression", &self.expression)?, e.field("direction", &self.direction)?, e.field("value_type", &self.value_type)?, e.field("source", &self.source)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectRelationOrderInput {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectRelationOrderInput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_relation_order_input") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("item", &self.item)?, e.field("expression", &self.expression)?, e.field("position", &self.position)?, e.field("resolution", &self.resolution)?, e.field("target", &self.target)?, e.field("determination_target", &self.determination_target)?, e.field("value_type", &self.value_type)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectRelationLimit {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectRelationLimit" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_relation_limit") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("clause", &self.clause)?, e.field("literal", &self.operand)?, e.field("value", &self.value)?, e.field("row_count_upper_bound", &self.row_count_upper_bound)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectSetFullRowUniqueness {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectSetFullRowUniqueness" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_set_full_row_uniqueness") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("nulls_equal", &self.nulls_equal)?]) }
}
impl Portable for pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceField {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceField" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_row_equivalence_field") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("selected", &self.selected)?, e.field("types", &self.types)?, e.field("resolution", &self.resolution)?, e.field("decimal_type_expr", &self.decimal_type_expr)?, e.field("decimal", &self.decimal)?, e.field("reason", &self.reason)?, e.field("parents", &self.parents)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectDistinctGrainOrigin {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectDistinctGrainOrigin" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_distinct_grain_origin") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("witness", &self.witness)?, e.field("kind", &self.kind)?, e.field("factor", &self.factor)?]) }
}
impl Portable for pietto_project_core::_project::project_set_operations::ProjectSetOperation {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_set_operations::ProjectSetOperation" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_set_operation") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("multiplicity", &self.multiplicity)?, e.field("requires_equivalence", &self.requires_equivalence)?, e.field("full_row_unique", &self.full_row_unique)?]) }
}
impl Portable for pietto_project_core::_project::project_set_operations::ProjectSetColumn {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_set_operations::ProjectSetColumn" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_set_column") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("uses", &self.uses)?, e.field("position", &self.position)?, e.field("kind", &self.kind)?, e.field("inputs", &self.inputs)?, e.field("nullability", &self.nullability)?, e.field("resolved_type", &self.resolved_type)?]) }
}
impl Portable for pietto_project_core::_project::project_set_operations::ProjectSetOperandUse {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_set_operations::ProjectSetOperandUse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_set_operand_use") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("resolution", &self.resolution)?, e.field("dependency", &self.dependency)?, e.field("fields", &self.fields)?]) }
}
impl Portable for pietto_project_core::_project::module_resolution::ProjectResolvedModuleTypeReference {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_resolution::ProjectResolvedModuleTypeReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_resolved_module_type_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("reference", &self.reference)?, e.field("direct_kind", &self.direct_kind)?, e.field("direct_symbol", &self.direct_symbol)?, e.field("canonical_kind", &self.canonical_kind)?, e.field("canonical_name", &self.canonical_name)?, e.field("canonical_target_identity", &self.canonical_target_identity)?, e.field("alias_chain", &*self.alias_chain)?]) }
}
impl Portable for pietto_project_core::_project::module_resolution::ProjectTypeSourceResolutionSet {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_resolution::ProjectTypeSourceResolutionSet" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_type_source_resolution_set") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("dependency_order", &self.dependency_order)?]) }
}
impl Portable for pietto_project_core::_project::module_relation_resolution::ProjectResolvedSetOperand {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_relation_resolution::ProjectResolvedSetOperand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_resolved_set_operand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("reference", &self.reference)?, e.field("candidates", &self.candidates)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputDeterminationResult {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputDeterminationResult" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_output_determination_result") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("seed", &self.seed)?, e.field("requested", &self.requested)?, e.field("closure", &self.closure)?, e.field("status", &self.status)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_output_relational_properties") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("fields", &self.fields)?, e.field("value_classes", &self.value_classes)?, e.field("keys", &self.keys)?, e.field("fds", &self.fds)?, e.field("grain", &self.grain)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_output_value_class") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("members", &self.members)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClassSet {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClassSet" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_output_value_class_set") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("index", &self.index)?, e.field("classes", &self.classes)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFDIndex {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFDIndex" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_output_fd_index") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("universe", &self.universe)?, e.field("facts", &self.facts)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputStrictClosure {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputStrictClosure" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_output_strict_closure") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("seed", &self.seed)?, e.field("classes", &self.classes)?, e.field("witness", &self.witness)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFDProofStep {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFDProofStep" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_output_fd_proof_step") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("fact", &self.fact)?, e.field("derived", &self.derived)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueFD {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueFD" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_output_value_fd") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("determinants", &self.determinants)?, e.field("dependents", &self.dependents)?, e.field("strength", &self.strength)?, e.field("supports", &self.supports)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputCandidateKey {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputCandidateKey" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_output_candidate_key") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("determinants", &self.determinants)?, e.field("strength", &self.strength)?, e.field("supports", &self.supports)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_provided_intrinsic_grain") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("state", &self.state)?, e.field("factors", &self.factors)?, e.field("active", &self.active)?, e.field("dependencies", &self.dependencies)?, e.field("witness", &self.witness)?]) }
}
impl Portable for pietto_project_core::_project::module_carrier::ProjectModuleIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_carrier::ProjectModuleIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("path", &self.path)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_completed_effective_output") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("root", &self.root)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutput {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_completed_set_output") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("root", &self.root)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectCompletedOutputField {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectCompletedOutputField" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_completed_output_field") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("select_fact", &self.select_fact)?, e.field("selected_output_ordinal", &self.selected_output_ordinal)?, e.field("item", &self.item)?, e.field("output_name", &self.output_name)?, e.field("identity", &self.identity)?, e.field("source", &self.source)?, e.field("type_sources", &self.type_sources)?, e.field("field", &self.field)?, e.field("result_role", &self.result_role)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectConcreteNoJoinReplay {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectConcreteNoJoinReplay" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; super::kind_project_concrete_no_join_replay(self, e) }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { Ok(match kind { "project_concrete_no_join_replay" => vec![e.field("owner", &self.owner)?, e.field("mode", &self.mode)?, e.field("input_schema", &self.input_schema)?], "project_predicate_no_join_replay" => vec![e.field("owner", &self.owner)?, e.field("mode", &self.mode)?, e.field("input_schema", &self.input_schema)?, e.field("predicate_expressions", &self.predicate_expressions)?], _ => return Err(super::unsupported()) }) }
}
impl Portable for pietto_project_core::_project::project_ir::ProjectIRSetInputUseOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIRSetInputUseOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_set_input_use_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("slot", &self.slot)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEffectEvidence {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEffectEvidence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_query_block_effect_evidence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("determinism", &self.determinism)?, e.field("error_behavior", &self.error_behavior)?, e.field("side_effects", &self.side_effects)?, e.field("evaluation_count", &self.evaluation_count)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIREffectEvidence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIREffectEvidence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_effect_evidence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("determinism", &self.determinism)?, e.field("error_behavior", &self.error_behavior)?, e.field("side_effects", &self.side_effects)?, e.field("evaluation_count", &self.evaluation_count)?]) }
}
impl Portable for pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_row_equivalence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("fields", &self.fields)?, e.field("types", &self.types)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceInput {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceInput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_row_equivalence_input") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("field_position", &self.field_position)?, e.field("identity", &self.identity)?, e.field("original", &self.original)?, e.field("type_sources", &self.type_sources)?, e.field("field", &self.field)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectDistinctGrainFactorIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectDistinctGrainFactorIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_distinct_grain_factor_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("origin", &self.origin)?, e.field("owner", &self.owner)?, e.field("kind", &self.kind)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectSetGrainOrigin {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectSetGrainOrigin" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_set_grain_origin") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("witness", &self.witness)?, e.field("input_domains", &self.input_domains)?, e.field("kind", &self.kind)?, e.field("factor", &self.factor)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectConcreteGrainOrigin {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectConcreteGrainOrigin" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_concrete_grain_origin") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectGrainDomainFactor {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectGrainDomainFactor" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_grain_domain_factor") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectRelationGrainFactorIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectRelationGrainFactorIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_relation_grain_factor_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("kind", &self.kind)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectSourceGrainFactorIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectSourceGrainFactorIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_source_grain_factor_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("kind", &self.kind)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectSetGrainFactorIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectSetGrainFactorIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_set_grain_factor_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("origin", &self.origin)?, e.field("owner", &self.owner)?, e.field("kind", &self.kind)?]) }
}
impl Portable for pietto_project_core::_project::module_resolution::ProjectModuleTypeReference {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_resolution::ProjectModuleTypeReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_type_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("role", &self.role)?, e.field("member_position", &self.member_position)?, e.field("type_expr", &self.type_expr)?]) }
}
impl Portable for pietto_project_core::_project::module_relation_resolution::ProjectModuleSetOperandReference {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_relation_resolution::ProjectModuleSetOperandReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_set_operand_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("operand_ordinal", &self.operand_ordinal)?, e.field("operand", &self.operand)?]) }
}
impl Portable for pietto_project_core::_project::project_row_keys::ProjectCandidateKeyFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_row_keys::ProjectCandidateKeyFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_candidate_key_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("supports", &self.supports)?]) }
}
impl Portable for pietto_semantic::semantic::model::DecimalPrecisionScale {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::model::DecimalPrecisionScale" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("decimal_precision_scale") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("precision", &self.precision)?, e.field("scale", &self.scale)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectGrainOriginIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectGrainOriginIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_grain_origin_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("owner", &self.owner)?, e.field("operator", &self.operator)?]) }
}
impl Portable for pietto_project_core::_project::project_row_keys::ProjectCandidateKeyIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_row_keys::ProjectCandidateKeyIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_candidate_key_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("determinants", &self.determinants)?, e.field("strength", &self.strength)?]) }
}
impl Portable for pietto_project_core::_project::project_row_keys::ProjectRowUniquenessEvidence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_row_keys::ProjectRowUniquenessEvidence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_row_uniqueness_evidence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("declaration", &self.declaration)?, e.field("scope", &self.scope)?, e.field("determinants", &self.determinants)?, e.field("null_policy", &self.null_policy)?, e.field("strength", &self.strength)?, e.field("origin", &self.origin)?, e.field("trust", &self.trust)?, e.field("enforcement", &self.enforcement)?]) }
}
impl Portable for pietto_project_core::_project::project_row_keys::ProjectRowUniquenessEvidenceIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_row_keys::ProjectRowUniquenessEvidenceIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_row_uniqueness_evidence_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("declaration", &self.declaration)?, e.field("source", &self.source)?]) }
}
impl Portable for pietto_project_core::_project::project_row_keys::ProjectUniqueDeclarationOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_row_keys::ProjectUniqueDeclarationOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_unique_declaration_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("shape_occurrence", &self.shape_occurrence)?, e.field("unique", &self.unique)?]) }
}
impl Portable for pietto_project_core::_project::project_row_keys::ProjectExactRowOutputConstraintScope {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_row_keys::ProjectExactRowOutputConstraintScope" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_exact_row_output_constraint_scope") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("owner", &self.owner)?]) }
}
impl Portable for pietto_project_core::_project::project_row_keys::ProjectUniqueDeterminantField {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_row_keys::ProjectUniqueDeterminantField" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_unique_determinant_field") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("evidence_identity", &self.evidence_identity)?, e.field("determinant_position", &self.determinant_position)?, e.field("field_def", &self.field_def)?, e.field("source_origin", &self.source_origin)?]) }
}
impl Portable for pietto_project_core::_project::project_row_keys::ProjectUniqueDeclarationIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_row_keys::ProjectUniqueDeclarationIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_unique_declaration_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("shape", &self.shape)?, e.field("shape_item_position", &self.shape_item_position)?]) }
}
impl Portable for pietto_project_core::_project::module_attribution::ProjectModuleSourceFieldOrigin {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_attribution::ProjectModuleSourceFieldOrigin" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_source_field_origin") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source_field", &self.source_field)?, e.field("shape_field", &self.shape_field)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectNoJoinQualify {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectNoJoinQualify" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_no_join_qualify") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("kind", &self.kind)?, e.field("mode", &self.mode)?, e.field("clause", &self.clause)?, e.field("references", &self.references)?, e.field("predicate", &self.predicate)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectNoJoinQualifyReferenceResolution {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectNoJoinQualifyReferenceResolution" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_no_join_qualify_reference_resolution") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("expression", &self.expression)?, e.field("status", &self.status)?, e.field("target", &self.target)?]) }
}
impl Portable for pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_relation_clause_dependency_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("source_occurrence", &self.source_occurrence)?, e.field("target_occurrence", &self.target_occurrence)?, e.field("target_field", &self.target_field)?, e.field("aggregate_result_fact", &self.aggregate_result_fact)?]) }
}
impl Portable for pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_aggregate_grouped_clause_readiness") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("definition", &self.definition)?, e.field("status", &self.status)?, e.field("reason", &self.reason)?, e.field("dependency_facts", &self.dependency_facts)?, e.field("limit_present", &self.limit_present)?, e.field("occurrence_facts", &self.occurrence_facts)?, e.field("satisfying", &self.satisfying)?]) }
}
impl Portable for pietto_project_core::_project::aggregate_grouped_schema::ProjectGroupKeyFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::aggregate_grouped_schema::ProjectGroupKeyFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_group_key_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("item", &self.item)?, e.field("effective_expression", &self.effective_expression)?, e.field("field_identity", &self.field_identity)?, e.field("input_field", &self.input_field)?]) }
}
impl Portable for pietto_project_core::_project::aggregate_grouped_schema::ProjectComputedGroupKeyFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::aggregate_grouped_schema::ProjectComputedGroupKeyFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_computed_group_key_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("item", &self.item)?, e.field("binding", &self.binding)?, e.field("value_type", &self.value_type)?, e.field("key_field", &self.key_field)?]) }
}
impl Portable for pietto_project_core::_project::aggregate_grouped_schema::ProjectAggregateExpressionAnalysis {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::aggregate_grouped_schema::ProjectAggregateExpressionAnalysis" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; super::kind_project_aggregate_expression_analysis(self, e) }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { Ok(match kind { "project_aggregate_expression_analysis" => vec![e.field("definition", &self.definition)?, e.field("item", &self.item)?, e.field("field", &self.field)?, e.field("fact", &self.fact)?, e.field("effective_argument", &self.effective_argument)?, e.field("result_value_type", &self.result_value_type)?], "project_predicate_aggregate_expression_analysis" => vec![e.field("definition", &self.definition)?, e.field("item", &self.item)?, e.field("field", &self.field)?, e.field("fact", &self.fact)?, e.field("effective_argument", &self.effective_argument)?, e.field("result_value_type", &self.result_value_type)?, e.field("predicate_expression", &self.predicate_expression)?], _ => return Err(super::unsupported()) }) }
}
impl Portable for pietto_project_core::_project::aggregate_grouped_schema::ProjectGroupedSelectedResult {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::aggregate_grouped_schema::ProjectGroupedSelectedResult" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_grouped_selected_result") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("field", &self.field)?, e.field("aggregate_fact", &self.aggregate_fact)?]) }
}
impl Portable for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_window_output_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("selected_output_ordinal", &self.selected_output_ordinal)?, e.field("item", &self.item)?, e.field("output_name", &self.output_name)?, e.field("status", &self.status)?, e.field("reason", &self.reason)?]) }
}
impl Portable for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_clause_dependency_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("role", &self.role)?, e.field("source_ordinal", &self.source_ordinal)?, e.field("source_occurrence", &self.source_occurrence)?, e.field("target_occurrences", &self.target_occurrences)?, e.field("target_fields", &self.target_fields)?, e.field("aggregate_result_facts", &self.aggregate_result_facts)?, e.field("status", &self.status)?]) }
}
impl Portable for pietto_project_core::_project::window_semantics::WindowComputationInput {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::window_semantics::WindowComputationInput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("window_computation_input") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("definition", &self.definition)?, e.field("item", &self.item)?, e.field("scope", &self.scope)?, e.field("project_schema", &self.project_schema)?]) }
}
impl Portable for pietto_project_core::_project::window_semantics::WindowDependencyOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::window_semantics::WindowDependencyOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("window_dependency_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("global_ordinal", &self.global_ordinal)?, e.field("role_ordinal", &self.role_ordinal)?, e.field("role", &self.role)?, e.field("target", &self.target)?, e.field("location", &self.location)?, e.field("target_result_role", &self.target_result_role)?, e.field("computation", &self.computation)?, e.field("expression", &self.expression)?, e.field("binding", &self.binding)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockWindowPolicy {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockWindowPolicy" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_query_block_window_policy") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("evidence", &self.evidence)?, e.field("policy", &self.policy)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_query_block_aggregate_evaluation_context") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("operator", &self.operator)?, e.field("mode", &self.mode)?, e.field("group_keys", &self.group_keys)?, e.field("aggregate_outputs", &self.aggregate_outputs)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockWindowEvidence {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockWindowEvidence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_query_block_window_evidence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("selected", &self.selected)?, e.field("hidden", &self.hidden)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockScalarOutput {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockScalarOutput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_query_block_scalar_output") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("occurrence", &self.occurrence)?, e.field("row_output", &self.row_output)?, e.field("field_position", &self.field_position)?, e.field("semantic_source", &self.semantic_source)?, e.field("final_identity", &self.final_identity)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockGrainOrigin {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockGrainOrigin" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_query_block_grain_origin") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("context", &self.context)?, e.field("factor", &self.factor)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectGroupedGrainFactorIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectGroupedGrainFactorIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_grouped_grain_factor_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("operator", &self.operator)?, e.field("kind", &self.kind)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectGrainDependencyFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectGrainDependencyFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_grain_dependency_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("determinants", &self.determinants)?, e.field("dependents", &self.dependents)?]) }
}
impl Portable for pietto_project_core::_project::model::ProjectAggregateResultFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::model::ProjectAggregateResultFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_aggregate_result_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("function", &self.function)?, e.field("output_name", &self.output_name)?, e.field("grouped", &self.grouped)?, e.field("argument_count", &self.argument_count)?, e.field("location", &self.location)?]) }
}
impl Portable for pietto_project_core::_project::model::ProjectAggregateLeafFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::model::ProjectAggregateLeafFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_aggregate_leaf_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("call", &self.call)?, e.field("function", &self.function)?, e.field("argument_value_types", &self.argument_value_types)?, e.field("result_value_type", &self.result_value_type)?]) }
}
impl Portable for pietto_project_core::_project::model::ProjectAggregateCompositionResultFact {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::model::ProjectAggregateCompositionResultFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_aggregate_composition_result_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("output_name", &self.output_name)?, e.field("grouped", &self.grouped)?, e.field("location", &self.location)?, e.field("leaves", &self.leaves)?, e.field("expression_value_types", &self.expression_value_types)?]) }
}
impl Portable for pietto_semantic::semantic::model::SatisfyingResultPredicateInfo {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::model::SatisfyingResultPredicateInfo" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("satisfying_result_predicate_info") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("clause", &self.clause)?, e.field("output_expressions", &self.output_expressions)?]) }
}
impl Portable for pietto_ast::window_identity::WindowFunctionIdentity {
    fn type_key(&self) -> &'static str { "pietto_ast::window_identity::WindowFunctionIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("window_function_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("namespace", &self.namespace)?, e.field("name", &self.name)?, e.field("role", &self.role)?]) }
}
impl Portable for pietto_semantic::semantic::window_input_analysis::WindowInputBinding {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_input_analysis::WindowInputBinding" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("window_input_binding") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("name", &self.name)?, e.field("value_type", &self.value_type)?, e.field("origin", &self.origin)?, e.field("target_name", &self.target_name)?, e.field("source_field_name", &self.source_field_name)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::ValidatedWindowSpecification {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::ValidatedWindowSpecification" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("validated_window_specification") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("resolved", &self.resolved)?, e.field("function_identity", &(super::WindowIdentity(&self.function_identity, super::WindowOwner::Copied(super::addr(self)))))?, e.field("function_policy", &self.function_policy)?, e.field("argument_expressions", &self.argument_expressions)?, e.field("frame", &self.frame)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::WindowOrderFieldBinding {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::WindowOrderFieldBinding" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("window_order_field_binding") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("order_item", &self.order_item)?, e.field("value_type", &self.value_type)?, e.field("effective_direction", &self.effective_direction)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_qualify::_ProjectQualifyPredicateAnalysis {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_qualify::_ProjectQualifyPredicateAnalysis" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("__project_qualify_predicate_analysis") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("clause", &self.clause)?, e.field("reason", &self.reason)?, e.field("kernel_value_type", &self.kernel_value_type)?, e.field("retention_effects", &self.retention_effects)?]) }
}
impl Portable for pietto_semantic::semantic::window_input_analysis::WindowInputScope {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_input_analysis::WindowInputScope" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("window_input_scope") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("bindings", &self.bindings)?, e.field("allows_qualified_fields", &self.allows_qualified_fields)?, e.field("has_valid_group_aggregate", &self.has_valid_group_aggregate)?]) }
}
impl Portable for pietto_project_core::_project::row_dependency_graph::ProjectRowDependencyNode {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::row_dependency_graph::ProjectRowDependencyNode" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_row_dependency_node") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("name", &self.name)?, e.field("relation_name", &self.relation_name)?, e.field("output_name", &self.output_name)?, e.field("binding_name", &self.binding_name)?, e.field("source_name", &self.source_name)?, e.field("field_name", &self.field_name)?]) }
}
impl Portable for pietto_diag::errors::SourceLocation {
    fn type_key(&self) -> &'static str { "pietto_diag::errors::SourceLocation" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("source_location") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("path", &self.path)?, e.field("line", &self.line)?, e.field("column", &self.column)?, e.field("end_line", &self.end_line)?, e.field("end_column", &self.end_column)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::ResolvedWindowSpecification {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::ResolvedWindowSpecification" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("resolved_window_specification") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("authored", &self.authored)?, e.field("partition_by", &self.partition_by)?, e.field("order_by", &self.order_by)?, e.field("partition_origin", &self.partition_origin)?, e.field("ordering_origin", &self.ordering_origin)?, e.field("frame", &self.frame)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::WindowFunctionFramePolicy {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::WindowFunctionFramePolicy" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("window_function_frame_policy") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &(super::WindowIdentity(&self.identity, super::WindowOwner::Policy)))?, e.field("kind", &self.kind)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::ValidatedFrameNotApplicable {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::ValidatedFrameNotApplicable" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("validated_frame_not_applicable") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("resolved", &self.resolved)?]) }
}
impl Portable for pietto_project_core::_project::project_ir::ProjectIRStageFieldAnchor {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIRStageFieldAnchor" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_stage_field_anchor") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("producer", &self.producer)?, e.field("field_position", &self.field_position)?]) }
}
impl Portable for pietto_project_core::_project::project_ir::ProjectIRPlanNodeRef {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIRPlanNodeRef" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_plan_node_ref") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::ResolvedWindowFrame {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::ResolvedWindowFrame" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("resolved_window_frame") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("applicability", &self.applicability)?, e.field("origin", &self.origin)?, e.field("authored", &self.authored)?, e.field("unit", &self.unit)?, e.field("start", &self.start)?, e.field("end", &self.end)?, e.field("exclusion", &self.exclusion)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::ResolvedNamedWindowTemplate {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::ResolvedNamedWindowTemplate" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("resolved_named_window_template") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("declaration", &self.declaration)?, e.field("occurrence", &self.occurrence)?, e.field("base", &self.base)?, e.field("base_template", &self.base_template)?, e.field("partition_by", &self.partition_by)?, e.field("order_by", &self.order_by)?, e.field("frame", &self.frame)?, e.field("partition_provenance", &self.partition_provenance)?, e.field("ordering_provenance", &self.ordering_provenance)?, e.field("frame_provenance", &self.frame_provenance)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::AuthoredWindowSpecification {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::AuthoredWindowSpecification" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("authored_window_specification") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("span", &self.span)?, e.field("partition_by", &self.partition_by)?, e.field("order_by", &self.order_by)?, e.field("frame", &self.frame)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::ResolvedNamedWindowUse {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::ResolvedNamedWindowUse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("resolved_named_window_use") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("composed", &self.composed)?, e.field("function_identity", &(super::WindowIdentity(&self.function_identity, super::WindowOwner::Copied(super::addr(self)))))?, e.field("function_policy", &self.function_policy)?, e.field("resolved", &self.resolved)?, e.field("partition_provenance", &self.partition_provenance)?, e.field("ordering_provenance", &self.ordering_provenance)?, e.field("frame_provenance", &self.frame_provenance)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::ResolvedWindowFunctionModifiers {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::ResolvedWindowFunctionModifiers" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("resolved_window_function_modifiers") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &(super::WindowIdentity(&self.identity, super::WindowOwner::Copied(super::addr(self)))))?, e.field("authored_null_treatment", &self.authored_null_treatment)?, e.field("null_treatment", &self.null_treatment)?, e.field("authored_nth_direction", &self.authored_nth_direction)?, e.field("nth_direction", &self.nth_direction)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::ValidatedFrame {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::ValidatedFrame" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("validated_frame") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("resolved", &self.resolved)?, e.field("classification", &self.classification)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::WindowPartitionFieldBinding {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::WindowPartitionFieldBinding" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("window_partition_field_binding") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("value_type", &self.value_type)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::FrameValueWindowComputation {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::FrameValueWindowComputation" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("frame_value_window_computation") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("function", &self.function)?, e.field("value_expression", &self.value_expression)?, e.field("value_type", &self.value_type)?, e.field("position_fact", &self.position_fact)?, e.field("modifiers", &self.modifiers)?, e.field("signature_match", &self.signature_match)?, e.field("result", &self.result)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::FrameValueWindowSemanticFact {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::FrameValueWindowSemanticFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("frame_value_window_semantic_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("semantic_fact", &self.semantic_fact)?, e.field("function", &self.function)?, e.field("value_expression", &self.value_expression)?, e.field("value_type", &self.value_type)?, e.field("position_fact", &self.position_fact)?, e.field("modifiers", &self.modifiers)?, e.field("signature_match", &self.signature_match)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::NavigationOffsetFact {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::NavigationOffsetFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("navigation_offset_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("effective_value", &self.effective_value)?, e.field("span", &self.span)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::NavigationDefaultFact {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::NavigationDefaultFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("navigation_default_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("value_type", &self.value_type)?, e.field("always_null", &self.always_null)?, e.field("span", &self.span)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::NavigationWindowComputation {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::NavigationWindowComputation" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("navigation_window_computation") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("direction", &self.direction)?, e.field("value_expression", &self.value_expression)?, e.field("value_type", &self.value_type)?, e.field("value_always_null", &self.value_always_null)?, e.field("modifiers", &self.modifiers)?, e.field("offset_fact", &self.offset_fact)?, e.field("default_fact", &self.default_fact)?, e.field("signature_match", &self.signature_match)?, e.field("nullability_match", &self.nullability_match)?, e.field("result", &self.result)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::NavigationWindowSemanticFact {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::NavigationWindowSemanticFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("navigation_window_semantic_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("semantic_fact", &self.semantic_fact)?, e.field("direction", &self.direction)?, e.field("value_expression", &self.value_expression)?, e.field("value_type", &self.value_type)?, e.field("value_always_null", &self.value_always_null)?, e.field("modifiers", &self.modifiers)?, e.field("offset_fact", &self.offset_fact)?, e.field("default_fact", &self.default_fact)?, e.field("signature_match", &self.signature_match)?, e.field("nullability_match", &self.nullability_match)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::ResolvedNamedWindowNamespace {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::ResolvedNamedWindowNamespace" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("resolved_named_window_namespace") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("query_block", &self.query_block)?, e.field("definition", &self.definition)?, e.field("templates", &self.templates)?, e.field("resolution_order", &self.resolution_order)?]) }
}
impl Portable for crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetLookup {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetLookup" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_target_lookup") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("request", &self.request)?, e.field("kind", &self.kind)?, e.field("key", &self.key)?, e.field("inputs", &self.inputs)?, e.field("profile_occurrences", &self.profile_occurrences)?, e.field("provider_result", &self.provider_result)?, e.field("profile_result", &self.profile_result)?, e.field("profile_applicable", &self.profile_applicable)?]) }
}
impl Portable for crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetAspect {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetAspect" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_target_aspect") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("ordinal", &self.ordinal)?, e.field("entry", &self.entry)?, e.field("proposition", &self.proposition)?, e.field("lookup", &self.lookup)?, e.field("outcomes", &self.outcomes)?]) }
}
impl Portable for crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetDemand {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetDemand" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_target_demand") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("entry", &self.entry)?, e.field("aspects", &self.aspects)?, e.field("posture", &self.posture)?]) }
}
impl Portable for crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetSummary {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetSummary" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_target_summary") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("demand_count", &self.demand_count)?, e.field("aspect_count", &self.aspect_count)?, e.field("query_count", &self.query_count)?, e.field("posture", &self.posture)?, e.field("categories", &self.categories)?, e.field("pending_realizations", &self.pending_realizations)?, e.field("original_obligations", &self.original_obligations)?, e.field("input_issues", &self.input_issues)?, e.field("catalog_residuals", &self.catalog_residuals)?]) }
}
impl Portable for crate::_project::project_sql_plan_target_assessment::TargetCatalogResidual {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_target_assessment::TargetCatalogResidual" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("target_catalog_residual") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("context", &self.context)?, e.field("selector", &self.selector)?, e.field("selection", &self.selection)?, e.field("issues", &self.issues)?]) }
}
impl Portable for crate::_project::project_sql_plan_target_mapping::ProjectSQLTargetProposition {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_target_mapping::ProjectSQLTargetProposition" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_target_proposition") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("witness", &self.witness)?, e.field("key", &self.key)?, e.field("gap", &self.gap)?]) }
}
impl Portable for pietto_semantic::semantic::capability_lookup::Found {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_lookup::Found" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("found") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("fact", &self.fact)?]) }
}
impl Portable for pietto_semantic::semantic::capability_lookup::Absent {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_lookup::Absent" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("absent") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("key", &self.key)?, e.field("reason", &self.reason)?]) }
}
impl Portable for pietto_semantic::semantic::capability_lookup::Unknown {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_lookup::Unknown" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("unknown") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("reason", &self.reason)?]) }
}
impl Portable for pietto_semantic::semantic::capability_lookup::Conflict {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_lookup::Conflict" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("conflict") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("reason", &self.reason)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_semantic::semantic::capability_facts::CapabilityKey {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_facts::CapabilityKey" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_key") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("domain", &self.domain)?, e.field("subject", &self.subject)?, e.field("operation", &self.operation)?, e.field("operands", &self.operands)?, e.field("context", &self.context)?, e.field("dialect", &self.dialect)?, e.field("extension", &self.extension)?]) }
}
impl Portable for pietto_semantic::semantic::capability_facts::CapabilityFact {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_facts::CapabilityFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("key", &self.key)?, e.field("support", &self.support)?, e.field("disposition", &self.disposition)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_semantic::semantic::capability_facts::CapabilityEvidence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_facts::CapabilityEvidence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_evidence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source", &self.source)?, e.field("source_path", &self.source_path)?, e.field("source_reference", &self.source_reference)?, e.field("reason", &self.reason)?, e.field("dialect", &self.dialect)?, e.field("backend", &self.backend)?, e.field("extension", &self.extension)?]) }
}
impl Portable for pietto_semantic::semantic::capability_providers::CanonicalCapabilityProviderInputs {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_providers::CanonicalCapabilityProviderInputs" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("canonical_capability_provider_inputs") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("key", &self.key)?, e.field("facts", &self.facts)?, e.field("domain_complete", &self.domain_complete)?, e.field("unknown_reason", &self.unknown_reason)?]) }
}
impl Portable for pietto_semantic::semantic::capability_profiles::CapabilityProfileTarget {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_profiles::CapabilityProfileTarget" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_profile_target") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("family", &self.family)?, e.field("release", &self.release)?, e.field("extension_identity", &self.extension_identity)?, e.field("extension_release", &self.extension_release)?]) }
}
impl Portable for pietto_semantic::semantic::capability_profiles::CapabilityProfileReference {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_profiles::CapabilityProfileReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_profile_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("release", &self.release)?]) }
}
impl Portable for pietto_semantic::semantic::capability_profiles::CapabilityProfileIdentity {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_profiles::CapabilityProfileIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_profile_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("namespace", &self.namespace)?, e.field("name", &self.name)?]) }
}
impl Portable for pietto_semantic::semantic::capability_profiles::StaticCapabilityProfile {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_profiles::StaticCapabilityProfile" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("static_capability_profile") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("schema_version", &self.schema_version)?, e.field("profile", &self.profile)?, e.field("target", &self.target)?, e.field("kind", &self.kind)?, e.field("base_occurrences", &self.base_occurrences)?, e.field("capability_occurrences", &self.capability_occurrences)?]) }
}
impl Portable for pietto_semantic::semantic::capability_profiles::CapabilityProfileBaseOccurrence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_profiles::CapabilityProfileBaseOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_profile_base_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("position", &self.position)?, e.field("base", &self.base)?]) }
}
impl Portable for pietto_semantic::semantic::capability_profiles::CapabilityProfileFactOccurrence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_profiles::CapabilityProfileFactOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_profile_fact_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("position", &self.position)?, e.field("fact", &self.fact)?]) }
}
impl Portable for pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionSuccess {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionSuccess" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_profile_composition_success") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("base", &self.base)?, e.field("overlays", &self.overlays)?, e.field("dependency_order", &self.dependency_order)?, e.field("effective_occurrences", &self.effective_occurrences)?]) }
}
impl Portable for pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionBlocked {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionBlocked" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_profile_composition_blocked") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("base", &self.base)?, e.field("overlays", &self.overlays)?, e.field("blockers", &self.blockers)?]) }
}
impl Portable for pietto_semantic::semantic::capability_composition::EffectiveCapabilityProfileFactOccurrence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_composition::EffectiveCapabilityProfileFactOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("effective_capability_profile_fact_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("profile", &self.profile)?, e.field("occurrence", &self.occurrence)?]) }
}
impl Portable for crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetAssessment {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetAssessment" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_target_assessment") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("request", &self.request)?, e.field("report", &self.report)?, e.field("demands", &self.demands)?, e.field("aspects", &self.aspects)?, e.field("lookups", &self.lookups)?, e.field("summary", &self.summary)?]) }
}
impl Portable for crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetRequest {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetRequest" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_target_request") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("target", &self.target)?, e.field("base", &self.base)?, e.field("overlays", &self.overlays)?, e.field("composition", &self.composition)?, e.field("catalog_context", &self.catalog_context)?, e.field("catalog_residuals", &self.catalog_residuals)?, e.field("issues", &self.issues)?]) }
}
impl Portable for pietto_semantic::semantic::capability_facts::CapabilityDisposition {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_facts::CapabilityDisposition" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_disposition") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("owner", &self.owner)?, e.field("reason", &self.reason)?]) }
}
impl Portable for pietto_diag::errors::Diagnostic {
    fn type_key(&self) -> &'static str { "pietto_diag::errors::Diagnostic" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("diagnostic") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("code", &self.code)?, e.field("severity", &self.severity)?, e.field("message", &self.message)?, e.field("location", &self.location)?, e.field("suggestion", &self.suggestion)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRJoinInputCorrespondence {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRJoinInputCorrespondence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_join_input_correspondence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source", &self.source)?, e.field("use", &self.r#use)?, e.field("producer", &self.producer)?]) }
}
impl Portable for pietto_project_core::_project::project_join_conditions::ProjectJoinCondition {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_join_conditions::ProjectJoinCondition" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; super::kind_project_join_condition(self, e) }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { Ok(match kind { "project_join_condition" => vec![e.field("use", &self.r#use)?, e.field("mode", &self.mode)?, e.field("expression", &self.expression)?, e.field("references", &self.references)?, e.field("value_type", &self.value_type)?, e.field("state", &self.state)?, e.field("null_rejections", &self.null_rejections)?], "project_any_join_condition" => vec![e.field("use", &self.r#use)?, e.field("mode", &self.mode)?, e.field("expression", &self.expression)?, e.field("references", &self.references)?, e.field("value_type", &self.value_type)?, e.field("state", &self.state)?, e.field("null_rejections", &self.null_rejections)?, e.field("predicate_expression", &(&self.environment.predicate_expression))?, e.field("match_inputs", &self.match_inputs)?, e.field("mandatory_equalities", &self.mandatory_equalities)?, e.field("key_matches", &self.key_matches)?, e.field("existence_values", &(&self.environment.existence_values))?], "project_predicate_join_condition" => vec![e.field("use", &self.r#use)?, e.field("mode", &self.mode)?, e.field("expression", &self.expression)?, e.field("references", &self.references)?, e.field("value_type", &self.value_type)?, e.field("state", &self.state)?, e.field("null_rejections", &self.null_rejections)?, e.field("predicate_expression", &(&self.environment.predicate_expression))?, e.field("match_inputs", &self.match_inputs)?, e.field("mandatory_equalities", &self.mandatory_equalities)?, e.field("key_matches", &self.key_matches)?], _ => return Err(super::unsupported()) }) }
}
impl Portable for pietto_project_core::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; super::kind_project_relationship_predicate_expression(self, e) }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { Ok(match kind { "project_relationship_predicate_expression" => vec![e.field("owner", &self.owner)?, e.field("context", &self.context)?, e.field("authored", &self.authored)?, e.field("expression", &self.expression)?, e.field("calls", &self.calls)?, e.field("argument_bindings", &self.argument_bindings)?, e.field("diagnostics", &self.diagnostics)?, e.field("parent", &self.parent)?], "project_predicate_expression_with_any" => vec![e.field("owner", &self.owner)?, e.field("context", &self.context)?, e.field("authored", &self.authored)?, e.field("expression", &self.expression)?, e.field("calls", &self.calls)?, e.field("argument_bindings", &self.argument_bindings)?, e.field("diagnostics", &self.diagnostics)?, e.field("parent", &self.parent)?, e.field("any_expressions", &self.any_expressions)?, e.field("any_bindings", &self.any_bindings)?], _ => return Err(super::unsupported()) }) }
}
impl Portable for pietto_semantic::semantic::model::RelationshipTemplateInfo {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::model::RelationshipTemplateInfo" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("relationship_template_info") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("declaration", &self.declaration)?, e.field("parameter_shapes", &self.parameter_shapes)?]) }
}
impl Portable for pietto_semantic::semantic::model::RelationshipCallInfo {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::model::RelationshipCallInfo" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("relationship_call_info") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("template", &self.template)?, e.field("call", &self.call)?, e.field("owner", &self.owner)?, e.field("context", &self.context)?, e.field("ordinal", &self.ordinal)?, e.field("arguments", &self.arguments)?, e.field("expanded", &self.expanded)?, e.field("mandatory_equalities", &self.mandatory_equalities)?]) }
}
impl Portable for pietto_semantic::semantic::model::RelationshipArgumentInfo {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::model::RelationshipArgumentInfo" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("relationship_argument_info") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("parameter", &self.parameter)?, e.field("argument", &self.argument)?, e.field("occurrence", &self.occurrence)?, e.field("relation", &self.relation)?, e.field("shape", &self.shape)?]) }
}
impl Portable for pietto_semantic::semantic::existence_generators::AnyUseInfo {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::existence_generators::AnyUseInfo" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("any_use_info") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("authored_owner", &self.authored_owner)?, e.field("context", &self.context)?, e.field("owner", &self.owner)?, e.field("clause", &self.clause)?, e.field("input_ordinal", &self.input_ordinal)?, e.field("preceding_join_count", &self.preceding_join_count)?, e.field("normalized_joins", &(super::any_use_normalized_joins(self, e)))?]) }
}
impl Portable for pietto_semantic::semantic::existence_generators::AnyValueInfo {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::existence_generators::AnyValueInfo" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("any_value_info") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("authored_expression", &self.authored_expression)?, e.field("authored_owner", &self.authored_owner)?, e.field("authored_context", &self.authored_context)?, e.field("authored_join_count", &self.authored_join_count)?, e.field("expression", &self.expression)?, e.field("owner", &self.owner)?, e.field("context", &self.context)?, e.field("join_prefix_count", &self.join_prefix_count)?]) }
}
impl Portable for pietto_project_core::_project::project_join_conditions::ProjectJoinConditionEquality {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_join_conditions::ProjectJoinConditionEquality" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_join_condition_equality") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("condition", &self.condition)?, e.field("conjunct_position", &self.conjunct_position)?, e.field("comparison", &self.comparison)?, e.field("left", &self.left)?, e.field("right", &self.right)?, e.field("calls", &self.calls)?]) }
}
impl Portable for pietto_project_core::_project::project_join_conditions::ProjectJoinConditionKeyMatch {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_join_conditions::ProjectJoinConditionKeyMatch" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_join_condition_key_match") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("condition", &self.condition)?, e.field("binding", &self.binding)?, e.field("key", &self.key)?, e.field("properties", &self.properties)?, e.field("equalities", &self.equalities)?, e.field("minimum", &self.minimum)?, e.field("maximum", &self.maximum)?]) }
}
impl Portable for pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; super::kind_project_concrete_joined_namespace_expression(self, e) }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { Ok(match kind { "project_concrete_joined_namespace_expression" => vec![e.field("namespace", &self.namespace)?, e.field("expression", &self.expression)?, e.field("resolutions", &self.resolutions)?, e.field("value_type", &self.value_type)?], "project_any_joined_namespace_expression" => vec![e.field("namespace", &self.namespace)?, e.field("expression", &self.expression)?, e.field("resolutions", &self.resolutions)?, e.field("value_type", &self.value_type)?, e.field("predicate_expression", &self.predicate_expression)?, e.field("normalized_expression", &(self.normalized_expression()))?, e.field("existence_values", &self.existence_values)?], "project_predicate_joined_namespace_expression" => vec![e.field("namespace", &self.namespace)?, e.field("expression", &self.expression)?, e.field("resolutions", &self.resolutions)?, e.field("value_type", &self.value_type)?, e.field("predicate_expression", &self.predicate_expression)?, e.field("normalized_expression", &(self.normalized_expression()))?], _ => return Err(super::unsupported()) }) }
}
impl Portable for pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_scalar_namespace") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("occurrences", &self.occurrences)?, e.field("stage", &self.stage)?, e.field("binding_ordinal", &self.binding_ordinal)?, e.field("let_values", &self.let_values)?]) }
}
impl Portable for pietto_project_core::_project::project_scalar_references::ProjectScalarReferenceResolution {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_scalar_references::ProjectScalarReferenceResolution" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_scalar_reference_resolution") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("reference", &self.reference)?, e.field("candidates", &self.candidates)?, e.field("status", &self.status)?, e.field("target", &self.target)?]) }
}
impl Portable for pietto_project_core::_project::project_scalar_references::ProjectScalarEnvironmentField {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_scalar_references::ProjectScalarEnvironmentField" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_scalar_environment_field") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source_field", &self.source_field)?, e.field("position", &self.position)?, e.field("evidence", &self.evidence)?, e.field("value_type", &self.value_type)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRComposedJoin {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRComposedJoin" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_composed_join") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source", &self.source)?, e.field("condition", &self.condition)?, e.field("node", &self.node)?]) }
}
impl Portable for pietto_project_core::_project::project_join_conditions::ProjectJoinConditionField {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_join_conditions::ProjectJoinConditionField" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_join_condition_field") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("binding", &self.binding)?, e.field("input_field", &self.input_field)?, e.field("nullability", &self.nullability)?, e.field("null_extensions", &self.null_extensions)?, e.field("value_type", &self.value_type)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRJoinedRowField {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRJoinedRowField" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_joined_row_field") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("field_position", &self.field_position)?, e.field("evidence", &self.evidence)?, e.field("introduction_use", &self.introduction_use)?, e.field("nulling_joins", &self.nulling_joins)?, e.field("effective_nullability", &self.effective_nullability)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_row_filter::ProjectConcreteJoinedRowFilter {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_row_filter::ProjectConcreteJoinedRowFilter" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_concrete_joined_row_filter") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("entry", &self.entry)?, e.field("kind", &self.kind)?, e.field("namespace", &self.namespace)?, e.field("where_clause", &self.where_clause)?, e.field("retention_effects", &self.retention_effects)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRSingleMatchRetention {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRSingleMatchRetention" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_single_match_retention") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("assessment", &self.assessment)?, e.field("owner_entry", &self.owner_entry)?, e.field("boundaries", &self.boundaries)?, e.field("proofs", &self.proofs)?]) }
}
impl Portable for pietto_project_core::_project::project_single_match::ProjectSingleMatchRequest {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_single_match::ProjectSingleMatchRequest" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_single_match_request") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("use", &self.r#use)?, e.field("scope", &self.scope)?, e.field("unit", &self.unit)?, e.field("condition", &self.condition)?, e.field("input_pairs", &self.input_pairs)?]) }
}
impl Portable for pietto_project_core::_project::project_single_match::ProjectSingleMatchAssessment {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_single_match::ProjectSingleMatchAssessment" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_single_match_assessment") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("request", &self.request)?, e.field("state", &self.state)?, e.field("condition", &self.condition)?, e.field("joins", &self.joins)?, e.field("input_pairs", &self.input_pairs)?, e.field("proofs", &self.proofs)?, e.field("problems", &self.problems)?, e.field("diagnostic", &self.diagnostic)?, e.field("downstream_enforcement_required", &self.downstream_enforcement_required)?]) }
}
impl Portable for pietto_project_core::_project::project_relationship_uses::ProjectRelationBindingOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_relationship_uses::ProjectRelationBindingOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_relation_binding_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("owner", &self.owner)?, e.field("site", &self.site)?, e.field("name", &self.name)?, e.field("relation_name", &self.relation_name)?, e.field("state", &self.state)?, e.field("target", &self.target)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRJoinRowOutput {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRJoinRowOutput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_join_row_output") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("occurrence", &self.occurrence)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_qualify::ProjectConcreteJoinedQualify {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_qualify::ProjectConcreteJoinedQualify" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_concrete_joined_qualify") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("qualify_clause", &self.qualify_clause)?, e.field("references", &self.references)?, e.field("hidden_computations", &self.hidden_computations)?, e.field("predicate_value_type", &self.predicate_value_type)?, e.field("retention_effects", &self.retention_effects)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectJoinGrainFactorIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectJoinGrainFactorIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_join_grain_factor_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("base", &self.base)?, e.field("introduction_use", &self.introduction_use)?, e.field("nulling_joins", &self.nulling_joins)?, e.field("source_factor", &self.source_factor)?, e.field("kind", &self.kind)?]) }
}
impl Portable for pietto_project_core::_project::project_current_joins::ProjectCurrentJoinGrainWitness {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_current_joins::ProjectCurrentJoinGrainWitness" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_current_join_grain_witness") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("condition", &self.condition)?, e.field("left", &self.left)?, e.field("right", &self.right)?]) }
}
impl Portable for pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetValue {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetValue" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; super::kind_project_joined_let_value(self, e) }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { Ok(match kind { "project_joined_let_value" => vec![e.field("occurrence", &self.occurrence)?, e.field("namespace", &self.namespace)?, e.field("value_type", &self.value_type)?, e.field("resolutions", &self.resolutions)?], "project_any_joined_let_value" => vec![e.field("occurrence", &self.occurrence)?, e.field("namespace", &self.namespace)?, e.field("value_type", &self.value_type)?, e.field("resolutions", &self.resolutions)?, e.field("predicate_expression", &self.predicate_expression)?, e.field("normalized_expression", &(self.normalized_expression()))?, e.field("existence_values", &self.existence_values)?], _ => return Err(super::unsupported()) }) }
}
impl Portable for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingAnalysis {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingAnalysis" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_satisfying_analysis") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("input_filter", &self.input_filter)?, e.field("mode", &self.mode)?, e.field("stage_outputs", &self.stage_outputs)?, e.field("aggregates", &self.aggregates)?, e.field("status", &self.status)?, e.field("predicate_value_type", &self.predicate_value_type)?, e.field("references", &self.references)?, e.field("retention_effects", &self.retention_effects)?]) }
}
impl Portable for pietto_project_core::_project::project_join_conditions::ProjectJoinConditionReference {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_join_conditions::ProjectJoinConditionReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_join_condition_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?, e.field("expression", &self.expression)?, e.field("binding_candidates", &self.binding_candidates)?, e.field("candidates", &self.candidates)?, e.field("state", &self.state)?, e.field("target", &self.target)?]) }
}
impl Portable for pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetReferenceResolution {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetReferenceResolution" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_let_reference_resolution") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("namespace", &self.namespace)?, e.field("reference", &self.reference)?, e.field("target", &self.target)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingOutputReference {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingOutputReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_satisfying_output_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("output", &self.output)?]) }
}
impl Portable for pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_let_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source_ordinal", &self.source_ordinal)?, e.field("binding", &self.binding)?, e.field("owner", &self.owner)?, e.field("expression", &self.expression)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedGroupKeyOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_aggregation::ProjectJoinedGroupKeyOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_group_key_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("input_filter", &self.input_filter)?, e.field("source_ordinal", &self.source_ordinal)?, e.field("item", &self.item)?, e.field("effective_expression", &self.effective_expression)?, e.field("resolutions", &self.resolutions)?, e.field("field_semantics", &self.field_semantics)?, e.field("value_type", &self.value_type)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedComputedGroupKeyOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_aggregation::ProjectJoinedComputedGroupKeyOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_computed_group_key_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("input_filter", &self.input_filter)?, e.field("source_ordinal", &self.source_ordinal)?, e.field("item", &self.item)?, e.field("resolutions", &self.resolutions)?, e.field("field_dependencies", &self.field_dependencies)?, e.field("value_type", &self.value_type)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregateOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregateOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_aggregate_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("input_filter", &self.input_filter)?, e.field("selected_output_ordinal", &self.selected_output_ordinal)?, e.field("item", &self.item)?, e.field("call", &self.call)?, e.field("function_name", &self.function_name)?, e.field("argument_analysis", &self.argument_analysis)?, e.field("field_dependencies", &self.field_dependencies)?, e.field("result_value_type", &self.result_value_type)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; super::kind_project_joined_stage_output_occurrence(self, e) }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { Ok(match kind { "project_joined_stage_output_occurrence" => vec![e.field("input_filter", &self.input_filter)?, e.field("selected_output_ordinal", &self.selected_output_ordinal)?, e.field("item", &self.item)?, e.field("output_name", &self.output_name)?, e.field("role", &self.role)?, e.field("value_type", &self.value_type)?, e.field("group_key", &self.group_key)?, e.field("aggregate", &self.aggregate)?], "project_joined_composition_output_occurrence" => vec![e.field("input_filter", &self.input_filter)?, e.field("selected_output_ordinal", &self.selected_output_ordinal)?, e.field("item", &self.item)?, e.field("output_name", &self.output_name)?, e.field("role", &self.role)?, e.field("value_type", &self.value_type)?, e.field("group_key", &self.group_key)?, e.field("aggregate", &self.aggregate)?, e.field("composition", &self.composition)?, e.field("composition_aggregates", &self.composition_aggregates)?, e.field("composition_group_keys", &self.composition_group_keys)?], _ => return Err(super::unsupported()) }) }
}
impl Portable for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedGroupProtection {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_aggregation::ProjectJoinedGroupProtection" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_group_protection") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("input_filter", &self.input_filter)?, e.field("input_properties", &self.input_properties)?, e.field("introduction_use", &self.introduction_use)?, e.field("group_keys", &self.group_keys)?, e.field("computed_keys", &self.computed_keys)?, e.field("seed", &self.seed)?, e.field("strict_keys", &self.strict_keys)?, e.field("determinations", &self.determinations)?, e.field("protected_factors", &self.protected_factors)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregateGrainLinkage {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregateGrainLinkage" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_aggregate_grain_linkage") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("aggregate", &self.aggregate)?, e.field("multifact_region", &self.multifact_region)?, e.field("argument_factors", &self.argument_factors)?, e.field("group_protection_factors", &self.group_protection_factors)?, e.field("computed_key_factors", &self.computed_key_factors)?, e.field("combined_seed", &self.combined_seed)?, e.field("closure", &self.closure)?, e.field("contextual_grain", &self.contextual_grain)?, e.field("final_grain", &self.final_grain)?, e.field("final_comparison", &self.final_comparison)?, e.field("multiplicity_exposures", &self.multiplicity_exposures)?, e.field("multiplicity_risks", &self.multiplicity_risks)?, e.field("requirements", &self.requirements)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregatePairLinkage {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregatePairLinkage" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_aggregate_pair_linkage") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("left", &self.left)?, e.field("right", &self.right)?, e.field("grain_comparison", &self.grain_comparison)?, e.field("common_grain", &self.common_grain)?, e.field("chasm_candidates", &self.chasm_candidates)?, e.field("structural", &self.structural)?, e.field("finer", &self.finer)?, e.field("multiplicity_risks", &self.multiplicity_risks)?, e.field("requirements", &self.requirements)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_concrete_joined_aggregation") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("input_filter", &self.input_filter)?, e.field("mode", &self.mode)?, e.field("group_keys", &self.group_keys)?, e.field("aggregates", &self.aggregates)?, e.field("stage_outputs", &self.stage_outputs)?, e.field("group_protections", &self.group_protections)?, e.field("grain_linkages", &self.grain_linkages)?, e.field("pair_linkages", &self.pair_linkages)?, e.field("satisfying", &self.satisfying)?]) }
}
impl Portable for pietto_project_core::_project::project_current_joins::ProjectCurrentBinaryJoin {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_current_joins::ProjectCurrentBinaryJoin" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_current_binary_join") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("condition", &self.condition)?, e.field("use", &self.r#use)?, e.field("kind", &self.kind)?, e.field("node", &self.node)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowComputation {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowComputation" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_no_join_hidden_window_computation") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("analysis", &self.analysis)?, e.field("input_context", &self.input_context)?, e.field("input_uses", &self.input_uses)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectNoJoinWindowInput {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectNoJoinWindowInput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_no_join_window_input") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("scope", &self.scope)?, e.field("input_schema", &self.input_schema)?, e.field("base_schema", &self.base_schema)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowInputUse {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowInputUse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_no_join_hidden_window_input_use") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("context", &self.context)?, e.field("hidden", &self.hidden)?, e.field("expression", &self.expression)?, e.field("role", &self.role)?, e.field("global_ordinal", &self.global_ordinal)?, e.field("role_ordinal", &self.role_ordinal)?, e.field("binding", &self.binding)?, e.field("target", &self.target)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRProvidedEvaluationPolicy {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRProvidedEvaluationPolicy" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_provided_evaluation_policy") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("evidence", &self.evidence)?, e.field("policy", &self.policy)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::NamedWindowBaseResolution {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::NamedWindowBaseResolution" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("named_window_base_resolution") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("reference", &self.reference)?, e.field("target_declaration", &self.target_declaration)?, e.field("target", &self.target)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::ComposedNamedWindowUse {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::ComposedNamedWindowUse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("composed_named_window_use") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("occurrence", &self.occurrence)?, e.field("namespace", &self.namespace)?, e.field("base", &self.base)?, e.field("target_template", &self.target_template)?, e.field("partition_by", &self.partition_by)?, e.field("order_by", &self.order_by)?, e.field("frame", &self.frame)?, e.field("partition_provenance", &self.partition_provenance)?, e.field("ordering_provenance", &self.ordering_provenance)?, e.field("frame_provenance", &self.frame_provenance)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::NamedWindowComponentProvenance {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::NamedWindowComponentProvenance" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("named_window_component_provenance") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("component", &self.component)?, e.field("origin", &self.origin)?, e.field("source", &self.source)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::QueryBlockOccurrence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::QueryBlockOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("query_block_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("relation_name", &self.relation_name)?, e.field("kind", &self.kind)?, e.field("span", &self.span)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::WindowExpressionSemanticFact {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::WindowExpressionSemanticFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("window_expression_semantic_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("occurrence", &self.occurrence)?, e.field("expression", &self.expression)?, e.field("identity", &(super::WindowIdentity(&self.identity, super::WindowOwner::Node(self.expression.raw()))))?, e.field("result", &self.result)?, e.field("stage", &self.stage)?]) }
}
impl Portable for pietto_semantic::semantic::generic_compatibility::SignatureMatch {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::generic_compatibility::SignatureMatch" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("signature_match") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("bindings", &self.bindings)?, e.field("result_type", &self.result_type)?, e.field("constraint_evidence", &self.constraint_evidence)?, e.field("omitted_positions", &self.omitted_positions)?]) }
}
impl Portable for pietto_semantic::semantic::nullability_formulas::NullabilityEvaluationMatch {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::nullability_formulas::NullabilityEvaluationMatch" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("nullability_evaluation_match") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("value", &self.value)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRStageScalarFieldOutput {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRStageScalarFieldOutput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_stage_scalar_field_output") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("occurrence", &self.occurrence)?, e.field("field", &self.field)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::NamedWindowOccurrence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::NamedWindowOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("named_window_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("query_block", &self.query_block)?, e.field("declaration_position", &self.declaration_position)?, e.field("span", &(super::KindSpan(pietto_ast::ast_nodes::NodeKind::NamedWindowDeclaration, &self.span)))?]) }
}
impl Portable for pietto_project_core::_project::project_ir::ProjectIRJoinInputUseOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIRJoinInputUseOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_join_input_use_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("slot", &self.slot)?]) }
}
impl Portable for pietto_project_core::_project::project_relationship_uses::ProjectNonConcreteJoinUse {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_relationship_uses::ProjectNonConcreteJoinUse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_non_concrete_join_use") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("owner", &self.owner)?, e.field("clause", &self.clause)?, e.field("target_binding", &self.target_binding)?, e.field("state", &self.state)?]) }
}
impl Portable for pietto_project_core::_project::project_scalar_references::ProjectScalarReferenceOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_scalar_references::ProjectScalarReferenceOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_scalar_reference_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("query_block", &self.query_block)?]) }
}
impl Portable for pietto_project_core::_project::project_completion::ProjectEffectiveOutputTerminal {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_completion::ProjectEffectiveOutputTerminal" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_effective_output_terminal") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("reason", &self.reason)?]) }
}
impl Portable for pietto_project_core::_project::project_relationship_uses::ProjectRelationBindingIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_relationship_uses::ProjectRelationBindingIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_relation_binding_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("binding_position", &self.binding_position)?]) }
}
impl Portable for pietto_project_core::_project::project_ir::ProjectIRUseRef {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIRUseRef" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_use_ref") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("position", &self.position)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_row_semantics::ProjectJoinedRowFieldSemantics {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_row_semantics::ProjectJoinedRowFieldSemantics" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_row_field_semantics") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("scalar_field", &self.scalar_field)?, e.field("joined_field", &self.joined_field)?, e.field("property_field", &self.property_field)?, e.field("input_field", &self.input_field)?, e.field("canonical_field", &self.canonical_field)?, e.field("current_input", &self.current_input)?, e.field("source_origin", &self.source_origin)?, e.field("output_attribution", &self.output_attribution)?, e.field("source_roots", &self.source_roots)?]) }
}
impl Portable for pietto_project_core::_project::project_multifact::ProjectCurrentMultiFactRegion {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_multifact::ProjectCurrentMultiFactRegion" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_current_multi_fact_region") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("actual_candidates", &self.evidence().map_err(|_| super::issue(super::RuntimeIssue::Correspondence))?.actual_candidates)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectGrainFactorSet {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectGrainFactorSet" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_grain_factor_set") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("universe", &self.universe)?, e.field("factors", &self.factors)?]) }
}
impl Portable for pietto_project_core::_project::project_multifact::ProjectFactContextualGrain {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_multifact::ProjectFactContextualGrain" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_fact_contextual_grain") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("state", &self.state)?, e.field("factors", &self.factors)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_project_core::_project::project_multifact::ProjectFactGrainComparison {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_multifact::ProjectFactGrainComparison" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_fact_grain_comparison") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("left", &self.left)?, e.field("right", &self.right)?, e.field("left_to_right", &self.left_to_right)?, e.field("right_to_left", &self.right_to_left)?, e.field("status", &self.status)?]) }
}
impl Portable for pietto_project_core::_project::project_multifact::ProjectCommonGrainResult {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_multifact::ProjectCommonGrainResult" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_common_grain_result") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("status", &self.status)?, e.field("actual_candidates", &self.actual_candidates)?, e.field("common_candidates", &self.common_candidates)?, e.field("candidates", &self.candidates)?]) }
}
impl Portable for pietto_project_core::_project::project_join_conditions::ProjectJoinNullRejection {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_join_conditions::ProjectJoinNullRejection" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_join_null_rejection") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("condition", &self.condition)?, e.field("conjunct_position", &self.conjunct_position)?, e.field("reference", &self.reference)?, e.field("reason", &self.reason)?, e.field("field", &self.field)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregateFieldDependency {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregateFieldDependency" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_aggregate_field_dependency") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("input_filter", &self.input_filter)?, e.field("selected_output_ordinal", &self.selected_output_ordinal)?, e.field("item", &self.item)?, e.field("reference", &self.reference)?, e.field("resolution", &self.resolution)?, e.field("let_path", &self.let_path)?, e.field("field_semantics", &self.field_semantics)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::WindowComputationAnalysis {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::WindowComputationAnalysis" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("window_computation_analysis") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("result", &self.result)?, e.field("modifiers", &self.modifiers)?, e.field("ranking_advance_policy", &self.ranking_advance_policy)?, e.field("distribution_policy", &self.distribution_policy)?, e.field("bucket_count", &self.bucket_count)?, e.field("partition_bindings", &self.partition_bindings)?, e.field("order_bindings", &self.order_bindings)?, e.field("validated_specification", &self.validated_specification)?, e.field("navigation", &self.navigation)?, e.field("frame_value", &self.frame_value)?, e.field("resolved_named_use", &self.resolved_named_use)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::AggregateWindowComputation {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::AggregateWindowComputation" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("aggregate_window_computation") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("result", &self.result)?, e.field("partition_bindings", &self.partition_bindings)?, e.field("order_bindings", &self.order_bindings)?, e.field("validated_specification", &self.validated_specification)?, e.field("argument_types", &self.argument_types)?, e.field("resolved_named_use", &self.resolved_named_use)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::WindowUseOccurrence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::WindowUseOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("window_use_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("query_block", &self.query_block)?, e.field("selected_output_ordinal", &self.selected_output_ordinal)?, e.field("kind", &self.kind)?, e.field("span", &self.span)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::WindowOccurrenceIdentity {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::WindowOccurrenceIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("window_occurrence_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("relation_name", &self.relation_name)?, e.field("selected_output_ordinal", &self.selected_output_ordinal)?, e.field("span", &self.span)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::WindowResultAvailability {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::WindowResultAvailability" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("window_result_availability") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("value_type", &self.value_type)?, e.field("reason", &self.reason)?]) }
}
impl Portable for pietto_semantic::semantic::generic_compatibility::LogicalTypeIdentity {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::generic_compatibility::LogicalTypeIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("logical_type_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("name", &self.name)?, e.field("kind", &self.kind)?]) }
}
impl Portable for pietto_semantic::semantic::nullability_formulas::NullabilityEvaluationEvidence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::nullability_formulas::NullabilityEvaluationEvidence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("nullability_evaluation_evidence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("value", &self.value)?, e.field("arguments", &self.arguments)?, e.field("default", &self.default)?, e.field("children", &self.children)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRStageRowField {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRStageRowField" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_stage_row_field") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("field_position", &self.field_position)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_semantic::semantic::generic_compatibility::TypeVariableBinding {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::generic_compatibility::TypeVariableBinding" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("type_variable_binding") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("variable_name", &self.variable_name)?, e.field("logical_type", &self.logical_type)?, e.field("first_parameter_position", &self.first_parameter_position)?]) }
}
impl Portable for pietto_project_core::_project::project_relationship_uses::ProjectJoinUseIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_relationship_uses::ProjectJoinUseIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_join_use_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("join_position", &self.join_position)?]) }
}
impl Portable for pietto_project_core::_project::project_query_block::ProjectConcreteQueryBlock {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_query_block::ProjectConcreteQueryBlock" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_concrete_query_block") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("compilation_mode", &self.compilation_mode)?, e.field("owner_bridge", &self.owner_bridge)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectGrainFactorUniverse {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectGrainFactorUniverse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_grain_factor_universe") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("factors", &self.factors)?]) }
}
impl Portable for pietto_project_core::_project::project_multifact::ProjectFactGrainDetermination {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_multifact::ProjectFactGrainDetermination" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_fact_grain_determination") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("index", &self.index)?, e.field("seed", &self.seed)?, e.field("requested", &self.requested)?, e.field("closure", &self.closure)?, e.field("status", &self.status)?]) }
}
impl Portable for pietto_project_core::_project::project_multifact::ProjectActualGrainCandidate {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_multifact::ProjectActualGrainCandidate" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_actual_grain_candidate") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("factors", &self.factors)?, e.field("authorities", &self.authorities)?]) }
}
impl Portable for pietto_project_core::_project::project_current_joins::ProjectCurrentJoinProperties {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_current_joins::ProjectCurrentJoinProperties" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_current_join_properties") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("join", &self.join)?, e.field("relational", &self.relational)?, e.field("null_extension", &self.null_extension)?, e.field("ordering", &self.ordering)?]) }
}
impl Portable for pietto_project_core::_project::project_multifact::ProjectCommonGrainCandidateEvidence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_multifact::ProjectCommonGrainCandidateEvidence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_common_grain_candidate_evidence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("candidate", &self.candidate)?, e.field("left_to_candidate", &self.left_to_candidate)?, e.field("right_to_candidate", &self.right_to_candidate)?]) }
}
impl Portable for pietto_semantic::semantic::nullability_formulas::NullabilityDefaultEvidence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::nullability_formulas::NullabilityDefaultEvidence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("nullability_default_evidence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("parameter_position", &self.parameter_position)?, e.field("omitted", &self.omitted)?, e.field("contribution", &self.contribution)?]) }
}
impl Portable for pietto_semantic::semantic::nullability_formulas::NullabilityArgumentEvidence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::nullability_formulas::NullabilityArgumentEvidence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("nullability_argument_evidence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("parameter_position", &self.parameter_position)?, e.field("supplied", &self.supplied)?, e.field("value", &self.value)?, e.field("contribution", &self.contribution)?]) }
}
impl Portable for pietto_project_core::_project::project_query_block::ProjectQueryBlockOwnerBridge {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_query_block::ProjectQueryBlockOwnerBridge" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_query_block_owner_bridge") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("query_block", &self.query_block)?]) }
}
impl Portable for pietto_project_core::_project::project_grain::ProjectGrainDependencyIndex {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::ProjectGrainDependencyIndex" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_grain_dependency_index") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("universe", &self.universe)?, e.field("facts", &self.facts)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRProvidedNullExtension {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRProvidedNullExtension" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_provided_null_extension") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("fields", &self.fields)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_joins::ProjectIRJoinUnavailableProperty {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_joins::ProjectIRJoinUnavailableProperty" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_join_unavailable_property") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("property_slot", &self.property_slot)?, e.field("availability", &self.availability)?]) }
}
impl Portable for pietto_project_core::_project::project_multifact::ProjectActualGrainAuthority {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_multifact::ProjectActualGrainAuthority" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_actual_grain_authority") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRSingleMatchProofImage {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRSingleMatchProofImage" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_single_match_proof_image") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source", &self.source)?, e.field("boundaries", &self.boundaries)?, e.field("producers", &self.producers)?, e.field("premise_nodes", &self.premise_nodes)?, e.field("children", &self.children)?]) }
}
impl Portable for pietto_project_core::_project::project_single_match::ProjectSingleMatchProof {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_single_match::ProjectSingleMatchProof" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_single_match_proof") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("roots", &self.roots)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRPropertyStage {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRPropertyStage" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_property_stage") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("provided", &self.provided)?, e.field("required", &self.required)?, e.field("effects", &self.effects)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRProvidedCardinalityUpperBound {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRProvidedCardinalityUpperBound" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_provided_cardinality_upper_bound") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("evidence", &self.evidence)?, e.field("upper_bound", &self.upper_bound)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRProvidedRelationOrdering {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRProvidedRelationOrdering" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_provided_relation_ordering") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("evidence", &self.evidence)?, e.field("items", &self.items)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRProvidedLocalGrainEvidence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRProvidedLocalGrainEvidence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_provided_local_grain_evidence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?, e.field("evidence", &self.evidence)?, e.field("occurrences", &self.occurrences)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRProvidedOutputShape {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRProvidedOutputShape" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_provided_output_shape") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRProvidedBagMultiplicity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRProvidedBagMultiplicity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_provided_bag_multiplicity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRProvidedClosedBindings {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRProvidedClosedBindings" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_provided_closed_bindings") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("output", &self.output)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRScalarFieldOutput {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRScalarFieldOutput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_scalar_field_output") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("occurrence", &self.occurrence)?, e.field("field", &self.field)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRRowField {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRRowField" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_row_field") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("anchor", &self.anchor)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_project_core::_project::project_ir::ProjectIRFieldAnchor {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIRFieldAnchor" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_field_anchor") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?]) }
}
impl Portable for pietto_semantic::semantic::window_semantics::NthValuePositionFact {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::NthValuePositionFact" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("nth_value_position_fact") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("expression", &self.expression)?, e.field("effective_value", &self.effective_value)?]) }
}
impl Portable for pietto_project_core::_project::project_current_join_inputs::ProjectCurrentMaterializedInput {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_current_join_inputs::ProjectCurrentMaterializedInput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_current_materialized_input") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("authority", &self.authority)?, e.field("incoming", &self.incoming)?, e.field("node", &self.node)?, e.field("occurrence", &self.occurrence)?]) }
}
impl Portable for pietto_project_core::_project::project_current_join_inputs::ProjectCurrentInputField {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_current_join_inputs::ProjectCurrentInputField" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_current_input_field") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("authority", &self.authority)?, e.field("field_position", &self.field_position)?, e.field("identity", &self.identity)?, e.field("evidence", &self.evidence)?, e.field("original", &self.original)?, e.field("effective_nullability", &self.effective_nullability)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectCurrentInputGrainAuthority {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectCurrentInputGrainAuthority" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_current_input_grain_authority") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source", &self.source)?, e.field("incoming", &self.incoming)?, e.field("context", &self.context)?]) }
}
impl Portable for pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionBlocker {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionBlocker" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_profile_composition_blocker") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("profiles", &self.profiles)?, e.field("base_occurrences", &self.base_occurrences)?, e.field("fact_occurrences", &self.fact_occurrences)?, e.field("reference_chain", &self.reference_chain)?]) }
}
impl Portable for pietto_capability::_project::extension_signature_provider::ExtensionSignatureProviderContext {
    fn type_key(&self) -> &'static str { "pietto_capability::_project::extension_signature_provider::ExtensionSignatureProviderContext" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_signature_provider_context") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("selectors", &self.selectors)?, e.field("selections", &self.selections)?]) }
}
impl Portable for pietto_semantic::semantic::extension_signature_requirements::ExtensionSignatureRequirementSelectorOccurrence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_signature_requirements::ExtensionSignatureRequirementSelectorOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_signature_requirement_selector_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("requirement_position", &self.requirement_position)?, e.field("selector", &self.selector)?]) }
}
impl Portable for pietto_capability::_project::extension_signature_provider::ExtensionSignatureProviderSelectionOccurrence {
    fn type_key(&self) -> &'static str { "pietto_capability::_project::extension_signature_provider::ExtensionSignatureProviderSelectionOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_signature_provider_selection_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("requirement_position", &self.requirement_position)?, e.field("selection", &self.selection)?]) }
}
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectEffectiveJoinInputAuthority {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectEffectiveJoinInputAuthority" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_effective_join_input_authority") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("entry", &self.entry)?]) }
}
impl Portable for pietto_semantic::semantic::extension_signature_requirements::ExtensionSignatureRequirementSelectors {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_signature_requirements::ExtensionSignatureRequirementSelectors" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_signature_requirement_selectors") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("requirements", &self.requirements)?, e.field("occurrences", &self.occurrences)?]) }
}
impl Portable for pietto_capability::_project::extension_catalog_availability::ExtensionCatalogSelectionResult {
    fn type_key(&self) -> &'static str { "pietto_capability::_project::extension_catalog_availability::ExtensionCatalogSelectionResult" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_selection_result") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("outcome", &self.outcome)?, e.field("requested_target", &self.requested_target)?, e.field("active_project", &self.active_project)?, e.field("availability", &self.availability)?, e.field("applicable_declarations", &self.applicable_declarations)?, e.field("excluded_project_declarations", &self.excluded_project_declarations)?, e.field("target_declarations", &self.target_declarations)?, e.field("candidates", &self.candidates)?, e.field("selected_catalog", &self.selected_catalog)?]) }
}
impl Portable for pietto_semantic::semantic::extension_signature_requirements::ExtensionSignatureRequirementSelector {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_signature_requirements::ExtensionSignatureRequirementSelector" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_signature_requirement_selector") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("scope", &self.scope)?]) }
}
impl Portable for pietto_semantic::semantic::capability_profiles::CapabilityRequirementCollection {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_profiles::CapabilityRequirementCollection" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_requirement_collection") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("occurrences", &self.occurrences)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionCatalogTarget {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionCatalogTarget" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_target") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("database_family", &self.database_family)?, e.field("database_release", &self.database_release)?, e.field("extension_identity", &self.extension_identity)?, e.field("extension_release", &self.extension_release)?]) }
}
impl Portable for pietto_capability::_project::extension_catalog_availability::DeclaredExtensionCatalogAvailability {
    fn type_key(&self) -> &'static str { "pietto_capability::_project::extension_catalog_availability::DeclaredExtensionCatalogAvailability" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("declared_extension_catalog_availability") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("declarations", &self.declarations)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ConstructedExtensionCatalog {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ConstructedExtensionCatalog" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("constructed_extension_catalog") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("metadata", &self.metadata)?, e.field("entries", &self.entries)?, e.field("completeness_claims", &self.completeness_claims)?, e.field("content_sha256", &self.content_sha256)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionCatalogLookupScope {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionCatalogLookupScope" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_lookup_scope") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("family", &self.family)?, e.field("identity", &self.identity)?]) }
}
impl Portable for pietto_capability::_project::extension_catalog_availability::ExtensionCatalogAvailabilityDeclaration {
    fn type_key(&self) -> &'static str { "pietto_capability::_project::extension_catalog_availability::ExtensionCatalogAvailabilityDeclaration" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_availability_declaration") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("position", &self.position)?, e.field("catalog", &self.catalog)?, e.field("project", &self.project)?]) }
}
impl Portable for pietto_capability::_project::extension_catalog_availability::ExtensionCatalogSelectionCandidate {
    fn type_key(&self) -> &'static str { "pietto_capability::_project::extension_catalog_availability::ExtensionCatalogSelectionCandidate" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_selection_candidate") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("catalog", &self.catalog)?, e.field("declarations", &self.declarations)?]) }
}
impl Portable for pietto_semantic::semantic::capability_profiles::CapabilityRequirementCollectionIdentity {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_profiles::CapabilityRequirementCollectionIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_requirement_collection_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("namespace", &self.namespace)?, e.field("name", &self.name)?]) }
}
impl Portable for pietto_semantic::semantic::capability_profiles::CapabilityRequirementOccurrence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::capability_profiles::CapabilityRequirementOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("capability_requirement_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("position", &self.position)?, e.field("key", &self.key)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionCatalogMetadata {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionCatalogMetadata" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_metadata") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("schema_version", &self.schema_version)?, e.field("catalog", &self.catalog)?, e.field("target", &self.target)?, e.field("source_occurrences", &self.source_occurrences)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::PostgreSQLCallableIdentity {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::PostgreSQLCallableIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("postgre_sql_callable_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("sql_name", &self.sql_name)?, e.field("input_types", &self.input_types)?]) }
}
impl Portable for pietto_capability::_project::extension_catalog_availability::ExtensionCatalogSelectionCandidateIdentity {
    fn type_key(&self) -> &'static str { "pietto_capability::_project::extension_catalog_availability::ExtensionCatalogSelectionCandidateIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_selection_candidate_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("reference", &self.reference)?, e.field("target", &self.target)?, e.field("content_sha256", &self.content_sha256)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionCatalogIdentity {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionCatalogIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("namespace", &self.namespace)?, e.field("name", &self.name)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionCatalogReference {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionCatalogReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("release", &self.release)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionCatalogSourceProvenance {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionCatalogSourceProvenance" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_source_provenance") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source_authority", &self.source_authority)?, e.field("source_revision", &self.source_revision)?, e.field("source_locator", &self.source_locator)?, e.field("curation", &self.curation)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionCatalogSourceOccurrence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionCatalogSourceOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_source_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &self.owner)?, e.field("position", &self.position)?, e.field("provenance", &self.provenance)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionCatalogTypeReference {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionCatalogTypeReference" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_type_reference") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("logical_type", &self.logical_type)?, e.field("physical_name", &self.physical_name)?, e.field("extension_identity", &self.extension_identity)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::PostgreSQLOperatorIdentity {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::PostgreSQLOperatorIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("postgre_sql_operator_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("operator_name", &self.operator_name)?, e.field("arity", &self.arity)?, e.field("operand_types", &self.operand_types)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::PostgreSQLCastIdentity {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::PostgreSQLCastIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("postgre_sql_cast_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source_type", &self.source_type)?, e.field("target_type", &self.target_type)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionCatalogDeclarationTypeUse {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionCatalogDeclarationTypeUse" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_declaration_type_use") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("exact_type", &self.exact_type)?, e.field("source_spelling", &self.source_spelling)?, e.field("unmodeled_reasons", &self.unmodeled_reasons)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionCatalogEntryEvidence {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionCatalogEntryEvidence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_entry_evidence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("matchability", &self.matchability)?, e.field("exposure", &self.exposure)?, e.field("unmodeled_reasons", &self.unmodeled_reasons)?, e.field("source_positions", &self.source_positions)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::PostgreSQLCallableDeclaration {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::PostgreSQLCallableDeclaration" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("postgre_sql_callable_declaration") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("sql_name", &self.sql_name)?, e.field("input_types", &self.input_types)?, e.field("identity", &self.identity)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionNativeTypeCatalogEntry {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionNativeTypeCatalogEntry" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_native_type_catalog_entry") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("type_identity", &self.type_identity)?, e.field("logical_mapping", &self.logical_mapping)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionScalarFunctionCatalogEntry {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionScalarFunctionCatalogEntry" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_scalar_function_catalog_entry") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("declaration", &self.declaration)?, e.field("result_type", &self.result_type)?, e.field("null_call_behavior", &self.null_call_behavior)?, e.field("volatility", &self.volatility)?, e.field("parallel_safety", &self.parallel_safety)?, e.field("has_default_arguments", &self.has_default_arguments)?, e.field("is_variadic", &self.is_variadic)?, e.field("returns_set", &self.returns_set)?, e.field("has_polymorphic_or_pseudo_types", &self.has_polymorphic_or_pseudo_types)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionAggregateCatalogEntry {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionAggregateCatalogEntry" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_aggregate_catalog_entry") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("declaration", &self.declaration)?, e.field("result_type", &self.result_type)?, e.field("parallel_safety", &self.parallel_safety)?, e.field("has_direct_arguments", &self.has_direct_arguments)?, e.field("is_variadic", &self.is_variadic)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionOperatorCatalogEntry {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionOperatorCatalogEntry" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_operator_catalog_entry") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("operator_name", &self.operator_name)?, e.field("arity", &self.arity)?, e.field("operand_types", &self.operand_types)?, e.field("identity", &self.identity)?, e.field("result_type", &self.result_type)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionCastCatalogEntry {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionCastCatalogEntry" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_cast_catalog_entry") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("source_type", &self.source_type)?, e.field("target_type", &self.target_type)?, e.field("identity", &self.identity)?, e.field("context", &self.context)?, e.field("method", &self.method)?, e.field("evidence", &self.evidence)?]) }
}
impl Portable for pietto_semantic::semantic::extension_catalog::ExtensionCatalogCompletenessClaim {
    fn type_key(&self) -> &'static str { "pietto_semantic::semantic::extension_catalog::ExtensionCatalogCompletenessClaim" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("extension_catalog_completeness_claim") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("scope", &self.scope)?, e.field("kind", &self.kind)?, e.field("source_positions", &self.source_positions)?]) }
}
impl Portable for pietto_project_core::_project::module_attribution::ProjectModuleReferenceAttribution {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_attribution::ProjectModuleReferenceAttribution" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_reference_attribution") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("owner_occurrence", &self.owner_occurrence)?, e.field("site", &self.site)?]) }
}
impl Portable for pietto_project_core::_project::module_resolution::ProjectResolvedNominalSymbol {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_resolution::ProjectResolvedNominalSymbol" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_resolved_nominal_symbol") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owning_module_path", &self.owning_module_path)?, e.field("local_name", &self.local_name)?, e.field("target_identity", &self.target_identity)?, e.field("target_occurrence", &self.target_occurrence)?, e.field("local_occurrence", &self.local_occurrence)?, e.field("imported_binding", &self.imported_binding)?]) }
}
impl Portable for pietto_project_core::_project::model::ProjectNominalDeclarationIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::model::ProjectNominalDeclarationIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_nominal_declaration_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("module_path", &self.module_path)?, e.field("namespace", &self.namespace)?, e.field("declaration_kind", &self.declaration_kind)?, e.field("declared_name", &self.declared_name)?]) }
}
impl Portable for pietto_project_core::_project::module_attribution::ProjectModuleImportAttribution {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_attribution::ProjectModuleImportAttribution" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_import_attribution") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("request", &self.request)?]) }
}
impl Portable for pietto_project_core::_project::module_attribution::ProjectModuleAccessHop {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_attribution::ProjectModuleAccessHop" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_access_hop") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("import_occurrence", &self.import_occurrence)?, e.field("facade_occurrence", &self.facade_occurrence)?, e.field("facade_origin", &self.facade_origin)?, e.field("target_identity", &self.target_identity)?]) }
}
impl Portable for pietto_project_core::_project::module_attribution::ProjectModuleFacadeAttribution {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_attribution::ProjectModuleFacadeAttribution" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_facade_attribution") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("origin", &self.origin)?, e.field("target_identity", &self.target_identity)?, e.field("target_occurrence", &self.target_occurrence)?, e.field("entry", &self.entry)?]) }
}
impl Portable for pietto_project_core::_project::module_bindings::ProjectResolvedImportedBinding {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_bindings::ProjectResolvedImportedBinding" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_resolved_imported_binding") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("target_module_path", &self.target_module_path)?, e.field("target_identity", &self.target_identity)?, e.field("request", &self.request)?, e.field("resolved_entry", &self.resolved_entry)?]) }
}
impl Portable for pietto_project_core::_project::module_attribution::ProjectModuleImportOccurrenceIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_attribution::ProjectModuleImportOccurrenceIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_import_occurrence_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("binding_identity", &self.binding_identity)?, e.field("target_module_path", &self.target_module_path)?, e.field("exported_name", &self.exported_name)?, e.field("module_statement_position", &self.module_statement_position)?, e.field("item_position", &self.item_position)?]) }
}
impl Portable for pietto_project_core::_project::model::ProjectRoot {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::model::ProjectRoot" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_root") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("path", &self.path)?]) }
}
impl Portable for pietto_project_core::_project::module_bindings::ProjectModuleImportRequest {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_bindings::ProjectModuleImportRequest" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_import_request") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("identity", &self.identity)?, e.field("target_module_path", &self.target_module_path)?, e.field("exported_name", &self.exported_name)?, e.field("module_statement_position", &self.module_statement_position)?, e.field("item_position", &self.item_position)?, e.field("source_statement", &self.source_statement)?, e.field("source_item", &self.source_item)?]) }
}
impl Portable for pietto_project_core::_project::module_attribution::ProjectModuleFacadeOccurrenceIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_attribution::ProjectModuleFacadeOccurrenceIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_facade_occurrence_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owning_module_path", &self.owning_module_path)?, e.field("namespace", &self.namespace)?, e.field("declaration_kind", &self.declaration_kind)?, e.field("exposed_name", &self.exposed_name)?, e.field("module_statement_position", &self.module_statement_position)?, e.field("item_position", &self.item_position)?]) }
}
impl Portable for pietto_project_core::_project::module_exports::ProjectModuleExportEntry {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_exports::ProjectModuleExportEntry" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_export_entry") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owning_module_path", &self.owning_module_path)?, e.field("namespace", &self.namespace)?, e.field("declaration_kind", &self.declaration_kind)?, e.field("exposed_name", &self.exposed_name)?, e.field("origin", &self.origin)?, e.field("target_identity", &self.target_identity)?, e.field("request", &self.request)?, e.field("resolved_from", &self.resolved_from)?]) }
}
impl Portable for pietto_project_core::_project::module_bindings::ProjectImportedBindingIdentity {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_bindings::ProjectImportedBindingIdentity" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_imported_binding_identity") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owning_module_path", &self.owning_module_path)?, e.field("namespace", &self.namespace)?, e.field("declaration_kind", &self.declaration_kind)?, e.field("local_binding_name", &self.local_binding_name)?]) }
}
impl Portable for pietto_project_core::_project::module_exports::ProjectModuleExportRequest {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_exports::ProjectModuleExportRequest" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_module_export_request") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owning_module_path", &self.owning_module_path)?, e.field("namespace", &self.namespace)?, e.field("declaration_kind", &self.declaration_kind)?, e.field("local_name", &self.local_name)?, e.field("module_statement_position", &self.module_statement_position)?, e.field("item_position", &self.item_position)?, e.field("source_item", &self.source_item)?]) }
}
impl Portable for pietto_project_core::_project::module_exports::ProjectImportedExportCandidate {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_exports::ProjectImportedExportCandidate" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_imported_export_candidate") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owning_module_path", &self.owning_module_path)?, e.field("namespace", &self.namespace)?, e.field("declaration_kind", &self.declaration_kind)?, e.field("local_binding_name", &self.local_binding_name)?, e.field("target_identity", &self.target_identity)?, e.field("proof", &self.proof)?, e.field("module_statement_position", &self.module_statement_position)?, e.field("item_position", &self.item_position)?, e.field("source_span", &self.source_span)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_qualify::ProjectQualifyReferenceResolution {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_qualify::ProjectQualifyReferenceResolution" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_qualify_reference_resolution") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("stage", &self.stage)?, e.field("expression", &self.expression)?, e.field("candidates", &self.candidates)?, e.field("status", &self.status)?, e.field("target", &self.target)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_windows::ProjectConcreteWindowComputation {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_windows::ProjectConcreteWindowComputation" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_concrete_window_computation") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("site", &self.site)?, e.field("input_namespace", &self.input_namespace)?, e.field("resolutions", &self.resolutions)?, e.field("analysis", &self.analysis)?, e.field("dependencies", &self.dependencies)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_windows::ProjectSelectedWindowResultBinding {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_windows::ProjectSelectedWindowResultBinding" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_selected_window_result_binding") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("computation", &self.computation)?, e.field("item", &self.item)?, e.field("selected_output_ordinal", &self.selected_output_ordinal)?, e.field("output_name", &self.output_name)?, e.field("occurrence", &self.occurrence)?, e.field("value_type", &self.value_type)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowInputNamespace {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowInputNamespace" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_window_input_namespace") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("aggregation", &self.aggregation)?, e.field("bindings", &self.bindings)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_windows::ProjectWindowDependencyOccurrence {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_windows::ProjectWindowDependencyOccurrence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_window_dependency_occurrence") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("site", &self.site)?, e.field("global_ordinal", &self.global_ordinal)?, e.field("role_ordinal", &self.role_ordinal)?, e.field("role", &self.role)?, e.field("expression", &self.expression)?, e.field("target", &self.target)?, e.field("location", &self.location)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowInputBinding {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowInputBinding" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_window_input_binding") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("aggregation", &self.aggregation)?, e.field("name", &self.name)?, e.field("qualifier", &self.qualifier)?, e.field("kind", &self.kind)?, e.field("value_type", &self.value_type)?, e.field("joined_field", &self.joined_field)?, e.field("let_value", &self.let_value)?, e.field("stage_output", &self.stage_output)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_windows::ProjectConcreteJoinedWindowStage {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_windows::ProjectConcreteJoinedWindowStage" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_concrete_joined_window_stage") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("input_aggregation", &self.input_aggregation)?, e.field("kind", &self.kind)?, e.field("named_namespace", &self.named_namespace)?, e.field("computations", &self.computations)?, e.field("selected_results", &self.selected_results)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_windows::ProjectWindowComputationSite {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_windows::ProjectWindowComputationSite" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_window_computation_site") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("kind", &self.kind)?, e.field("root", &self.root)?, e.field("expression", &self.expression)?, e.field("item", &self.item)?, e.field("selected_output_ordinal", &self.selected_output_ordinal)?, e.field("occurrence", &self.occurrence)?]) }
}
impl Portable for pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowInputResolution {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowInputResolution" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_joined_window_input_resolution") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("namespace", &self.namespace)?, e.field("expression", &self.expression)?, e.field("candidates", &self.candidates)?, e.field("status", &self.status)?, e.field("target", &self.target)?]) }
}
impl Portable for pietto_project_core::_project::aggregate_grouped_schema::ProjectAggregateSelectedResult {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::aggregate_grouped_schema::ProjectAggregateSelectedResult" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_aggregate_selected_result") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("field", &self.field)?, e.field("fact", &self.fact)?]) }
}
impl Portable for pietto_project_core::_project::project_ir_evaluation_context::ProjectIRAggregateEvaluationContext {
    fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_evaluation_context::ProjectIRAggregateEvaluationContext" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_aggregate_evaluation_context") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("operator", &self.operator)?, e.field("input_row_output", &self.input_row_output)?, e.field("result_row_output", &self.result_row_output)?, e.field("semantic_facts", &self.semantic_facts)?, e.field("readiness", &self.readiness)?, e.field("group_keys", &self.group_keys)?, e.field("aggregate_results", &self.aggregate_results)?, e.field("let_scope", &self.let_scope)?, e.field("input_closed_bindings", &self.input_closed_bindings)?, e.field("result_closed_bindings", &self.result_closed_bindings)?, e.field("input_effect", &self.input_effect)?, e.field("result_effect", &self.result_effect)?]) }
}
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRReboundExistingOutput {
    fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRReboundExistingOutput" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_ir_rebound_existing_output") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("owner", &(&self.semantic_entry.owner))?, e.field("semantic_entry", &self.semantic_entry)?, e.field("relation_input", &self.relation_input)?, e.field("operators", &(&self.rebuilt_fragment.logical_stage.operators))?, e.field("original_operators", &(&self.semantic_entry.fragment.logical_stage.operators))?]) }
}

// Phase88's rewrite records (no Python class: written by hand).
impl Enc for crate::_project::project_sql_plan_rewrites::ProjectSQLRewriteRuleSet { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for crate::_project::project_sql_plan_rewrites::ProjectSQLRewriteRule { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Enc for pietto_project_core::_project::project_ir_properties::ProjectIREffectCatalogOperation { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.enum_value(self.value()) } }
impl Portable for crate::_project::project_sql_plan_rewrites::ProjectSQLRewrite {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_rewrites::ProjectSQLRewrite" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_rewrite") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("rule_set", &self.rule_set)?, e.field("records", &self.records)?]) }
}
impl Portable for crate::_project::project_sql_plan_rewrites::ProjectSQLRewriteRecord {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_rewrites::ProjectSQLRewriteRecord" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok("project_sql_rewrite_record") }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(vec![e.field("rule", &self.rule)?, e.field("rule_set", &self.rule_set)?, e.field("occurrences", &self.occurrences)?, e.field("evidence", &self.evidence)?]) }
}
/// Held by value in its record, so its identity is its place there.
impl Enc for crate::_project::project_sql_plan_rewrites::ProjectSQLRewriteEvidence {
    fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.reach(super::Obj::Value(super::Key::Rec(std::ptr::from_ref(self) as usize, "crate::_project::project_sql_plan_rewrites::ProjectSQLRewriteEvidence"), std::sync::Arc::new(self.clone()))) }
}
impl Portable for crate::_project::project_sql_plan_rewrites::ProjectSQLRewriteEvidence {
    fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_rewrites::ProjectSQLRewriteEvidence" }
    fn kind(&self, e: &Encoder<'_>) -> R<&'static str> { let _ = e; Ok(match self { Self::Plan(_) => "project_sql_rewrite_plan_evidence", Self::Effect(..) => "project_sql_rewrite_effect_evidence", Self::Key(..) => "project_sql_rewrite_key_evidence" }) }
    fn fields(&self, e: &mut Encoder<'_>, kind: &'static str) -> R<Vec<Field>> { let _ = kind; Ok(match self { Self::Plan(r) => vec![e.field("ref", r)?], Self::Effect(r, operation) => vec![e.field("expression", r)?, e.field("operation", operation)?], Self::Key(r, position, _) => vec![e.field("distinct", r)?, e.field("key", position)?] }) }
}
/// `_fields(node)`'s kind: the class's kind, or UNSUPPORTED_VALUE outside `_ADAPTERS`.
pub(super) fn node_kind(ast: &pietto_ast::ast_nodes::Ast, raw: pietto_ast::ast_nodes::NodeId) -> R<&'static str> {
    match ast.kind(raw) {
        pietto_ast::ast_nodes::NodeKind::QueryDef => super::kind_query_def(ast, raw),
        pietto_ast::ast_nodes::NodeKind::TableDef => super::kind_table_def(ast, raw),
        pietto_ast::ast_nodes::NodeKind::SetRelationDef => Ok("set_relation_def"),
        pietto_ast::ast_nodes::NodeKind::SourceDef => Ok("source_def"),
        pietto_ast::ast_nodes::NodeKind::CallExpr => Ok("call_expr"),
        pietto_ast::ast_nodes::NodeKind::ConditionalExpr => Ok("conditional_expr"),
        pietto_ast::ast_nodes::NodeKind::MembershipExpr => Ok("membership_expr"),
        pietto_ast::ast_nodes::NodeKind::RelationExistsExpr => Ok("relation_exists_expr"),
        pietto_ast::ast_nodes::NodeKind::RelationScalarExpr => Ok("relation_scalar_expr"),
        pietto_ast::ast_nodes::NodeKind::RelationMembershipExpr => Ok("relation_membership_expr"),
        pietto_ast::ast_nodes::NodeKind::CastExpr => Ok("cast_expr"),
        pietto_ast::ast_nodes::NodeKind::SelectItem => Ok("select_item"),
        pietto_ast::ast_nodes::NodeKind::FromClause => super::kind_from_clause(ast, raw),
        pietto_ast::ast_nodes::NodeKind::NameExpr => Ok("name_expr"),
        pietto_ast::ast_nodes::NodeKind::LiteralExpr => Ok("literal_expr"),
        pietto_ast::ast_nodes::NodeKind::ShapeDef => Ok("shape_def"),
        pietto_ast::ast_nodes::NodeKind::FieldDef => Ok("field_def"),
        pietto_ast::ast_nodes::NodeKind::TypeExpr => Ok("type_expr"),
        pietto_ast::ast_nodes::NodeKind::DottedNameExpr => Ok("dotted_name_expr"),
        pietto_ast::ast_nodes::NodeKind::LetBinding => Ok("let_binding"),
        pietto_ast::ast_nodes::NodeKind::WhereClause => Ok("where_clause"),
        pietto_ast::ast_nodes::NodeKind::BinaryExpr => Ok("binary_expr"),
        pietto_ast::ast_nodes::NodeKind::ComparisonExpr => Ok("comparison_expr"),
        pietto_ast::ast_nodes::NodeKind::UnaryExpr => Ok("unary_expr"),
        pietto_ast::ast_nodes::NodeKind::BetweenExpr => Ok("between_expr"),
        pietto_ast::ast_nodes::NodeKind::IsNullExpr => Ok("is_null_expr"),
        pietto_ast::ast_nodes::NodeKind::LetClause => Ok("let_clause"),
        pietto_ast::ast_nodes::NodeKind::SetOperand => Ok("set_operand"),
        pietto_ast::ast_nodes::NodeKind::DistinctClause => Ok("distinct_clause"),
        pietto_ast::ast_nodes::NodeKind::OrderByClause => Ok("order_by_clause"),
        pietto_ast::ast_nodes::NodeKind::OrderItem => super::kind_order_item(ast, raw),
        pietto_ast::ast_nodes::NodeKind::LimitClause => Ok("limit_clause"),
        pietto_ast::ast_nodes::NodeKind::SetOperationBody => Ok("set_operation_body"),
        pietto_ast::ast_nodes::NodeKind::TypeArgument => Ok("type_argument"),
        pietto_ast::ast_nodes::NodeKind::UniqueDef => Ok("unique_def"),
        pietto_ast::ast_nodes::NodeKind::SatisfyingClause => Ok("satisfying_clause"),
        pietto_ast::ast_nodes::NodeKind::QualifyClause => Ok("qualify_clause"),
        pietto_ast::ast_nodes::NodeKind::GroupByItem => Ok("group_by_item"),
        pietto_ast::ast_nodes::NodeKind::WindowExpr => Ok("window_expr"),
        pietto_ast::ast_nodes::NodeKind::WindowSpec => Ok("window_spec"),
        pietto_ast::ast_nodes::NodeKind::WindowFrameBound => Ok("window_frame_bound"),
        pietto_ast::ast_nodes::NodeKind::AuthoredWindowFrame => Ok("authored_window_frame"),
        pietto_ast::ast_nodes::NodeKind::AuthoredWindowNullTreatment => Ok("authored_window_null_treatment"),
        pietto_ast::ast_nodes::NodeKind::JoinClause => super::kind_join_clause(ast, raw),
        pietto_ast::ast_nodes::NodeKind::JoinOnClause => Ok("join_on_clause"),
        pietto_ast::ast_nodes::NodeKind::RelationshipTemplate => Ok("relationship_template"),
        pietto_ast::ast_nodes::NodeKind::AnyExpr => Ok("any_expr"),
        pietto_ast::ast_nodes::NodeKind::JoinFilterClause => Ok("join_filter_clause"),
        pietto_ast::ast_nodes::NodeKind::RelationshipParameter => Ok("relationship_parameter"),
        pietto_ast::ast_nodes::NodeKind::QueryLetDeclaration => Ok("query_let_declaration"),
        pietto_ast::ast_nodes::NodeKind::FunctionDef => Ok("function_def"),
        pietto_ast::ast_nodes::NodeKind::NamedWindowDeclaration => Ok("named_window_declaration"),
        pietto_ast::ast_nodes::NodeKind::NamedWindowReference => Ok("named_window_reference"),
        pietto_ast::ast_nodes::NodeKind::RelationshipMetadata => Ok("relationship_metadata"),
        pietto_ast::ast_nodes::NodeKind::JoinTraversalStep => Ok("join_traversal_step"),
        pietto_ast::ast_nodes::NodeKind::RelationshipMatchClause => Ok("relationship_match_clause"),
        pietto_ast::ast_nodes::NodeKind::RelationshipEndpoint => Ok("relationship_endpoint"),
        pietto_ast::ast_nodes::NodeKind::AuthoredWindowNthDirection => Ok("authored_window_nth_direction"),
        pietto_ast::ast_nodes::NodeKind::TypeDef => Ok("type_def"),
        pietto_ast::ast_nodes::NodeKind::ImportItem => Ok("import_item"),
        pietto_ast::ast_nodes::NodeKind::ImportStatement => Ok("import_statement"),
        pietto_ast::ast_nodes::NodeKind::ExportItem => Ok("export_item"),
        pietto_ast::ast_nodes::NodeKind::ExportStatement => Ok("export_statement"),
        pietto_ast::ast_nodes::NodeKind::EnumDef => Ok("enum_def"),
        pietto_ast::ast_nodes::NodeKind::EnsureClause => Ok("ensure_clause"),
        pietto_ast::ast_nodes::NodeKind::Annotation => Ok("annotation"),
        _ => Err(super::unsupported()),
    }
}

/// `_fields(node)`'s fields for `kind`.
pub(super) fn node_fields(e: &mut Encoder<'_>, raw: pietto_ast::ast_nodes::NodeId, kind: &'static str) -> R<Vec<Field>> {
    let ast = e.ast;
    Ok(match ast.node(raw) {
        pietto_ast::ast_nodes::Node::QueryDef(n) => match kind { "query_def" => vec![e.span(raw)?, e.field("name", &n.name)?], "authored_any_query" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("from_clause", &n.from_clause)?, e.field("join_clauses", &n.join_clauses)?, e.field("join_filters", &n.join_filters)?, e.field("where_clause", &n.where_clause)?, e.field("let_clause", &n.let_clause)?, e.field("naming_declarations", &n.naming_declarations)?, e.field("select_items", &n.select_items)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::TableDef(n) => match kind { "table_def" => vec![e.span(raw)?, e.field("name", &n.name)?], "authored_any_table" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("from_clause", &n.from_clause)?, e.field("join_clauses", &n.join_clauses)?, e.field("join_filters", &n.join_filters)?, e.field("where_clause", &n.where_clause)?, e.field("let_clause", &n.let_clause)?, e.field("naming_declarations", &n.naming_declarations)?, e.field("select_items", &n.select_items)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::SetRelationDef(n) => match kind { "set_relation_def" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("kind", &n.kind)?, e.field("body", &n.body)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::SourceDef(n) => match kind { "source_def" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("shape_name", &n.shape_name)?, e.field("connector", &n.connector)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::CallExpr(n) => match kind { "call_expr" => vec![e.span(raw)?, e.field("callee", &n.callee)?, e.field("arguments", &n.arguments)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::ConditionalExpr(n) => match kind { "conditional_expr" => vec![e.span(raw)?, e.field("when_true", &n.when_true)?, e.field("condition", &n.condition)?, e.field("when_false", &n.when_false)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::MembershipExpr(n) => match kind { "membership_expr" => vec![e.span(raw)?, e.field("value", &n.value)?, e.field("options", &n.options)?, e.field("negated", &n.negated)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::RelationExistsExpr(n) => match kind { "relation_exists_expr" => vec![e.span(raw)?, e.field("relation_name", &n.relation_name)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::RelationScalarExpr(n) => match kind { "relation_scalar_expr" => vec![e.span(raw)?, e.field("relation_name", &n.relation_name)?, e.field("column_name", &n.column_name)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::RelationMembershipExpr(n) => match kind { "relation_membership_expr" => vec![e.span(raw)?, e.field("value", &n.value)?, e.field("relation_name", &n.relation_name)?, e.field("negated", &n.negated)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::CastExpr(n) => match kind { "cast_expr" => vec![e.span(raw)?, e.field("value", &n.value)?, e.field("target", &n.target)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::SelectItem(n) => match kind { "select_item" => vec![e.span(raw)?, e.field("alias", &n.alias)?, e.field("expression", &n.expression)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::FromClause(n) => match kind { "from_clause" => vec![e.span(raw)?, e.field("source_name", &n.source_name)?], "bound_from_clause" => vec![e.span(raw)?, e.field("source_name", &n.source_name)?, e.field("binding_name", &n.binding_name)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::NameExpr(n) => match kind { "name_expr" => vec![e.span(raw)?, e.field("name", &n.name)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::LiteralExpr(n) => match kind { "literal_expr" => vec![e.span(raw)?, e.field("value", &n.value)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::ShapeDef(n) => match kind { "shape_def" => vec![e.span(raw)?, e.field("name", &n.name)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::FieldDef(n) => match kind { "field_def" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("type_expr", &n.type_expr)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::TypeExpr(n) => match kind { "type_expr" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("arguments", &n.arguments)?, e.field("nullability", &n.nullability)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::DottedNameExpr(n) => match kind { "dotted_name_expr" => vec![e.span(raw)?, e.field("parts", &n.parts)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::LetBinding(n) => match kind { "let_binding" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("expression", &n.expression)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::WhereClause(n) => match kind { "where_clause" => vec![e.span(raw)?, e.field("expression", &n.expression)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::BinaryExpr(n) => match kind { "binary_expr" => vec![e.span(raw)?, e.field("left", &n.left)?, e.field("operator", &n.operator)?, e.field("right", &n.right)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::ComparisonExpr(n) => match kind { "comparison_expr" => vec![e.span(raw)?, e.field("left", &n.left)?, e.field("operator", &n.operator)?, e.field("right", &n.right)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::UnaryExpr(n) => match kind { "unary_expr" => vec![e.span(raw)?, e.field("operator", &n.operator)?, e.field("operand", &n.operand)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::BetweenExpr(n) => match kind { "between_expr" => vec![e.span(raw)?, e.field("value", &n.value)?, e.field("lower", &n.lower)?, e.field("upper", &n.upper)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::IsNullExpr(n) => match kind { "is_null_expr" => vec![e.span(raw)?, e.field("value", &n.value)?, e.field("negated", &n.negated)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::LetClause(n) => match kind { "let_clause" => vec![e.span(raw)?, e.field("bindings", &n.bindings)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::SetOperand(n) => match kind { "set_operand" => vec![e.span(raw)?, e.field("relation_name", &n.relation_name)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::DistinctClause(_) => match kind { "distinct_clause" => vec![e.span(raw)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::OrderByClause(n) => match kind { "order_by_clause" => vec![e.span(raw)?, e.field("items", &n.items)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::OrderItem(n) => match kind { "order_item" => vec![e.span(raw)?, e.field("expression", &n.expression)?, e.field("direction", &n.direction)?], "placed_order_item" => vec![e.span(raw)?, e.field("expression", &n.expression)?, e.field("direction", &n.direction)?, e.field("nulls", &n.nulls)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::LimitClause(n) => match kind { "limit_clause" => vec![e.span(raw)?, e.field("expression", &n.expression)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::SetOperationBody(n) => match kind { "set_operation_body" => vec![e.span(raw)?, e.field("kind", &n.kind)?, e.extra_span(raw, "operator_span", super::SpanField::span_ref(&n.operator_span))?, e.field("quantifier", &n.quantifier)?, e.extra_span(raw, "quantifier_span", super::SpanField::span_ref(&n.quantifier_span))?, e.field("operands", &n.operands)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::TypeArgument(n) => match kind { "type_argument" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("value", &n.value)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::UniqueDef(n) => match kind { "unique_def" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("field_names", &n.field_names)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::SatisfyingClause(n) => match kind { "satisfying_clause" => vec![e.span(raw)?, e.field("expression", &n.expression)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::QualifyClause(n) => match kind { "qualify_clause" => vec![e.span(raw)?, e.field("expression", &n.expression)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::GroupByItem(n) => match kind { "group_by_item" => vec![e.span(raw)?, e.field("key", &n.key)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::WindowExpr(n) => match kind { "window_expr" => vec![e.span(raw)?, e.field("call", &n.call)?, e.field("spec", &n.spec)?, e.field("identity", &(super::WindowIdentity(&n.identity, super::WindowOwner::Node(raw))))?, e.field("use_kind", &n.use_kind)?, e.field("base", &n.base)?, e.field("nth_direction", &n.nth_direction)?, e.field("null_treatment", &n.null_treatment)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::WindowSpec(n) => match kind { "window_spec" => vec![e.span(raw)?, e.field("partition_by", &n.partition_by)?, e.field("order_by", &n.order_by)?, e.field("frame", &n.frame)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::WindowFrameBound(n) => match kind { "window_frame_bound" => vec![e.field("kind", &n.kind)?, e.field("offset", &n.offset)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::AuthoredWindowFrame(n) => match kind { "authored_window_frame" => vec![e.field("kind", &n.kind)?, e.field("unit", &n.unit)?, e.field("start", &n.start)?, e.field("end", &n.end)?, e.field("exclusion", &n.exclusion)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::AuthoredWindowNullTreatment(n) => match kind { "authored_window_null_treatment" => vec![e.span(raw)?, e.field("kind", &n.kind)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::JoinClause(n) => match kind { "join_clause" => vec![e.span(raw)?, e.field("kind", &n.kind)?, e.field("target_relation_name", &n.target_relation_name)?, e.field("target_binding_name", &n.target_binding_name)?, e.field("source_binding_name", &n.source_binding_name)?, e.field("traversal_steps", &n.traversal_steps)?, e.field("on_clause", &n.on_clause)?], "named_join_clause" => vec![e.span(raw)?, e.field("kind", &n.kind)?, e.field("target_relation_name", &n.target_relation_name)?, e.field("target_binding_name", &n.target_binding_name)?, e.field("source_binding_name", &n.source_binding_name)?, e.field("traversal_steps", &n.traversal_steps)?, e.field("on_clause", &n.on_clause)?, e.field("uses_named_input", &n.uses_named_input)?, e.extra_span(raw, "target_binding_span", super::SpanField::span_ref(&n.target_binding_span))?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::JoinOnClause(n) => match kind { "join_on_clause" => vec![e.span(raw)?, e.field("expression", &n.expression)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::RelationshipTemplate(n) => match kind { "relationship_template" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("parameters", &n.parameters)?, e.field("body", &n.body)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::AnyExpr(n) => match kind { "any_expr" => vec![e.span(raw)?, e.field("predicate", &n.predicate)?, e.field("binding_name", &n.binding_name)?, e.extra_span(raw, "binding_span", super::SpanField::span_ref(&n.binding_span))?, e.field("relation_name", &n.relation_name)?, e.extra_span(raw, "relation_span", super::SpanField::span_ref(&n.relation_span))?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::JoinFilterClause(n) => match kind { "join_filter_clause" => vec![e.span(raw)?, e.field("expression", &n.expression)?, e.field("preceding_join_count", &n.preceding_join_count)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::RelationshipParameter(n) => match kind { "relationship_parameter" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("shape_name", &n.shape_name)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::QueryLetDeclaration(n) => match kind { "query_let_declaration" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("expression", &n.expression)?, e.extra_span(raw, "name_span", super::SpanField::span_ref(&n.name_span))?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::FunctionDef(n) => match kind { "function_def" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("parameters", &n.parameters)?, e.field("return_type", &n.return_type)?, e.field("body", &n.body)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::NamedWindowDeclaration(n) => match kind { "named_window_declaration" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("base", &n.base)?, e.field("spec", &n.spec)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::NamedWindowReference(n) => match kind { "named_window_reference" => vec![e.span(raw)?, e.field("name", &n.name)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::RelationshipMetadata(n) => match kind { "relationship_metadata" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("endpoints", &n.endpoints)?, e.field("base_match", &n.base_match)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::JoinTraversalStep(n) => match kind { "join_traversal_step" => vec![e.span(raw)?, e.field("relationship_name", &n.relationship_name)?, e.field("source_endpoint_role", &n.source_endpoint_role)?, e.field("target_endpoint_role", &n.target_endpoint_role)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::RelationshipMatchClause(n) => match kind { "relationship_match_clause" => vec![e.span(raw)?, e.field("expression", &n.expression)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::RelationshipEndpoint(n) => match kind { "relationship_endpoint" => vec![e.span(raw)?, e.field("local_name", &n.local_name)?, e.field("relation_name", &n.relation_name)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::AuthoredWindowNthDirection(n) => match kind { "authored_window_nth_direction" => vec![e.span(raw)?, e.field("kind", &n.kind)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::TypeDef(n) => match kind { "type_def" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("base", &n.base)?, e.field("ensures", &n.ensures)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::ImportItem(n) => match kind { "import_item" => vec![e.span(raw)?, e.field("declaration_kind", &n.declaration_kind)?, e.field("exported_name", &n.exported_name)?, e.field("local_name", &n.local_name)?, e.extra_span(raw, "declaration_kind_span", super::SpanField::span_ref(&n.declaration_kind_span))?, e.extra_span(raw, "exported_name_span", super::SpanField::span_ref(&n.exported_name_span))?, e.extra_span(raw, "local_name_span", super::SpanField::span_ref(&n.local_name_span))?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::ImportStatement(n) => match kind { "import_statement" => vec![e.span(raw)?, e.field("target", &n.target)?, e.extra_span(raw, "target_span", super::SpanField::span_ref(&n.target_span))?, e.field("items", &n.items)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::ExportItem(n) => match kind { "export_item" => vec![e.span(raw)?, e.field("declaration_kind", &n.declaration_kind)?, e.field("local_name", &n.local_name)?, e.extra_span(raw, "declaration_kind_span", super::SpanField::span_ref(&n.declaration_kind_span))?, e.extra_span(raw, "local_name_span", super::SpanField::span_ref(&n.local_name_span))?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::ExportStatement(n) => match kind { "export_statement" => vec![e.span(raw)?, e.field("items", &n.items)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::EnumDef(n) => match kind { "enum_def" => vec![e.span(raw)?, e.field("name", &n.name)?, e.field("members", &n.members)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::EnsureClause(n) => match kind { "ensure_clause" => vec![e.span(raw)?, e.field("expression", &n.expression)?], _ => return Err(super::unsupported()) },
        pietto_ast::ast_nodes::Node::Annotation(n) => match kind { "annotation" => vec![e.span(raw)?, e.field("name", &n.name)?], _ => return Err(super::unsupported()) },
        _ => return Err(super::unsupported()),
    })
}

/// A node's extra `*_span` fields, in field order.
pub(super) fn node_extra_spans(ast: &pietto_ast::ast_nodes::Ast, raw: pietto_ast::ast_nodes::NodeId) -> Vec<(&'static str, Option<&pietto_ast::ast_nodes::Span>)> {
    match ast.node(raw) {
        pietto_ast::ast_nodes::Node::AnyExpr(n) => vec![("binding_span", super::SpanField::span_ref(&n.binding_span)), ("relation_span", super::SpanField::span_ref(&n.relation_span))],
        pietto_ast::ast_nodes::Node::GeneratorExpr(n) => vec![("binding_span", super::SpanField::span_ref(&n.binding_span)), ("source_span", super::SpanField::span_ref(&n.source_span))],
        pietto_ast::ast_nodes::Node::ImportItem(n) => vec![("declaration_kind_span", super::SpanField::span_ref(&n.declaration_kind_span)), ("exported_name_span", super::SpanField::span_ref(&n.exported_name_span)), ("local_name_span", super::SpanField::span_ref(&n.local_name_span))],
        pietto_ast::ast_nodes::Node::ImportStatement(n) => vec![("target_span", super::SpanField::span_ref(&n.target_span))],
        pietto_ast::ast_nodes::Node::ExportItem(n) => vec![("declaration_kind_span", super::SpanField::span_ref(&n.declaration_kind_span)), ("local_name_span", super::SpanField::span_ref(&n.local_name_span))],
        pietto_ast::ast_nodes::Node::JoinClause(n) => vec![("target_binding_span", super::SpanField::span_ref(&n.target_binding_span))],
        pietto_ast::ast_nodes::Node::QueryLetDeclaration(n) => vec![("name_span", super::SpanField::span_ref(&n.name_span))],
        pietto_ast::ast_nodes::Node::SetOperationBody(n) => vec![("operator_span", super::SpanField::span_ref(&n.operator_span)), ("quantifier_span", super::SpanField::span_ref(&n.quantifier_span))],
        _ => Vec::new(),
    }
}
impl Enc for crate::_project::project_sql_plan::ProjectSQLCause { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::SetOperationBody(x) => x.enc(e, depth), Self::ValuesBody(x) => x.enc(e, depth), Self::ValuesColumn(x) => x.enc(e, depth), Self::ValuesRelationDef(x) => x.enc(e, depth), Self::TableFunctionFromClause(x) => x.enc(e, depth), Self::TableFunctionRelationDef(x) => x.enc(e, depth), Self::UnnestRelationDef(x) => x.enc(e, depth), Self::DistinctClause(x) => x.enc(e, depth), Self::OrderByClause(x) => x.enc(e, depth), Self::LimitClause(x) => x.enc(e, depth), Self::JoinOnClause(x) => x.enc(e, depth), Self::SourceDef(x) => x.enc(e, depth), Self::TableDef(x) => x.enc(e, depth), Self::QueryDef(x) => x.enc(e, depth), Self::SetRelationDef(x) => x.enc(e, depth), Self::FromClause(x) => x.enc(e, depth), Self::JoinClause(x) => x.enc(e, depth), Self::SetOperand(x) => x.enc(e, depth), Self::SelectItem(x) => x.enc(e, depth), Self::LetBinding(x) => x.enc(e, depth), Self::WhereClause(x) => x.enc(e, depth), Self::Expression(x) => x.enc(e, depth), Self::SatisfyingClause(x) => x.enc(e, depth), Self::GroupByItem(x) => x.enc(e, depth), Self::CaptureClause(x) => x.enc(e, depth), Self::QualifyClause(x) => x.enc(e, depth), Self::OrderItem(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan::ProjectSQLDemand { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLLiteralDemand(x) => x.enc(e, depth), Self::ProjectSQLSetDemand(x) => x.enc(e, depth), Self::ProjectSQLValuesDemand(x) => x.enc(e, depth), Self::ProjectSQLResultDemand(x) => x.enc(e, depth), Self::ProjectSQLSourceRealizationDemand(x) => x.enc(e, depth), Self::ProjectSQLExportRepresentationDemand(x) => x.enc(e, depth), Self::ProjectSQLExpressionDemand(x) => x.enc(e, depth), Self::ProjectSQLStageValueDemand(x) => x.enc(e, depth), Self::ProjectSQLFilterDemand(x) => x.enc(e, depth), Self::ProjectSQLScopeDemand(x) => x.enc(e, depth), Self::ProjectSQLJoinDemand(x) => x.enc(e, depth), Self::ProjectSQLAggregateDemand(x) => x.enc(e, depth), Self::ProjectSQLWindowDemand(x) => x.enc(e, depth), Self::ProjectSQLCollectionDemand(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan::ProjectSQLInputEdge { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRCrossRelationEdge(x) => x.enc(e, depth), Self::ProjectIRQueryBlockRelationInputEdge(x) => x.enc(e, depth), Self::ProjectIRSetOperandInput(x) => x.enc(e, depth), Self::ProjectIRJoinInputCorrespondence(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan::ProjectSQLOriginEvidence { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::Witness(x) => x.enc(e, depth), Self::Witness2(x) => x.enc(e, depth), Self::Witness3(x) => x.enc(e, depth), Self::Witness4(x) => x.enc(e, depth), Self::Witness5(x) => x.enc(e, depth), Self::Qualify(x) => x.enc(e, depth), Self::Witness6(x) => x.enc(e, depth), Self::Evidence(x) => x.enc(e, depth), Self::GroupKey(x) => x.enc(e, depth), Self::Output(x) => x.enc(e, depth), Self::Risk(x) => x.enc(e, depth), Self::ProjectSQLScalarEvidence(x) => x.enc(e, depth), Self::ProjectSQLJoinWitness(x) => x.enc(e, depth), Self::ProjectDeclarationOccurrence(x) => x.enc(e, depth), Self::ProjectIRQueryBlockEntry(x) => x.enc(e, depth), Self::ProjectCompletionDependency(x) => x.enc(e, depth), Self::ProjectExpressionBlockUse(x) => x.enc(e, depth), Self::ProjectCaptureUse(x) => x.enc(e, depth), Self::ProjectModuleSelectFact(x) => x.enc(e, depth), Self::ProjectIROutputFieldOccurrence(x) => x.enc(e, depth), Self::ProjectModuleLetBindingFact(x) => x.enc(e, depth), Self::ProjectModuleWhereFact(x) => x.enc(e, depth), Self::ProjectModuleSelectExpressionFact(x) => x.enc(e, depth), Self::ProjectNoJoinScalarExpression(x) => x.enc(e, depth), Self::ValueType(x) => x.enc(e, depth), Self::ProjectRowField(x) => x.enc(e, depth), Self::ProjectSQLCollect(x) => x.enc(e, depth), Self::ProjectSQLUnnest(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_aggregation::Aggregate { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectAggregateExpressionAnalysis(x) => x.enc(e, depth), Self::ProjectJoinedAggregateOccurrence(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_aggregation::Evidence { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectAggregateCompositionResultFact(x) => x.enc(e, depth), Self::ProjectAggregateExpressionAnalysis(x) => x.enc(e, depth), Self::ProjectConcreteJoinedNamespaceExpression(x) => x.enc(e, depth), Self::ProjectJoinedSatisfyingAnalysis(x) => x.enc(e, depth), Self::SatisfyingResultPredicateInfo(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_aggregation::GroupKey { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectGroupKeyFact(x) => x.enc(e, depth), Self::ProjectComputedGroupKeyFact(x) => x.enc(e, depth), Self::ProjectJoinedGroupKeyOccurrence(x) => x.enc(e, depth), Self::ProjectJoinedComputedGroupKeyOccurrence(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_aggregation::Output { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectAggregateSelectedResult(x) => x.enc(e, depth), Self::ProjectGroupedSelectedResult(x) => x.enc(e, depth), Self::ProjectJoinedStageOutputOccurrence(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_aggregation::Reference { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::Expression(x) => x.enc(e, depth), Self::ProjectModuleExpressionReferenceFact(x) => x.enc(e, depth), Self::ProjectJoinedNamespaceReferenceResolution(x) => x.enc(e, depth), Self::ProjectRelationClauseDependencyFact(x) => x.enc(e, depth), Self::ProjectJoinedSatisfyingOutputReference(x) => x.enc(e, depth), Self::ProjectJoinedSatisfyingAggregateReference(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_aggregation::ResultKey { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::GroupKey(x) => x.enc(e, depth), Self::SelectItem(x) => x.enc(e, depth), Self::CallExpr(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_aggregation::Risk { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinedGroupProtection(x) => x.enc(e, depth), Self::ProjectJoinedAggregateGrainLinkage(x) => x.enc(e, depth), Self::ProjectJoinedAggregatePairLinkage(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_aggregation::Witness { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLAggregation(x) => x.enc(e, depth), Self::ProjectSQLGroupKey(x) => x.enc(e, depth), Self::ProjectSQLAggregate(x) => x.enc(e, depth), Self::ProjectSQLAggregateProjection(x) => x.enc(e, depth), Self::ProjectSQLAggregateRisk(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_expressions::ProjectSQLExpression { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLLiteral(x) => x.enc(e, depth), Self::ProjectSQLBoundLiteral(x) => x.enc(e, depth), Self::ProjectSQLParameterRead(x) => x.enc(e, depth), Self::ProjectSQLReference(x) => x.enc(e, depth), Self::ProjectSQLJoinedReference(x) => x.enc(e, depth), Self::ProjectSQLMatchReference(x) => x.enc(e, depth), Self::ProjectSQLUnary(x) => x.enc(e, depth), Self::ProjectSQLBinary(x) => x.enc(e, depth), Self::ProjectSQLComparison(x) => x.enc(e, depth), Self::ProjectSQLIsNull(x) => x.enc(e, depth), Self::ProjectSQLBetween(x) => x.enc(e, depth), Self::ProjectSQLConditional(x) => x.enc(e, depth), Self::ProjectSQLMembership(x) => x.enc(e, depth), Self::ProjectSQLAny(x) => x.enc(e, depth), Self::ProjectSQLAnyReference(x) => x.enc(e, depth), Self::ProjectSQLRelationExists(x) => x.enc(e, depth), Self::ProjectSQLRelationScalar(x) => x.enc(e, depth), Self::ProjectSQLRelationMembership(x) => x.enc(e, depth), Self::ProjectSQLCapturedField(x) => x.enc(e, depth), Self::ProjectSQLCast(x) => x.enc(e, depth), Self::ProjectSQLScalarCall(x) => x.enc(e, depth), Self::ProjectSQLListOperation(x) => x.enc(e, depth), Self::ProjectSQLElementReference(x) => x.enc(e, depth), Self::ProjectSQLResultReference(x) => x.enc(e, depth), Self::ProjectSQLWindowReference(x) => x.enc(e, depth), Self::ProjectSQLAggregateArgumentCall(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_expressions::ProjectSQLOrdinaryEvidence { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectModuleLetBindingFact(x) => x.enc(e, depth), Self::ProjectModuleSelectExpressionFact(x) => x.enc(e, depth), Self::ProjectModuleWhereFact(x) => x.enc(e, depth), Self::ProjectNoJoinScalarExpression(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLOrdinaryEvidence(x) => x.enc(e, depth), Self::ProjectModuleNestedCarryFact(x) => x.enc(e, depth), Self::ProjectJoinedLetValue(x) => x.enc(e, depth), Self::ProjectConcreteJoinedNamespaceExpression(x) => x.enc(e, depth), Self::ProjectJoinCondition(x) => x.enc(e, depth), Self::Evidence(x) => x.enc(e, depth), Self::Qualify(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_expressions::ProjectSQLSite { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLExpressionSite(x) => x.enc(e, depth), Self::ProjectSQLJoinedSite(x) => x.enc(e, depth), Self::ProjectSQLMatchSite(x) => x.enc(e, depth), Self::ProjectSQLAggregateSite(x) => x.enc(e, depth), Self::ProjectSQLQualifySite(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_joins::ProjectSQLJoinWitness { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLJoin(x) => x.enc(e, depth), Self::ProjectSQLJoinInput(x) => x.enc(e, depth), Self::ProjectSQLJoinPort(x) => x.enc(e, depth), Self::ProjectSQLRelationshipMatch(x) => x.enc(e, depth), Self::ProjectSQLJoinTail(x) => x.enc(e, depth), Self::ProjectSQLSingleMatch(x) => x.enc(e, depth), Self::ProjectSQLSingleMatchProof(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_literals::ProjectSQLLiteralContext { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLSourceBinding(x) => x.enc(e, depth), Self::ProjectSQLPort(x) => x.enc(e, depth), Self::ProjectSQLSite(x) => x.enc(e, depth), Self::ProjectSQLWindowArgument(x) => x.enc(e, depth), Self::ProjectSQLWindowPolicy(x) => x.enc(e, depth), Self::ProjectSQLOrderItem(x) => x.enc(e, depth), Self::ProjectSQLResultLimit(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_literals::ProjectSQLLiteralEvidence { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRReusedEffectiveOutput(x) => x.enc(e, depth), Self::ProjectIROutputFieldOccurrence(x) => x.enc(e, depth), Self::ProjectResolvedModuleTypeReference(x) => x.enc(e, depth), Self::ProjectSQLScalarEvidence(x) => x.enc(e, depth), Self::ProjectSQLWindowArgument(x) => x.enc(e, depth), Self::ProjectSQLWindowPolicy(x) => x.enc(e, depth), Self::ProjectRelationOrderItem(x) => x.enc(e, depth), Self::ProjectRelationLimitOrProjectIRProvidedCardinalityUpperBound(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_literals::Witness { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLLiteralSite(x) => x.enc(e, depth), Self::ProjectSQLLiteralSlot(x) => x.enc(e, depth), Self::ProjectSQLFixedLiteralValue(x) => x.enc(e, depth), Self::ProjectSQLBindUse(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_requirements::ProjectSQLDemandSubkind { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLExpressionRole(x) => x.enc(e, depth), Self::ProjectSQLStageKind(x) => x.enc(e, depth), Self::ProjectSQLStagePortKind(x) => x.enc(e, depth), Self::ProjectSQLJoinDemandKind(x) => x.enc(e, depth), Self::ProjectSQLAggregateDemandKind(x) => x.enc(e, depth), Self::ProjectSQLWindowDemandKind(x) => x.enc(e, depth), Self::ProjectSQLResultDemandKind(x) => x.enc(e, depth), Self::ProjectSQLSetDemandKind(x) => x.enc(e, depth), Self::ProjectSQLValuesDemandKind(x) => x.enc(e, depth), Self::ProjectSQLLiteralTag(x) => x.enc(e, depth), Self::ProjectSQLCollectionDemandKind(x) => x.enc(e, depth), Self::None => e.absent(), } } }
impl Enc for crate::_project::project_sql_plan_results::ProjectSQLResultPortKey { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::Port(x) => x.enc(e, depth), Self::Stage(x) => x.enc(e, depth), Self::OrderKey(x) => x.enc(e, depth), Self::ValuesField(x) => x.enc(e, depth), Self::SetField(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_results::Witness { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLResultBoundary(x) => x.enc(e, depth), Self::ProjectSQLResultPort(x) => x.enc(e, depth), Self::ProjectSQLDistinct(x) => x.enc(e, depth), Self::ProjectSQLQuotientField(x) => x.enc(e, depth), Self::ProjectSQLOrder(x) => x.enc(e, depth), Self::ProjectSQLOrderItem(x) => x.enc(e, depth), Self::ProjectSQLOrderExpression(x) => x.enc(e, depth), Self::ProjectSQLOrderUse(x) => x.enc(e, depth), Self::ProjectSQLHiddenOrderRequirement(x) => x.enc(e, depth), Self::ProjectSQLResultLimit(x) => x.enc(e, depth), Self::ProjectSQLResultExport(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_sets::Witness { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLSetBody(x) => x.enc(e, depth), Self::ProjectSQLSetOperand(x) => x.enc(e, depth), Self::ProjectSQLSetInput(x) => x.enc(e, depth), Self::ProjectSQLSetColumn(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_source_maps::SourceEvidence { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::Origin(x) => x.enc(e, depth), Self::Cause(x) => x.enc(e, depth), Self::PredicateCall(x) => x.enc(e, depth), Self::PredicateArgument(x) => x.enc(e, depth), Self::PredicateExpression(x) => x.enc(e, depth), Self::AnyUse(x) => x.enc(e, depth), Self::AnyValue(x) => x.enc(e, depth), Self::Reference(x) => x.enc(e, depth), Self::Import(x) => x.enc(e, depth), Self::Facade(x) => x.enc(e, depth), Self::Declaration(x) => x.enc(e, depth), Self::ReferenceAttribution(x) => x.enc(e, depth), Self::RowField(x) => x.enc(e, depth), Self::Source(x) => x.enc(e, depth), Self::Window(x) => x.enc(e, depth), Self::NamedWindowBase(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_values::Witness { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLValuesBody(x) => x.enc(e, depth), Self::ProjectSQLValuesColumn(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_windows::FrameValue { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::FrameValueWindowSemanticFact(x) => x.enc(e, depth), Self::FrameValueWindowComputation(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_windows::InputContext { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::WindowComputationInput(x) => x.enc(e, depth), Self::ProjectNoJoinWindowInput(x) => x.enc(e, depth), Self::ProjectJoinedWindowInputNamespace(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_windows::InputUse { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::WindowDependencyOccurrence(x) => x.enc(e, depth), Self::ProjectWindowDependencyOccurrence(x) => x.enc(e, depth), Self::ProjectNoJoinHiddenWindowInputUse(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_windows::Navigation { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::NavigationWindowSemanticFact(x) => x.enc(e, depth), Self::NavigationWindowComputation(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_windows::Qualify { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectNoJoinQualify(x) => x.enc(e, depth), Self::ProjectConcreteJoinedQualify(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_windows::Reference { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectNoJoinQualifyReferenceResolution(x) => x.enc(e, depth), Self::ProjectQualifyReferenceResolution(x) => x.enc(e, depth), Self::ProjectNoJoinHiddenWindowComputation(x) => x.enc(e, depth), Self::ProjectConcreteWindowComputation(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_windows::Selected { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectModuleWindowOutputFact(x) => x.enc(e, depth), Self::ProjectSelectedWindowResultBinding(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_windows::Source { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectModuleWindowOutputFact(x) => x.enc(e, depth), Self::ProjectConcreteWindowComputation(x) => x.enc(e, depth), Self::ProjectNoJoinHiddenWindowComputation(x) => x.enc(e, depth), } } }
impl Enc for crate::_project::project_sql_plan_windows::Witness { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLWindow(x) => x.enc(e, depth), Self::ProjectSQLWindowUse(x) => x.enc(e, depth), Self::ProjectSQLWindowArgument(x) => x.enc(e, depth), Self::ProjectSQLWindowPolicy(x) => x.enc(e, depth), Self::ProjectSQLWindowProjection(x) => x.enc(e, depth), } } }
impl Enc for crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::LetBinding(x) => x.enc(e, depth), Self::WhereClause(x) => x.enc(e, depth), Self::SelectItem(x) => x.enc(e, depth), Self::OrderItem(x) => x.enc(e, depth), } } }
impl Enc for crate::py::MappingGapOrProjectSQLLiteralRequirement { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::MappingGap(x) => x.enc(e, depth), Self::ProjectSQLLiteralRequirement(x) => x.enc(e, depth), } } }
impl Enc for crate::py::NameExprOrDottedNameExpr { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::NameExpr(x) => x.enc(e, depth), Self::DottedNameExpr(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectAggregateGroupedClauseReadiness(x) => x.enc(e, depth), Self::ProjectConcreteJoinedAggregation(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectIRAggregateEvaluationContextOrProjectIRQueryBlockAggregateEvaluationContextEtc1c252f { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRAggregateEvaluationContext(x) => x.enc(e, depth), Self::ProjectIRQueryBlockAggregateEvaluationContext(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectIREffectEvidenceOrProjectIRQueryBlockEffectEvidence { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIREffectEvidence(x) => x.enc(e, depth), Self::ProjectIRQueryBlockEffectEvidence(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRLogicalOperatorOccurrence(x) => x.enc(e, depth), Self::ProjectIRQueryBlockOperatorOccurrence(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIROutputFieldOccurrence(x) => x.enc(e, depth), Self::ProjectIRJoinedRowField(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectIRProvidedEvaluationPolicyOrProjectIRQueryBlockWindowPolicyEtcfa6346 { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRProvidedEvaluationPolicy(x) => x.enc(e, depth), Self::ProjectIRQueryBlockWindowPolicy(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRQueryBlockResultProperties(x) => x.enc(e, depth), Self::ProjectIRPropertyStage(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectJoinConditionFieldOrProjectIROutputFieldOccurrenceEtcaab6cf { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinConditionField(x) => x.enc(e, depth), Self::ProjectIROutputFieldOccurrence(x) => x.enc(e, depth), Self::ProjectIRJoinedRowField(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155 { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinedLetValue(x) => x.enc(e, depth), Self::ProjectConcreteJoinedNamespaceExpression(x) => x.enc(e, depth), Self::ProjectModuleNestedCarryFact(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29 { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinedNamespaceReferenceResolution(x) => x.enc(e, depth), Self::ProjectScalarReferenceResolution(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectJoinedSatisfyingAnalysisOrSatisfyingResultPredicateInfo { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinedSatisfyingAnalysis(x) => x.enc(e, depth), Self::SatisfyingResultPredicateInfo(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectRelationLimitOrProjectIRProvidedCardinalityUpperBound { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectRelationLimit(x) => x.enc(e, depth), Self::ProjectIRProvidedCardinalityUpperBound(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectRowFieldOrLetBindingEtc4210bf { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectRowField(x) => x.enc(e, depth), Self::LetBinding(x) => x.enc(e, depth), Self::ProjectScalarEnvironmentField(x) => x.enc(e, depth), Self::ProjectJoinedLetOccurrence(x) => x.enc(e, depth), Self::ResultKey(x) => x.enc(e, depth), Self::Source(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectRowFieldOrValueType { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectRowField(x) => x.enc(e, depth), Self::ValueType(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectSQLBoundaryOrProjectSQLJoinTail { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLBoundary(x) => x.enc(e, depth), Self::ProjectSQLJoinTail(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLExpressionSite(x) => x.enc(e, depth), Self::ProjectSQLJoinedSite(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLExpressionSite(x) => x.enc(e, depth), Self::ProjectSQLJoinedSite(x) => x.enc(e, depth), Self::ProjectSQLAggregateSite(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLExpressionSite(x) => x.enc(e, depth), Self::ProjectSQLJoinedSite(x) => x.enc(e, depth), Self::ProjectSQLAggregateSite(x) => x.enc(e, depth), Self::ProjectSQLQualifySite(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectSQLPlanOrProjectSQLPlanUnavailable { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLPlan(x) => x.enc(e, depth), Self::ProjectSQLPlanUnavailable(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectSQLPlanScopeOrProjectSQLPlanRef { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLPlanScope(x) => x.enc(e, depth), Self::ProjectSQLPlanRef(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectSQLPortOrProjectSQLResultPort { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLPort(x) => x.enc(e, depth), Self::ProjectSQLResultPort(x) => x.enc(e, depth), } } }
impl Enc for crate::py::ProjectSQLSourceMapEntryOrProjectSQLMappedSubject { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSQLSourceMapEntry(x) => x.enc(e, depth), Self::ProjectSQLMappedSubject(x) => x.enc(e, depth), } } }
impl Enc for crate::py::SelectItemOrSatisfyingClause { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::SelectItem(x) => x.enc(e, depth), Self::SatisfyingClause(x) => x.enc(e, depth), } } }
impl Enc for crate::py::SpanOrSourceLocation { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::Span(x) => x.enc(e, depth), Self::SourceLocation(x) => x.enc(e, depth), } } }
impl Enc for crate::py::WindowInputBindingOrProjectJoinedWindowInputBinding { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::WindowInputBinding(x) => x.enc(e, depth), Self::ProjectJoinedWindowInputBinding(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectGroupKeyFact(x) => x.enc(e, depth), Self::ProjectComputedGroupKeyFact(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::model::ProjectAnyAggregateResultFact { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectAggregateResultFact(x) => x.enc(e, depth), Self::ProjectAggregateCompositionResultFact(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::module_attribution::_ReferenceSite { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::TypeExpr(x) => x.enc(e, depth), Self::SourceDef(x) => x.enc(e, depth), Self::FromClause(x) => x.enc(e, depth), Self::SelectItem(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::module_catalog::RelationReadExpression { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::AnyExpr(x) => x.enc(e, depth), Self::CollectRelationExpr(x) => x.enc(e, depth), Self::RelationExistsExpr(x) => x.enc(e, depth), Self::RelationMembershipExpr(x) => x.enc(e, depth), Self::RelationScalarExpr(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_current_join_inputs::ProjectCurrentInputAuthority { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectEffectiveJoinInputAuthority(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_current_join_inputs::ProjectCurrentSourceField { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIROutputFieldOccurrence(x) => x.enc(e, depth), Self::ProjectCurrentInputField(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_final_outputs::ProjectCompletedOutputSource { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectConcreteJoinedNamespaceExpression(x) => x.enc(e, depth), Self::ProjectJoinedStageOutputOccurrence(x) => x.enc(e, depth), Self::ProjectSelectedWindowResultBinding(x) => x.enc(e, depth), Self::ProjectNoJoinScalarExpression(x) => x.enc(e, depth), Self::ProjectNoJoinGroupedOutput(x) => x.enc(e, depth), Self::ProjectModuleWindowOutputFact(x) => x.enc(e, depth), Self::ProjectModuleCollectReadFact(x) => x.enc(e, depth), Self::ProjectModuleNestedCarryFact(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectExistingEffectiveOutput(x) => x.enc(e, depth), Self::ProjectCompletedEffectiveOutput(x) => x.enc(e, depth), Self::ProjectCompletedSetOutput(x) => x.enc(e, depth), Self::ProjectCompletedValuesOutput(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_final_outputs::ProjectFinalOutputRoot { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectConcreteJoinedQualify(x) => x.enc(e, depth), Self::ProjectConcreteNoJoinReplay(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_final_outputs::ProjectGroupedRowDomainBasis { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinedGroupKeyOccurrence(x) => x.enc(e, depth), Self::ProjectJoinedComputedGroupKeyOccurrence(x) => x.enc(e, depth), Self::ProjectRelationClauseDependencyFact(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_final_outputs::ProjectNoJoinQualifyCandidate { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::WindowInputBinding(x) => x.enc(e, depth), Self::ProjectModuleWindowOutputFact(x) => x.enc(e, depth), Self::SelectItem(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_final_outputs::ProjectPreservedRowDomainAuthority { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRProvidedIntrinsicGrain(x) => x.enc(e, depth), Self::ProjectCompletedRowDomain(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_final_outputs::ProjectRelationOrderSource { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectModuleSelectFact(x) => x.enc(e, depth), Self::ProjectConcreteJoinedNamespaceExpression(x) => x.enc(e, depth), Self::ProjectJoinedWindowInputBinding(x) => x.enc(e, depth), Self::ProjectSelectedWindowResultBinding(x) => x.enc(e, depth), Self::ProjectNoJoinScalarExpression(x) => x.enc(e, depth), Self::ProjectModuleClauseDependencyFact(x) => x.enc(e, depth), Self::ProjectModuleWindowOutputFact(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_final_outputs::ProjectRetainedTarget { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::EnvironmentField(x) => x.enc(e, depth), Self::LetValue(x) => x.enc(e, depth), Self::Expression(x) => x.enc(e, depth), Self::RowField(x) => x.enc(e, depth), Self::StageOutput(x) => x.enc(e, depth), Self::SelectItem(x) => x.enc(e, depth), Self::GroupByItem(x) => x.enc(e, depth), Self::SelectedWindow(x) => x.enc(e, depth), Self::WindowOutput(x) => x.enc(e, depth), Self::CollectRead(x) => x.enc(e, depth), Self::NestedCarry(x) => x.enc(e, depth), Self::LetBinding(x) => x.enc(e, depth), Self::LetOccurrence(x) => x.enc(e, depth), Self::JoinedWindowInput(x) => x.enc(e, depth), Self::ClauseDependency(x) => x.enc(e, depth), Self::None => e.absent(), } } }
impl Enc for pietto_project_core::_project::project_grain::ProjectBaseGrainFactorIdentity { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSourceGrainFactorIdentity(x) => x.enc(e, depth), Self::ProjectGroupedGrainFactorIdentity(x) => x.enc(e, depth), Self::ProjectDistinctGrainFactorIdentity(x) => x.enc(e, depth), Self::ProjectSetGrainFactorIdentity(x) => x.enc(e, depth), Self::ProjectRelationGrainFactorIdentity(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_grain::ProjectGrainFactorIdentity { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSourceGrainFactorIdentity(x) => x.enc(e, depth), Self::ProjectGroupedGrainFactorIdentity(x) => x.enc(e, depth), Self::ProjectDistinctGrainFactorIdentity(x) => x.enc(e, depth), Self::ProjectSetGrainFactorIdentity(x) => x.enc(e, depth), Self::ProjectRelationGrainFactorIdentity(x) => x.enc(e, depth), Self::ProjectJoinGrainFactorIdentity(x) => x.enc(e, depth), Self::CompiledGrainFactorIdentity(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_ir::ProjectIROutputAnchor { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRRelationAnchor(x) => x.enc(e, depth), Self::ProjectIRFieldAnchor(x) => x.enc(e, depth), Self::ProjectIRStageFieldAnchor(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_ir::ProjectIRUseAnchor { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRResolvedRelationAnchor(x) => x.enc(e, depth), Self::ProjectIRResolvedFieldAnchor(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_ir_properties::ProjectIRCurrentOutput { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRScalarFieldOutput(x) => x.enc(e, depth), Self::ProjectIRStageScalarFieldOutput(x) => x.enc(e, depth), Self::ProjectIRRelationRowOutput(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_ir_properties::ProjectIRProvidedProperty { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRProvidedOutputShape(x) => x.enc(e, depth), Self::ProjectIRProvidedBagMultiplicity(x) => x.enc(e, depth), Self::ProjectIRProvidedClosedBindings(x) => x.enc(e, depth), Self::ProjectIRProvidedRelationOrdering(x) => x.enc(e, depth), Self::ProjectIRProvidedLocalGrainEvidence(x) => x.enc(e, depth), Self::ProjectIRProvidedCardinalityUpperBound(x) => x.enc(e, depth), Self::ProjectIRProvidedEvaluationPolicy(x) => x.enc(e, depth), Self::ProjectIRUnavailableProvidedProperty(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRRelationRowOutput(x) => x.enc(e, depth), Self::ProjectIRJoinRowOutput(x) => x.enc(e, depth), Self::ProjectIRRelationalRowOutputExtension(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::Key(x) => x.enc(e, depth), Self::Fd(x) => x.enc(e, depth), Self::CandidateKeyFact(x) => x.enc(e, depth), Self::GroupedContext(x) => x.enc(e, depth), Self::Opaque(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAnyGroupKey { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinedGroupKeyOccurrence(x) => x.enc(e, depth), Self::ProjectJoinedComputedGroupKeyOccurrence(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingReference { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinedSatisfyingOutputReference(x) => x.enc(e, depth), Self::ProjectJoinedSatisfyingAggregateReference(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_joined_qualify::ProjectQualifyReferenceCandidate { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinedWindowInputBinding(x) => x.enc(e, depth), Self::ProjectSelectedWindowResultBinding(x) => x.enc(e, depth), Self::SelectItem(x) => x.enc(e, depth), Self::ProjectJoinedLetValue(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_joined_windows::_Computation { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::WindowComputationAnalysis(x) => x.enc(e, depth), Self::AggregateWindowComputation(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_relationship_predicates::ProjectPredicateArgumentBinding { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectRelationBindingOccurrence(x) => x.enc(e, depth), Self::ProjectResolvedModuleRelationReference(x) => x.enc(e, depth), Self::ProjectAnyRowBinding(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinedLetReferenceResolution(x) => x.enc(e, depth), Self::ProjectScalarReferenceResolution(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_scalar_references::ProjectScalarSourceField { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRRowField(x) => x.enc(e, depth), Self::ProjectIRStageRowField(x) => x.enc(e, depth), Self::ProjectIRJoinedRowField(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::_project::project_single_match::ProjectSingleMatchRoot { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::Entry(x) => x.enc(e, depth), Self::JoinInputUse(x) => x.enc(e, depth), Self::JoinedAggregation(x) => x.enc(e, depth), Self::NoJoinReplay(x) => x.enc(e, depth), Self::LogicalOperator(x) => x.enc(e, depth), Self::RelationLimit(x) => x.enc(e, depth), Self::Condition(x) => x.enc(e, depth), Self::KeyMatch(x) => x.enc(e, depth), Self::Key(x) => x.enc(e, depth), Self::Equality(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::Definition(x) => x.enc(e, depth), Self::ValuesRelationDef(x) => x.enc(e, depth), Self::TableFunctionRelationDef(x) => x.enc(e, depth), Self::UnnestRelationDef(x) => x.enc(e, depth), Self::RelationshipTemplate(x) => x.enc(e, depth), Self::ConstantDef(x) => x.enc(e, depth), Self::ModelDef(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::FromClauseOrJoinClause { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::FromClause(x) => x.enc(e, depth), Self::JoinClause(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::GroupByItemOrExpressionOrOrderItem { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::GroupByItem(x) => x.enc(e, depth), Self::Expression(x) => x.enc(e, depth), Self::OrderItem(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::GroupByItemOrOrderItemOrNameExprOrCallExpr { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::GroupByItem(x) => x.enc(e, depth), Self::OrderItem(x) => x.enc(e, depth), Self::NameExpr(x) => x.enc(e, depth), Self::CallExpr(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::NameExprOrDottedNameExpr { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::NameExpr(x) => x.enc(e, depth), Self::DottedNameExpr(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectAggregateResultFactOrProjectAggregateLeafFact { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectAggregateResultFact(x) => x.enc(e, depth), Self::ProjectAggregateLeafFact(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectAnyFieldOrProjectAnyLetValue { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectAnyField(x) => x.enc(e, depth), Self::ProjectAnyLetValue(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectAnyGroupKeyFactOrSelectItem { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectAnyGroupKeyFact(x) => x.enc(e, depth), Self::SelectItem(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectAnyRowBinding(x) => x.enc(e, depth), Self::ProjectRelationBindingOccurrence(x) => x.enc(e, depth), Self::ProjectResolvedModuleRelationReference(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectCompletedOutputField(x) => x.enc(e, depth), Self::ProjectRowEquivalenceInput(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectConcreteJoinedAggregationOrProjectConcreteJoinedWindowStageEtc863fda { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectConcreteJoinedAggregation(x) => x.enc(e, depth), Self::ProjectConcreteJoinedWindowStage(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectDeclarationOccurrenceOrProjectImportedExportCandidate { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectDeclarationOccurrence(x) => x.enc(e, depth), Self::ProjectImportedExportCandidate(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectIRProvidedNullExtensionOrProjectIRJoinUnavailableProperty { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRProvidedNullExtension(x) => x.enc(e, depth), Self::ProjectIRJoinUnavailableProperty(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRScalarFieldOutput(x) => x.enc(e, depth), Self::ProjectIRStageScalarFieldOutput(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectJoinedLetValueOrProjectRelationLetScopeFacts { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinedLetValue(x) => x.enc(e, depth), Self::ProjectRelationLetScopeFacts(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectJoinedWindowInputNamespaceOrProjectJoinedWindowInputBindingEtcfe7e2a { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinedWindowInputNamespace(x) => x.enc(e, depth), Self::ProjectJoinedWindowInputBinding(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectModuleExpressionReferenceFactOrProjectScalarReferenceResolutionEtc47d45b { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectModuleSelectFact(x) => x.enc(e, depth), Self::ProjectModuleExpressionReferenceFact(x) => x.enc(e, depth), Self::ProjectScalarReferenceResolution(x) => x.enc(e, depth), Self::ProjectJoinedLetReferenceResolution(x) => x.enc(e, depth), Self::ProjectModuleClauseDependencyFact(x) => x.enc(e, depth), Self::ProjectModuleWindowOutputFact(x) => x.enc(e, depth), Self::ProjectJoinedWindowInputBinding(x) => x.enc(e, depth), Self::ProjectSelectedWindowResultBinding(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectResolvedModuleRelationReference(x) => x.enc(e, depth), Self::ProjectRelationBindingOccurrence(x) => x.enc(e, depth), Self::ProjectResolvedSetOperand(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectRowFieldOrLetBindingOrSelectItem { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectRowField(x) => x.enc(e, depth), Self::LetBinding(x) => x.enc(e, depth), Self::SelectItem(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7 { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectRowField(x) => x.enc(e, depth), Self::ProjectJoinConditionField(x) => x.enc(e, depth), Self::ProjectScalarEnvironmentField(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::Role { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectModuleFactOccurrenceRole(x) => x.enc(e, depth), Self::ProjectModuleWhereReferenceRole(x) => x.enc(e, depth), Self::ProjectModuleOrderReferenceRole(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::SelectItemOrGroupByItem { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::SelectItem(x) => x.enc(e, depth), Self::GroupByItem(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::TableDefOrQueryDef { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::TableDef(x) => x.enc(e, depth), Self::QueryDef(x) => x.enc(e, depth), } } }
impl Enc for pietto_project_core::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::WindowComputationAnalysis(x) => x.enc(e, depth), Self::AggregateWindowComputation(x) => x.enc(e, depth), Self::WindowComputationUnsupported(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRActiveRowOutput { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRRelationRowOutput(x) => x.enc(e, depth), Self::ProjectIRQueryBlockRowOutput(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRAggregateGroupKey { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinedAnyGroupKey(x) => x.enc(e, depth), Self::ProjectRelationClauseDependencyFact(x) => x.enc(e, depth), Self::GroupByItem(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRAggregateOutput { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectJoinedStageOutputOccurrence(x) => x.enc(e, depth), Self::ProjectRowField(x) => x.enc(e, depth), Self::ProjectAnyAggregateResultFact(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRReusedEffectiveOutput(x) => x.enc(e, depth), Self::ProjectIRReboundExistingOutput(x) => x.enc(e, depth), Self::ProjectIRCompletedQueryBlockOutput(x) => x.enc(e, depth), Self::ProjectIRCompletedSetOperationOutput(x) => x.enc(e, depth), Self::ProjectIRCompletedValuesOutput(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockAggregateOperator { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRLogicalOperatorOccurrence(x) => x.enc(e, depth), Self::ProjectIRQueryBlockOperatorOccurrence(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockCardinality { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRProvidedCardinalityUpperBound(x) => x.enc(e, depth), Self::ProjectRelationLimit(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEffectOutput { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRQueryBlockRowOutput(x) => x.enc(e, depth), Self::ProjectIRQueryBlockScalarOutput(x) => x.enc(e, depth), Self::ProjectIRJoinRowOutput(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRReusedEffectiveOutput(x) => x.enc(e, depth), Self::ProjectIRReboundExistingOutput(x) => x.enc(e, depth), Self::ProjectIRCompletedQueryBlockOutput(x) => x.enc(e, depth), Self::ProjectIRCompletedSetOperationOutput(x) => x.enc(e, depth), Self::ProjectIRCompletedValuesOutput(x) => x.enc(e, depth), Self::ProjectIRQueryBlockTerminal(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorEvidence { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectConcreteJoinedRowFilter(x) => x.enc(e, depth), Self::ProjectConcreteJoinedAggregation(x) => x.enc(e, depth), Self::ProjectJoinedSatisfyingAnalysis(x) => x.enc(e, depth), Self::ProjectIRQueryBlockWindowEvidence(x) => x.enc(e, depth), Self::ProjectConcreteJoinedQualify(x) => x.enc(e, depth), Self::ProjectConcreteNoJoinReplay(x) => x.enc(e, depth), Self::ProjectCompletedEffectiveOutput(x) => x.enc(e, depth), Self::ProjectRelationOrdering(x) => x.enc(e, depth), Self::ProjectRelationLimit(x) => x.enc(e, depth), Self::ProjectIRDistinctComparison(x) => x.enc(e, depth), Self::ProjectCompletedSetOutput(x) => x.enc(e, depth), Self::ProjectCompletedValuesOutput(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorKind { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRLogicalOperatorKind(x) => x.enc(e, depth), Self::ProjectIRQueryBlockOperatorExtensionKind(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOutputEffect { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIREffectEvidence(x) => x.enc(e, depth), Self::ProjectIRQueryBlockEffectEvidence(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRelationOrdering { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectIRProvidedRelationOrdering(x) => x.enc(e, depth), Self::ProjectRelationOrdering(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockWindowHiddenEvidence { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectConcreteWindowComputation(x) => x.enc(e, depth), Self::ProjectNoJoinHiddenWindowComputation(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockWindowSelectedEvidence { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectConcreteWindowComputation(x) => x.enc(e, depth), Self::ProjectModuleWindowOutputFact(x) => x.enc(e, depth), } } }
impl Enc for pietto_qbir::py::ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtc4531f8 { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ProjectSelectedWindowResultBinding(x) => x.enc(e, depth), Self::ProjectModuleWindowOutputFact(x) => x.enc(e, depth), Self::ProjectCompletedOutputField(x) => x.enc(e, depth), } } }
impl Enc for pietto_semantic::py::JoinFilterClauseOrWhereClause { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::JoinFilterClause(x) => x.enc(e, depth), Self::WhereClause(x) => x.enc(e, depth), } } }
impl Enc for pietto_semantic::py::LiteralExprOrParameterRefExpr { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::LiteralExpr(x) => x.enc(e, depth), Self::ParameterRefExpr(x) => x.enc(e, depth), } } }
impl Enc for pietto_semantic::py::NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::NameExpr(x) => x.enc(e, depth), Self::DottedNameExpr(x) => x.enc(e, depth), Self::LiteralExpr(x) => x.enc(e, depth), Self::ParameterRefExpr(x) => x.enc(e, depth), } } }
impl Enc for pietto_semantic::py::NamedWindowOccurrenceOrWindowUseOccurrence { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::NamedWindowOccurrence(x) => x.enc(e, depth), Self::WindowUseOccurrence(x) => x.enc(e, depth), } } }
impl Enc for pietto_semantic::py::SourceDefOrTableDefOrQueryDef { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::SourceDef(x) => x.enc(e, depth), Self::TableDef(x) => x.enc(e, depth), Self::QueryDef(x) => x.enc(e, depth), } } }
impl Enc for pietto_semantic::py::TableDefOrQueryDef { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::TableDef(x) => x.enc(e, depth), Self::QueryDef(x) => x.enc(e, depth), } } }
impl Enc for pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ValidatedFrame(x) => x.enc(e, depth), Self::ValidatedFrameNotApplicable(x) => x.enc(e, depth), } } }
impl Enc for pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionResult { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::CapabilityProfileCompositionSuccess(x) => x.enc(e, depth), Self::CapabilityProfileCompositionBlocked(x) => x.enc(e, depth), } } }
impl Enc for pietto_semantic::semantic::capability_lookup::CapabilityLookupResult { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::Found(x) => x.enc(e, depth), Self::Absent(x) => x.enc(e, depth), Self::Unknown(x) => x.enc(e, depth), Self::Conflict(x) => x.enc(e, depth), } } }
impl Enc for pietto_semantic::semantic::extension_catalog::_ExtensionCatalogEntry { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ExtensionNativeTypeCatalogEntry(x) => x.enc(e, depth), Self::ExtensionScalarFunctionCatalogEntry(x) => x.enc(e, depth), Self::ExtensionAggregateCatalogEntry(x) => x.enc(e, depth), Self::ExtensionOperatorCatalogEntry(x) => x.enc(e, depth), Self::ExtensionCastCatalogEntry(x) => x.enc(e, depth), } } }
impl Enc for pietto_semantic::semantic::extension_catalog::_ExtensionCatalogLookupIdentity { fn enc(&self, e: &mut Encoder<'_>, depth: usize) -> R<Value> { match self { Self::ExtensionCatalogTypeReference(x) => x.enc(e, depth), Self::PostgreSQLCallableIdentity(x) => x.enc(e, depth), Self::PostgreSQLOperatorIdentity(x) => x.enc(e, depth), Self::PostgreSQLCastIdentity(x) => x.enc(e, depth), } } }
impl Portable for crate::_project::project_sql_plan::ProjectSQLPlanUnavailable { fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan::ProjectSQLPlanUnavailable" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLCapturedField { fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLCapturedField" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLElementReference { fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLElementReference" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLListOperation { fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLListOperation" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for crate::_project::project_sql_plan_expressions::ProjectSQLParameterRead { fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_expressions::ProjectSQLParameterRead" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for crate::_project::project_sql_plan_nested::ProjectSQLCollect { fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_nested::ProjectSQLCollect" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for crate::_project::project_sql_plan_nested::ProjectSQLCollectionDemand { fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_nested::ProjectSQLCollectionDemand" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for crate::_project::project_sql_plan_nested::ProjectSQLUnnest { fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_nested::ProjectSQLUnnest" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for crate::_project::project_sql_plan_values::ProjectSQLValuesDemand { fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_values::ProjectSQLValuesDemand" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::model::ProjectSymbol { fn type_key(&self) -> &'static str { "pietto_project_core::_project::model::ProjectSymbol" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::module_attribution::ProjectModuleRelationOutputFieldAttribution { fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_attribution::ProjectModuleRelationOutputFieldAttribution" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact { fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCollectReadFact" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact { fn type_key(&self) -> &'static str { "pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::project_completion::ProjectCaptureUse { fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_completion::ProjectCaptureUse" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutput { fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutput" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutputField { fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutputField" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectCurrentInputGroupedContext { fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectCurrentInputGroupedContext" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::project_final_outputs::ProjectNoJoinGroupedOutput { fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_final_outputs::ProjectNoJoinGroupedOutput" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::project_grain::CompiledGrainFactorIdentity { fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_grain::CompiledGrainFactorIdentity" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::project_ir::ProjectIRResolvedFieldAnchor { fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir::ProjectIRResolvedFieldAnchor" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRRequiredRowShape { fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRRequiredRowShape" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::project_ir_properties::ProjectIRUnavailableProvidedProperty { fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_ir_properties::ProjectIRUnavailableProvidedProperty" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingAggregateReference { fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingAggregateReference" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_project_core::_project::project_multifact::ProjectCurrentMultiplicityExposure { fn type_key(&self) -> &'static str { "pietto_project_core::_project::project_multifact::ProjectCurrentMultiplicityExposure" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedValuesOutput { fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedValuesOutput" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockTerminal { fn type_key(&self) -> &'static str { "pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockTerminal" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_semantic::semantic::generic_compatibility::ConstraintEvidence { fn type_key(&self) -> &'static str { "pietto_semantic::semantic::generic_compatibility::ConstraintEvidence" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for pietto_semantic::semantic::window_semantics::WindowComputationUnsupported { fn type_key(&self) -> &'static str { "pietto_semantic::semantic::window_semantics::WindowComputationUnsupported" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for crate::_project::project_sql_plan_values::ProjectSQLValuesBody { fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_values::ProjectSQLValuesBody" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Portable for crate::_project::project_sql_plan_values::ProjectSQLValuesColumn { fn type_key(&self) -> &'static str { "crate::_project::project_sql_plan_values::ProjectSQLValuesColumn" } fn kind(&self, _: &Encoder<'_>) -> R<&'static str> { Err(super::unsupported()) } fn fields(&self, _: &mut Encoder<'_>, _: &'static str) -> R<Vec<Field>> { Err(super::unsupported()) } }
impl Enc for crate::_project::project_sql_plan_nested::ProjectSQLCollectionDemandKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.unsupported_ref() } }
impl Enc for crate::_project::project_sql_plan_values::ProjectSQLValuesDemandKind { fn enc(&self, e: &mut Encoder<'_>, _: usize) -> R<Value> { e.unsupported_ref() } }

/// A type-erased record (`Arc<dyn Any>`) as the record class it is.
pub(super) fn any_record(value: &std::sync::Arc<dyn std::any::Any + Send + Sync>) -> Option<std::sync::Arc<dyn Portable>> {
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::existence_values::ProjectAnyRowBinding>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::existence_values::ProjectAnyInput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::existence_values::ProjectAnyField>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::existence_values::ProjectAnyLetValue>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::existence_values::ProjectAnyReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::existence_values::ProjectAnyValue>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLAny>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLAnyReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLPlanScope>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLPlanRef>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLPort>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLDefinition>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLSourceBinding>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLInputUse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLBoundary>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLExpressionBlockUse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLSymbol>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLSelectBlock>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLProjection>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLOrigin>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLSourceRealizationDemand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLExportRepresentationDemand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLBindings>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan::ProjectSQLPlan>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLExpressionSite>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLJoinedSite>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLMatchSite>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLLiteral>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLBoundLiteral>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLJoinedReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLMatchReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLUnary>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLBinary>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLComparison>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLIsNull>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLBetween>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLConditional>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLMembership>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLRelationExists>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLRelationScalar>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLRelationMembership>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLCast>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLScalarCall>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLExpressionOperand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLStagePort>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLLetValue>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLFilter>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLExpressionDemand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLStageValueDemand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLFilterDemand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_expressions::ProjectSQLScopeDemand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_literals::ProjectSQLLiteralPosition>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_literals::ProjectSQLLiteralSite>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_literals::ProjectSQLLiteralSlot>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_literals::ProjectSQLFixedLiteralValue>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_literals::ProjectSQLBindUse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_literals::ProjectSQLFixedEnvelope>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_literals::ProjectSQLLiteralDemand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_results::ProjectSQLResultBoundary>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_results::ProjectSQLResultPort>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_results::ProjectSQLDistinct>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_results::ProjectSQLQuotientField>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_results::ProjectSQLOrder>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_results::ProjectSQLOrderItem>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_results::ProjectSQLOrderExpression>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_results::ProjectSQLOrderUse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_results::ProjectSQLHiddenOrderRequirement>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_results::ProjectSQLResultLimit>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_results::ProjectSQLResultExport>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_results::ProjectSQLResultDemand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_sets::ProjectSQLSetBody>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_sets::ProjectSQLSetOperand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_sets::ProjectSQLSetInput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_sets::ProjectSQLSetColumn>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_sets::ProjectSQLSetDemand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_joins::ProjectSQLJoinInput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_joins::ProjectSQLJoinPort>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_joins::ProjectSQLRelationshipMatch>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_joins::ProjectSQLJoin>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_joins::ProjectSQLJoinTail>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_joins::ProjectSQLSingleMatch>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_joins::ProjectSQLSingleMatchProof>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_joins::ProjectSQLJoinDemand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregation>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_aggregation::ProjectSQLGroupKey>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregate>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateSite>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_aggregation::ProjectSQLResultReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateArgumentCall>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateProjection>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateRisk>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateDemand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_windows::ProjectSQLWindow>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_windows::ProjectSQLWindowUse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_windows::ProjectSQLWindowArgument>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_windows::ProjectSQLWindowPolicy>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_windows::ProjectSQLQualifySite>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_windows::ProjectSQLWindowReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_windows::ProjectSQLWindowProjection>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_windows::ProjectSQLWindowDemand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_requirements::ProjectSQLDemandScope>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_requirements::ProjectSQLDemandEntry>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_requirements::ProjectSQLDemandLink>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_requirements::ProjectSQLSingleMatchReport>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_requirements::ProjectSQLHiddenOrderReport>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_requirements::ProjectSQLAggregateEvidenceReport>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_requirements::ProjectSQLDemandFamilyReport>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_requirements::ProjectSQLRequirementSummary>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_requirements::ProjectSQLRequirementReport>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_source_maps::ProjectSQLSourcePosition>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_source_maps::ProjectSQLMappedSource>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_source_maps::ProjectSQLSourceSite>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_source_maps::ProjectSQLSourceMapEntry>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_source_maps::ProjectSQLSourceAssociation>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_source_maps::ProjectSQLLegacySourcePosition>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_source_maps::ProjectSQLMappedSubject>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_source_maps::ProjectSQLSourceLink>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_source_maps::ProjectSQLSourceMap>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_ast::ast_nodes::Span>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRReusedEffectiveOutput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_completion::ProjectExistingEffectiveOutput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_carrier::ProjectLogicalModule>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRExpressionBlockUse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_completion::ProjectExpressionBlockUse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_relation_resolution::ProjectResolvedExpressionBlockRead>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_relation_resolution::ProjectExpressionBlockRead>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_ir::ir::model::SymbolId>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_composition::ProjectIRCrossRelationEdge>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_completion::ProjectCompletionDependency>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_relation_resolution::ProjectResolvedModuleRelationSymbol>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_attribution::ProjectModuleOriginPath>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::model::ProjectRowField>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectExpressionFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::model::ValueType>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::model::ProjectResolvedType>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::model::ProjectRowSchema>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::let_scope_facts::ProjectRelationLetScopeFacts>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir::ProjectIRInputSlotOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir::ProjectIRUseOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_relation_resolution::ProjectResolvedModuleRelationReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::model::ProjectDeclarationOccurrenceIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::model::ResolvedType>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir::ProjectIRConcreteRelationSubject>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir::ProjectIRResolvedRelationAnchor>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_relation_resolution::ProjectModuleRelationReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir::ProjectIRRelationAnchor>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_attribution::ProjectModuleDependencyFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_attribution::ProjectModuleReferenceOccurrenceIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleLetBindingFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWhereFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowRetentionEffect>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedQueryBlockOutput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRelationInputEdge>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRSetOperandInput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRCompletedSetOperationOutput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRDistinctComparison>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectNoJoinScalarExpression>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutputField>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectDistinct>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectDistinctFullRowUniqueness>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectCompletedRowDomain>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectRelationOrdering>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectRelationOrderItem>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectRelationOrderInput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectRelationLimit>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectSetFullRowUniqueness>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceField>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectDistinctGrainOrigin>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_set_operations::ProjectSetOperation>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_set_operations::ProjectSetColumn>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_set_operations::ProjectSetOperandUse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_resolution::ProjectResolvedModuleTypeReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_resolution::ProjectTypeSourceResolutionSet>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_relation_resolution::ProjectResolvedSetOperand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputDeterminationResult>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClassSet>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFDIndex>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputStrictClosure>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFDProofStep>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueFD>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputCandidateKey>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_carrier::ProjectModuleIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectCompletedOutputField>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectConcreteNoJoinReplay>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir::ProjectIRSetInputUseOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEffectEvidence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIREffectEvidence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceInput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectDistinctGrainFactorIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectSetGrainOrigin>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectConcreteGrainOrigin>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectGrainDomainFactor>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectSourceGrainFactorIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectRelationGrainFactorIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectSetGrainFactorIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_resolution::ProjectModuleTypeReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_relation_resolution::ProjectModuleSetOperandReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_row_keys::ProjectCandidateKeyFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::model::DecimalPrecisionScale>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectGrainOriginIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_row_keys::ProjectCandidateKeyIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_row_keys::ProjectRowUniquenessEvidence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_row_keys::ProjectRowUniquenessEvidenceIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_row_keys::ProjectUniqueDeclarationOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_row_keys::ProjectExactRowOutputConstraintScope>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_row_keys::ProjectUniqueDeterminantField>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_row_keys::ProjectUniqueDeclarationIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_attribution::ProjectModuleSourceFieldOrigin>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectNoJoinQualify>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectNoJoinQualifyReferenceResolution>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::aggregate_grouped_schema::ProjectGroupKeyFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::aggregate_grouped_schema::ProjectComputedGroupKeyFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::aggregate_grouped_schema::ProjectAggregateExpressionAnalysis>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::aggregate_grouped_schema::ProjectGroupedSelectedResult>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::window_semantics::WindowComputationInput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::window_semantics::WindowDependencyOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockWindowPolicy>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockWindowEvidence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockScalarOutput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockGrainOrigin>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectGroupedGrainFactorIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectGrainDependencyFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::model::ProjectAggregateResultFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::model::ProjectAggregateLeafFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::model::ProjectAggregateCompositionResultFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::model::SatisfyingResultPredicateInfo>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_ast::window_identity::WindowFunctionIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_input_analysis::WindowInputBinding>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::ValidatedWindowSpecification>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::WindowOrderFieldBinding>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_qualify::_ProjectQualifyPredicateAnalysis>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_input_analysis::WindowInputScope>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::row_dependency_graph::ProjectRowDependencyNode>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_diag::errors::SourceLocation>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::ResolvedWindowSpecification>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::WindowFunctionFramePolicy>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::ValidatedFrameNotApplicable>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir::ProjectIRStageFieldAnchor>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir::ProjectIRPlanNodeRef>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::ResolvedWindowFrame>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowTemplate>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::AuthoredWindowSpecification>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowUse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::ResolvedWindowFunctionModifiers>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::ValidatedFrame>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::WindowPartitionFieldBinding>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::FrameValueWindowComputation>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::FrameValueWindowSemanticFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::NavigationOffsetFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::NavigationDefaultFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::NavigationWindowComputation>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::NavigationWindowSemanticFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowNamespace>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetLookup>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetAspect>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetDemand>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetSummary>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_target_assessment::TargetCatalogResidual>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_target_mapping::ProjectSQLTargetProposition>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_lookup::Found>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_lookup::Absent>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_lookup::Unknown>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_lookup::Conflict>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_facts::CapabilityKey>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_facts::CapabilityFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_facts::CapabilityEvidence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_providers::CanonicalCapabilityProviderInputs>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_profiles::CapabilityProfileTarget>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_profiles::CapabilityProfileReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_profiles::CapabilityProfileIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_profiles::StaticCapabilityProfile>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_profiles::CapabilityProfileBaseOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_profiles::CapabilityProfileFactOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionSuccess>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionBlocked>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_composition::EffectiveCapabilityProfileFactOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetAssessment>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<crate::_project::project_sql_plan_target_assessment::ProjectSQLTargetRequest>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_facts::CapabilityDisposition>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_diag::errors::Diagnostic>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRJoinInputCorrespondence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_join_conditions::ProjectJoinCondition>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::model::RelationshipTemplateInfo>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::model::RelationshipCallInfo>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::model::RelationshipArgumentInfo>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::existence_generators::AnyUseInfo>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::existence_generators::AnyValueInfo>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_join_conditions::ProjectJoinConditionEquality>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_join_conditions::ProjectJoinConditionKeyMatch>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedScalarNamespace>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_scalar_references::ProjectScalarReferenceResolution>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_scalar_references::ProjectScalarEnvironmentField>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRComposedJoin>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_join_conditions::ProjectJoinConditionField>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRJoinedRowField>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_row_filter::ProjectConcreteJoinedRowFilter>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRSingleMatchRetention>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_single_match::ProjectSingleMatchRequest>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_single_match::ProjectSingleMatchAssessment>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_relationship_uses::ProjectRelationBindingOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRJoinRowOutput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_qualify::ProjectConcreteJoinedQualify>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectJoinGrainFactorIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_current_joins::ProjectCurrentJoinGrainWitness>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetValue>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingAnalysis>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_join_conditions::ProjectJoinConditionReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetReferenceResolution>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingOutputReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedGroupKeyOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedComputedGroupKeyOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregateOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedGroupProtection>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregateGrainLinkage>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregatePairLinkage>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_current_joins::ProjectCurrentBinaryJoin>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowComputation>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectNoJoinWindowInput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowInputUse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRProvidedEvaluationPolicy>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::NamedWindowBaseResolution>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::ComposedNamedWindowUse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::NamedWindowComponentProvenance>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::QueryBlockOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::WindowExpressionSemanticFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::generic_compatibility::SignatureMatch>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::nullability_formulas::NullabilityEvaluationMatch>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRStageScalarFieldOutput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::NamedWindowOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir::ProjectIRJoinInputUseOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_relationship_uses::ProjectNonConcreteJoinUse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_scalar_references::ProjectScalarReferenceOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_completion::ProjectEffectiveOutputTerminal>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_relationship_uses::ProjectRelationBindingIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir::ProjectIRUseRef>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_row_semantics::ProjectJoinedRowFieldSemantics>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_multifact::ProjectCurrentMultiFactRegion>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectGrainFactorSet>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_multifact::ProjectFactContextualGrain>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_multifact::ProjectFactGrainComparison>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_multifact::ProjectCommonGrainResult>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_join_conditions::ProjectJoinNullRejection>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregateFieldDependency>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::WindowComputationAnalysis>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::AggregateWindowComputation>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::WindowUseOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::WindowOccurrenceIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::WindowResultAvailability>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::generic_compatibility::LogicalTypeIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::nullability_formulas::NullabilityEvaluationEvidence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRStageRowField>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::generic_compatibility::TypeVariableBinding>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_relationship_uses::ProjectJoinUseIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_query_block::ProjectConcreteQueryBlock>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectGrainFactorUniverse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_multifact::ProjectFactGrainDetermination>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_multifact::ProjectActualGrainCandidate>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_current_joins::ProjectCurrentJoinProperties>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_multifact::ProjectCommonGrainCandidateEvidence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::nullability_formulas::NullabilityDefaultEvidence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::nullability_formulas::NullabilityArgumentEvidence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_query_block::ProjectQueryBlockOwnerBridge>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_grain::ProjectGrainDependencyIndex>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRProvidedNullExtension>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_joins::ProjectIRJoinUnavailableProperty>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_multifact::ProjectActualGrainAuthority>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRSingleMatchProofImage>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_single_match::ProjectSingleMatchProof>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRPropertyStage>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRProvidedCardinalityUpperBound>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRProvidedRelationOrdering>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRProvidedLocalGrainEvidence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRProvidedOutputShape>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRProvidedBagMultiplicity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRProvidedClosedBindings>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRScalarFieldOutput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_properties::ProjectIRRowField>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir::ProjectIRFieldAnchor>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::window_semantics::NthValuePositionFact>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_current_join_inputs::ProjectCurrentMaterializedInput>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_current_join_inputs::ProjectCurrentInputField>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectCurrentInputGrainAuthority>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_composition::CapabilityProfileCompositionBlocker>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_capability::_project::extension_signature_provider::ExtensionSignatureProviderContext>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_signature_requirements::ExtensionSignatureRequirementSelectorOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_capability::_project::extension_signature_provider::ExtensionSignatureProviderSelectionOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_final_outputs::ProjectEffectiveJoinInputAuthority>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_signature_requirements::ExtensionSignatureRequirementSelectors>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_capability::_project::extension_catalog_availability::ExtensionCatalogSelectionResult>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_signature_requirements::ExtensionSignatureRequirementSelector>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_profiles::CapabilityRequirementCollection>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionCatalogTarget>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_capability::_project::extension_catalog_availability::DeclaredExtensionCatalogAvailability>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ConstructedExtensionCatalog>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionCatalogLookupScope>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_capability::_project::extension_catalog_availability::ExtensionCatalogAvailabilityDeclaration>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_capability::_project::extension_catalog_availability::ExtensionCatalogSelectionCandidate>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_profiles::CapabilityRequirementCollectionIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::capability_profiles::CapabilityRequirementOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionCatalogMetadata>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::PostgreSQLCallableIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_capability::_project::extension_catalog_availability::ExtensionCatalogSelectionCandidateIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionCatalogIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionCatalogReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionCatalogSourceProvenance>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionCatalogSourceOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionCatalogTypeReference>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::PostgreSQLOperatorIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::PostgreSQLCastIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionCatalogDeclarationTypeUse>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionCatalogEntryEvidence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::PostgreSQLCallableDeclaration>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionNativeTypeCatalogEntry>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionScalarFunctionCatalogEntry>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionAggregateCatalogEntry>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionOperatorCatalogEntry>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionCastCatalogEntry>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_semantic::semantic::extension_catalog::ExtensionCatalogCompletenessClaim>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_attribution::ProjectModuleReferenceAttribution>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_resolution::ProjectResolvedNominalSymbol>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::model::ProjectNominalDeclarationIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_attribution::ProjectModuleImportAttribution>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_attribution::ProjectModuleAccessHop>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_attribution::ProjectModuleFacadeAttribution>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_bindings::ProjectResolvedImportedBinding>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_attribution::ProjectModuleImportOccurrenceIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::model::ProjectRoot>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_bindings::ProjectModuleImportRequest>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_attribution::ProjectModuleFacadeOccurrenceIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_exports::ProjectModuleExportEntry>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_bindings::ProjectImportedBindingIdentity>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_exports::ProjectModuleExportRequest>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::module_exports::ProjectImportedExportCandidate>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_qualify::ProjectQualifyReferenceResolution>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_windows::ProjectConcreteWindowComputation>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_windows::ProjectSelectedWindowResultBinding>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowInputNamespace>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_windows::ProjectWindowDependencyOccurrence>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowInputBinding>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_windows::ProjectConcreteJoinedWindowStage>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_windows::ProjectWindowComputationSite>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowInputResolution>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::aggregate_grouped_schema::ProjectAggregateSelectedResult>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_project_core::_project::project_ir_evaluation_context::ProjectIRAggregateEvaluationContext>() { return Some(record); }
    if let Ok(record) = value.clone().downcast::<pietto_qbir::_project::project_query_block_ir::ProjectIRReboundExistingOutput>() { return Some(record); }
    None
}
