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
pyvalue::identity_eq!(CompiledBlock);

/// py: `_project/project_compiled_lowering.py:55`
#[derive(Debug)]
pub struct CompiledSubject {
    pub r#ref: Arc<CompiledIRReference>,
}
pyvalue::identity_eq!(CompiledSubject);
