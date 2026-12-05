//! Items of `pietto._project.project_compiled_verification` moved down into `pietto-project-base` (crate-dag section 4.2).

use crate::_project::project_compiled_schema::CompiledError;

/// py: `_project/project_compiled_verification.py:76`
pub const RELATIONS: &[&str] = &[
    "source",
    "scan",
    "row",
    "join",
    "aggregate",
    "window",
    "result",
    "set",
    "values",
    "table_function",
];

/// py: `_project/project_compiled_verification.py:147`
pub fn need(condition: bool, category: &str) -> Result<(), CompiledError> {
    if condition {
        Ok(())
    } else {
        Err(CompiledError(format!("COMPILED_{category}")))
    }
}
