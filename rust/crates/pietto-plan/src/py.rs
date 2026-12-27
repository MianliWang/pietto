//! Placeholders of this crate's generated skeleton (tools/skeleton): Python types with no Rust
//! mapping yet (`Any`, `object`, third-party types), the anonymous unions, and names from crates
//! that are not ported yet (`unported::<module>::<Name>`: swap the path for the real crate once it
//! lands; the name is the same) or that sit above this crate (`upward`: crate-dag section 4).
#![allow(
    non_camel_case_types,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)]

#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub enum BoolOrIntOrFloatOrStr {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub enum BoolOrIntOrStrOrFloat {
    Bool(bool),
    Int(i64),
    Str(String),
    Float(f64),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FromClauseOrJoinClauseOrSetOperand {
    FromClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>),
    JoinClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>),
    SetOperand(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetOperand>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LetBindingOrWhereClauseOrSelectItemOrOrderItem {
    LetBinding(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>),
    WhereClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WhereClause>),
    SelectItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
    OrderItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MappingGapOrProjectSQLLiteralRequirement {
    MappingGap(crate::_project::project_sql_plan_target_mapping::MappingGap),
    ProjectSQLLiteralRequirement(
        crate::_project::project_sql_plan_literals::ProjectSQLLiteralRequirement,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NameExprOrDottedNameExpr {
    NameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NameExpr>),
    DottedNameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectAggregateExpressionAnalysisOrProjectConcreteJoinedNamespaceExpressionEtc1cda53 {
    ProjectAggregateExpressionAnalysis(std::sync::Arc<pietto_project_core::_project::aggregate_grouped_schema::ProjectAggregateExpressionAnalysis>),
    ProjectConcreteJoinedNamespaceExpression(std::sync::Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 {
    ProjectAggregateGroupedClauseReadiness(std::sync::Arc<pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness>),
    ProjectConcreteJoinedAggregation(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectConcreteJoinedNamespaceExpressionOrProjectModuleNestedCarryFactEtc5bca2f {
    ProjectConcreteJoinedNamespaceExpression(std::sync::Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>),
    ProjectModuleNestedCarryFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact>),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRAggregateEvaluationContextOrProjectIRQueryBlockAggregateEvaluationContextEtc1c252f
{
    ProjectIRAggregateEvaluationContext(std::sync::Arc<pietto_project_core::_project::project_ir_evaluation_context::ProjectIRAggregateEvaluationContext>),
    ProjectIRQueryBlockAggregateEvaluationContext(std::sync::Arc<pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext>),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIREffectEvidenceOrProjectIRQueryBlockEffectEvidence {
    ProjectIREffectEvidence(
        std::sync::Arc<
            pietto_project_core::_project::project_ir_properties::ProjectIREffectEvidence,
        >,
    ),
    ProjectIRQueryBlockEffectEvidence(
        std::sync::Arc<
            pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEffectEvidence,
        >,
    ),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c {
    ProjectIRLogicalOperatorOccurrence(
        std::sync::Arc<
            pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorOccurrence,
        >,
    ),
    ProjectIRQueryBlockOperatorOccurrence(
        std::sync::Arc<
            pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence,
        >,
    ),
}

#[derive(Clone)]
pub enum ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField {
    ProjectIROutputFieldOccurrence(std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>),
    ProjectIRJoinedRowField(std::sync::Arc<pietto_project_core::_project::project_ir_properties::ProjectIRJoinedRowField>),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRProvidedEvaluationPolicyOrProjectIRQueryBlockWindowPolicyEtcfa6346 {
    ProjectIRProvidedEvaluationPolicy(
        std::sync::Arc<
            pietto_project_core::_project::project_ir_properties::ProjectIRProvidedEvaluationPolicy,
        >,
    ),
    ProjectIRQueryBlockWindowPolicy(
        std::sync::Arc<
            pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockWindowPolicy,
        >,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockEntryOrProjectCompletionDependencyEtc585651 {
    ProjectIRQueryBlockEntry(pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockEntry),
    ProjectCompletionDependency(std::sync::Arc<pietto_project_core::_project::project_completion::ProjectCompletionDependency>),
    ProjectConcreteCompletedSemanticResult(std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage {
    ProjectIRQueryBlockResultProperties(
        std::sync::Arc<
            pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
        >,
    ),
    ProjectIRPropertyStage(
        std::sync::Arc<
            pietto_project_core::_project::project_ir_properties::ProjectIRPropertyStage,
        >,
    ),
}

#[derive(Clone)]
pub enum ProjectJoinConditionFieldOrProjectIROutputFieldOccurrenceEtcaab6cf {
    ProjectJoinConditionField(std::sync::Arc<pietto_project_core::_project::project_join_conditions::ProjectJoinConditionField>),
    ProjectIROutputFieldOccurrence(std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>),
    ProjectIRJoinedRowField(std::sync::Arc<pietto_project_core::_project::project_ir_properties::ProjectIRJoinedRowField>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155 {
    ProjectJoinedLetValue(std::sync::Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetValue>),
    ProjectConcreteJoinedNamespaceExpression(std::sync::Arc<pietto_project_core::_project::project_scalar_namespaces::ProjectConcreteJoinedNamespaceExpression>),
    ProjectModuleNestedCarryFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29 {
    ProjectJoinedNamespaceReferenceResolution(pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution),
    ProjectScalarReferenceResolution(std::sync::Arc<pietto_project_core::_project::project_scalar_references::ProjectScalarReferenceResolution>),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectJoinedSatisfyingAnalysisOrSatisfyingResultPredicateInfo {
    ProjectJoinedSatisfyingAnalysis(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingAnalysis>),
    SatisfyingResultPredicateInfo(std::sync::Arc<pietto_semantic::semantic::model::SatisfyingResultPredicateInfo>),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectModuleRelationSemanticFactsOrProjectConcreteNoJoinReplayEtc8c0b18 {
    ProjectModuleRelationSemanticFacts(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts>),
    ProjectConcreteNoJoinReplay(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectConcreteNoJoinReplay>),
    ProjectConcreteJoinedQualify(std::sync::Arc<pietto_project_core::_project::project_joined_qualify::ProjectConcreteJoinedQualify>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectModuleSelectExpressionFactOrProjectNoJoinScalarExpressionEtc5a9c26 {
    ProjectModuleSelectExpressionFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSelectExpressionFact>),
    ProjectNoJoinScalarExpression(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinScalarExpression>),
    ProjectModuleNestedCarryFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact>),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectModuleWhereFactOrProjectNoJoinScalarExpression {
    ProjectModuleWhereFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWhereFact>),
    ProjectNoJoinScalarExpression(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinScalarExpression>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectNoJoinHiddenWindowComputationOrProjectConcreteWindowComputationEtc282eb3 {
    ProjectNoJoinHiddenWindowComputation(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowComputation>),
    ProjectConcreteWindowComputation(std::sync::Arc<pietto_project_core::_project::project_joined_windows::ProjectConcreteWindowComputation>),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectRelationLimitOrProjectIRProvidedCardinalityUpperBound {
    ProjectRelationLimit(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectRelationLimit>),
    ProjectIRProvidedCardinalityUpperBound(std::sync::Arc<pietto_project_core::_project::project_ir_properties::ProjectIRProvidedCardinalityUpperBound>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectRowFieldOrLetBindingEtc4210bf {
    ProjectRowField(std::sync::Arc<pietto_project_core::_project::model::ProjectRowField>),
    LetBinding(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>),
    ProjectScalarEnvironmentField(
        std::sync::Arc<
            pietto_project_core::_project::project_scalar_references::ProjectScalarEnvironmentField,
        >,
    ),
    ProjectJoinedLetOccurrence(
        std::sync::Arc<
            pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetOccurrence,
        >,
    ),
    ResultKey(crate::_project::project_sql_plan_aggregation::ResultKey),
    Source(crate::_project::project_sql_plan_windows::Source),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectRowFieldOrValueType {
    ProjectRowField(std::sync::Arc<pietto_project_core::_project::model::ProjectRowField>),
    ValueType(std::sync::Arc<pietto_semantic::semantic::model::ValueType>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLBindingsOrProjectSQLPlanUnavailable {
    ProjectSQLBindings(std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLBindings>),
    ProjectSQLPlanUnavailable(
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanUnavailable>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLBoundaryOrProjectSQLJoinTail {
    ProjectSQLBoundary(std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLBoundary>),
    ProjectSQLJoinTail(std::sync::Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinTail>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLCollectOrProjectSQLUnnest {
    ProjectSQLCollect(std::sync::Arc<crate::_project::project_sql_plan_nested::ProjectSQLCollect>),
    ProjectSQLUnnest(std::sync::Arc<crate::_project::project_sql_plan_nested::ProjectSQLUnnest>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLExpressionSiteOrProjectSQLJoinedSite {
    ProjectSQLExpressionSite(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLExpressionSite>,
    ),
    ProjectSQLJoinedSite(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLJoinedSite>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 {
    ProjectSQLExpressionSite(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLExpressionSite>,
    ),
    ProjectSQLJoinedSite(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLJoinedSite>,
    ),
    ProjectSQLAggregateSite(
        std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateSite>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 {
    ProjectSQLExpressionSite(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLExpressionSite>,
    ),
    ProjectSQLJoinedSite(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLJoinedSite>,
    ),
    ProjectSQLAggregateSite(
        std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateSite>,
    ),
    ProjectSQLQualifySite(
        std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLQualifySite>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLInputUseOrProjectSQLPort {
    ProjectSQLInputUse(std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLInputUse>),
    ProjectSQLPort(std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLLiteralOrProjectSQLFixedLiteralValue {
    ProjectSQLLiteral(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLLiteral>,
    ),
    ProjectSQLFixedLiteralValue(
        std::sync::Arc<crate::_project::project_sql_plan_literals::ProjectSQLFixedLiteralValue>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLMappedSubjectOrProjectSQLSourceMapEntry {
    ProjectSQLMappedSubject(
        std::sync::Arc<crate::_project::project_sql_plan_source_maps::ProjectSQLMappedSubject>,
    ),
    ProjectSQLSourceMapEntry(
        std::sync::Arc<crate::_project::project_sql_plan_source_maps::ProjectSQLSourceMapEntry>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLPlanOrProjectSQLPlanUnavailable {
    ProjectSQLPlan(std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlan>),
    ProjectSQLPlanUnavailable(
        std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanUnavailable>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLPlanScopeOrProjectSQLPlanRef {
    ProjectSQLPlanScope(std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanScope>),
    ProjectSQLPlanRef(std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPlanRef>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLPortOrProjectSQLResultPort {
    ProjectSQLPort(std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLPort>),
    ProjectSQLResultPort(
        std::sync::Arc<crate::_project::project_sql_plan_results::ProjectSQLResultPort>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLProjectionOrProjectSQLAggregateProjection {
    ProjectSQLProjection(std::sync::Arc<crate::_project::project_sql_plan::ProjectSQLProjection>),
    ProjectSQLAggregateProjection(
        std::sync::Arc<
            crate::_project::project_sql_plan_aggregation::ProjectSQLAggregateProjection,
        >,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLReferenceOrProjectSQLJoinedReferenceEtc6a29c3 {
    ProjectSQLReference(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLReference>,
    ),
    ProjectSQLJoinedReference(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLJoinedReference>,
    ),
    ProjectSQLMatchReference(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLMatchReference>,
    ),
    ProjectSQLResultReference(
        std::sync::Arc<crate::_project::project_sql_plan_aggregation::ProjectSQLResultReference>,
    ),
    ProjectSQLWindowReference(
        std::sync::Arc<crate::_project::project_sql_plan_windows::ProjectSQLWindowReference>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority {
    ProjectSQLRowAuthority(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLRowAuthority>,
    ),
    ProjectSQLJoinedRowAuthority(
        std::sync::Arc<crate::_project::project_sql_plan_expressions::ProjectSQLJoinedRowAuthority>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSQLSourceMapEntryOrProjectSQLMappedSubject {
    ProjectSQLSourceMapEntry(
        std::sync::Arc<crate::_project::project_sql_plan_source_maps::ProjectSQLSourceMapEntry>,
    ),
    ProjectSQLMappedSubject(
        std::sync::Arc<crate::_project::project_sql_plan_source_maps::ProjectSQLMappedSubject>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectValuesRelationOrProjectTableFunctionRelation {
    ProjectValuesRelation(
        std::sync::Arc<pietto_project_core::_project::project_values::ProjectValuesRelation>,
    ),
    ProjectTableFunctionRelation(
        std::sync::Arc<
            pietto_project_core::_project::project_table_function::ProjectTableFunctionRelation,
        >,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SQLAnchorOrSQLUnary {
    SQLAnchor(std::sync::Arc<crate::_project::project_sql_emission_parameters::SQLAnchor>),
    SQLUnary(std::sync::Arc<crate::_project::project_sql_emission_parameters::SQLUnary>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SQLLiteralOrSQLParameter {
    SQLLiteral(std::sync::Arc<crate::_project::project_sql_emission_parameters::SQLLiteral>),
    SQLParameter(std::sync::Arc<crate::_project::project_sql_emission_parameters::SQLParameter>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SQLNullOrSQLAnchorOrSQLUnary {
    SQLNull(std::sync::Arc<crate::_project::project_sql_emission_parameters::SQLNull>),
    SQLAnchor(std::sync::Arc<crate::_project::project_sql_emission_parameters::SQLAnchor>),
    SQLUnary(std::sync::Arc<crate::_project::project_sql_emission_parameters::SQLUnary>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SelectItemOrCallExpr {
    SelectItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
    CallExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SelectItemOrSatisfyingClause {
    SelectItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
    SatisfyingClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SatisfyingClause>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SourceDefOrTableDefEtc2e8a6a {
    SourceDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>),
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
    SelectItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
    ValuesColumn(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesColumn>),
    TableFunctionRelationDef(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
    ),
    UnnestRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::UnnestRelationDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SpanOrSourceLocation {
    Span(pietto_ast::ast_nodes::Span),
    SourceLocation(std::sync::Arc<pietto_diag::errors::SourceLocation>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum WindowComputationInputOrProjectNoJoinWindowInput {
    WindowComputationInput(
        std::sync::Arc<pietto_project_core::_project::window_semantics::WindowComputationInput>,
    ),
    ProjectNoJoinWindowInput(
        std::sync::Arc<
            pietto_project_core::_project::project_final_outputs::ProjectNoJoinWindowInput,
        >,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum WindowInputBindingOrProjectJoinedWindowInputBinding {
    WindowInputBinding(
        std::sync::Arc<pietto_semantic::semantic::window_input_analysis::WindowInputBinding>,
    ),
    ProjectJoinedWindowInputBinding(
        std::sync::Arc<
            pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowInputBinding,
        >,
    ),
}

/// Python `Any`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Any;

/// Python `Object`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Object;

/// Python `T`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct T;

/// Python `Type`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Type;

pub mod unported {
    pub mod errors {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Copy, Default)]
        pub struct Diagnostic;
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Copy, Default)]
        pub struct SourceLocation;
    }
}
