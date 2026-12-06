//! `project_compiled_lowering`'s two record wrappers, moved down from `pietto-compiled`
//! (which re-exports them): emit's AST holds them on the compiled path.

use std::sync::Arc;

use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStageKind;
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;

/// py: `_project/project_compiled_lowering.py:49`
#[derive(Debug)]
pub struct CompiledBlock {
    pub r#ref: Arc<CompiledIRReference>,
    pub kind: ProjectSQLStageKind,
}
impl PartialEq for CompiledBlock {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledBlock {}
impl std::hash::Hash for CompiledBlock {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_compiled_lowering.py:55`
#[derive(Debug)]
pub struct CompiledSubject {
    pub r#ref: Arc<CompiledIRReference>,
}
impl PartialEq for CompiledSubject {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSubject {}
impl std::hash::Hash for CompiledSubject {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
