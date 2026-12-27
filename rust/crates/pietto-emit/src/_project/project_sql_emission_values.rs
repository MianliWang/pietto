//! Mirror of `pietto._project.project_sql_emission_values` (`src/pietto/_project/project_sql_emission_values.py`, 454 lines; Pietto 191f0eed).
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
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

use std::collections::HashMap;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_plan::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef as Ref};
use pietto_plan::_project::project_sql_plan_values::{
    ProjectSQLValuesBody, ProjectSQLValuesColumn,
};

use pietto_plan::_project::project_sql_emission_parameters::{self as parameters, PyValue};

use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan::ProjectSQLPort;
use pietto_project_core::_project::project_values::ProjectValuesLiteral;
use pietto_semantic::semantic::decimal_types::DecimalType;

use crate::_project::project_sql_emission_ast::{
    OrCompiled, SQLSymbol, Unit, canonical_is, problem, terminal_ref,
};
use crate::_project::project_sql_emission_contract::{Blocker, Premise, PremiseScope};
use crate::_project::project_sql_emission_rows::{self as rows, PlanRef, Realization, StageColumn};
use crate::_project::project_sql_emission_scopes::PortOrCompiled;
use crate::_project::project_sql_emission_scopes::{ScopeDefinition, Terminal};
use crate::py::BoolOrStr;
use pietto_plan::_project::project_sql_plan::CompiledSQLPlan;
use pietto_plan::py::ProjectValuesRelationOrProjectTableFunctionRelation as Relation;
use pietto_project_base::_project::project_compiled_schema::{
    Record, ScalarValue, SchemaError, Value,
};
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;

/// py: `_project/project_sql_emission_values.py:31`
pub const ROWS_RULE: &str = "R04";

/// py: `_project/project_sql_emission_values.py:32`
pub const COLUMN_RULE: &str = "R02";

/// py: `_project/project_sql_emission_values.py:33`
pub const INT_BOUNDS: (i64, i64) = (i64::MIN, i64::MAX);

/// py: `_project/project_sql_emission_values.py:35`
pub const SERIES_FUNCTION: &str = "pg_catalog.generate_series";

/// py: `_project/project_sql_emission_values.py:36`
pub const SERIES_IDENTITY: &str =
    "pg_catalog.generate_series(pg_catalog.int8,pg_catalog.int8,pg_catalog.int8)";

/// py: `_project/project_sql_emission_values.py:39`
pub const SERIES_PHYSICAL: &str = "pg_int8";

/// py: `_project/project_sql_emission_values.py:42`
/// `_scalar(value)` of an int or str field, as an f-string writes it.
pub fn _scalar(value: &dyn std::fmt::Display) -> String {
    value.to_string()
}

/// py: `_project/project_sql_emission_values.py:47`
pub struct ValuesOutputColumn {
    pub ordinal: i64,
    pub source: OrCompiled<ProjectSQLValuesColumn, CompiledValuesColumnSource>,
    pub export: PortOrCompiled,
    pub output: Terminal,
    pub realization: std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>,
    pub physical: String,
    pub symbol: Arc<SQLSymbol>,
    pub label: String,
    pub column: std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>,
}
impl PartialEq for ValuesOutputColumn {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ValuesOutputColumn {}
impl std::hash::Hash for ValuesOutputColumn {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ValuesOutputColumn {
    /// py: line 60
    pub fn __repr__(&self) -> String {
        format!(
            "ValuesOutputColumn(ordinal={}, label={}, physical={})",
            self.ordinal, self.label, self.physical
        )
    }
}
name_debug!(ValuesOutputColumn, ValuesBody);

/// py: `_project/project_sql_emission_values.py:68`
pub struct ValuesBody {
    pub definition: Arc<ScopeDefinition>,
    pub body: OrCompiled<ProjectSQLValuesBody, CompiledValuesSubject>,
    pub index: i64,
    pub columns:
        Vec<std::sync::Arc<crate::_project::project_sql_emission_values::ValuesOutputColumn>>,
    /// `body.rows`: the fixed cells, `ProjectValuesLiteral::None` a NULL cell.
    pub rows: Vec<Vec<ProjectValuesLiteral>>,
    pub terminals: Vec<Terminal>,
    pub r#final: bool,
    pub symbol: Option<Arc<SQLSymbol>>,
    pub cte_columns: Vec<Arc<SQLSymbol>>,
    pub scope: Arc<SQLSymbol>,
    pub predicate: (),
    pub aggregation: (),
    pub window: (),
    pub function: Option<String>,
    pub arguments: Vec<i64>,
}
impl PartialEq for ValuesBody {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ValuesBody {}
impl std::hash::Hash for ValuesBody {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ValuesBody {
    /// py: line 89
    /// The plan VALUES body names this unit wherever a stage block would.
    pub fn block(&self) -> &Arc<ProjectSQLValuesBody> {
        &self.body
    }
    /// py: line 94
    pub fn __repr__(&self) -> String {
        format!(
            "ValuesBody(index={}, final={}, columns=<{}>, rows=<{}>)",
            self.index,
            if self.r#final { "True" } else { "False" },
            self.columns.len(),
            self.rows.len()
        )
    }
}

/// py: `_project/project_sql_emission_values.py:101`
pub fn bodies_by_definition(
    plan: &ProjectSQLPlan,
) -> IndexMap<Arc<Ref>, Arc<ProjectSQLValuesBody>> {
    let mut result = IndexMap::new();
    for body in &plan.values_bodies {
        if result.contains_key(&body.definition) {
            return IndexMap::new();
        }
        result.insert(body.definition.clone(), body.clone());
    }
    result
}

/// py: `_project/project_sql_emission_values.py:110`
/// Whether every VALUES body has the closed shape this owner emits.
pub fn bodies_admitted(plan: &ProjectSQLPlan) -> bool {
    let columns: HashMap<&Arc<Ref>, &Arc<ProjectSQLValuesColumn>> =
        plan.values_columns.iter().map(|c| (&c.r#ref, c)).collect();
    if bodies_by_definition(plan).len() != plan.values_bodies.len() {
        return false;
    }
    plan.values_bodies.iter().all(|body| {
        !body.columns.is_empty()
            && body.columns.len() == body.outputs.len()
            && body.columns.iter().all(|r| columns.contains_key(r))
            && body
                .columns
                .iter()
                .enumerate()
                .all(|(i, r)| columns[r].position == i as i64)
            && body.rows.iter().all(|row| row.len() == body.columns.len())
    })
}

/// py: `_project/project_sql_emission_values.py:127`
pub fn node_count(unit: &ValuesBody) -> i64 {
    let columns = unit.columns.len() as i64;
    if unit.function.is_some() {
        return 2 + columns + unit.arguments.len() as i64;
    }
    2 + columns * (1 + unit.rows.len() as i64)
}

/// py: `_project/project_sql_emission_values.py:135`
/// `values`: the column's fixed cells, `PyValue::None` for a NULL cell.
pub fn column_realization(
    tag: &str,
    decimal: Option<(i64, i64)>,
    nullable: bool,
    values: &[PyValue],
    family: &str,
) -> Option<Arc<Realization>> {
    let present: Vec<&PyValue> = values
        .iter()
        .filter(|v| !matches!(v, PyValue::None))
        .collect();
    if present
        .iter()
        .any(|value| !parameters::value_valid(tag, value, family))
    {
        return None;
    }
    if let Some((precision, scale)) = decimal {
        return rows::decimal_fits_target(family, precision, scale).then(|| {
            let digits = DecimalType { precision, scale };
            rows::decimal_realization(family, digits, &BoolOrStr::Bool(nullable))
        });
    }
    let physical = parameters::PHYSICAL
        .iter()
        .find(|(f, _)| *f == family)
        .expect("PHYSICAL[family]")
        .1;
    let kind = physical
        .iter()
        .find(|(t, _)| *t == tag)
        .expect("PHYSICAL[family][tag]")
        .1;
    let storage = rows::dict(&[("kind", kind)]);
    let domain = match tag {
        "Bool" => rows::dict(&[("kind", "bool01")]),
        "Int" => {
            let ints: Vec<i128> = present
                .iter()
                .map(|v| match v {
                    PyValue::Int(n) => n.decimal_unlimited().parse().expect("a valid Int cell"),
                    other => panic!("not an Int cell: {other:?}"),
                })
                .collect();
            let (low, high) = match (ints.iter().min(), ints.iter().max()) {
                (Some(low), Some(high)) => (*low, *high),
                _ => (i128::from(INT_BOUNDS.0), i128::from(INT_BOUNDS.1)),
            };
            let mut domain = rows::dict(&[("kind", "int_range")]);
            domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
            domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
            domain
        }
        "Float" => rows::dict(&[("kind", "finite_float"), ("format", "binary64")]),
        _ => {
            let width = present
                .iter()
                .map(|v| match v {
                    PyValue::Str(s) => s.len(),
                    other => panic!("len() of {other:?}"),
                })
                .max()
                .unwrap_or(0);
            let mut domain = rows::dict(&[("kind", "text")]);
            domain.insert("max_characters".to_owned(), rows::int_value(width as i64));
            let postgres = family == "postgres";
            domain.insert(
                "encoding".to_owned(),
                rows::str_value(if postgres { "UTF8" } else { "utf8mb4" }),
            );
            domain.insert(
                "collation".to_owned(),
                rows::str_value(if postgres { "C" } else { "utf8mb4_0900_bin" }),
            );
            domain.insert("padding".to_owned(), rows::str_value("NO PAD"));
            domain
        }
    };
    let value = Realization::new(tag, storage, BoolOrStr::Bool(nullable), domain, None);
    // A Text of VALUES comes from no column, as a literal elsewhere.
    if tag == "Text" {
        return Some(Arc::new(value));
    }
    rows::source_realization(&Arc::new(value))
}

/// py: `_project/project_sql_emission_values.py:165`
/// i128: an i64 series can hold 2**64 rows.
pub fn series_rows(start: i64, stop: i64, step: i64) -> i128 {
    if step == 0 {
        panic!("generate_series step must be nonzero");
    }
    if (step > 0 && start > stop) || (step < 0 && start < stop) {
        return 0;
    }
    (i128::from(stop) - i128::from(start)).abs() / i128::from(step).abs() + 1
}

/// py: `_project/project_sql_emission_values.py:175`
pub fn cell_token(tag: &str, value: &PyValue, family: &str) -> String {
    match value {
        PyValue::None => "NULL".to_owned(),
        value => parameters::scalar_token(tag, value, family),
    }
}

/// py: `_project/project_sql_emission_values.py:181`
/// Realize one VALUES definition as its own closed zero-input unit. Python's `symbol` argument
/// is always the `SQLSymbol` class; `Err` is the `(code, detail, subject, location)` problem.
pub fn build_values_unit(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    family: &str,
    definition: &Arc<ScopeDefinition>,
    body: &Arc<ProjectSQLValuesBody>,
    index: i64,
    r#final: bool,
) -> Result<Arc<ValuesBody>, Arc<Blocker>> {
    let exports = &definition.original.exports;
    let mut columns: Vec<&Arc<ProjectSQLValuesColumn>> = plan
        .values_columns
        .iter()
        .filter(|c| Arc::ptr_eq(&c.body, &body.r#ref))
        .collect();
    columns.sort_by_key(|c| c.position); // stable, as `sorted`
    if columns.len() != body.columns.len()
        || columns
            .iter()
            .zip(&body.columns)
            .any(|(c, r)| !Arc::ptr_eq(&c.r#ref, r))
        || columns.len() != exports.len()
        || exports.len() != definition.terminals.len()
        || body.rows.iter().any(|row| row.len() != columns.len())
    {
        return Err(problem(
            "PIE-B1001",
            "internal_values_inventory_drift",
            &body.r#ref,
            None,
        ));
    }
    let relation = match &body.relation {
        Relation::ProjectValuesRelation(relation) => relation,
        Relation::ProjectTableFunctionRelation(relation) => {
            // A table-function body always carries its `function` (plan invariant).
            assert!(
                body.function.is_some(),
                "table-function body without a function"
            );
            return _function_unit(
                ast, family, definition, body, relation, &columns, index, r#final,
            );
        }
    };
    if body.function.is_some() {
        // `body.relation.definition` of a VALUES relation reaches the table-function branch only
        // through a drifted plan; Python would read the wrong attribute and raise.
        panic!("AttributeError: a VALUES relation has no table-function source");
    }
    let authored = ast.get(ast.get(relation.definition).body);
    let mut realized = Vec::new();
    for (ordinal, ((column, export), terminal)) in columns
        .iter()
        .zip(exports)
        .zip(&definition.terminals)
        .enumerate()
    {
        let declared = &column.source;
        if !Arc::ptr_eq(&column.output, terminal_ref(terminal))
            || !canonical_is(terminal, export)
            || declared.position != ordinal as i64
        {
            return Err(problem(
                "PIE-B1001",
                "internal_values_column_inventory_drift",
                &column.r#ref,
                None,
            ));
        }
        let cells: Vec<PyValue> = body.rows.iter().map(|row| literal(&row[ordinal])).collect();
        let Some(realization) = column_realization(
            &declared.logical_type,
            declared.decimal,
            declared.nullable,
            &cells,
            family,
        ) else {
            return Err(problem(
                "PIE-B1002",
                "values_cell_unrepresentable",
                &column.r#ref,
                Some(ast.get(authored.columns[ordinal]).span.clone()),
            ));
        };
        let label = if r#final {
            export.identity.name.clone()
        } else {
            format!("c{ordinal}")
        };
        realized.push(output_column(
            ordinal as i64,
            column,
            export,
            terminal,
            realization,
            parameters::physical(family, &declared.logical_type)
                .expect("KeyError: PHYSICAL[family][logical_type]"),
            label,
        ));
    }
    Ok(Arc::new(ValuesBody {
        definition: definition.clone(),
        body: body.clone().into(),
        index,
        columns: realized,
        rows: body.rows.clone(),
        terminals: definition.terminals.clone(),
        r#final,
        symbol: (!r#final).then(|| SQLSymbol::new(index, body.r#ref.clone(), format!("p{index}"))),
        cte_columns: if r#final {
            Vec::new()
        } else {
            cte_columns(&definition.terminals)
        },
        scope: SQLSymbol::new(0, body.r#ref.clone(), format!("v{}", body.r#ref.position)),
        predicate: (),
        aggregation: (),
        window: (),
        function: None,
        arguments: Vec::new(),
    }))
}

/// One VALUES row cell as the plan's Python value (`None` a NULL cell).
pub(crate) fn literal(value: &ProjectValuesLiteral) -> PyValue {
    match value {
        ProjectValuesLiteral::Bool(v) => PyValue::Bool(*v),
        ProjectValuesLiteral::Int(v) => PyValue::Int(v.clone()),
        ProjectValuesLiteral::Float(v) => PyValue::Float(*v),
        ProjectValuesLiteral::Decimal(v) => {
            PyValue::Decimal(parameters::DecimalValue::Finite(v.clone()))
        }
        ProjectValuesLiteral::Str(v) => PyValue::Str(pyvalue::PyStr::from(v.as_str())),
        ProjectValuesLiteral::None => PyValue::None,
    }
}

/// `tuple(symbol(i, t.ref, f"c{i}") for i, t in enumerate(definition.terminals))`.
fn cte_columns(terminals: &[Terminal]) -> Vec<Arc<SQLSymbol>> {
    terminals
        .iter()
        .enumerate()
        .map(|(i, t)| SQLSymbol::new(i as i64, terminal_ref(t).clone(), format!("c{i}")))
        .collect()
}

/// `ValuesOutputColumn(ordinal, column, export, terminal, realization, physical, symbol(ordinal
/// + 1, export.ref, label), label, StageColumn(ordinal, label, terminal.ref, realization))`.
fn output_column(
    ordinal: i64,
    column: &Arc<ProjectSQLValuesColumn>,
    export: &Arc<ProjectSQLPort>,
    terminal: &Terminal,
    realization: Arc<Realization>,
    physical: &str,
    label: String,
) -> Arc<ValuesOutputColumn> {
    Arc::new(ValuesOutputColumn {
        ordinal,
        source: column.clone().into(),
        export: export.clone().into(),
        output: terminal.clone(),
        realization: realization.clone(),
        physical: physical.to_owned(),
        symbol: SQLSymbol::new(ordinal + 1, export.r#ref.clone(), label.clone()),
        column: Arc::new(StageColumn::new(
            ordinal,
            &label,
            terminal_ref(terminal).clone().into(),
            realization,
        )),
        label,
    })
}

/// py: `_project/project_sql_emission_values.py:264`
/// Realize one table-function input as a PostgreSQL CTE over its call. `emission_blockers` has
/// already refused every call off PostgreSQL and every binding PostgreSQL cannot spell.
pub fn _function_unit(
    ast: &Ast,
    family: &str,
    definition: &Arc<ScopeDefinition>,
    body: &Arc<ProjectSQLValuesBody>,
    relation: &pietto_project_core::_project::project_table_function::ProjectTableFunctionRelation,
    columns: &[&Arc<ProjectSQLValuesColumn>],
    index: i64,
    r#final: bool,
) -> Result<Arc<ValuesBody>, Arc<Blocker>> {
    let exports = &definition.original.exports;
    let authored = ast.get(relation.definition);
    if r#final || columns.len() != 1 {
        return Err(problem(
            "PIE-B1003",
            "table_function_not_admitted",
            &body.r#ref,
            Some(authored.span.clone()),
        ));
    }
    // `exports[0]`, `definition.terminals[0]`: IndexError in Python when empty.
    let (column, export, terminal) = (
        columns[0],
        exports.first().expect("IndexError: exports[0]"),
        definition
            .terminals
            .first()
            .expect("IndexError: terminals[0]"),
    );
    if !Arc::ptr_eq(&column.output, terminal_ref(terminal))
        || !canonical_is(terminal, export)
        || column.position != 0
        || column.source.logical_type != "Int"
        || column.source.nullable
    {
        return Err(problem(
            "PIE-B1001",
            "internal_values_column_inventory_drift",
            &column.r#ref,
            None,
        ));
    }
    let realization = column_realization("Int", None, false, &[], family).expect("Int realization");
    Ok(Arc::new(ValuesBody {
        definition: definition.clone(),
        body: body.clone().into(),
        index,
        columns: vec![output_column(
            0,
            column,
            export,
            terminal,
            realization,
            SERIES_PHYSICAL,
            "c0".to_owned(),
        )],
        rows: Vec::new(),
        terminals: definition.terminals.clone(),
        r#final: false,
        symbol: Some(SQLSymbol::new(
            index,
            body.r#ref.clone(),
            format!("p{index}"),
        )),
        cte_columns: cte_columns(&definition.terminals),
        scope: SQLSymbol::new(0, body.r#ref.clone(), authored.name.clone()),
        predicate: (),
        aggregation: (),
        window: (),
        function: body.function.clone(),
        arguments: body.arguments.clone(),
    }))
}

/// py: `_project/project_sql_emission_values.py:321`
/// Every requirement this VALUES unit's own generated structures introduce; `requirement` is the
/// caller's `requirement(kind, subject, rule, premises)`.
pub fn requirements<R>(
    premises: &[Arc<Premise>],
    unit: &ValuesBody,
    naming: &[Arc<Premise>],
    requirement: impl Fn(&str, &PlanRef, &str, Vec<Arc<Premise>>) -> R,
) -> Vec<R> {
    let encoding: Vec<Arc<Premise>> = premises
        .iter()
        .filter(|p| matches!(p.scope, PremiseScope::Statement) && p.key == "client_encoding")
        .cloned()
        .collect();
    let mut result = Vec::with_capacity(1 + unit.columns.len());
    if unit.function.is_some() {
        result.push(requirement(
            "table_function",
            &unit.body.r#ref(),
            ROWS_RULE,
            naming.to_vec(),
        ));
        for column in &unit.columns {
            result.push(requirement(
                "values_column",
                &column.source.r#ref(),
                COLUMN_RULE,
                Vec::new(),
            ));
        }
        return result;
    }
    result.push(requirement(
        "values_rows",
        &unit.body.r#ref(),
        ROWS_RULE,
        naming.to_vec(),
    ));
    for column in &unit.columns {
        let premises = if column.realization.tag == "Text" {
            encoding.clone()
        } else {
            Vec::new()
        };
        result.push(requirement(
            "values_column",
            &column.source.r#ref(),
            COLUMN_RULE,
            premises,
        ));
    }
    result
}

/// py: `_project/project_sql_emission_values.py:351`
/// Public evidence for one generated VALUES requirement (`kind`, `subject`), from its AST node:
/// `getattr(query, "units", ())`, so a row query (no units) has none.
pub fn requirement_evidence(
    units: &[Unit],
    kind: &str,
    subject: &Arc<Ref>,
) -> Vec<IndexMap<String, pyvalue::json::Value>> {
    use pyvalue::json::Value;
    for unit in units {
        let Unit::Values(unit) = unit else { continue };
        if kind == "table_function" && Arc::ptr_eq(&unit.body.r#ref, subject) {
            // `start, stop, step = unit.arguments`: ValueError unless exactly three.
            let [start, stop, step] = unit.arguments[..] else {
                panic!("ValueError: table-function arguments are not three");
            };
            let mut entry = IndexMap::new();
            entry.insert(
                "function".to_owned(),
                unit.function
                    .as_deref()
                    .map_or(Value::Null, rows::str_value),
            );
            entry.insert(
                "arguments".to_owned(),
                Value::Array(
                    [start, stop, step]
                        .iter()
                        .map(|v| rows::str_value(&v.to_string()))
                        .collect(),
                ),
            );
            entry.insert(
                "rows".to_owned(),
                Value::Int(pyvalue::PyInt::from(series_rows(start, stop, step))),
            );
            return vec![entry];
        }
        if kind == "values_rows" && Arc::ptr_eq(&unit.body.r#ref, subject) {
            let mut entry = IndexMap::new();
            entry.insert("rows".to_owned(), rows::int_value(unit.rows.len() as i64));
            entry.insert(
                "columns".to_owned(),
                rows::int_value(unit.columns.len() as i64),
            );
            return vec![entry];
        }
        if kind == "values_column" {
            for column in &unit.columns {
                if Arc::ptr_eq(&column.source.r#ref, subject) {
                    let mut entry = IndexMap::new();
                    entry.insert("position".to_owned(), rows::int_value(column.ordinal));
                    entry.insert("tag".to_owned(), rows::str_value(&column.realization.tag));
                    entry.insert(
                        "nullable".to_owned(),
                        match &column.realization.nullable {
                            BoolOrStr::Bool(b) => Value::Bool(*b),
                            BoolOrStr::Str(s) => rows::str_value(s),
                        },
                    );
                    return vec![entry];
                }
            }
        }
    }
    Vec::new()
}

/// py: `_project/project_sql_emission_values.py:382`
#[derive(Debug)]
pub struct CompiledValuesSubject {
    pub r#ref: Arc<CompiledIRReference>,
}
impl PartialEq for CompiledValuesSubject {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledValuesSubject {}
impl std::hash::Hash for CompiledValuesSubject {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_values.py:387`
#[derive(Debug)]
pub struct CompiledValuesColumnSource {
    pub r#ref: Arc<CompiledIRReference>,
    pub name: String,
}
impl PartialEq for CompiledValuesColumnSource {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledValuesColumnSource {}
impl std::hash::Hash for CompiledValuesColumnSource {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledValuesColumnSource {
    /// py: line 394
    pub fn source(&self) -> &Self {
        self
    }
}

/// py: `_project/project_sql_emission_values.py:398`
/// Realize one compiled VALUES record over its fresh typed ports.
///
/// # Errors
/// The Python exception class a malformed record raises (`KeyError`, `ValueError`; a field
/// of another type is `TypeError`), or `COMPILED_LOGICAL_ONLY_FACT`.
pub fn build_compiled_unit(
    plan: &CompiledSQLPlan,
    record: &Record,
    definition: &Arc<ScopeDefinition>,
    family: &str,
) -> Result<Arc<ValuesBody>, SchemaError> {
    let (key_error, value_error, type_error) = (
        || SchemaError::Python("KeyError"),
        || SchemaError::Python("ValueError"),
        || SchemaError::Python("TypeError"),
    );
    let facts: IndexMap<_, _> = (plan.ir.completed.facts.iter())
        .map(|f| (&*f.address, f))
        .collect();
    let refs = &plan.references;
    let records = &plan.ir.completed.root.records;
    let reference = |value: &Value| {
        let address = value.address().ok_or_else(key_error)?;
        refs.get(address).cloned().ok_or_else(key_error)
    };
    let tuple = |value: &Value| match value {
        Value::Tuple(items) => Ok(items.clone()),
        _ => Err(type_error()),
    };
    let text = |value: &Value| match value {
        Value::Str(text) => Ok(text.clone()),
        _ => Err(type_error()),
    };
    let layout = tuple(record.get("layout")?)?;
    let [name, labels, alias, r#final, index] = layout.as_slice() else {
        return Err(value_error());
    };
    let (Value::Bool(r#final), Value::Int(index)) = (r#final, index) else {
        return Err(type_error());
    };
    let function = record.address.kind == "table_function";
    let (fields, outputs) = (
        tuple(record.get("fields")?)?,
        tuple(record.get("outputs")?)?,
    );
    let mut columns = Vec::new();
    for (ordinal, (field_address, port_address)) in fields.iter().zip(&outputs).enumerate() {
        let ordinal = ordinal as i64;
        let address = port_address.address().ok_or_else(key_error)?;
        let port = plan.ports.get(address).ok_or_else(key_error)?;
        let realization = facts
            .get(address)
            .ok_or_else(key_error)?
            .require_realization()?;
        let label = port.identity.name.clone();
        let field = field_address.address().ok_or_else(key_error)?;
        let source = Arc::new(CompiledValuesColumnSource {
            r#ref: reference(field_address)?,
            name: text(records.get(field).ok_or_else(key_error)?.get("label")?)?,
        });
        let physical = parameters::physical(family, &realization.tag).ok_or_else(key_error)?;
        columns.push(Arc::new(ValuesOutputColumn {
            ordinal,
            source: OrCompiled::Compiled(source),
            export: OrCompiled::Compiled(port.clone()),
            output: Terminal::Compiled(port.clone()),
            realization: realization.clone(),
            physical: physical.to_owned(),
            symbol: SQLSymbol::new(ordinal + 1, port.r#ref.clone(), label.clone()),
            column: Arc::new(StageColumn::new(
                ordinal,
                &label,
                port.r#ref.clone().into(),
                realization,
            )),
            label,
        }));
    }
    if fields.len() != outputs.len() {
        return Err(value_error());
    }
    let subject = reference(&Value::Address(record.address.clone()))?;
    let cell = |value: &Value| match value {
        Value::None => Ok(ProjectValuesLiteral::None),
        Value::Scalar(scalar) => Ok(match &scalar.value {
            ScalarValue::Bool(v) => ProjectValuesLiteral::Bool(*v),
            ScalarValue::Int(v) => ProjectValuesLiteral::Int((*v).into()),
            ScalarValue::Float(v) => ProjectValuesLiteral::Float(*v),
            ScalarValue::Decimal(v) => ProjectValuesLiteral::Decimal(v.clone()),
            ScalarValue::Str(v) => ProjectValuesLiteral::Str(v.clone()),
        }),
        _ => Err(SchemaError::Python("AttributeError")),
    };
    let rows = if function {
        Vec::new()
    } else {
        (tuple(record.get("rows")?)?.iter())
            .map(|row| tuple(row)?.iter().map(cell).collect())
            .collect::<Result<_, _>>()?
    };
    let exports: Vec<_> = columns.iter().map(|c| c.export.clone()).collect();
    let labels = tuple(labels)?;
    if !labels.is_empty() && labels.len() != columns.len() {
        return Err(value_error());
    }
    let cte_columns = (columns.iter().zip(&labels).enumerate())
        .map(|(i, (c, label))| Ok(SQLSymbol::new(i as i64, c.export.r#ref(), text(label)?)))
        .collect::<Result<_, SchemaError>>()?;
    let (function, arguments) = if function {
        let arguments = tuple(record.get("arguments")?)?;
        // shortcut: a table function's arguments are its int cells (the one admitted function
        // is generate_series); another scalar is a TypeError here, stored as is in Python.
        let arguments = (arguments.iter())
            .map(|cell| match cell {
                Value::Scalar(scalar) => match scalar.value {
                    ScalarValue::Int(value) => Ok(value),
                    _ => Err(type_error()),
                },
                _ => Err(SchemaError::Python("AttributeError")),
            })
            .collect::<Result<_, _>>()?;
        (Some(text(record.get("function")?)?), arguments)
    } else {
        (None, Vec::new())
    };
    Ok(Arc::new(ValuesBody {
        definition: definition.clone(),
        body: OrCompiled::Compiled(Arc::new(CompiledValuesSubject {
            r#ref: subject.clone(),
        })),
        index: *index,
        rows,
        terminals: (exports.iter())
            .map(|e| Terminal::Compiled(e.compiled().clone()))
            .collect(),
        r#final: *r#final,
        symbol: match name {
            Value::None => None,
            name => Some(SQLSymbol::new(*index, subject.clone(), text(name)?)),
        },
        cte_columns,
        scope: SQLSymbol::new(0, subject, text(alias)?),
        columns,
        predicate: (),
        aggregation: (),
        window: (),
        function,
        arguments,
    }))
}
