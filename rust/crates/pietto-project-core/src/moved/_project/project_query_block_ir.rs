//! Items of `pietto._project.project_query_block_ir` moved down into `pietto-project-core` (crate-dag section 4.2).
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

/// py: `_project/project_query_block_ir.py:5201`
#[derive(Debug)]
pub struct CompiledIRReference {
    pub scope: crate::py::Object,
    pub kind: String,
    pub position: i64,
}
impl PartialEq for CompiledIRReference {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledIRReference {}
impl std::hash::Hash for CompiledIRReference {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
