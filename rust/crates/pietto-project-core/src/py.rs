//! Placeholders of this crate's generated skeleton (tools/skeleton): Python types with no Rust
//! mapping yet (`Any`, `object`, third-party types), the anonymous unions, and names from crates
//! that are not ported yet (`unported::<module>::<Name>`: swap the path for the real crate once it
//! lands; the name is the same) or that sit above this crate (`upward`: crate-dag section 4).
#![allow(
    non_camel_case_types,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)]

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BlockRelationDefOrLetRelationDef {
    BlockRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::BlockRelationDef>),
    LetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetRelationDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BoolOrStr {
    Bool(bool),
    Str(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureEnvironmentOrObject {
    CaptureEnvironment(crate::_project::module_semantic_fact_preservation::_CaptureEnvironment),
    Object(crate::py::Object),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DefinitionOrValuesRelationDefEtc8760f1 {
    Definition(pietto_ast::ast_nodes::Definition),
    ValuesRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesRelationDef>),
    TableFunctionRelationDef(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
    ),
    UnnestRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::UnnestRelationDef>),
    RelationshipTemplate(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::RelationshipTemplate>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DefinitionOrValuesRelationDefEtc9e5f87 {
    Definition(pietto_ast::ast_nodes::Definition),
    ValuesRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesRelationDef>),
    TableFunctionRelationDef(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
    ),
    UnnestRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::UnnestRelationDef>),
    LetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetRelationDef>),
    TableFunctionFromClause(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionFromClause>,
    ),
    QueryLetDeclaration(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryLetDeclaration>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DefinitionOrValuesRelationDefEtcab6652 {
    Definition(pietto_ast::ast_nodes::Definition),
    ValuesRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesRelationDef>),
    TableFunctionRelationDef(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
    ),
    UnnestRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::UnnestRelationDef>),
    /// Only a callable view (`check._callable_view`) lists a relationship among definitions.
    RelationshipTemplate(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::RelationshipTemplate>),
    ConstantDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ConstantDef>),
    ModelDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ModelDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DerivedRelationOrSetRelationDefEtc885a69 {
    DerivedRelation(crate::_project::let_scope_facts::_DerivedRelation),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
    ValuesRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesRelationDef>),
    TableFunctionRelationDef(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FromClauseOrJoinClause {
    FromClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>),
    JoinClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FromClauseOrJoinClauseOrAnyExpr {
    FromClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>),
    JoinClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>),
    AnyExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AnyExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FromClauseOrTableFunctionFromClause {
    FromClause(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>),
    TableFunctionFromClause(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionFromClause>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GroupByItemOrExpressionOrOrderItem {
    GroupByItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem>),
    Expression(pietto_ast::ast_nodes::Expr),
    OrderItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GroupByItemOrOrderItemOrNameExprOrCallExpr {
    GroupByItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem>),
    OrderItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>),
    NameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NameExpr>),
    CallExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NameExprOrCallExpr {
    NameExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::NameExpr>),
    CallExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>),
}

pub use pietto_semantic::py::NameExprOrDottedNameExpr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectAggregateResultFactOrProjectAggregateLeafFact {
    ProjectAggregateResultFact(std::sync::Arc<crate::_project::model::ProjectAggregateResultFact>),
    ProjectAggregateLeafFact(std::sync::Arc<crate::_project::model::ProjectAggregateLeafFact>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts {
    ProjectAggregateSchemaFacts(
        std::sync::Arc<crate::_project::aggregate_grouped_schema::ProjectAggregateSchemaFacts>,
    ),
    ProjectGroupedSchemaFacts(
        std::sync::Arc<crate::_project::aggregate_grouped_schema::ProjectGroupedSchemaFacts>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectAnyFieldOrProjectAnyLetValue {
    ProjectAnyField(std::sync::Arc<crate::_project::existence_values::ProjectAnyField>),
    ProjectAnyLetValue(std::sync::Arc<crate::_project::existence_values::ProjectAnyLetValue>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectAnyGroupKeyFactOrSelectItem {
    ProjectAnyGroupKeyFact(crate::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact),
    SelectItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
}

#[derive(Clone)]
pub enum ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c {
    ProjectAnyRowBinding(std::sync::Arc<crate::_project::existence_values::ProjectAnyRowBinding>),
    ProjectRelationBindingOccurrence(
        std::sync::Arc<
            crate::_project::project_relationship_uses::ProjectRelationBindingOccurrence,
        >,
    ),
    ProjectResolvedModuleRelationReference(
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationReference,
        >,
    ),
}

#[derive(Clone)]
pub enum ProjectBaseGrainFactorIdentityOrCompiledGrainFactorIdentity {
    ProjectBaseGrainFactorIdentity(crate::_project::project_grain::ProjectBaseGrainFactorIdentity),
    CompiledGrainFactorIdentity(
        std::sync::Arc<crate::_project::project_grain::CompiledGrainFactorIdentity>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectCompletedEffectiveOutputOrProjectEffectiveOutputCompletionTerminalEtc1461a2 {
    ProjectCompletedEffectiveOutput(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedEffectiveOutput>,
    ),
    ProjectEffectiveOutputCompletionTerminal(
        std::sync::Arc<
            crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionTerminal,
        >,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectCompletedOutputFieldOrProjectRowEquivalenceInput {
    ProjectCompletedOutputField(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedOutputField>,
    ),
    ProjectRowEquivalenceInput(
        std::sync::Arc<crate::_project::project_row_equivalence::ProjectRowEquivalenceInput>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectCompletedSetOutputOrProjectEffectiveOutputCompletionTerminalEtc170a72 {
    ProjectCompletedSetOutput(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedSetOutput>,
    ),
    ProjectEffectiveOutputCompletionTerminal(
        std::sync::Arc<
            crate::_project::project_final_outputs::ProjectEffectiveOutputCompletionTerminal,
        >,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectCompletedValuesOutputOrProjectEffectiveOutputEntry {
    ProjectCompletedValuesOutput(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedValuesOutput>,
    ),
    ProjectEffectiveOutputEntry(crate::_project::project_completion::ProjectEffectiveOutputEntry),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectCompletionDependencyOrProjectExpressionBlockUse {
    ProjectCompletionDependency(
        std::sync::Arc<crate::_project::project_completion::ProjectCompletionDependency>,
    ),
    ProjectExpressionBlockUse(
        std::sync::Arc<crate::_project::project_completion::ProjectExpressionBlockUse>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectConcreteJoinedAggregationOrProjectConcreteJoinedWindowStageEtc863fda {
    ProjectConcreteJoinedAggregation(
        std::sync::Arc<
            crate::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation,
        >,
    ),
    ProjectConcreteJoinedWindowStage(
        std::sync::Arc<crate::_project::project_joined_windows::ProjectConcreteJoinedWindowStage>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43 {
    ProjectConcreteJoinedRowSemantics(
        std::sync::Arc<
            crate::_project::project_joined_row_semantics::ProjectConcreteJoinedRowSemantics,
        >,
    ),
    ProjectNonConcreteJoinedRowSemantics(
        std::sync::Arc<
            crate::_project::project_joined_row_semantics::ProjectNonConcreteJoinedRowSemantics,
        >,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectConcreteNoJoinWhereOrProjectNoJoinScalarExpression {
    ProjectConcreteNoJoinWhere(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectConcreteNoJoinWhere>,
    ),
    ProjectNoJoinScalarExpression(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectNoJoinScalarExpression>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectConcreteQueryBlockOrProjectNonConcreteQueryBlock {
    ProjectConcreteQueryBlock(
        std::sync::Arc<crate::_project::project_query_block::ProjectConcreteQueryBlock>,
    ),
    ProjectNonConcreteQueryBlock(
        std::sync::Arc<crate::_project::project_query_block::ProjectNonConcreteQueryBlock>,
    ),
}

#[derive(Clone)]
pub enum ProjectCurrentInputFieldOrProjectIROutputFieldOccurrence {
    ProjectCurrentInputField(
        std::sync::Arc<crate::_project::project_current_join_inputs::ProjectCurrentInputField>,
    ),
    ProjectIROutputFieldOccurrence(
        std::sync::Arc<
            crate::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence,
        >,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion {
    ProjectCurrentMaterializedInput(
        std::sync::Arc<
            crate::_project::project_current_join_inputs::ProjectCurrentMaterializedInput,
        >,
    ),
    ProjectCurrentJoinRegion(
        std::sync::Arc<crate::_project::project_current_joins::ProjectCurrentJoinRegion>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectDeclarationOccurrenceOrBool {
    ProjectDeclarationOccurrence(
        std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    ),
    Bool(bool),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectDeclarationOccurrenceOrProjectImportedExportCandidate {
    ProjectDeclarationOccurrence(
        std::sync::Arc<crate::_project::module_catalog::ProjectDeclarationOccurrence>,
    ),
    ProjectImportedExportCandidate(
        std::sync::Arc<crate::_project::module_exports::ProjectImportedExportCandidate>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectDistinctGrainOriginOrCompiledGrainChange {
    ProjectDistinctGrainOrigin(
        std::sync::Arc<crate::_project::project_grain::ProjectDistinctGrainOrigin>,
    ),
    CompiledGrainChange(std::sync::Arc<crate::_project::project_grain::CompiledGrainChange>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectExistingEffectiveOutputOrProjectCompletedEffectiveOutput {
    ProjectExistingEffectiveOutput(
        std::sync::Arc<crate::_project::project_completion::ProjectExistingEffectiveOutput>,
    ),
    ProjectCompletedEffectiveOutput(
        std::sync::Arc<crate::_project::project_final_outputs::ProjectCompletedEffectiveOutput>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRJoinInputUseOccurrenceOrCompiledGrainUse {
    ProjectIRJoinInputUseOccurrence(
        std::sync::Arc<crate::_project::project_ir::ProjectIRJoinInputUseOccurrence>,
    ),
    CompiledGrainUse(std::sync::Arc<crate::_project::project_multifact::CompiledGrainUse>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRProvidedNullExtensionOrProjectIRJoinUnavailableProperty {
    ProjectIRProvidedNullExtension(
        std::sync::Arc<crate::_project::project_ir_properties::ProjectIRProvidedNullExtension>,
    ),
    ProjectIRJoinUnavailableProperty(
        std::sync::Arc<crate::_project::project_ir_joins::ProjectIRJoinUnavailableProperty>,
    ),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRRowFieldOrProjectIRStageRowField {
    ProjectIRRowField(std::sync::Arc<crate::_project::project_ir_properties::ProjectIRRowField>),
    ProjectIRStageRowField(
        std::sync::Arc<crate::_project::project_ir_properties::ProjectIRStageRowField>,
    ),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput {
    ProjectIRScalarFieldOutput(
        std::sync::Arc<crate::_project::project_ir_properties::ProjectIRScalarFieldOutput>,
    ),
    ProjectIRStageScalarFieldOutput(
        std::sync::Arc<crate::_project::project_ir_properties::ProjectIRStageScalarFieldOutput>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrence {
    ProjectIRUseOccurrence(std::sync::Arc<crate::_project::project_ir::ProjectIRUseOccurrence>),
    ProjectIROperatorFlowUseOccurrence(
        std::sync::Arc<crate::_project::project_ir::ProjectIROperatorFlowUseOccurrence>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinConditionSetOrProjectJoinConditionCompletion {
    ProjectJoinConditionSet(
        std::sync::Arc<crate::_project::project_join_conditions::ProjectJoinConditionSet>,
    ),
    ProjectJoinConditionCompletion(
        std::sync::Arc<crate::_project::project_join_conditions::ProjectJoinConditionCompletion>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedAggregateOccurrenceOrProjectJoinedAggregateIssue {
    ProjectJoinedAggregateOccurrence(
        std::sync::Arc<
            crate::_project::project_joined_aggregation::ProjectJoinedAggregateOccurrence,
        >,
    ),
    ProjectJoinedAggregateIssue(
        std::sync::Arc<crate::_project::project_joined_aggregation::ProjectJoinedAggregateIssue>,
    ),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectJoinedLetValueOrProjectRelationLetScopeFacts {
    ProjectJoinedLetValue(
        std::sync::Arc<crate::_project::project_scalar_namespaces::ProjectJoinedLetValue>,
    ),
    ProjectRelationLetScopeFacts(
        std::sync::Arc<crate::_project::let_scope_facts::ProjectRelationLetScopeFacts>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedRowFieldSemanticsOrProjectJoinedRowLineageIssue {
    ProjectJoinedRowFieldSemantics(
        std::sync::Arc<
            crate::_project::project_joined_row_semantics::ProjectJoinedRowFieldSemantics,
        >,
    ),
    ProjectJoinedRowLineageIssue(
        std::sync::Arc<crate::_project::project_joined_row_semantics::ProjectJoinedRowLineageIssue>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedStageOutputOccurrenceOrList {
    ProjectJoinedStageOutputOccurrence(
        std::sync::Arc<
            crate::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence,
        >,
    ),
    List(Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectJoinedWindowInputNamespaceOrProjectJoinedWindowInputBindingEtcfe7e2a {
    ProjectJoinedWindowInputNamespace(
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputNamespace>,
    ),
    ProjectJoinedWindowInputBinding(
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>,
    ),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectModuleAttributionFactSetOrProjectModuleAttributionAuthorityEtc70414c {
    ProjectModuleAttributionFactSet(
        std::sync::Arc<crate::_project::module_attribution::ProjectModuleAttributionFactSet>,
    ),
    ProjectModuleAttributionAuthority(
        std::sync::Arc<crate::_project::module_attribution::_ProjectModuleAttributionAuthority>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectModuleNestedCarryFactOrProjectScalarReferenceResolution {
    ProjectModuleNestedCarryFact(
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact,
        >,
    ),
    ProjectScalarReferenceResolution(
        std::sync::Arc<
            crate::_project::project_scalar_references::ProjectScalarReferenceResolution,
        >,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectModuleNestedCarryFactOrSelectItem {
    ProjectModuleNestedCarryFact(
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleNestedCarryFact,
        >,
    ),
    SelectItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
}

#[derive(Clone, PartialEq, Eq)]
pub enum ProjectModuleExpressionReferenceFactOrProjectScalarReferenceResolutionEtc47d45b {
    ProjectModuleSelectFact(
        std::sync::Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact>,
    ),
    ProjectModuleExpressionReferenceFact(
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact,
        >,
    ),
    ProjectScalarReferenceResolution(
        std::sync::Arc<
            crate::_project::project_scalar_references::ProjectScalarReferenceResolution,
        >,
    ),
    ProjectJoinedLetReferenceResolution(
        std::sync::Arc<
            crate::_project::project_scalar_namespaces::ProjectJoinedLetReferenceResolution,
        >,
    ),
    ProjectModuleClauseDependencyFact(
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleClauseDependencyFact,
        >,
    ),
    ProjectModuleWindowOutputFact(
        std::sync::Arc<
            crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact,
        >,
    ),
    ProjectJoinedWindowInputBinding(
        std::sync::Arc<crate::_project::project_joined_windows::ProjectJoinedWindowInputBinding>,
    ),
    ProjectSelectedWindowResultBinding(
        std::sync::Arc<crate::_project::project_joined_windows::ProjectSelectedWindowResultBinding>,
    ),
}

#[derive(Clone)]
pub enum ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c {
    ProjectResolvedModuleRelationReference(
        std::sync::Arc<
            crate::_project::module_relation_resolution::ProjectResolvedModuleRelationReference,
        >,
    ),
    ProjectRelationBindingOccurrence(
        std::sync::Arc<
            crate::_project::project_relationship_uses::ProjectRelationBindingOccurrence,
        >,
    ),
    ProjectResolvedSetOperand(
        std::sync::Arc<crate::_project::module_relation_resolution::ProjectResolvedSetOperand>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectRowFieldOrLetBindingOrSelectItem {
    ProjectRowField(std::sync::Arc<crate::_project::model::ProjectRowField>),
    LetBinding(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>),
    SelectItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7 {
    ProjectRowField(std::sync::Arc<crate::_project::model::ProjectRowField>),
    ProjectJoinConditionField(
        std::sync::Arc<crate::_project::project_join_conditions::ProjectJoinConditionField>,
    ),
    ProjectScalarEnvironmentField(
        std::sync::Arc<crate::_project::project_scalar_references::ProjectScalarEnvironmentField>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectTrustedSourceSnapshotOrDiagnostic {
    ProjectTrustedSourceSnapshot(
        std::sync::Arc<crate::_project::trusted_source::ProjectTrustedSourceSnapshot>,
    ),
    Diagnostic(std::sync::Arc<pietto_diag::errors::Diagnostic>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectValuesColumnOrProjectUnnestColumn {
    ProjectValuesColumn(std::sync::Arc<crate::_project::project_values::ProjectValuesColumn>),
    ProjectUnnestColumn(std::sync::Arc<crate::_project::project_unnest::ProjectUnnestColumn>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe {
    ProjectValuesRelation(std::sync::Arc<crate::_project::project_values::ProjectValuesRelation>),
    ProjectTableFunctionRelation(
        std::sync::Arc<crate::_project::project_table_function::ProjectTableFunctionRelation>,
    ),
    ProjectUnnestRelation(std::sync::Arc<crate::_project::project_unnest::ProjectUnnestRelation>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RelationScalarExprOrRelationMembershipExpr {
    RelationScalarExpr(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::RelationScalarExpr>),
    RelationMembershipExpr(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::RelationMembershipExpr>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure {
    ResolvedNamedWindowNamespace(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::ResolvedNamedWindowNamespace>,
    ),
    NamedWindowResolutionFailure(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::NamedWindowResolutionFailure>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SelectItemOrGroupByItem {
    SelectItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>),
    GroupByItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SourceDefOrTableDefEtcd9442d {
    SourceDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>),
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
    ValuesRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesRelationDef>),
    TableFunctionRelationDef(
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StrOrInt {
    Str(String),
    Int(i64),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TableDefOrQueryDef {
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TableDefOrQueryDefOrBlockRelationDef {
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    BlockRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::BlockRelationDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TableDefOrQueryDefOrSelectBody {
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SelectBody(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectBody>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TableDefOrQueryDefOrSetRelationDefOrValuesRelationDef {
    TableDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableDef>),
    QueryDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::QueryDef>),
    SetRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SetRelationDef>),
    ValuesRelationDef(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ValuesRelationDef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TypeOrList {
    Type(crate::py::Type),
    List(Vec<crate::py::Type>),
}

/// The semantic crate's union: captures pass straight into its inference.
pub use pietto_semantic::py::ValueTypeOrDiagnostic;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WindowAnalysisOrWindowExpressionUnsupported {
    WindowAnalysis(crate::_project::window_semantics::WindowAnalysis),
    WindowExpressionUnsupported(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowExpressionUnsupported>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WindowComputationAnalysisOrAggregateWindowComputationEtc306895 {
    WindowComputationAnalysis(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowComputationAnalysis>,
    ),
    AggregateWindowComputation(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::AggregateWindowComputation>,
    ),
    WindowComputationUnsupported(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowComputationUnsupported>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WindowResultProjectFactOrWindowExpressionUnsupported {
    WindowResultProjectFact(
        std::sync::Arc<crate::_project::window_semantics::WindowResultProjectFact>,
    ),
    WindowExpressionUnsupported(
        std::sync::Arc<pietto_semantic::semantic::window_semantics::WindowExpressionUnsupported>,
    ),
}

/// Python `Any`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Any;

/// Python `ContextvarsContextVar`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContextvarsContextVar;

/// Python `Key`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key;

/// Python `Never`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Never;

/// Python `Object`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Object;

/// A Python `object`-typed provenance field (a grain `witness`, a field's `original`, an opaque
/// key or FD support): the objects it holds, records by identity (the `Arc` pointee). Python
/// keeps these fields out of equality and hashing; only the portable encoder reads them.
#[derive(Clone, Default)]
pub enum Witness {
    /// A site that does not carry its value: the portable encoder fails closed.
    #[default]
    Unset,
    /// One record.
    Record(std::sync::Arc<dyn std::any::Any + Send + Sync>),
    /// A tuple.
    Tuple(Vec<Witness>),
}
impl Witness {
    /// One record.
    pub fn of<T: std::any::Any + Send + Sync>(record: &std::sync::Arc<T>) -> Self {
        Self::Record(record.clone())
    }
}

/// `ProjectModuleExpressionReferenceFact.role`: a let or SELECT value, a WHERE or an ORDER BY key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    ProjectModuleFactOccurrenceRole(
        crate::_project::module_semantic_fact_preservation::ProjectModuleFactOccurrenceRole,
    ),
    ProjectModuleWhereReferenceRole(
        crate::_project::module_semantic_fact_preservation::ProjectModuleWhereReferenceRole,
    ),
    ProjectModuleOrderReferenceRole(
        crate::_project::module_semantic_fact_preservation::ProjectModuleOrderReferenceRole,
    ),
}
impl Role {
    /// The `StrEnum` value.
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::ProjectModuleFactOccurrenceRole(role) => role.value(),
            Self::ProjectModuleWhereReferenceRole(role) => role.value(),
            Self::ProjectModuleOrderReferenceRole(role) => role.value(),
        }
    }
}
impl PartialOrd for Role {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Role {
    /// `StrEnum` members order as their strings.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// Python `StrEnum`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StrEnum;

/// Python `T`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct T;

/// Python `Type`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Type;

/// Python `Value`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Value;

pub mod unported {
    pub mod errors {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Copy, Default)]
        pub struct Diagnostic;
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Copy, Default)]
        pub struct SourceLocation;
    }
}
