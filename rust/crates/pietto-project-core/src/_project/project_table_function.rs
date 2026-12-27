//! Mirror of `pietto._project.project_table_function` (`src/pietto/_project/project_table_function.py`, 243 lines; Pietto 191f0eed).
//! Bounded native table functions: the one closed PostgreSQL `generate_series`.

use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Id, NameOrDotted, Span, TableFunctionRelationDef};
use pietto_diag::errors::{Diagnostic, Severity};
use pyvalue::{PyError, PyErrorKind};

use crate::_project::model::ProjectRowSchema;
use crate::_project::project_values::{
    ProjectValuesColumn, columns_schema, expression_span, fixed_literal, span_location,
};

/// py: `_project/project_table_function.py:24` — D70.07: the static row
/// bound of one generate_series call (the default max_rows).
pub const GENERATE_SERIES_MAX_ROWS: i64 = 1_048_576;

/// py: `_project/project_table_function.py:25`
pub const _INT_MIN: i64 = i64::MIN;

/// py: `_project/project_table_function.py:26`
pub const _INT_MAX: i64 = i64::MAX;

/// py: `_project/project_table_function.py:29`
pub const FUNCTION_NOT_ADMITTED: &str = "PIE-S2373";

/// py: `_project/project_table_function.py:30`
pub const ARGUMENT_COUNT: &str = "PIE-S2374";

/// py: `_project/project_table_function.py:31`
pub const NOT_A_FIXED_INTEGER: &str = "PIE-S2375";

/// py: `_project/project_table_function.py:32`
pub const ZERO_STEP: &str = "PIE-S2376";

/// py: `_project/project_table_function.py:33`
pub const ROW_BOUND: &str = "PIE-S2377";

/// py: `_project/project_table_function.py:37`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectTableFunctionSignature {
    pub name: String,
    pub family: String,
    pub identity: String,
    pub argument_type: String,
    pub arity: i64,
    pub determinism: String,
    pub side_effects: String,
    pub error_behavior: String,
    pub evaluation_count: String,
}
impl ProjectTableFunctionSignature {
    /// py: line 58 — admission consumes explicit determinism and side-effect evidence.
    #[must_use]
    pub fn admitted(&self) -> bool {
        self.determinism == "deterministic" && self.side_effects == "side_effect_free"
    }
}

/// py: `_project/project_table_function.py:67`
pub static GENERATE_SERIES: LazyLock<Arc<ProjectTableFunctionSignature>> = LazyLock::new(|| {
    Arc::new(ProjectTableFunctionSignature {
        name: "generate_series".to_owned(),
        family: "postgres".to_owned(),
        identity: "pg_catalog.generate_series(pg_catalog.int8,pg_catalog.int8,pg_catalog.int8)"
            .to_owned(),
        argument_type: "pg_catalog.int8".to_owned(),
        arity: 3,
        determinism: "deterministic".to_owned(),
        side_effects: "side_effect_free".to_owned(),
        error_behavior: "unknown".to_owned(),
        evaluation_count: "unknown".to_owned(),
    })
});

/// py: `_project/project_table_function.py:79` — the closed catalog: one
/// function, one overload, no search.
pub static CATALOG: LazyLock<IndexMap<String, Arc<ProjectTableFunctionSignature>>> =
    LazyLock::new(|| IndexMap::from([("generate_series".to_owned(), GENERATE_SERIES.clone())]));

/// py: `_project/project_table_function.py:82` — exact rows of
/// `generate_series(start, stop, step)`.
///
/// # Errors
/// `ValueError` when `step` is zero.
pub fn series_row_count(start: i64, stop: i64, step: i64) -> Result<i128, PyError> {
    if step == 0 {
        return Err(PyError {
            kind: PyErrorKind::ValueError,
            message: "generate_series step must be nonzero".to_owned(),
        });
    }
    if (step > 0 && start > stop) || (step < 0 && start < stop) {
        return Ok(0);
    }
    let (start, stop, step) = (i128::from(start), i128::from(stop), i128::from(step));
    Ok((stop - start).abs() / step.abs() + 1)
}

/// py: `_project/project_table_function.py:93`
#[derive(Debug)]
pub struct ProjectTableFunctionRelation {
    pub definition: Id<TableFunctionRelationDef>,
    pub signature: Option<Arc<ProjectTableFunctionSignature>>,
    pub arguments: Vec<i64>,
    pub row_count: i64,
    pub columns: Vec<Arc<ProjectValuesColumn>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub schema: Option<Arc<ProjectRowSchema>>,
}
impl PartialEq for ProjectTableFunctionRelation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectTableFunctionRelation {}
impl std::hash::Hash for ProjectTableFunctionRelation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectTableFunctionRelation {
    /// py: line 93 (with `__post_init__`, line 109)
    #[must_use]
    pub fn new(ast: &Ast, definition: Id<TableFunctionRelationDef>) -> Self {
        let (signature, arguments, rows, diagnostics) = _analyze(ast, definition);
        let columns = vec![Arc::new(
            ProjectValuesColumn::new(0, &ast.get(definition).name, "Int", None, false)
                .expect("a parsed binding name is not empty"),
        )];
        let complete = diagnostics.is_empty();
        Self {
            definition,
            signature: signature.filter(|_| complete),
            arguments: if complete { arguments } else { Vec::new() },
            row_count: if complete { rows } else { 0 },
            schema: complete.then(|| columns_schema(&columns)),
            columns,
            diagnostics,
        }
    }
}

/// py: `_project/project_table_function.py:135`
#[must_use]
pub fn table_function_diagnostics(
    ast: &Ast,
    definition: Id<TableFunctionRelationDef>,
) -> Vec<Arc<Diagnostic>> {
    ProjectTableFunctionRelation::new(ast, definition).diagnostics
}

/// py: `_project/project_table_function.py:143`
#[must_use]
pub fn _diagnostic(span: &Span, code: &str, message: &str) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        span_location(span),
        None,
    ))
}

type Analysis = (
    Option<Arc<ProjectTableFunctionSignature>>,
    Vec<i64>,
    i64,
    Vec<Arc<Diagnostic>>,
);

fn refused(diagnostic: Arc<Diagnostic>) -> Analysis {
    (None, Vec::new(), 0, vec![diagnostic])
}

/// py: `_project/project_table_function.py:158`
#[must_use]
pub fn _analyze(ast: &Ast, definition: Id<TableFunctionRelationDef>) -> Analysis {
    let call = ast.get(ast.get(ast.get(definition).source).call);
    let callee_span = ast
        .node(call.callee.raw())
        .span()
        .expect("a callee is a Node");
    let signature = match call.callee {
        NameOrDotted::NameExpr(name) => CATALOG.get(&ast.get(name).name),
        NameOrDotted::DottedNameExpr(_) => None,
    };
    let Some(signature) = signature.filter(|signature| signature.admitted()) else {
        return refused(_diagnostic(
            callee_span,
            FUNCTION_NOT_ADMITTED,
            "Only generate_series(Int, Int, Int) is an admitted table function.",
        ));
    };
    if call.arguments.len() as i64 != signature.arity {
        return refused(_diagnostic(
            &call.span,
            ARGUMENT_COUNT,
            &format!(
                "generate_series takes exactly 3 arguments, not {}.",
                call.arguments.len()
            ),
        ));
    }
    let mut diagnostics = Vec::new();
    let mut values = Vec::new();
    for argument in &call.arguments {
        let (fixed, value) = fixed_literal(ast, *argument);
        // `type(value) is not int`: a bool is not an int here.
        match value.as_i64().filter(|_| fixed) {
            Some(value) => values.push(value),
            None => diagnostics.push(_diagnostic(
                expression_span(ast, *argument),
                NOT_A_FIXED_INTEGER,
                "generate_series arguments are fixed non-null Int literals \
                 within the signed 64-bit range, not parameters or expressions.",
            )),
        }
    }
    if !diagnostics.is_empty() {
        return (None, Vec::new(), 0, diagnostics);
    }
    let [start, stop, step] = values[..] else {
        unreachable!("the arity is 3")
    };
    if step == 0 {
        return refused(_diagnostic(
            expression_span(ast, call.arguments[2]),
            ZERO_STEP,
            "generate_series step cannot be zero.",
        ));
    }
    let rows = series_row_count(start, stop, step).expect("a nonzero step");
    if rows > i128::from(GENERATE_SERIES_MAX_ROWS) {
        return refused(_diagnostic(
            &call.span,
            ROW_BOUND,
            &format!(
                "generate_series produces {rows} rows; at most {GENERATE_SERIES_MAX_ROWS} are allowed."
            ),
        ));
    }
    let rows = i64::try_from(rows).expect("within GENERATE_SERIES_MAX_ROWS");
    (
        Some(signature.clone()),
        vec![start, stop, step],
        rows,
        Vec::new(),
    )
}
