//! Implementations of lower crates' port traits (crate-dag section 4).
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

impl pietto_project_core::ports::CompiledIr
    for crate::_project::project_query_block_ir::CompiledIROperator
{
    fn kind(&self) -> pietto_project_core::ports::CompiledIrKind {
        pietto_project_core::ports::CompiledIrKind::CompiledIROperator
    }
}
impl pietto_project_core::ports::CompiledIr
    for crate::_project::project_query_block_ir::CompiledIRRowOutput
{
    fn kind(&self) -> pietto_project_core::ports::CompiledIrKind {
        pietto_project_core::ports::CompiledIrKind::CompiledIRRowOutput
    }
}
impl pietto_project_core::ports::CompiledIr
    for crate::_project::project_query_block_ir::CompiledQueryBlockIR
{
    fn kind(&self) -> pietto_project_core::ports::CompiledIrKind {
        pietto_project_core::ports::CompiledIrKind::CompiledQueryBlockIR
    }
}

impl pietto_project_core::ports::CompiledIrOperator
    for crate::_project::project_query_block_ir::CompiledIROperator
{
    fn r#ref(
        &self,
    ) -> &std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    > {
        &self.r#ref
    }
    fn owner(
        &self,
    ) -> &std::sync::Arc<
        pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence,
    > {
        &self.owner
    }
    fn kind(&self) -> &str {
        &self.kind
    }
    fn record(
        &self,
    ) -> &std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Record> {
        &self.record
    }
    fn fields(
        &self,
    ) -> Vec<(
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
        pietto_project_core::_project::model::ProjectRowFieldNullability,
    )> {
        self.fields
            .iter()
            .map(|field| (field.r#ref.clone(), field.effective_nullability()))
            .collect()
    }
    fn relational(
        &self,
    ) -> &std::sync::Arc<
        pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
    >{
        &self.properties.relational
    }
}
impl pietto_project_core::ports::CompiledIrBlock
    for crate::_project::project_query_block_ir::CompiledQueryBlockIR
{
    fn completed(
        &self,
    ) -> &std::sync::Arc<
        pietto_project_core::_project::project_completed_semantics::CompiledCompletedSemanticResult,
    > {
        &self.completed
    }
    fn references(
        &self,
    ) -> &indexmap::IndexMap<
        std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    > {
        &self.references
    }
    fn operators(&self) -> Vec<std::sync::Arc<dyn pietto_project_core::ports::CompiledIrOperator>> {
        self.operators
            .iter()
            .map(|operator| {
                operator.clone()
                    as std::sync::Arc<dyn pietto_project_core::ports::CompiledIrOperator>
            })
            .collect()
    }
}
