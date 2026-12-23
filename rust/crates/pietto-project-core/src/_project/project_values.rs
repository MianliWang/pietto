//! Mirror of `pietto._project.project_values` (`src/pietto/_project/project_values.py`, 258 lines; Pietto 191f0eed).
//! Typed VALUES relation semantics: header schema, fixed literal cells, limits.

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Expr, Id, LiteralValue, Nullability, Span, ValuesRelationDef};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pyvalue::{PyError, PyErrorKind, PyInt};

use crate::_project::model::{
    ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability,
    ProjectRowResultRole, ProjectRowSchema,
};

/// py: `_project/project_values.py:29`
pub const VALUES_MAX_ROWS: i64 = 1000;

/// py: `_project/project_values.py:30`
pub const VALUES_MAX_COLUMNS: i64 = 64;

/// py: `_project/project_values.py:32` — the closed header type set, by name
/// (`bool`, `int`, `float`, `str`).
pub const _LITERAL_TYPES: [&str; 4] = ["Bool", "Int", "Float", "Text"];

/// py: `_project/project_values.py:38`
pub const _INT_MIN: i64 = i64::MIN;

/// py: `_project/project_values.py:39`
pub const _INT_MAX: i64 = i64::MAX;

/// py: `_project/project_values.py:42`
pub const DUPLICATE_COLUMN: &str = "PIE-S2001";

/// py: `_project/project_values.py:43`
pub const INVALID_COLUMN: &str = "PIE-S2361";

/// py: `_project/project_values.py:44`
pub const ROW_WIDTH: &str = "PIE-S2362";

/// py: `_project/project_values.py:45`
pub const NOT_A_LITERAL: &str = "PIE-S2363";

/// py: `_project/project_values.py:46`
pub const CELL_TYPE: &str = "PIE-S2364";

/// py: `_project/project_values.py:47`
pub const LIMIT_EXCEEDED: &str = "PIE-S2365";

/// py: `_project/project_values.py:49` — `bool | int | float | str | None`.
/// `Int` is any Python int; kept rows only hold signed 64-bit values.
#[derive(Debug, Clone, PartialEq)]
pub enum ProjectValuesLiteral {
    Bool(bool),
    Int(PyInt),
    Float(f64),
    Str(String),
    None,
}

impl ProjectValuesLiteral {
    /// The value as an `i64`, when it is an int within the signed 64-bit range.
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(value) => value.decimal_unlimited().parse().ok(),
            _ => None,
        }
    }
}

/// py: `_project/project_values.py:53`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectValuesColumn {
    pub position: i64,
    pub name: String,
    pub logical_type: String,
    pub nullable: bool,
    pub field: Arc<ProjectRowField>,
}
impl ProjectValuesColumn {
    /// py: line 53 (with `__post_init__`, line 62)
    ///
    /// # Errors
    /// `ValueError` for a header the VALUES admission would not admit.
    pub fn new(
        position: i64,
        name: &str,
        logical_type: &str,
        nullable: bool,
    ) -> Result<Self, PyError> {
        if position < 0 || name.is_empty() || !_LITERAL_TYPES.contains(&logical_type) {
            return Err(PyError {
                kind: PyErrorKind::ValueError,
                message: "VALUES column requires an admitted typed header.".to_owned(),
            });
        }
        let field = Arc::new(ProjectRowField {
            name: name.to_owned(),
            resolved_type: Arc::new(ProjectResolvedType {
                name: logical_type.to_owned(),
                kind: ProjectResolvedTypeKind::Builtin,
                symbol: None,
                nested: None,
            }),
            nullability: if nullable {
                ProjectRowFieldNullability::Nullable
            } else {
                ProjectRowFieldNullability::NonNull
            },
            field_def: None,
            provenance: None,
            result_role: ProjectRowResultRole::OrdinaryRowValue,
        });
        Ok(Self {
            position,
            name: name.to_owned(),
            logical_type: logical_type.to_owned(),
            nullable,
            field,
        })
    }
}

/// `ProjectRowSchema(fields={c.name: c.field for c in columns})`.
pub(crate) fn columns_schema(columns: &[Arc<ProjectValuesColumn>]) -> Arc<ProjectRowSchema> {
    Arc::new(ProjectRowSchema {
        fields: columns
            .iter()
            .map(|column| (column.name.clone(), column.field.clone()))
            .collect(),
        is_unknown: false,
    })
}

/// py: `_project/project_values.py:90`
#[derive(Debug)]
pub struct ProjectValuesRelation {
    pub definition: Id<ValuesRelationDef>,
    pub columns: Vec<Arc<ProjectValuesColumn>>,
    pub rows: Vec<Vec<ProjectValuesLiteral>>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub schema: Option<Arc<ProjectRowSchema>>,
}
impl PartialEq for ProjectValuesRelation {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectValuesRelation {}
impl std::hash::Hash for ProjectValuesRelation {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectValuesRelation {
    /// py: line 90 (with `__post_init__`, line 103)
    #[must_use]
    pub fn new(ast: &Ast, definition: Id<ValuesRelationDef>) -> Self {
        let (columns, rows, diagnostics) = _analyze(ast, definition);
        let schema = diagnostics.is_empty().then(|| columns_schema(&columns));
        Self {
            definition,
            columns,
            rows,
            diagnostics,
            schema,
        }
    }
}

/// py: `_project/project_values.py:119`
#[must_use]
pub fn values_diagnostics(ast: &Ast, definition: Id<ValuesRelationDef>) -> Vec<Arc<Diagnostic>> {
    ProjectValuesRelation::new(ast, definition).diagnostics
}

/// `SourceLocation(path=span.path, line=..., end_column=...)`.
pub(crate) fn span_location(span: &Span) -> Arc<SourceLocation> {
    Arc::new(SourceLocation::new(
        span.path.as_deref().cloned(),
        i64::from(span.line),
        i64::from(span.column),
        Some(i64::from(span.end_line)),
        Some(i64::from(span.end_column)),
    ))
}

/// py: `_project/project_values.py:125`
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

fn negated(value: &PyInt) -> PyInt {
    let text = value.decimal_unlimited();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(digits) => (false, digits),
        None => (true, text.as_str()),
    };
    PyInt::from_decimal(negative, digits).expect("an int's decimal digits")
}

/// py: `_project/project_values.py:140` — fold one authored cell: a literal,
/// or a sign directly on a number literal.
#[must_use]
pub fn fixed_literal(ast: &Ast, expression: Expr) -> (bool, ProjectValuesLiteral) {
    match expression {
        Expr::LiteralExpr(id) => match &ast.get(id).value {
            LiteralValue::None => return (true, ProjectValuesLiteral::None),
            LiteralValue::Bool(value) => return (true, ProjectValuesLiteral::Bool(*value)),
            LiteralValue::Int(value) => return (true, ProjectValuesLiteral::Int(value.clone())),
            LiteralValue::Float(value) => return (true, ProjectValuesLiteral::Float(*value)),
            LiteralValue::Decimal(value) => {
                return (true, ProjectValuesLiteral::Float(value.to_f64()));
            }
            LiteralValue::Str(value) => {
                return (true, ProjectValuesLiteral::Str(value.to_string()));
            }
            // A date value is only a single-file constant read, never a
            // project cell (`isinstance(value, date)` holds for a datetime too).
            LiteralValue::Date(_) | LiteralValue::DateTime(_) => {}
        },
        Expr::UnaryExpr(id) => {
            let unary = ast.get(id);
            let minus = unary.operator == "-";
            if (minus || unary.operator == "+")
                && let Expr::LiteralExpr(operand) = unary.operand
            {
                let literal = &ast.get(operand).value;
                if let LiteralValue::Int(value) = literal {
                    let value = if minus { negated(value) } else { value.clone() };
                    return (true, ProjectValuesLiteral::Int(value));
                }
                if let Some(value) = literal.binary64() {
                    let value = if minus { -value } else { value };
                    return (true, ProjectValuesLiteral::Float(value));
                }
            }
        }
        _ => {}
    }
    (false, ProjectValuesLiteral::None)
}

/// py: `_project/project_values.py:157`
#[must_use]
pub fn _cell_matches(value: &ProjectValuesLiteral, column: &ProjectValuesColumn) -> bool {
    let logical_type = match value {
        ProjectValuesLiteral::None => return column.nullable,
        ProjectValuesLiteral::Bool(_) => "Bool",
        ProjectValuesLiteral::Int(_) => "Int",
        ProjectValuesLiteral::Float(_) => "Float",
        ProjectValuesLiteral::Str(_) => "Text",
    };
    if logical_type != column.logical_type {
        return false;
    }
    match value {
        ProjectValuesLiteral::Int(_) => value.as_i64().is_some(),
        ProjectValuesLiteral::Float(value) => value.is_finite(),
        _ => true,
    }
}

pub(crate) fn expression_span(ast: &Ast, expression: Expr) -> &Span {
    ast.node(expression.raw())
        .span()
        .expect("an expression is a Node")
}

/// The columns, fixed rows and diagnostics of one VALUES body.
pub type ValuesAnalysis = (
    Vec<Arc<ProjectValuesColumn>>,
    Vec<Vec<ProjectValuesLiteral>>,
    Vec<Arc<Diagnostic>>,
);

/// py: `_project/project_values.py:169`
#[must_use]
pub fn _analyze(ast: &Ast, definition: Id<ValuesRelationDef>) -> ValuesAnalysis {
    let body = ast.get(ast.get(definition).body);
    let mut diagnostics = Vec::new();
    if body.columns.len() as i64 > VALUES_MAX_COLUMNS || body.rows.len() as i64 > VALUES_MAX_ROWS {
        diagnostics.push(_diagnostic(
            &body.span,
            LIMIT_EXCEEDED,
            &format!(
                "VALUES allows at most {VALUES_MAX_ROWS} rows and {VALUES_MAX_COLUMNS} columns."
            ),
        ));
    }
    let mut columns: Vec<Option<Arc<ProjectValuesColumn>>> = Vec::new();
    let mut seen = BTreeSet::new();
    for (position, column) in body.columns.iter().enumerate() {
        let column = ast.get(*column);
        let declared = ast.get(column.r#type);
        if !seen.insert(column.name.as_str()) {
            diagnostics.push(_diagnostic(
                &column.span,
                DUPLICATE_COLUMN,
                &format!("Duplicate VALUES column name '{}'.", column.name),
            ));
        }
        if !_LITERAL_TYPES.contains(&declared.name.as_str()) || !declared.arguments.is_empty() {
            diagnostics.push(_diagnostic(
                &declared.span,
                INVALID_COLUMN,
                "VALUES column type must be Bool, Int, Float or Text, \
                 optionally followed by '| None'.",
            ));
            columns.push(None);
            continue;
        }
        // Python lets the constructor's ValueError escape; a parsed column
        // name is never empty.
        let built = ProjectValuesColumn::new(
            position as i64,
            &column.name,
            &declared.name,
            declared.nullability == Nullability::Nullable,
        )
        .expect("a parsed VALUES header column is admitted");
        columns.push(Some(Arc::new(built)));
    }
    let mut rows = Vec::new();
    for row in &body.rows {
        let row = ast.get(*row);
        if row.values.len() != columns.len() {
            diagnostics.push(_diagnostic(
                &row.span,
                ROW_WIDTH,
                &format!(
                    "VALUES row has {} values for {} columns.",
                    row.values.len(),
                    columns.len()
                ),
            ));
            continue;
        }
        let mut values = Vec::new();
        for (cell, column) in row.values.iter().zip(&columns) {
            let (fixed, value) = fixed_literal(ast, *cell);
            if !fixed {
                diagnostics.push(_diagnostic(
                    expression_span(ast, *cell),
                    NOT_A_LITERAL,
                    "VALUES cells accept fixed literals only, not parameters or expressions.",
                ));
            } else if let Some(column) = column
                && !_cell_matches(&value, column)
            {
                diagnostics.push(_diagnostic(
                    expression_span(ast, *cell),
                    CELL_TYPE,
                    &format!(
                        "VALUES cell does not match column '{}' declared {}{}.",
                        column.name,
                        column.logical_type,
                        if column.nullable { " | None" } else { "" }
                    ),
                ));
            }
            values.push(value);
        }
        rows.push(values);
    }
    let complete: Vec<_> = columns.into_iter().flatten().collect();
    if diagnostics.is_empty() {
        (complete, rows, diagnostics)
    } else {
        (complete, Vec::new(), diagnostics)
    }
}
