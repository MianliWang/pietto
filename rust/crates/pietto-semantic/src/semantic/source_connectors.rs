//! Mirror of `pietto.semantic.source_connectors` (`src/pietto/semantic/source_connectors.py`, 303 lines; Pietto 191f0eed).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Definition, Expr, Id, LiteralValue, NameOrDotted, NodeId, Script, SourceDef,
};
use pietto_diag::errors::{Diagnostic, Severity};

use crate::semantic::model::{TypeKind, ValueType, ValueTypeKind};
use crate::semantic::shapes::span_location;

/// Internal row type carrier for an already checked VALUES body, called with
/// its number of rows. Neither a connector spelling the parser can produce nor
/// a physical table.
pub const FILE_VALUES: &str = "pietto$values";

/// The same for a set operation, called with the places of its operation and quantifier
/// (`set_operations::operation`) and the names of its operands.
pub const FILE_SET: &str = "pietto$set";

pub const _POSTGRES_TABLE: &str = "postgres.table";

pub const _MYSQL_TABLE: &str = "mysql.table";

pub const _SQLITE_TABLE: &str = "sqlite.table";

pub const _BIGQUERY_TABLE: &str = "bigquery.table";
pub const _REDSHIFT_TABLE: &str = "redshift.table";
pub const _SNOWFLAKE_TABLE: &str = "snowflake.table";
pub const _TRINO_TABLE: &str = "trino.table";

pub const _DUCKDB_ARROW: &str = "duckdb.arrow";

/// The built-in connectors of each compilation mode. A single file's set grows with its
/// emitters; a LEGACY_FLAT project emits no SQL and keeps its own set, so a single-file-only
/// connector (D78.01) stays unknown there. `duckdb.arrow` is project-only (AD78.03), so only an
/// EXPLICIT_MODULES project knows it; such a project also knows `sqlite.table` (PL.47).
pub const SINGLE_FILE_CONNECTORS: &[&str] = &[
    _POSTGRES_TABLE,
    _MYSQL_TABLE,
    _SQLITE_TABLE,
    _BIGQUERY_TABLE,
    _REDSHIFT_TABLE,
    _SNOWFLAKE_TABLE,
    _TRINO_TABLE,
];

pub const LEGACY_FLAT_CONNECTORS: &[&str] = &[_POSTGRES_TABLE, _MYSQL_TABLE];

pub const EXPLICIT_MODULE_CONNECTORS: &[&str] = &[
    _POSTGRES_TABLE,
    _MYSQL_TABLE,
    _DUCKDB_ARROW,
    _SQLITE_TABLE,
    _BIGQUERY_TABLE,
    _REDSHIFT_TABLE,
    _SNOWFLAKE_TABLE,
    _TRINO_TABLE,
];

/// The connectors whose one argument is a non-empty string literal; a project's `sqlite.table`
/// too, while a single file checks that string's table-name form.
pub const _LITERAL_KEY_CONNECTORS: &[&str] = &[
    _MYSQL_TABLE,
    _DUCKDB_ARROW,
    _BIGQUERY_TABLE,
    _REDSHIFT_TABLE,
    _SNOWFLAKE_TABLE,
    _TRINO_TABLE,
];

/// py: `_TABLE_NAME_FORMS`: the table names a single-file connector string spells; a
/// `sqlite.table` string names a bare table only (D78.01).
pub fn _table_name_forms(connector: &str) -> &'static [&'static str] {
    match connector {
        _POSTGRES_TABLE | _MYSQL_TABLE => &["<table>", "<schema>.<table>"],
        _SQLITE_TABLE => &["<table>"],
        _BIGQUERY_TABLE | _REDSHIFT_TABLE | _SNOWFLAKE_TABLE | _TRINO_TABLE => {
            &["<table>", "<schema>.<table>", "<catalog>.<schema>.<table>"]
        }
        _ => &[],
    }
}

/// Diagnostic starts per path, sorted (`starts` in `check_table_names`).
type Starts = IndexMap<Option<pyvalue::PyStr>, Vec<(i64, i64)>>;

/// py: `semantic/source_connectors.py:50`: one `<table>` or `<schema>.<table>` string per
/// single-file connector, and one `<table>` string per `sqlite.table` (only single-file
/// analysis runs this check; see the Python docstring for the full rule).
pub fn check_table_names(
    ast: &Ast,
    script: Id<Script>,
    reported: &[Arc<Diagnostic>],
) -> Vec<Arc<Diagnostic>> {
    let mut starts: Starts = IndexMap::new();
    for reported_diagnostic in reported {
        let location = &reported_diagnostic.location;
        starts
            .entry(location.path.clone())
            .or_default()
            .push((location.line, location.column));
    }
    for positions in starts.values_mut() {
        positions.sort();
    }
    let mut diagnostics = Vec::new();
    for definition in &ast.get(script).definitions {
        let Definition::SourceDef(source) = definition else {
            continue;
        };
        let Expr::CallExpr(connector) = ast.get(*source).connector else {
            continue;
        };
        let connector_name = _callee_name(ast, connector);
        let arguments = &ast.get(connector).arguments;
        if matches!(connector_name.as_str(), FILE_VALUES | FILE_SET) {
            continue;
        }
        let known = SINGLE_FILE_CONNECTORS.contains(&connector_name.as_str());
        if !known || arguments.len() != 1 {
            // The signature check leaves a call with an Unknown argument to that argument's
            // error; an argument without one leaves the call's own error to this check.
            if !_has_start_within(ast, &starts, connector.raw()) {
                diagnostics.push(if known {
                    _invalid_arguments_diagnostic(ast, connector, &connector_name)
                } else {
                    _connector_diagnostic(
                        ast,
                        connector.raw(),
                        &format!("Unknown source connector: {connector_name}"),
                    )
                });
            }
            continue;
        }
        let argument = arguments[0];
        let forms = _table_name_forms(&connector_name);
        let text = match argument {
            Expr::LiteralExpr(literal) => match &ast.get(literal).value {
                LiteralValue::Str(text) => Some(&**text),
                _ => None,
            },
            _ => None,
        };
        let Some(text) = text else {
            if !_has_start_within(ast, &starts, connector.raw()) {
                let quoted: Vec<String> = forms.iter().map(|form| format!("\"{form}\"")).collect();
                diagnostics.push(_connector_diagnostic(
                    ast,
                    argument.raw(),
                    &format!(
                        "Invalid source connector arguments for {connector_name}: expected a string literal {}",
                        quoted.join(" or ")
                    ),
                ));
            }
            continue;
        };
        if connector_name == _MYSQL_TABLE && text.is_empty() {
            continue;
        }
        let parts: Vec<&str> = text.split('.').collect();
        let problem = if parts.len() <= forms.len() && parts.iter().all(|part| !part.is_empty()) {
            if connector_name != _MYSQL_TABLE || !_mysql_check_refuses(&parts) {
                continue;
            }
            "a table or database name must not end with a space or hold /, \\ or a character outside the Basic Multilingual Plane".to_owned()
        } else {
            format!("expected {}", forms.join(" or "))
        };
        diagnostics.push(_connector_diagnostic(
            ast,
            argument.raw(),
            &format!("Invalid source connector arguments for {connector_name}: {problem}"),
        ));
    }
    diagnostics
}

/// py: `semantic/source_connectors.py:140`: whether `family` SQL can name `name`: an output
/// label, a column or, with `relation`, a table or schema; the rule project emission applies.
/// (A Python `name` that is not a `str`, or does not encode as UTF-8, is `False`; a Rust `&str`
/// is always both.)
pub fn identifier_valid(name: &str, family: &str, label: bool, relation: bool) -> bool {
    if name.is_empty() || name.contains('\0') {
        return false;
    }
    if family == "postgres" {
        return name.len() <= 63;
    }
    if family != "mysql"
        || name.chars().count() > if label { 256 } else { 64 }
        || name.chars().any(|c| u32::from(c) > 0xFFFF)
    {
        return false;
    }
    // MySQL counts vertical tab as space here, but not non-breaking space.
    if !label && name.ends_with(|c| matches!(c, ' ' | '\t'..='\r')) {
        return false;
    }
    !relation || !name.chars().any(|c| matches!(c, '.' | '/' | '\\'))
}

/// py: `semantic/source_connectors.py:162`: whether single-file `check` refuses the parts of a
/// `mysql.table` string.
pub fn _mysql_check_refuses(parts: &[&str]) -> bool {
    if parts
        .iter()
        .any(|part| part.contains('\0') || part.chars().count() > 64)
    {
        return false;
    }
    !parts
        .iter()
        .all(|part| identifier_valid(part, "mysql", false, true))
}

/// py: `semantic/source_connectors.py:179`: validate source connectors against the built-in
/// catalog of one compilation mode (`SINGLE_FILE_CONNECTORS`, `LEGACY_FLAT_CONNECTORS` or
/// `EXPLICIT_MODULE_CONNECTORS`).
pub fn check_source_connectors(
    ast: &Ast,
    script: Id<Script>,
    expression_value_types: &IndexMap<Expr, Arc<ValueType>>,
    connectors: &[&str],
) -> Vec<Arc<Diagnostic>> {
    ast.get(script)
        .definitions
        .iter()
        .filter_map(|definition| match definition {
            Definition::SourceDef(source) => _check_connector(
                ast,
                ast.get(*source).connector,
                expression_value_types,
                connectors,
            ),
            _ => None,
        })
        .collect()
}

/// py: `semantic/source_connectors.py:203`: validate one connector call without database access.
pub fn _check_connector(
    ast: &Ast,
    expression: Expr,
    expression_value_types: &IndexMap<Expr, Arc<ValueType>>,
    connectors: &[&str],
) -> Option<Arc<Diagnostic>> {
    let Expr::CallExpr(call) = expression else {
        return Some(_connector_diagnostic(
            ast,
            expression.raw(),
            "Invalid source connector expression",
        ));
    };
    let arguments = &ast.get(call).arguments;
    let argument_types: Vec<Option<&Arc<ValueType>>> = arguments
        .iter()
        .map(|argument| expression_value_types.get(argument))
        .collect();
    if argument_types
        .iter()
        .flatten()
        .any(|value_type| value_type.kind == ValueTypeKind::Unknown)
    {
        return None;
    }
    let connector_name = _callee_name(ast, call);
    if matches!(connector_name.as_str(), FILE_VALUES | FILE_SET)
        && connectors == SINGLE_FILE_CONNECTORS
    {
        return None;
    }
    if !connectors.contains(&connector_name.as_str()) {
        return Some(_connector_diagnostic(
            ast,
            call.raw(),
            &format!("Unknown source connector: {connector_name}"),
        ));
    }
    if argument_types.len() != 1 {
        return Some(_invalid_arguments_diagnostic(ast, call, &connector_name));
    }
    let text_typed = argument_types[0].is_some_and(|value_type| {
        value_type.resolved_type.kind == TypeKind::Builtin
            && value_type.resolved_type.name == "Text"
    });
    if !text_typed {
        return Some(_invalid_arguments_diagnostic(ast, call, &connector_name));
    }
    if _LITERAL_KEY_CONNECTORS.contains(&connector_name.as_str())
        || (connector_name == _SQLITE_TABLE && connectors == EXPLICIT_MODULE_CONNECTORS)
    {
        let non_empty_literal = match arguments[0] {
            Expr::LiteralExpr(literal) => {
                matches!(&ast.get(literal).value, LiteralValue::Str(text) if !text.is_empty())
            }
            _ => false,
        };
        if !non_empty_literal {
            return Some(_invalid_arguments_diagnostic(ast, call, &connector_name));
        }
    }
    None
}

/// The database family of a source's connector call, and the string it is called with: a table
/// name, or an Arrow key. `None` for a connector of no family and for an argument that is no
/// string literal.
pub fn connector_target(ast: &Ast, connector: Expr) -> (Option<&'static str>, Option<String>) {
    let Expr::CallExpr(call) = connector else {
        return (None, None);
    };
    let family = match _callee_name(ast, call).as_str() {
        _POSTGRES_TABLE => Some("postgres"),
        _MYSQL_TABLE => Some("mysql"),
        _SQLITE_TABLE => Some("sqlite"),
        _DUCKDB_ARROW => Some("duckdb"),
        _BIGQUERY_TABLE => Some("bigquery"),
        _REDSHIFT_TABLE => Some("redshift"),
        _SNOWFLAKE_TABLE => Some("snowflake"),
        _TRINO_TABLE => Some("trino"),
        _ => None,
    };
    let text = match ast.get(call).arguments.first() {
        Some(Expr::LiteralExpr(literal)) => match &ast.get(*literal).value {
            LiteralValue::Str(text) => Some(text.to_string()),
            _ => None,
        },
        _ => None,
    };
    (family, text)
}

/// py: `semantic/source_connectors.py:255`: the source-level name of a connector call target.
pub fn _callee_name(ast: &Ast, expression: Id<CallExpr>) -> String {
    match ast.get(expression).callee {
        NameOrDotted::NameExpr(name) => ast.get(name).name.clone(),
        NameOrDotted::DottedNameExpr(dotted) => ast.get(dotted).parts.join("."),
    }
}

/// Whether `source` holds the rows of a VALUES body of a single file, and no stored data.
pub fn is_values(ast: &Ast, source: Id<SourceDef>) -> bool {
    is_called(ast, source, FILE_VALUES)
}

/// Whether `source` stands for a set operation of a single file.
pub fn is_set(ast: &Ast, source: Id<SourceDef>) -> bool {
    is_called(ast, source, FILE_SET)
}

fn is_called(ast: &Ast, source: Id<SourceDef>, connector: &str) -> bool {
    matches!(ast.get(source).connector, Expr::CallExpr(call) if _callee_name(ast, call) == connector)
}

/// py: `semantic/source_connectors.py:264`: a known connector call with incompatible arguments.
pub fn _invalid_arguments_diagnostic(
    ast: &Ast,
    expression: Id<CallExpr>,
    connector_name: &str,
) -> Arc<Diagnostic> {
    _connector_diagnostic(
        ast,
        expression.raw(),
        &format!("Invalid source connector arguments for {connector_name}"),
    )
}

/// py: `semantic/source_connectors.py:276`: whether a sorted diagnostic start lies inside one
/// node's half-open span.
pub fn _has_start_within(ast: &Ast, starts: &Starts, node: NodeId) -> bool {
    let span = ast.node(node).span().expect("a Node has a span");
    let path = span.path.as_deref().cloned();
    let Some(positions) = starts.get(&path) else {
        return false;
    };
    let start = (i64::from(span.line), i64::from(span.column));
    let index = positions.partition_point(|position| *position < start);
    let end = (i64::from(span.end_line), i64::from(span.end_column));
    index < positions.len() && positions[index] < end
}

/// py: `semantic/source_connectors.py:288`: a connector diagnostic at one connector expression
/// or argument.
pub fn _connector_diagnostic(ast: &Ast, node: NodeId, message: &str) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        "PIE-S2306",
        Severity::Error,
        message,
        span_location(ast, node),
        None,
    ))
}
