//! Mirror of `pietto.sql.relations` (`src/pietto/sql/relations.py`, 1139 lines; Pietto 191f0eed):
//! PostgreSQL rendering for minimal relation SELECT statements.
//!
//! Python's generic `fields()` walks become typed walks over `RelationIR::field_expressions`
//! and `ExpressionIR::nested_expressions` / `expression_fields`; a walk that pops the last
//! pending value first ("mirrored") is kept where the first error or match depends on it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::syntax_admission::EDGE_KEY;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_ir::ir::model::{
    _field_refs, AggregateCallIR, BinaryIR, ComparisonIR, ConnectorIR, ExistsIR, ExpressionIR,
    FieldId, FieldRefIR, FileRelationsIR, LiteralIR, NamedWindowDeclarationIR,
    NamedWindowOccurrenceIR, NullabilityIR, OrderItemIR, ProjectionIR, RelationIR, SourceIR,
    SourceSpan, StaticValue, SymbolId, TypeKindIR, TypeRefIR, WindowOrderItemIR, WindowUseKindIR,
    aggregate_composition_leaves,
};
use pietto_semantic::_generated_names::generated_name;
use pietto_semantic::semantic::decimal_types::{DecimalType, Digits};
use pietto_semantic::semantic::source_connectors::{FILE_SET, FILE_VALUES};

use crate::sql::decimals::{checked, output_type};
use crate::sql::expressions::{
    _builtin_type_name, expression_uses_qualified_field, is_untyped_null, output_sql,
    refuse_text_null_condition, render_aggregate_window_call_sql, render_expression_sql,
    render_window_call_sql, render_window_components_sql,
};
use crate::sql::grouping_sets;
use crate::sql::joins::{JoinTarget, POSTGRESQL, render_conjunction_sql, render_join_sql};
use crate::sql::latest_rows::{conjuncts, latest_stage, native_form, outer_join_tests};
use crate::sql::mysql_expressions::{column, node_id};
use crate::sql::mysql_relations::derived_name;
use crate::sql::null_order::{NullOrderDialect, order_key_sql, settle_tested_keys};
use crate::sql::render::{
    FILE_ONE_ZERO, SqlResultOf, dropped, from_py_error, quote_identifier,
    quote_qualified_identifier, render_literal, value_error,
};
use crate::sql::server_limits::keep_apart;
use crate::sql::sets::render_postgres_set;
use crate::sql::window_strategy::{
    NamedWindowLoweringDecision, NamedWindowLoweringStrategy, WindowTargetDialect,
    decide_named_window_lowering, named_use_of,
};

pub type Sources = IndexMap<Arc<SymbolId>, Arc<SourceIR>>;
pub type Relations = IndexMap<Arc<SymbolId>, Arc<RelationIR>>;

pub fn casefold(name: &str) -> String {
    pyvalue::unicode::casefold(&pyvalue::PyStr::from(name))
        .as_str()
        .expect("the casefold of a str without surrogates has none")
        .to_owned()
}

/// `generated_name` over an endless candidate list, which always has a free name.
pub(crate) fn generated(
    candidates: impl Iterator<Item = String>,
    used: &mut BTreeSet<String>,
) -> String {
    generated_name(candidates, used).expect("an endless candidate list always has a free name")
}

/// The names, without case, that a relation of the compiler's own does not take: those of the
/// file's relations and sources, and of the tables, which its CTE would hide.
pub(crate) fn taken(sources: &Sources, relations: &Relations) -> BTreeSet<String> {
    let tables = (sources.values()).filter_map(|source| source.connector.arguments.first());
    (sources.keys().chain(relations.keys()))
        .map(|symbol| casefold(&symbol.name))
        .chain(tables.map(|table| casefold(&static_str(table))))
        .collect()
}

pub fn is_window(expression: &ExpressionIR) -> bool {
    matches!(
        expression,
        ExpressionIR::WindowCallIR(_) | ExpressionIR::AggregateWindowCallIR(_)
    )
}

/// Python `str()` of a static value.
pub fn static_str(value: &StaticValue) -> String {
    match value {
        StaticValue::None => "None".to_owned(),
        StaticValue::Bool(value) => if *value { "True" } else { "False" }.to_owned(),
        StaticValue::Int(value) => value.to_string(),
        StaticValue::Float(value) => pyvalue::float::repr(*value),
        StaticValue::Decimal(value) => value.format_f(),
        StaticValue::Date(year, month, day) => StaticValue::date_isoformat(*year, *month, *day),
        StaticValue::DateTime(value) => StaticValue::datetime_str(value),
        StaticValue::Str(value) => value.to_string(),
    }
}

/// The type `Int` of a value that is never None.
pub(crate) fn int_type() -> Arc<TypeRefIR> {
    Arc::new(TypeRefIR {
        symbol: None,
        canonical_symbol: None,
        declared_name: "Int".to_owned(),
        canonical_name: "Int".to_owned(),
        kind: TypeKindIR::Builtin,
        canonical_kind: TypeKindIR::Builtin,
        nullability: NullabilityIR::NonNull,
        digits: Digits::default(),
    })
}

/// Every expression of the relation's fields, flattened in field order.
pub fn relation_expressions(relation: &RelationIR) -> Vec<ExpressionIR> {
    relation
        .field_expressions()
        .into_iter()
        .flat_map(|(_, values)| values)
        .collect()
}

/// The tables and queries of a file that compute or read a value of a `refused` type, or a
/// `Duration` that a source declares, with the reason why their target writes no SQL for them.
pub fn time_relations(
    relations: &Relations,
    sources: &Sources,
    refused: &[&str],
) -> HashMap<Arc<SymbolId>, String> {
    (relations.iter())
        .filter_map(|(symbol, relation)| {
            let reason = refused_time(relation_expressions(relation), sources, refused)?;
            Some((symbol.clone(), reason))
        })
        .collect()
}

/// The reason that one of `pending`, or a part of it, gives for `time_relations`.
pub fn refused_time(
    mut pending: Vec<ExpressionIR>,
    sources: &Sources,
    refused: &[&str],
) -> Option<String> {
    // The reads of a `let` share its value, which the walk enters once.
    let mut seen = HashSet::new();
    while let Some(expression) = pending.pop() {
        if !seen.insert(address(&expression)) {
            continue;
        }
        let kind = expression.value_type();
        if kind.canonical_kind == TypeKindIR::Builtin {
            let name = kind.canonical_name.as_str();
            if refused.contains(&name) {
                return Some(format!("SQL has no {name} value yet"));
            }
            // A database has no column of this type, and `check` cannot see what a declared one
            // holds. The source of a set stands for its operands.
            let stored = |id: &SymbolId| {
                let source = sources.get(id);
                source.is_some_and(|source| source.connector.name != FILE_SET)
            };
            if name == "Duration" && owner(&expression).is_some_and(stored) {
                return Some("a stored column holds no Duration; declare an Int and read it as microseconds(n)".to_owned());
            }
        }
        pending.extend(expression.nested_expressions().into_iter().cloned());
    }
    None
}

/// The table, query or source whose field `expression` reads.
fn owner(expression: &ExpressionIR) -> Option<&SymbolId> {
    match expression {
        ExpressionIR::FieldRefIR(read) => read.field.as_ref()?.owner.as_deref(),
        ExpressionIR::AnyFieldIR(read) => Some(&read.relation),
        _ => None,
    }
}

/// Refuses `relation` where it, or a relation that its SQL holds, is one of `time_relations`.
pub fn refuse_time_types(
    relation: &RelationIR,
    relations: &Relations,
    timed: &HashMap<Arc<SymbolId>, String>,
) -> SqlResultOf<()> {
    if timed.is_empty() {
        return Ok(());
    }
    let read = _relation_dependencies(relation, relations)?;
    let mut symbols = read
        .iter()
        .map(|read| &read.symbol)
        .chain([&relation.symbol]);
    match symbols.find_map(|symbol| timed.get(symbol)) {
        Some(reason) => Err(value_error(reason.clone())),
        None => Ok(()),
    }
}

/// Where the node of `expression` stands in memory.
pub(crate) fn address(expression: &ExpressionIR) -> usize {
    match expression {
        ExpressionIR::AggregateCallIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::LiteralIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::FieldRefIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::AnyFieldIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::ExistsIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::CallIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::UnaryIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::ConditionalIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::MembershipIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::CastIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::BinaryIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::ComparisonIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::BetweenIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::IsNullIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::WindowCallIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::AggregateWindowCallIR(node) => Arc::as_ptr(node).addr(),
        ExpressionIR::ExpressionIRBase(node) => Arc::as_ptr(node).addr(),
    }
}

/// The expressions of `roots` and below, in source order (Python pushes reversed children). It
/// goes through each read of a shared `let`, so a list of them all could fill the memory.
pub fn source_order(roots: Vec<ExpressionIR>) -> impl Iterator<Item = ExpressionIR> {
    let mut pending: Vec<ExpressionIR> = roots.into_iter().rev().collect();
    std::iter::from_fn(move || {
        let item = pending.pop()?;
        pending.extend(item.nested_expressions().into_iter().rev().cloned());
        Some(item)
    })
}

/// The expressions of `roots` and below in the order of a stack walk that pops the last
/// pending value first and pushes children in order.
pub fn mirrored_order(roots: Vec<ExpressionIR>) -> impl Iterator<Item = ExpressionIR> {
    let mut pending = roots;
    std::iter::from_fn(move || {
        let item = pending.pop()?;
        pending.extend(item.nested_expressions().into_iter().cloned());
        Some(item)
    })
}

/// py: `sql/relations.py:54`: a minimal relation, defining the relations it reads as CTEs.
pub fn render_relation_sql(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    _include_dependencies: bool,
) -> SqlResultOf<String> {
    render_file_relation(
        relation,
        sources,
        relations,
        _include_dependencies,
        &FileRelationsIR::default(),
        None,
    )
}

/// VALUES and sets write their own columns. A guard can append a row marker
/// after them, constant across all operands so set equality stays unchanged.
pub(super) fn row_marker(relation: &RelationIR) -> SqlResultOf<String> {
    let width = relation.row_schema.fields.len();
    let mut sql = String::new();
    for item in relation.projections.iter().skip(width) {
        let marker =
            _render_projection(&item.expression, item.name.as_deref(), None, false, false)?;
        sql.push_str(", ");
        sql.push_str(&marker);
    }
    Ok(sql)
}

/// Give every literal, including NULL, the declared PostgreSQL type. A bare
/// VALUES would let PostgreSQL infer a different type from each column's cells.
fn render_values(relation: &RelationIR, rows: &[Vec<StaticValue>]) -> SqlResultOf<String> {
    let fields = &relation.row_schema.fields;
    if fields.is_empty() || relation.row_schema.is_unknown {
        return Err(value_error("VALUES requires a known row schema"));
    }
    let mut names = Vec::with_capacity(fields.len());
    let mut types = Vec::with_capacity(fields.len());
    for field in fields {
        names.push(quote_identifier(&field.name)?);
        let digits = field.type_ref.digits.0;
        types.push(match (field.type_ref.canonical_name.as_str(), digits) {
            ("Int", _) => "BIGINT".to_owned(),
            ("Text", _) => "TEXT".to_owned(),
            ("Float", _) => "DOUBLE PRECISION".to_owned(),
            ("Bool", _) => "BOOLEAN".to_owned(),
            ("Decimal", Some(DecimalType { precision, scale })) => {
                format!("pg_catalog.numeric({precision}, {scale})")
            }
            _ => return Err(value_error("Unsupported PostgreSQL VALUES column type")),
        });
    }
    let marker = row_marker(relation)?;
    if rows.is_empty() {
        let columns = types
            .iter()
            .zip(names)
            .map(|(ty, name)| format!("CAST(NULL AS {ty}) AS {name}"))
            .collect::<Vec<_>>();
        return Ok(format!("SELECT {}{marker} WHERE FALSE", columns.join(", ")));
    }
    let mut tuples = Vec::with_capacity(rows.len());
    for row in rows {
        if row.len() != types.len() {
            return Err(value_error("VALUES row does not match the declared width"));
        }
        let mut cells = Vec::with_capacity(row.len());
        for (value, ty) in row.iter().zip(&types) {
            // Text input to float8 preserves the sign of negative zero.
            let literal = if let StaticValue::Float(value) = value {
                format!("'{}'", pyvalue::float::repr(*value))
            } else {
                render_literal(value)?
            };
            cells.push(format!("CAST({literal} AS {ty})"));
        }
        tuples.push(format!("({})", cells.join(", ")));
    }
    Ok(format!(
        "SELECT *{marker} FROM (VALUES {}) AS \"v\"({})",
        tuples.join(", "),
        names.join(", ")
    ))
}

/// A step of a walk compares its text twice (`walk_text`), so that an index of the key serves it and
/// a nondeterministic collation of the key makes no two texts equal.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn walk_condition(condition: &ExpressionIR) -> SqlResultOf<String> {
    let mut tests = Vec::new();
    for test in conjuncts(condition) {
        match test {
            ExpressionIR::ComparisonIR(eq)
                if eq.operator == "==" && eq.left.value_type().canonical_name == "Text" =>
            {
                let vertex = render_expression_sql(&eq.left)?;
                let key = render_expression_sql(&eq.right)?;
                tests.push(format!("{vertex} = {key}"));
                tests.push(format!(r#"{vertex} COLLATE "C" = {key}"#));
            }
            _ => tests.push(render_expression_sql(test)?),
        }
    }
    Ok(render_conjunction_sql(&tests))
}

/// A text of a walk. A column that has the collation `default` takes that of the column which it is
/// compared with, in the walk and after it, and an index serves no other. The cast keeps the letter
/// case of a `citext` column.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub(super) fn walk_text(sql: &str) -> String {
    format!(r#"CAST({sql} AS pg_catalog.text) COLLATE "default""#)
}

/// `shown` names the outputs whose declared type a reader shows, all of them where it is None.
pub(crate) fn render_file_relation(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    _include_dependencies: bool,
    blocks: &FileRelationsIR,
    shown: Option<&HashSet<String>>,
) -> SqlResultOf<String> {
    if let Some(rows) = blocks.values.get(&relation.name) {
        return render_values(relation, rows);
    }
    if let Some(set) = &relation.set {
        let sql = render_postgres_set(relation, set, sources, relations)?;
        let dependencies = if _include_dependencies {
            _relation_dependencies(relation, relations)?
        } else {
            Vec::new()
        };
        return _with_dependencies(&sql, relation, &dependencies, sources, relations, blocks);
    }
    let relation = &settle_tested_keys(NullOrderDialect::PostgreSql, relation);
    // From the whole relation: a QUALIFY outer stage keeps its `any` reads.
    let dependencies = if _include_dependencies {
        _relation_dependencies(relation, relations)?
    } else {
        Vec::new()
    };
    _validate_exists_targets(relation, sources, relations)?;
    if relation.qualify.is_some() {
        let sql = _render_qualify_relation_sql(relation, sources, relations)?;
        return _with_dependencies(&sql, relation, &dependencies, sources, relations, blocks);
    }
    let input_name = if relation.joins.is_empty() {
        _relation_input_name(&relation.source.target, sources, relations)?
    } else {
        Vec::new()
    };
    let read = relation;
    let walk = blocks.walk_layers.contains(&relation.name);
    let (mut rest, mut tests) = (None, Vec::new());
    let (join_lines, mut conjuncts) = if relation.joins.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        // Every input name resolves before any is quoted.
        let names = relation
            .inputs
            .iter()
            .map(|item| _relation_input_name(&item.target, sources, relations))
            .collect::<SqlResultOf<Vec<_>>>()?;
        let mut inputs = relation
            .inputs
            .iter()
            .zip(&names)
            .map(|(item, name)| _render_input(name, Some(&item.binding)))
            .collect::<SqlResultOf<Vec<_>>>()?;
        if let Some(position) = relation.joins.iter().position(|join| join.latest.is_some()) {
            let name = derived_name(relation, relations, None, "__pietto_asof");
            let form = native_form(relation, position, relations, &POSTGRESQL)?;
            let stage = latest_stage(
                relation,
                relations,
                form,
                &name,
                &inputs,
                false,
                &POSTGRESQL,
            )?;
            let name = quote_identifier(&name)?;
            let mut earlier = stage.earlier;
            let mut after = stage.rest;
            tests = outer_join_tests(&mut after, &POSTGRESQL)?;
            // PostgreSQL computes a derived table again for each row of another input where it
            // expects one such row, as it can of a later JOIN or an `any`.
            if after.joins.len() > 1 || after.filter.is_some() {
                earlier =
                    format!("WITH {name} AS MATERIALIZED (\n{earlier}\n)\nSELECT * FROM {name}");
            }
            let earlier = format!("(\n{earlier}\n) AS {name}");
            inputs.splice(..=position, [earlier]);
            rest = Some(Arc::new(after));
        }
        let relation = rest.as_ref().unwrap_or(relation);
        let mut target = POSTGRESQL;
        if walk {
            target.render = &walk_condition;
        }
        render_join_sql(relation, &inputs, &target, None, false, false)?
    };
    conjuncts.extend(tests);
    let relation = rest.as_ref().unwrap_or(relation);
    if relation.projections.is_empty() {
        return Err(value_error(
            "PostgreSQL relation emission requires projections",
        ));
    }
    if relation
        .projections
        .iter()
        .any(|projection| is_untyped_null(&projection.expression))
        && relations.values().any(|other| {
            other.source.target == relation.symbol
                || other
                    .inputs
                    .iter()
                    .any(|item| item.target == relation.symbol)
        })
    {
        return Err(value_error(
            "PostgreSQL types a NULL output that another relation reads as text, which Pietto leaves untyped",
        ));
    }
    if has_untyped_result_predicate(relation) {
        return Err(value_error(
            "PostgreSQL result predicate requires a known Bool type",
        ));
    }
    if relation.result_predicate.is_some() && relation.group_keys.is_empty() {
        return Err(value_error("PostgreSQL result predicate requires GROUP BY"));
    }
    _validate_window_clause_boundaries(relation)?;
    if !relation.group_keys.is_empty() {
        _validate_grouped_relation(relation)?;
    }
    let relation = &read_group_keys(relation);
    let named_decision = decide_named_window_lowering(relation, WindowTargetDialect::Postgresql)?;
    if let Some(decision) = &named_decision
        && decision.strategy == NamedWindowLoweringStrategy::NotLowerable
    {
        return Err(value_error(decision.reason.clone().unwrap_or_default()));
    }
    let over_sets = over_sets(relation, shown)?;
    let mut relation = one_zeros(relation, over_sets.is_none());
    let mut alias = None;
    if relation.joins.is_empty() {
        // A qualified field already aliases the input with its Pietto name; else a captured
        // key is qualified with the table's own name and FROM is kept.
        alias = _relation_uses_qualified_fields(&relation).then(|| relation.source.name.clone());
        let qualifier = match &alias {
            Some(alias) if !alias.is_empty() => alias.clone(),
            _ => input_name.last().cloned().unwrap_or_default(),
        };
        relation = qualify_alias_captured_order_fields(&relation, &qualifier, false)?;
    }
    let positions = order_output_positions(&relation, false);
    let projections = relation.projections.iter().map(|projection| {
        let shown = is_shown(projection, shown)
            && (over_sets.is_none() || !is_group_key(&relation, &projection.expression));
        Ok(format!(
            "    {}",
            _render_projection(
                &projection.expression,
                projection.name.as_deref(),
                named_decision.as_deref(),
                shown,
                walk,
            )?
        ))
    });
    let projection_sql = projections.collect::<SqlResultOf<Vec<_>>>()?.join(",\n");
    let mut lines = vec![select_keyword(&relation).to_owned(), projection_sql];
    if join_lines.is_empty() {
        lines.push(format!(
            "FROM {}",
            _render_input(&input_name, alias.as_deref())?
        ));
    } else {
        lines.extend(join_lines);
    }
    if let Some(filter) = &relation.filter {
        refuse_text_null_condition(&filter.expression)?;
        conjuncts.push(render_expression_sql(&filter.expression)?);
    }
    if !conjuncts.is_empty() {
        lines.push(format!("WHERE {}", render_conjunction_sql(&conjuncts)));
    }
    if !relation.group_keys.is_empty() {
        let keys =
            (relation.group_keys.iter().map(_render_group_key)).collect::<SqlResultOf<Vec<_>>>()?;
        grouping_sets::told_apart(&relation, &keys, &POSTGRESQL)?;
        let keys = if relation.grouping_sets.is_empty() {
            format!("    {}", keys.join(",\n    "))
        } else {
            grouping_sets::clause(&relation.grouping_sets, &keys)
        };
        lines.extend(["GROUP BY".to_owned(), keys]);
    }
    if let Some(predicate) = &relation.result_predicate {
        lines.extend([
            "HAVING".to_owned(),
            format!("    {}", render_expression_sql(&predicate.expression)?),
        ]);
    }
    if let Some(decision) = &named_decision
        && matches!(
            decision.strategy,
            NamedWindowLoweringStrategy::NativePreserve
                | NamedWindowLoweringStrategy::NativeReorder
        )
    {
        let declarations = decision.emission_declarations.iter().map(|declaration| {
            Ok(format!(
                "    {}",
                _render_named_declaration(declaration, &decision.emission_declarations)?
            ))
        });
        lines.extend([
            "WINDOW".to_owned(),
            declarations.collect::<SqlResultOf<Vec<_>>>()?.join(",\n"),
        ]);
    }
    if !relation.order_by.is_empty() {
        let items = relation.order_by.iter().enumerate().map(|(index, item)| {
            Ok(format!(
                "    {}",
                _render_order_item(item, positions.get(&index).copied())?
            ))
        });
        lines.extend([
            "ORDER BY".to_owned(),
            items.collect::<SqlResultOf<Vec<_>>>()?.join(",\n"),
        ]);
    }
    if let Some(limit) = &relation.limit {
        lines.push(format!("LIMIT {}", _render_limit(limit.value)?));
    }
    if let Some(outputs) = over_sets {
        lines.splice(..0, ["SELECT".to_owned(), outputs, "FROM (".to_owned()]);
        lines.push(") AS \"__pietto_sets\"".to_owned());
    }
    _with_dependencies(
        &lines.join("\n"),
        read,
        &dependencies,
        sources,
        relations,
        blocks,
    )
}

/// py: `sql/relations.py:213`: define each relation the statement reads as a CTE before its SQL.
pub fn _with_dependencies(
    sql: &str,
    relation: &Arc<RelationIR>,
    dependencies: &[Arc<RelationIR>],
    sources: &Sources,
    relations: &Relations,
    blocks: &FileRelationsIR,
) -> SqlResultOf<String> {
    if dependencies.is_empty() {
        return Ok(sql.to_owned());
    }
    let joins = |item: &Arc<RelationIR>| !item.joins.is_empty() || !_exists_reads(item).is_empty();
    let last = (dependencies.iter()).rposition(joins);
    let last = if joins(relation) {
        Some(dependencies.len())
    } else {
        last
    };
    let (shown, none) = (shown_types(relation, dependencies), HashSet::new());
    let definitions = dependencies
        .iter()
        .zip(alias_cte_outputs(dependencies, relation)?)
        .enumerate()
        .map(|(at, (item, cte))| {
            if !Arc::ptr_eq(&cte, item) {
                // A relation that refuses an output without an alias refuses here.
                dropped(|| render_relation_sql(item, sources, relations, false))?;
            }
            let shown = Some(shown.get(&item.symbol).unwrap_or(&none));
            let mut sql_text =
                render_file_relation(&cte, sources, relations, false, blocks, shown)?;
            // So it can compute the window of an asof JOIN again where a later relation joins this
            // one, or tests its joined rows: it stores the first, and OFFSET keeps out the tests.
            let mut stored = "";
            // It computes them once: it takes a grouped JOIN for free to compute again.
            if blocks.stored.contains(&item.name) {
                stored = "MATERIALIZED ";
            }
            if item.joins.iter().any(|join| join.latest.is_some()) {
                if last.is_some_and(|last| at < last) {
                    stored = "MATERIALIZED ";
                } else if item.limit.is_none() {
                    sql_text.push_str("\nOFFSET 0");
                }
            } else if blocks.fenced.contains(&item.name) {
                sql_text.push_str("\nOFFSET 0");
            }
            Ok(format!(
                "{} AS {stored}(\n{sql_text}\n)",
                quote_identifier(&item.name)?
            ))
        });
    let definitions = definitions.collect::<SqlResultOf<Vec<_>>>()?;
    if let Some((cte, table)) = hidden_table_read(relation, dependencies, sources, relations, false)
    {
        return Err(value_error(format!(
            "Its SQL defines relation {cte} as a CTE, which would hide table {table} read in the same SQL; rename the relation or read the table with its schema"
        )));
    }
    if let Some(unnamed) = unnamed_output_read(relation, dependencies, false) {
        return Err(value_error(unnamed));
    }
    Ok(keep_apart(format!(
        "WITH {}\n{sql}",
        definitions.join(",\n")
    )))
}

/// The outputs of a statement's `dependencies` whose declared type its result shows: those that the
/// outputs of `relation` hand on, through any relation. Whatever computes a number or a test of its
/// own takes the value alone. In a statement with a `limit` the operands of what is shown are too:
/// PostgreSQL computes the outputs that cost more than some bound last, for the rows that stay, and
/// a cheaper one could fail for a row that the limit drops.
fn shown_types(
    relation: &Arc<RelationIR>,
    dependencies: &[Arc<RelationIR>],
) -> HashMap<Arc<SymbolId>, HashSet<String>> {
    let mut found: HashMap<Arc<SymbolId>, HashSet<String>> = HashMap::new();
    let readers = || std::iter::once(relation).chain(dependencies.iter().rev());
    let capped = readers().any(|reader| reader.limit.is_some());
    // Each relation follows what it reads.
    for reader in readers() {
        if reader.limit.is_some() {
            let outputs = reader
                .projections
                .iter()
                .filter_map(|output| output.name.clone());
            (found.entry(reader.symbol.clone()).or_default()).extend(outputs);
        }
        let own = found.get(&reader.symbol).cloned().unwrap_or_default();
        // A set hands on the columns of each operand, by their places.
        for operand in reader.set.iter().flat_map(|set| &set.operands) {
            let columns = reader.projections.iter().zip(&operand.columns);
            let shown = columns.filter(|(output, _)| {
                let own = output.name.as_ref().is_none_or(|name| own.contains(name));
                own || Arc::ptr_eq(reader, relation)
            });
            let names = shown.filter_map(|(_, column)| Some(column.as_ref()?.name.clone()));
            (found.entry(operand.source.target.clone()).or_default()).extend(names);
        }
        let mut pending: Vec<(&ExpressionIR, bool)> = (reader.projections.iter())
            .map(|output| {
                let shown = Arc::ptr_eq(reader, relation)
                    || output.name.as_ref().is_none_or(|name| own.contains(name));
                (&output.expression, shown)
            })
            .collect();
        // A `let` is one value however often it is read.
        let mut seen = HashSet::new();
        while let Some((expression, shown)) = pending.pop() {
            if !seen.insert((node_id(expression), shown)) {
                continue;
            }
            if let Some((owner, name)) = column(expression).filter(|_| shown) {
                // A read that names no owner can be of any relation.
                let read =
                    |item: &&Arc<RelationIR>| owner.is_none_or(|owner| *item.symbol == *owner);
                for item in dependencies.iter().filter(read) {
                    let shown = found.entry(item.symbol.clone()).or_default();
                    shown.insert(name.to_owned());
                }
            }
            let row = !matches!(
                expression,
                ExpressionIR::AggregateCallIR(_) | ExpressionIR::AggregateWindowCallIR(_)
            );
            let shown = match _builtin_type_name(expression) {
                _ if shown && capped && row => true,
                Some("Decimal") => shown && output_type(expression).is_none(),
                Some("Bool" | "Int" | "Float") => false,
                _ => true,
            };
            let operands = expression.nested_expressions().into_iter();
            pending.extend(operands.map(|operand| (operand, shown)));
        }
    }
    found
}

/// py: `sql/relations.py:249`: the statement's CTEs, each output without an alias given a
/// private one that takes no name the statement selects or reads, in any case.
pub fn alias_cte_outputs(
    dependencies: &[Arc<RelationIR>],
    relation: &Arc<RelationIR>,
) -> SqlResultOf<Vec<Arc<RelationIR>>> {
    let named = |dependency: &RelationIR| {
        dependency
            .projections
            .iter()
            .all(|item| item.name.is_some())
    };
    if dependencies.iter().all(|dependency| named(dependency)) {
        return Ok(dependencies.to_vec());
    }
    let mut statement: Vec<Arc<RelationIR>> = dependencies.to_vec();
    statement.push(relation.clone());
    let names = _statement_names(&statement);
    let mut aliased = Vec::new();
    for dependency in dependencies {
        if named(dependency) {
            aliased.push(dependency.clone());
            continue;
        }
        // Only this CTE's aliases: a copy of `names` for each CTE is quadratic in the CTEs.
        let mut used = BTreeSet::new();
        let projections = dependency
            .projections
            .iter()
            .map(|item| {
                if item.name.is_some() {
                    return item.clone();
                }
                Arc::new(ProjectionIR {
                    name: Some(generated(
                        (1..)
                            .map(|n| format!("__pietto_column_{n}"))
                            .filter(|name| !names.contains(&casefold(name))),
                        &mut used,
                    )),
                    ..(**item).clone()
                })
            })
            .collect();
        let replaced = RelationIR {
            projections,
            ..(**dependency).clone()
        };
        replaced.__post_init__().map_err(from_py_error)?;
        aliased.push(Arc::new(replaced));
    }
    Ok(aliased)
}

/// py: `sql/relations.py:283`: each column name the relations select or read, case-folded.
pub fn _statement_names(relations: &[Arc<RelationIR>]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for relation in relations {
        for projection in &relation.projections {
            if let Some(name) = projection.name.as_deref().filter(|name| !name.is_empty()) {
                found.insert(casefold(name));
            }
        }
        for item in source_order(relation_expressions(relation)) {
            let name = match &item {
                ExpressionIR::FieldRefIR(field) => &field.name,
                ExpressionIR::AnyFieldIR(field) => &field.name,
                _ => continue,
            };
            if !name.is_empty() {
                found.insert(casefold(name));
            }
        }
    }
    found
}

/// py: `sql/relations.py:299`: QUALIFY as an exact derived-table post-window predicate.
pub fn _render_qualify_relation_sql(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
) -> SqlResultOf<String> {
    if relation.qualify.is_none() {
        return Err(value_error(
            "PostgreSQL QUALIFY requires an exact predicate",
        ));
    }
    let names: Vec<&str> = relation
        .projections
        .iter()
        .filter_map(|projection| projection.name.as_deref())
        .collect();
    if names.len() != relation.projections.len() || names.iter().any(|name| name.is_empty()) {
        return Err(value_error(
            "PostgreSQL QUALIFY requires named selected outputs",
        ));
    }
    let (derived, hidden, predicate, order_by) = _qualify_outer_stage(relation)?;
    // The outer stage reads the inner one as a derived table, whose NULL outputs PostgreSQL
    // types as text, as it does a CTE's.
    let untyped: HashSet<&str> = relation
        .projections
        .iter()
        .filter(|projection| is_untyped_null(&projection.expression))
        .filter_map(|projection| projection.name.as_deref())
        .collect();
    let mut pending = vec![&predicate];
    while let Some(item) = pending.pop() {
        if let ExpressionIR::FieldRefIR(field) = item
            && field.field.is_none()
            && untyped.contains(field.name.as_str())
        {
            return Err(value_error(
                "PostgreSQL types a NULL output that its QUALIFY stage reads as text, which Pietto leaves untyped",
            ));
        }
        pending.extend(item.expression_fields());
    }
    refuse_text_null_condition(&predicate)?;
    let mut projections = relation.projections.clone();
    projections.extend(hidden);
    let inner = RelationIR {
        qualify: None,
        projections,
        order_by: Vec::new(),
        limit: None,
        ..(**relation).clone()
    };
    inner.__post_init__().map_err(from_py_error)?;
    // The statement defines the relations both stages read, once, at its top.
    let inner_sql = render_relation_sql(&Arc::new(inner), sources, relations, false)?;
    let selected = names
        .iter()
        .map(|name| Ok(format!("    {}", quote_identifier(name)?)))
        .collect::<SqlResultOf<Vec<_>>>()?
        .join(",\n");
    let mut lines = vec![
        "SELECT".to_owned(),
        selected,
        "FROM (".to_owned(),
        inner_sql,
        format!(") AS {}", quote_identifier(&derived)?),
        "WHERE".to_owned(),
        format!("    {}", render_expression_sql(&predicate)?),
    ];
    if !order_by.is_empty() {
        let items = order_by
            .iter()
            .map(|item| Ok(format!("    {}", _render_order_item(item, None)?)));
        lines.extend([
            "ORDER BY".to_owned(),
            items.collect::<SqlResultOf<Vec<_>>>()?.join(",\n"),
        ]);
    }
    if let Some(limit) = &relation.limit {
        lines.push(format!("LIMIT {}", _render_limit(limit.value)?));
    }
    Ok(lines.join("\n"))
}

/// The private ports of an outer SELECT over the rows of a relation: that of a QUALIFY
/// (`_qualify_outer_stage`'s closures) or of rows that tie in a MySQL window.
pub(crate) struct OuterStage {
    pub derived: String,
    /// What its derived table and its ports are called.
    prefix: &'static str,
    used: BTreeSet<String>,
    pub hidden: Vec<Arc<ProjectionIR>>,
    /// By object identity, as Python's `id()`.
    windows: HashMap<usize, ExpressionIR>,
    /// The computed GROUP BY keys that read a field that is no key.
    keys: Vec<ExpressionIR>,
    /// The fields and `keys` read so far, each with its port.
    inputs: Vec<(ExpressionIR, Arc<FieldRefIR>)>,
}

/// Python `id()` of a window or aggregate call, the calls a QUALIFY stage ports by identity.
fn identity(expression: &ExpressionIR) -> Option<usize> {
    Some(match expression {
        ExpressionIR::WindowCallIR(call) => Arc::as_ptr(call).addr(),
        ExpressionIR::AggregateWindowCallIR(call) => Arc::as_ptr(call).addr(),
        ExpressionIR::AggregateCallIR(call) => Arc::as_ptr(call).addr(),
        _ => return None,
    })
}

impl OuterStage {
    pub fn new(relation: &RelationIR, prefix: &'static str) -> Self {
        // A port avoids each output name and the derived table each input alias.
        let used = relation
            .projections
            .iter()
            .filter_map(|projection| projection.name.as_deref())
            .filter(|name| !name.is_empty())
            .map(casefold)
            .collect();
        let mut taken: BTreeSet<String> = std::iter::once(&relation.source.name)
            .chain(relation.inputs.iter().map(|item| &item.binding))
            .map(|name| casefold(name))
            .collect();
        let derived = generated(
            std::iter::once(prefix.to_owned()).chain((2..).map(|n| format!("{prefix}{n}"))),
            &mut taken,
        );
        Self {
            derived,
            prefix,
            used,
            hidden: Vec::new(),
            windows: HashMap::new(),
            keys: (relation.group_keys.iter())
                .filter(|key| {
                    _field_refs(&[*key]).into_iter().any(|field| {
                        let field = ExpressionIR::FieldRefIR(field);
                        !relation.group_keys.iter().any(|key| is_key(key, &field))
                    })
                })
                .cloned()
                .collect(),
            inputs: Vec::new(),
        }
    }

    pub fn port(&mut self, expression: &ExpressionIR) -> Arc<FieldRefIR> {
        let alias = generated(
            (0..).map(|n| format!("{}_{n}", self.prefix)),
            &mut self.used,
        );
        let span: &Arc<SourceSpan> = expression.span();
        self.hidden.push(Arc::new(ProjectionIR {
            name: Some(alias.clone()),
            expression: expression.clone(),
            type_ref: None,
            span: span.clone(),
        }));
        Arc::new(FieldRefIR {
            span: span.clone(),
            value_type: expression.value_type().clone(),
            name: alias,
            qualifier: Vec::new(),
            field: None,
        })
    }

    pub fn outer(&mut self, expression: &ExpressionIR, nested: bool) -> ExpressionIR {
        if let Some(key) = identity(expression) {
            if let Some(saved) = self.windows.get(&key) {
                return saved.clone();
            }
            let saved = ExpressionIR::FieldRefIR(self.port(expression));
            self.windows.insert(key, saved.clone());
            return saved;
        }
        let input = match expression {
            ExpressionIR::FieldRefIR(reference) => reference.field.is_some(),
            _ => self.keys.contains(expression),
        };
        if input {
            let known = (self.inputs.iter()).find(|(known, _)| is_key(known, expression));
            let saved = match known {
                Some((_, saved)) => saved.clone(),
                None => {
                    let saved = self.port(expression);
                    self.inputs.push((expression.clone(), saved.clone()));
                    saved
                }
            };
            // Inside EXISTS a bare port would first bind to a same-named column of the
            // subquery's own FROM, so it names the derived table.
            return ExpressionIR::FieldRefIR(if nested {
                Arc::new(FieldRefIR {
                    qualifier: vec![self.derived.clone()],
                    ..(*saved).clone()
                })
            } else {
                saved
            });
        }
        let nested = nested || matches!(expression, ExpressionIR::ExistsIR(_));
        expression.map_expression_fields(|item| self.outer(item, nested))
    }
}

/// The derived table name, its private ports, the outer predicate and the outer ORDER BY.
pub type QualifyOuterStage = (
    String,
    Vec<Arc<ProjectionIR>>,
    ExpressionIR,
    Vec<Arc<OrderItemIR>>,
);

/// py: `sql/relations.py:371`: name the derived table and carry every outer QUALIFY/ORDER
/// input as a private port of it.
pub fn _qualify_outer_stage(relation: &RelationIR) -> SqlResultOf<QualifyOuterStage> {
    let Some(qualify) = &relation.qualify else {
        return Err(value_error("QUALIFY stage requires an exact predicate"));
    };
    let mut stage = OuterStage::new(relation, "__pietto_qualify");
    // Hidden named windows retain source-selected ordinals, so they must occupy the slots
    // immediately after visible projections, before carried inputs.
    for expression in _qualify_windows(&qualify.expression) {
        stage.outer(&expression, false);
    }
    let predicate = stage.outer(&qualify.expression, false);
    let order_by = relation
        .order_by
        .iter()
        .map(|item| {
            Arc::new(OrderItemIR {
                expression: stage.outer(&item.expression, false),
                ..(**item).clone()
            })
        })
        .collect();
    Ok((stage.derived, stage.hidden, predicate, order_by))
}

/// py: `sql/relations.py:463`: the window calls of a QUALIFY predicate, in source order, not
/// looking inside a window call.
pub fn _qualify_windows(expression: &ExpressionIR) -> Vec<ExpressionIR> {
    let mut found = Vec::new();
    let mut pending = vec![expression];
    while let Some(item) = pending.pop() {
        if is_window(item) {
            found.push(item.clone());
            continue;
        }
        pending.extend(item.expression_fields().into_iter().rev());
    }
    found
}

/// The ORDER BY rewrite of `qualify_alias_captured_order_fields`: each field reference through
/// `rewrite`; on MySQL also inside a key, except in ANY reads and window calls.
fn qualified_key(
    expression: &ExpressionIR,
    mysql: bool,
    rewrite: &dyn Fn(&Arc<FieldRefIR>) -> Option<ExpressionIR>,
) -> ExpressionIR {
    if let ExpressionIR::FieldRefIR(reference) = expression {
        return rewrite(reference).unwrap_or_else(|| expression.clone());
    }
    if !mysql
        || matches!(
            expression,
            ExpressionIR::ExistsIR(_) | ExpressionIR::WindowCallIR(_)
        )
    {
        return expression.clone();
    }
    expression.map_expression_fields(|item| qualified_key(item, mysql, rewrite))
}

/// py: `sql/relations.py:483`: qualify each bare ORDER BY input field that a SELECT item could
/// capture (MySQL: each field inside a key too, comparing names without case).
pub fn qualify_alias_captured_order_fields(
    relation: &Arc<RelationIR>,
    qualifier: &str,
    mysql: bool,
) -> SqlResultOf<Arc<RelationIR>> {
    let spelling = |name: &str| {
        if mysql {
            casefold(name)
        } else {
            name.to_owned()
        }
    };
    let unaliased = relation
        .projections
        .iter()
        .any(|projection| projection.name.is_none());
    let captures = |projection: &ProjectionIR, key: &FieldRefIR| {
        projection
            .name
            .as_deref()
            .is_some_and(|name| spelling(name) == spelling(&key.name))
            && !matches!(
                &projection.expression,
                ExpressionIR::FieldRefIR(expression)
                    if expression.field == key.field
                        // A field of a row of unknown type is selected by name alone.
                        || (expression.field.is_none() && expression.name == key.name)
            )
    };
    let rewrite = |reference: &Arc<FieldRefIR>| {
        (reference.qualifier.is_empty()
            && reference.field.is_some()
            && (unaliased
                || relation
                    .projections
                    .iter()
                    .any(|projection| captures(projection, reference))))
        .then(|| {
            ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
                qualifier: vec![qualifier.to_owned()],
                ..(**reference).clone()
            }))
        })
    };
    let order_by: Vec<Arc<OrderItemIR>> = relation
        .order_by
        .iter()
        .map(|item| {
            Arc::new(OrderItemIR {
                expression: qualified_key(&item.expression, mysql, &rewrite),
                ..(**item).clone()
            })
        })
        .collect();
    if order_by == relation.order_by {
        return Ok(relation.clone());
    }
    let replaced = RelationIR {
        order_by,
        ..(**relation).clone()
    };
    replaced.__post_init__().map_err(from_py_error)?;
    Ok(Arc::new(replaced))
}

/// py: `sql/relations.py:558`: the SELECT list position each ORDER BY key that reads an output
/// by its name sorts by, keyed by the key's index, where the name could bind to another item.
pub fn order_output_positions(relation: &RelationIR, mysql: bool) -> IndexMap<usize, usize> {
    let names: Vec<Option<&str>> = relation
        .projections
        .iter()
        .map(|projection| projection.name.as_deref())
        .collect();
    let mut positions = IndexMap::new();
    for (index, item) in relation.order_by.iter().enumerate() {
        let ExpressionIR::FieldRefIR(key) = &item.expression else {
            continue;
        };
        if key.field.is_some() || !key.qualifier.is_empty() {
            continue;
        }
        let Some(position) = names
            .iter()
            .position(|name| *name == Some(key.name.as_str()))
        else {
            continue;
        };
        if names.contains(&None)
            || (mysql
                && names
                    .iter()
                    .flatten()
                    .any(|name| *name != key.name && casefold(name) == casefold(&key.name)))
        {
            positions.insert(index, position + 1);
        }
    }
    positions
}

pub(crate) fn select_keyword(relation: &RelationIR) -> &'static str {
    if relation.distinct.is_some() {
        "SELECT DISTINCT"
    } else {
        "SELECT"
    }
}

/// py: `sql/relations.py:588`: alias an input only when qualified field SQL needs its logical name.
pub fn _render_input(input_name: &[String], alias: Option<&str>) -> SqlResultOf<String> {
    let sql = quote_qualified_identifier(input_name)?;
    match alias {
        None => Ok(sql),
        Some(alias) => Ok(format!("{sql} AS {}", quote_identifier(alias)?)),
    }
}

/// py: `sql/relations.py:597`
pub fn _relation_uses_qualified_fields(relation: &RelationIR) -> bool {
    relation
        .projections
        .iter()
        .map(|projection| &projection.expression)
        .chain(relation.filter.iter().map(|item| &item.expression))
        .chain(
            relation
                .result_predicate
                .iter()
                .map(|item| &item.expression),
        )
        .chain(relation.order_by.iter().map(|item| &item.expression))
        .chain(relation.group_keys.iter())
        .any(expression_uses_qualified_field)
}

// py: `sql/relations.py:610` `_ir_children` reads every dataclass field and turns a missing one
// into a ValueError; a Rust value has every field, so the typed walks need no such step.

/// py: `sql/relations.py:622`: every scalar ANY read in the relation, in source order.
pub fn _exists_reads(relation: &RelationIR) -> Vec<Arc<ExistsIR>> {
    source_order(relation_expressions(relation))
        .filter_map(|item| match item {
            ExpressionIR::ExistsIR(exists) => Some(exists),
            _ => None,
        })
        .collect()
}

/// The operands of the set operation that a relation stands for.
pub(crate) fn set_reads(relation: &RelationIR) -> impl Iterator<Item = &Arc<SymbolId>> {
    let operands = relation.set.iter().flat_map(|set| &set.operands);
    operands.map(|operand| &operand.source.target)
}

/// py: `sql/relations.py:638`: what one relation reads, in order: FROM, each operand of a set, each
/// JOIN input, each ANY.
pub fn _read_targets(relation: &RelationIR) -> Vec<Arc<SymbolId>> {
    std::iter::once(relation.source.target.clone())
        .chain(set_reads(relation).cloned())
        .chain(relation.inputs.iter().map(|item| item.target.clone()))
        .chain(
            _exists_reads(relation)
                .iter()
                .map(|item| item.target.clone()),
        )
        .collect()
}

/// The measure of `FileRelationsIR::apart` that the SQL of `relation` would hold: why it has none, and
/// where it is read.
pub(crate) fn needs_a_select(
    relation: &RelationIR,
    relations: &Relations,
    blocks: &FileRelationsIR,
) -> Option<(String, Arc<SourceLocation>)> {
    if blocks.apart.is_empty() {
        return None;
    }
    let read = _relation_dependencies(relation, relations).unwrap_or_default();
    let (text, span) = (read.iter().map(|own| &own.name))
        .chain([&relation.name])
        .find_map(|name| blocks.apart.get(name))?;
    let reason = format!(
        "The measure {text} needs a SELECT of its own: in one SELECT its rows, or those that the rest \
         of the query aggregates, would repeat; read it in a query over its own relation, or without \
         what repeats them"
    );
    let location = SourceLocation {
        path: span.path.clone(),
        line: span.line,
        column: span.column,
        end_line: Some(span.end_line),
        end_column: Some(span.end_column),
    };
    Some((reason, Arc::new(location)))
}

/// The refusal of `relation` where its SQL would hold such a measure.
pub(crate) fn measure_apart(
    backend: &str,
    relation: &RelationIR,
    relations: &Relations,
    blocks: &FileRelationsIR,
) -> Option<Arc<Diagnostic>> {
    let (reason, location) = needs_a_select(relation, relations, blocks)?;
    Some(Arc::new(Diagnostic {
        code: "PIE-B1000".to_owned(),
        severity: Severity::Error,
        message: format!(
            "{backend} SQL emission is not implemented for RelationIR: {}. {reason}",
            relation.name
        )
        .into(),
        location,
        suggestion: None,
        fixes: Vec::new(),
        related: Vec::new(),
    }))
}

/// py: `sql/relations.py:648`: the tables and queries of the file that a reader's SQL defines,
/// each after the ones it reads (a depth-first walk on an explicit stack).
pub fn _relation_dependencies(
    relation: &RelationIR,
    relations: &Relations,
) -> SqlResultOf<Vec<Arc<RelationIR>>> {
    let reader = HashSet::from([relation.symbol.clone()]);
    after_what_they_read(_read_targets(relation), reader, relations)
}

/// Those of `targets` that are tables or queries of the file, and what they read, each after the
/// ones it reads. None of them may read one of `active`.
pub fn after_what_they_read(
    targets: Vec<Arc<SymbolId>>,
    mut active: HashSet<Arc<SymbolId>>,
    relations: &Relations,
) -> SqlResultOf<Vec<Arc<RelationIR>>> {
    let mut done: HashSet<Arc<SymbolId>> = HashSet::new();
    let mut result = Vec::new();
    // A reader (None for the start), what it reads and how far the walk got.
    type Frame = (Option<Arc<RelationIR>>, Vec<Arc<SymbolId>>, usize);
    let mut stack: Vec<Frame> = vec![(None, targets, 0)];
    while let Some((dependency, children, next)) = stack.last_mut() {
        let mut found = None;
        while *next < children.len() {
            let symbol = children[*next].clone();
            *next += 1;
            let Some(child) = relations.get(&symbol) else {
                continue;
            };
            if done.contains(&symbol) {
                continue;
            }
            if active.contains(&symbol) {
                return Err(value_error("Relation dependency contains a cycle"));
            }
            active.insert(symbol);
            found = Some(child.clone());
            break;
        }
        if let Some(child) = found {
            let targets = _read_targets(&child);
            stack.push((Some(child), targets, 0));
            continue;
        }
        if let Some(dependency) = dependency.take() {
            active.remove(&dependency.symbol);
            done.insert(dependency.symbol.clone());
            result.push(dependency);
        }
        stack.pop();
    }
    Ok(result)
}

/// A read target and the connector an ANY read names.
type TableRead = (Arc<SymbolId>, Option<Arc<ConnectorIR>>);

/// py: `sql/relations.py:685`: the first CTE name and table read that the CTE would hide (a
/// CTE takes the place of a table named without a schema; MySQL compares names without case).
pub fn hidden_table_read(
    relation: &Arc<RelationIR>,
    dependencies: &[Arc<RelationIR>],
    sources: &Sources,
    relations: &Relations,
    mysql: bool,
) -> Option<(String, String)> {
    let spelling = |name: &str| {
        if mysql {
            casefold(name)
        } else {
            name.to_owned()
        }
    };
    let ctes: HashSet<&Arc<SymbolId>> = dependencies.iter().map(|item| &item.symbol).collect();
    let readers = dependencies.iter().chain(std::iter::once(relation));
    let mut visible: HashMap<String, &str> = HashMap::new();
    for reader in readers {
        let mut reads: Vec<TableRead> = std::iter::once(&reader.source.target)
            .chain(set_reads(reader))
            .chain(reader.inputs.iter().map(|item| &item.target))
            .map(|target| (target.clone(), None))
            .collect();
        reads.extend(
            _exists_reads(reader)
                .iter()
                .map(|item| (item.target.clone(), item.connector.clone())),
        );
        for (target, connector) in reads {
            if ctes.contains(&target) {
                continue;
            }
            let connector =
                connector.or_else(|| sources.get(&target).map(|source| source.connector.clone()));
            let name = match connector {
                None => relations[&target].name.clone(),
                // A zero-input VALUES body reads no physical table, and a set its operands alone.
                Some(connector) if matches!(&*connector.name, FILE_VALUES | FILE_SET) => continue,
                Some(connector) => static_str(&connector.arguments[0]),
            };
            if !name.contains('.')
                && let Some(cte) = visible.get(&spelling(&name))
            {
                return Some(((*cte).to_owned(), name));
            }
        }
        // One map for every reader: built anew for each, a statement is quadratic in its CTEs.
        visible.insert(spelling(&reader.name), &reader.name);
    }
    None
}

type FoundRead<'a> = (String, Arc<SourceSpan>, &'a Arc<RelationIR>);

/// py: `sql/relations.py:728`: why the statement reads a CTE column that its relation does not
/// name, at the first such read in source order, or None.
pub fn unnamed_output_read(
    relation: &Arc<RelationIR>,
    dependencies: &[Arc<RelationIR>],
    mysql: bool,
) -> Option<String> {
    let spelling = |name: &str| {
        if mysql {
            casefold(name)
        } else {
            name.to_owned()
        }
    };
    let ctes: HashMap<&Arc<SymbolId>, &Arc<RelationIR>> = dependencies
        .iter()
        .filter(|item| item.row_schema.is_unknown)
        .map(|item| (&item.symbol, item))
        .collect();
    if ctes.is_empty() {
        return None;
    }
    for reader in dependencies.iter().chain(std::iter::once(relation)) {
        let inputs: HashMap<&str, &Arc<SymbolId>> = if reader.inputs.is_empty() {
            HashMap::from([
                ("", &reader.source.target),
                (reader.source.name.as_str(), &reader.source.target),
            ])
        } else {
            reader
                .inputs
                .iter()
                .map(|item| (item.binding.as_str(), &item.target))
                .collect()
        };
        let mut found: Vec<FoundRead> = Vec::new();
        for (part, values) in reader.field_expressions() {
            let own = matches!(part, "order_by" | "result_predicate" | "qualify");
            for item in mirrored_order(values) {
                let (name, span, cte) = match &item {
                    ExpressionIR::AnyFieldIR(field) => {
                        (&field.name, &field.span, ctes.get(&field.relation))
                    }
                    ExpressionIR::FieldRefIR(field)
                        if field.qualifier.len() <= 1 && !(own && field.field.is_none()) =>
                    {
                        let target = inputs.get(field.qualifier.concat().as_str());
                        (
                            &field.name,
                            &field.span,
                            target.and_then(|target| ctes.get(*target)),
                        )
                    }
                    _ => continue,
                };
                if let Some(cte) = cte
                    && !cte
                        .projections
                        .iter()
                        .filter_map(|output| output.name.as_deref())
                        .filter(|output| !output.is_empty())
                        .any(|output| spelling(output) == spelling(name))
                {
                    found.push((name.clone(), span.clone(), cte));
                }
            }
        }
        // `min` keeps the first of equal keys.
        let mut first: Option<&FoundRead> = None;
        for item in &found {
            if first.is_none_or(|best| (item.1.line, item.1.column) < (best.1.line, best.1.column))
            {
                first = Some(item);
            }
        }
        let Some((name, _, cte)) = first else {
            continue;
        };
        let reason = format!(
            "Its SQL reads {name} from relation {}, which names no output {name}",
            cte.name
        );
        let unnamed: Vec<&Arc<SourceSpan>> = cte
            .projections
            .iter()
            .filter(|item| item.name.is_none())
            .map(|item| &item.span)
            .collect();
        // A read that differs from an output only in case means that output.
        let folded = casefold(name);
        if unnamed.is_empty()
            || cte
                .projections
                .iter()
                .filter_map(|output| output.name.as_deref())
                .filter(|output| !output.is_empty())
                .any(|output| casefold(output) == folded)
        {
            return Some(reason);
        }
        let place = unnamed
            .iter()
            .map(|span| format!("line {}, column {}", span.line, span.column))
            .collect::<Vec<_>>()
            .join(" and ");
        let many = unnamed.len() > 1;
        return Some(format!(
            "{reason}; if it means {}the unaliased output{} at {place}, which {} no name a reader can use, write `{name} = ...` there to name it",
            if many { "one of " } else { "" },
            if many { "s" } else { "" },
            if many { "have" } else { "has" },
        ));
    }
    None
}

/// py: `sql/relations.py:814`
pub fn _validate_exists_targets(
    relation: &RelationIR,
    sources: &Sources,
    relations: &Relations,
) -> SqlResultOf<()> {
    for item in mirrored_order(relation_expressions(relation)) {
        let ExpressionIR::ExistsIR(exists) = &item else {
            continue;
        };
        let target = relations.get(&exists.target);
        match sources.get(&exists.target) {
            Some(source) => {
                if target.is_some() || exists.connector.as_ref() != Some(&source.connector) {
                    return Err(value_error(
                        "Scalar ANY requires the exact source connector.",
                    ));
                }
            }
            None => {
                if target.is_none() || exists.connector.is_some() {
                    return Err(value_error(
                        "Scalar ANY target does not resolve to a relation.",
                    ));
                }
            }
        }
    }
    Ok(())
}

/// py: `sql/relations.py:836`: an input as static table metadata or a relation artifact name.
pub fn _relation_input_name(
    target: &Arc<SymbolId>,
    sources: &Sources,
    relations: &Relations,
) -> SqlResultOf<Vec<String>> {
    if let Some(source) = sources.get(target) {
        return _postgres_table_name(source);
    }
    if let Some(upstream) = relations.get(target) {
        return Ok(vec![upstream.name.clone()]);
    }
    Err(value_error(
        "PostgreSQL relation input does not resolve to SourceIR or RelationIR",
    ))
}

/// py: `sql/relations.py:855`: the static `<table>` or `<schema>.<table>` name parts.
pub fn _postgres_table_name(source: &SourceIR) -> SqlResultOf<Vec<String>> {
    let connector = &source.connector;
    let table = match connector.arguments.as_slice() {
        [StaticValue::Str(table)] if connector.name == "postgres.table" && !table.is_empty() => {
            table
        }
        _ => {
            return Err(value_error(
                "PostgreSQL relation emission requires postgres.table(Text)",
            ));
        }
    };
    let parts: Vec<String> = table.split('.').map(str::to_owned).collect();
    if parts.len() > 2 || parts.iter().any(String::is_empty) {
        return Err(value_error(
            "PostgreSQL table name must be <table> or <schema>.<table>",
        ));
    }
    Ok(parts)
}

/// py: `sql/relations.py:872`: one expression with a stable explicit output alias when present, and
/// in its declared type where that is `shown` or the value can pass it.
pub fn _render_projection(
    expression: &ExpressionIR,
    name: Option<&str>,
    named_decision: Option<&NamedWindowLoweringDecision>,
    shown: bool,
    walk: bool,
) -> SqlResultOf<String> {
    if is_window(expression) && name.is_none() {
        return Err(value_error(
            "PostgreSQL window projections require an explicit alias",
        ));
    }
    let sql = if named_use_of(expression).is_some() {
        let Some(decision) = named_decision else {
            return Err(value_error(
                "named window call requires one relation strategy",
            ));
        };
        let over_sql = if matches!(
            decision.strategy,
            NamedWindowLoweringStrategy::NativePreserve
                | NamedWindowLoweringStrategy::NativeReorder
        ) {
            Some(_render_named_over(expression)?)
        } else {
            None
        };
        match expression {
            ExpressionIR::WindowCallIR(call) => render_window_call_sql(call, over_sql.as_deref())?,
            ExpressionIR::AggregateWindowCallIR(call) => {
                render_aggregate_window_call_sql(call, over_sql.as_deref())?
            }
            _ => unreachable!("only window calls have a named use"),
        }
    } else {
        render_expression_sql(expression)?
    };
    let sql = if walk && expression.value_type().canonical_name == "Text" {
        // The key of an edge stays the column itself, which its index serves.
        match name {
            Some(name) if name.starts_with(EDGE_KEY) => sql,
            _ => walk_text(&sql),
        }
    } else if shown || checked(expression).is_some() {
        output_sql(expression, sql)
    } else {
        sql
    };
    match name {
        None => Ok(sql),
        Some(name) => Ok(format!("{sql} AS {}", quote_identifier(name)?)),
    }
}

/// py: `sql/relations.py:908`
pub fn _render_named_over(expression: &ExpressionIR) -> SqlResultOf<String> {
    let Some(named) = named_use_of(expression) else {
        return Err(value_error("native named OVER requires named use evidence"));
    };
    let spec = match expression {
        ExpressionIR::WindowCallIR(call) => &call.spec,
        ExpressionIR::AggregateWindowCallIR(call) => &call.spec,
        _ => unreachable!("only window calls have a named use"),
    };
    let local = &named.local_spec;
    let mut frame = local.frame.as_ref();
    if frame.is_none()
        && let Some(effective) = &spec.frame
        && !effective.frame_is_explicit
    {
        frame = Some(effective);
    }
    let components = render_window_components_sql(
        &local.partition_by,
        &local.order_by,
        frame,
        Some(&spec.order_by),
    )?;
    let reference = quote_identifier(&named.reference_spelling)?;
    if components.is_empty() {
        return Ok(if named.occurrence.kind == WindowUseKindIR::NamedExtended {
            format!("({reference})")
        } else {
            reference
        });
    }
    Ok(format!("({reference} {})", components.join(" ")))
}

/// py: `sql/relations.py:937`
pub fn _render_named_declaration(
    declaration: &NamedWindowDeclarationIR,
    declarations: &[Arc<NamedWindowDeclarationIR>],
) -> SqlResultOf<String> {
    let effective = _named_declaration_order_by(declaration, declarations)?;
    let components = render_window_components_sql(
        &declaration.local_spec.partition_by,
        &declaration.local_spec.order_by,
        declaration.local_spec.frame.as_ref(),
        Some(&effective),
    )?;
    let mut parts = Vec::new();
    if let Some(base) = &declaration.base {
        parts.push(quote_identifier(&base.spelling)?);
    }
    parts.extend(components);
    Ok(format!(
        "{} AS ({})",
        quote_identifier(&declaration.name)?,
        parts.join(" ")
    ))
}

/// py: `sql/relations.py:957`: the ORDER BY a declaration has, or inherits from its bases.
pub fn _named_declaration_order_by(
    declaration: &NamedWindowDeclarationIR,
    declarations: &[Arc<NamedWindowDeclarationIR>],
) -> SqlResultOf<Vec<Arc<WindowOrderItemIR>>> {
    let mut by_occurrence: HashMap<&NamedWindowOccurrenceIR, &NamedWindowDeclarationIR> =
        HashMap::new();
    for item in declarations {
        by_occurrence.insert(&item.occurrence, item);
    }
    let mut current = declaration;
    let mut seen: HashSet<&NamedWindowOccurrenceIR> = HashSet::new();
    while current.local_spec.order_by.is_empty() {
        if !seen.insert(&current.occurrence) {
            return Err(value_error(
                "named window declaration graph contains a cycle",
            ));
        }
        let Some(base) = &current.base else {
            return Ok(Vec::new());
        };
        let Some(next) = by_occurrence.get(&*base.target) else {
            return Err(value_error("named window declaration base is absent"));
        };
        current = next;
    }
    Ok(current.local_spec.order_by.clone())
}

/// native: the relation with each calendar GROUP BY key that a call reads marked `group_key`, so
/// that each read has the key's own text. PostgreSQL knows a key by that text alone: a second read
/// without its guards (`expressions::unguarded`) would read the fields of the key (error 42803).
/// A key `a and b` that a longer `and` begins with is `(a AND b) = TRUE` there (`joins_key`).
fn read_group_keys(relation: &Arc<RelationIR>) -> Arc<RelationIR> {
    let of_sets = (!relation.grouping_sets.is_empty())
        .then(|| Arc::new(grouping_sets::without_constant_keys(relation)));
    let relation = of_sets.as_ref().unwrap_or(relation);
    let keys = &relation.group_keys;
    if !(keys.iter()).any(|key| is_calendar(key) || connective(key).is_some()) {
        return relation.clone();
    }
    let mark = |expression: &mut ExpressionIR| {
        if !keys.contains(expression) {
            *expression = mark_group_keys(expression, keys);
        }
    };
    let mut read = (**relation).clone();
    (read.projections.iter_mut()).for_each(|item| mark(&mut Arc::make_mut(item).expression));
    (read.result_predicate.iter_mut()).for_each(|item| mark(&mut Arc::make_mut(item).expression));
    (read.order_by.iter_mut()).for_each(|item| mark(&mut Arc::make_mut(item).expression));
    Arc::new(read)
}

/// Whether a second read of a value leaves out a guard of its own (`expressions::unguarded`).
fn is_calendar(expression: &ExpressionIR) -> bool {
    matches!(expression, ExpressionIR::CallIR(call)
        if matches!(call.callee.as_str(), "add_months" | "date_trunc" | "date_of" | "local" | "instant"))
}

/// The operator of an `and` or `or`.
fn connective(expression: &ExpressionIR) -> Option<&str> {
    match expression {
        ExpressionIR::BinaryIR(node) if matches!(node.operator.as_str(), "and" | "or") => {
            Some(&node.operator)
        }
        _ => None,
    }
}

/// Whether PostgreSQL would lose the key that `node` begins with: it reads `(a AND b) AND c` as one
/// AND of three, in which it finds no `a AND b`.
fn joins_key(node: &BinaryIR, keys: &[ExpressionIR]) -> bool {
    connective(&node.left) == Some(&node.operator) && keys.contains(&node.left)
}

/// An expression over groups with each calendar key of `keys` inside it marked. An aggregate reads
/// rows, and the GROUP BY writes any other key as it stands, also one that reads a calendar key.
fn mark_group_keys(expression: &ExpressionIR, keys: &[ExpressionIR]) -> ExpressionIR {
    let key = keys.contains(expression);
    if key && is_calendar(expression) {
        return ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
            span: expression.span().clone(),
            value_type: expression.value_type().clone(),
            function: "group_key".to_owned(),
            arguments: vec![expression.clone()],
            order_by: Vec::new(),
            or_zero: false,
        }));
    }
    match expression {
        _ if key => expression.clone(),
        ExpressionIR::AggregateCallIR(_) => expression.clone(),
        ExpressionIR::BinaryIR(node) if joins_key(node, keys) => {
            let whole = ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
                span: node.span.clone(),
                value_type: node.value_type.clone(),
                left: node.left.clone(),
                operator: "==".to_owned(),
                right: ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                    span: node.span.clone(),
                    value_type: node.value_type.clone(),
                    value: StaticValue::Bool(true),
                })),
            }));
            ExpressionIR::BinaryIR(Arc::new(BinaryIR {
                left: whole,
                right: mark_group_keys(&node.right, keys),
                ..(**node).clone()
            }))
        }
        _ => expression.map_expression_fields(|item| mark_group_keys(item, keys)),
    }
}

/// native: a value over the rows of `relation` with `render::FILE_ONE_ZERO` on each `Float` in it that
/// stands for rows that compare equal: a GROUP BY key, a column of a DISTINCT, a MIN, a MAX or a
/// quantile of Floats. The SQL of a MIN or MAX window ends in its own. A key takes it only with `keys`: on MySQL one that
/// no function reads (`mysql_relations::read_keys`) is a DECIMAL, which has one zero, and MySQL does not know it in a sum.
pub(crate) fn one_zero(
    expression: &ExpressionIR,
    relation: &RelationIR,
    keys: bool,
) -> ExpressionIR {
    let extreme = matches!(expression, ExpressionIR::AggregateCallIR(call)
        if matches!(call.function.as_str(), "min" | "max" | "any_value" | "group_key")
            || matches!(call.function.as_str(), "median" | "quantile")
                && call.arguments.first().and_then(_builtin_type_name) == Some("Float"));
    let key = (relation.group_keys.iter()).any(|key| is_key(key, expression));
    let row = relation.distinct.is_some()
        && (relation.projections.iter()).any(|output| is_key(&output.expression, expression));
    if _builtin_type_name(expression) == Some("Float") && (extreme || keys && (key || row)) {
        return ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
            span: expression.span().clone(),
            value_type: expression.value_type().clone(),
            function: "one_zero".to_owned(),
            arguments: vec![expression.clone()],
            order_by: Vec::new(),
            or_zero: false,
        }));
    }
    match expression {
        // MySQL knows a key only as the GROUP BY writes it.
        _ if key => expression.clone(),
        ExpressionIR::AggregateCallIR(_)
        | ExpressionIR::AggregateWindowCallIR(_)
        | ExpressionIR::ExistsIR(_) => expression.clone(),
        // The value that a window reads from another group; its keys only compare.
        ExpressionIR::WindowCallIR(call) => {
            let mut call = (**call).clone();
            for argument in &mut call.arguments {
                *argument = one_zero(argument, relation, keys);
            }
            ExpressionIR::WindowCallIR(Arc::new(call))
        }
        _ => expression.map_expression_fields(|item| one_zero(item, relation, keys)),
    }
}

/// native: the relation with `one_zero` on its outputs, on its keys only with `keys`, so that an ORDER
/// BY key reads its field and not the sum under the same name, which has no index. PostgreSQL orders the
/// rows of a DISTINCT only by the values that it selects.
fn one_zeros(relation: &Arc<RelationIR>, keys: bool) -> Arc<RelationIR> {
    let mut shown = (**relation).clone();
    for output in &mut shown.projections {
        let output = Arc::make_mut(output);
        output.expression = one_zero(&output.expression, relation, keys);
    }
    if relation.distinct.is_some() {
        for item in &mut shown.order_by {
            let item = Arc::make_mut(item);
            item.expression = one_zero(&item.expression, relation, true);
        }
    }
    Arc::new(shown)
}

/// native: the outputs of a SELECT around the groups of several sets, where one of them writes more
/// than its key: the zero of a `Float` or the CAST of a computed Decimal. In the SELECT of the groups
/// PostgreSQL can take such an output from another key or from a constant, and then it has a value in a
/// total over its own key, so the groups show each key alone. A column that is the only `Float` among
/// the keys is neither. The groups stand in a query of their own, which has no ORDER BY and no LIMIT.
// server fault: self-joined-key-in-a-total, constant-key-in-a-total
fn over_sets(
    relation: &RelationIR,
    shown: Option<&HashSet<String>>,
) -> SqlResultOf<Option<String>> {
    if relation.grouping_sets.is_empty() {
        return Ok(None);
    }
    let is_float = |key: &&ExpressionIR| _builtin_type_name(key) == Some("Float");
    let one_float = relation.group_keys.iter().filter(is_float).count() == 1;
    let (mut computes, mut outputs) = (false, Vec::new());
    for output in &relation.projections {
        let Some(name) = &output.name else {
            return Ok(None);
        };
        let (key, name) = (&output.expression, quote_identifier(name)?);
        let mut sql = name.clone();
        if is_group_key(relation, key) {
            if is_float(&key) {
                sql.push_str(FILE_ONE_ZERO);
            }
            if is_shown(output, shown) {
                sql = output_sql(key, sql);
            }
            let is_alone = one_float && matches!(key, ExpressionIR::FieldRefIR(_));
            computes |= sql != name && !is_alone;
        }
        outputs.push(format!("    {sql} AS {name}"));
    }
    Ok(computes.then(|| outputs.join(",\n")))
}

fn is_group_key(relation: &RelationIR, expression: &ExpressionIR) -> bool {
    (relation.group_keys.iter()).any(|key| is_key(key, expression))
}

/// Whether a reader shows the declared type of this output.
fn is_shown(output: &ProjectionIR, shown: Option<&HashSet<String>>) -> bool {
    (output.name.as_ref().zip(shown)).is_none_or(|(name, shown)| shown.contains(name))
}

/// Whether an expression is `key`, by the field alone where each reads one.
pub(crate) fn is_key(key: &ExpressionIR, expression: &ExpressionIR) -> bool {
    match (key, expression) {
        (ExpressionIR::FieldRefIR(key), ExpressionIR::FieldRefIR(field)) => {
            key.field == field.field
        }
        _ => key == expression,
    }
}

/// py: `sql/relations.py:976`: fail closed for grouped IR shapes the semantic slice does not
/// authorize.
pub fn _validate_grouped_relation(relation: &RelationIR) -> SqlResultOf<()> {
    validate_grouped_relation(relation, &POSTGRESQL)
}

/// `_validate_grouped_relation` of the PostgreSQL and MySQL modules, which differ only in the
/// target named in their errors and the exception raised.
pub fn validate_grouped_relation(relation: &RelationIR, target: &JoinTarget) -> SqlResultOf<()> {
    let refuse = |message: &str| Err((target.error)(format!("{} {message}", target.name)));
    let group_fields = group_key_fields(&relation.group_keys, target)?;
    let mut orderable_expressions: Vec<ExpressionIR> = Vec::new();
    let mut selected_window_aliases: HashSet<String> = HashSet::new();
    let mut saw_aggregate = false;
    for projection in &relation.projections {
        let expression = &projection.expression;
        if let Some(leaves) = aggregate_composition_leaves(expression, &relation.group_keys)
            && leaves.iter().all(|leaf| {
                matches!(
                    leaf,
                    ExpressionIR::AggregateCallIR(_) | ExpressionIR::LiteralIR(_)
                ) || matches!(leaf, ExpressionIR::FieldRefIR(field)
                    if field.field.as_ref().is_some_and(|field| group_fields.contains(field)))
                    || relation.group_keys.contains(leaf)
            })
        {
            saw_aggregate |= leaves
                .iter()
                .any(|leaf| matches!(leaf, ExpressionIR::AggregateCallIR(_)));
            orderable_expressions.push(expression.clone());
            continue;
        }
        if is_window(expression) {
            match projection.name.as_deref() {
                Some(name) if !name.is_empty() => {
                    selected_window_aliases.insert(name.to_owned());
                }
                _ => return refuse("grouped window projections require an explicit alias"),
            }
            continue;
        }
        return refuse(
            "grouped projection is neither a GROUP BY key, aggregate, nor direct window",
        );
    }
    if !saw_aggregate {
        return refuse("pure grouped output without an aggregate is not supported");
    }
    for item in &relation.order_by {
        if orderable_expressions.contains(&item.expression) {
            continue;
        }
        if let ExpressionIR::FieldRefIR(field) = &item.expression
            && field.qualifier.is_empty()
            && field.field.is_none()
            && selected_window_aliases.contains(&field.name)
        {
            continue;
        }
        return refuse(
            "grouped ORDER BY expression must match a selected GROUP BY key, aggregate projection, or window alias",
        );
    }
    Ok(())
}

// py: `sql/relations.py:1020` `_validate_grouped_order_by` is the ORDER BY loop of
// `validate_grouped_relation`, its only caller.

/// py: `sql/relations.py:1044`: whether a result predicate was checked without a known Bool
/// type (gradual typing keeps it; no target reads it as a Bool).
pub fn has_untyped_result_predicate(relation: &RelationIR) -> bool {
    let Some(predicate) = &relation.result_predicate else {
        return false;
    };
    let value_type = predicate.expression.value_type();
    !(value_type.canonical_kind == TypeKindIR::Builtin && value_type.canonical_name == "Bool")
}

/// py: `sql/relations.py:1060`: reject direct windows outside an explicitly aliased projection.
pub fn _validate_window_clause_boundaries(relation: &RelationIR) -> SqlResultOf<()> {
    validate_window_clause_boundaries(relation, &POSTGRESQL)
}

/// `_validate_window_clause_boundaries` of the PostgreSQL and MySQL modules.
pub fn validate_window_clause_boundaries(
    relation: &RelationIR,
    target: &JoinTarget,
) -> SqlResultOf<()> {
    let refuse = |message: &str| Err((target.error)(format!("{} {message}", target.name)));
    if relation
        .filter
        .as_ref()
        .is_some_and(|filter| is_window(&filter.expression))
    {
        return refuse("WHERE does not support direct window calls");
    }
    if relation
        .result_predicate
        .as_ref()
        .is_some_and(|predicate| is_window(&predicate.expression))
    {
        return refuse("HAVING does not support direct window calls");
    }
    if relation.group_keys.iter().any(is_window) {
        return refuse("GROUP BY does not support direct window calls");
    }
    if relation
        .order_by
        .iter()
        .any(|item| is_window(&item.expression))
    {
        // The MySQL module words this one refusal differently.
        return refuse(if target.name == "MySQL" {
            "relation ORDER BY does not support direct windows"
        } else {
            "relation ORDER BY does not support direct window calls"
        });
    }
    Ok(())
}

/// py: `sql/relations.py:1085`
pub fn _group_key_fields(group_keys: &[ExpressionIR]) -> SqlResultOf<HashSet<Arc<FieldId>>> {
    group_key_fields(group_keys, &POSTGRESQL)
}

/// `_group_key_fields` of the PostgreSQL and MySQL modules.
pub fn group_key_fields(
    group_keys: &[ExpressionIR],
    target: &JoinTarget,
) -> SqlResultOf<HashSet<Arc<FieldId>>> {
    let refuse = |message: &str| Err((target.error)(format!("{} {message}", target.name)));
    let mut identities: HashSet<Arc<FieldId>> = HashSet::new();
    let mut seen: Vec<&ExpressionIR> = Vec::new();
    for key in group_keys {
        if seen.contains(&key) {
            return refuse("GROUP BY keys must be unique");
        }
        seen.push(key);
        let mut pending = vec![key];
        while let Some(value) = pending.pop() {
            match value {
                ExpressionIR::AggregateCallIR(_)
                | ExpressionIR::WindowCallIR(_)
                | ExpressionIR::AggregateWindowCallIR(_) => {
                    return refuse("GROUP BY keys must be row expressions");
                }
                ExpressionIR::FieldRefIR(field) if field.field.is_none() => {
                    return refuse("GROUP BY keys must be resolved fields");
                }
                _ => pending.extend(value.expression_fields()),
            }
        }
        if let ExpressionIR::FieldRefIR(field) = key {
            let field = field.field.clone().expect("checked above");
            if !identities.insert(field) {
                return refuse("GROUP BY keys must be unique");
            }
        }
    }
    Ok(identities)
}

/// py: `sql/relations.py:1113`
pub fn _render_group_key(key: &ExpressionIR) -> SqlResultOf<String> {
    render_group_key(key, &POSTGRESQL)
}

/// `_render_group_key` of the PostgreSQL and MySQL modules.
pub fn render_group_key(key: &ExpressionIR, target: &JoinTarget) -> SqlResultOf<String> {
    if matches!(key, ExpressionIR::FieldRefIR(field) if field.field.is_none()) {
        return Err((target.error)(format!(
            "{} GROUP BY keys must be resolved fields",
            target.name
        )));
    }
    let sql = (target.render)(key)?;
    // Signed literals must also be values, never SELECT-position ordinals.
    let (mut value, mut converted) = (key, false);
    loop {
        value = match value {
            ExpressionIR::UnaryIR(unary) => &unary.operand,
            ExpressionIR::CastIR(cast) => {
                converted = true;
                &cast.value
            }
            _ => break,
        };
    }
    // A test of no option (`x in ()`) is a bare TRUE or FALSE.
    let constant = match value {
        // `Decimal(k)` of a Decimal constant is written as its number alone.
        ExpressionIR::LiteralIR(_) => !converted || !sql.contains("CAST("),
        ExpressionIR::MembershipIR(test) => test.options.is_empty(),
        _ => false,
    };
    Ok(if constant {
        format!("COALESCE({sql}, {sql})")
    } else {
        sql
    })
}

/// py: `sql/relations.py:1124`: a validated static limit; fail closed for malformed IR.
pub fn _render_limit(value: i64) -> SqlResultOf<String> {
    render_limit(value, &POSTGRESQL)
}

/// `_render_limit` of the PostgreSQL and MySQL modules.
pub fn render_limit(value: i64, target: &JoinTarget) -> SqlResultOf<String> {
    if value < 0 {
        return Err((target.error)(format!(
            "{} relation limit is outside the supported range",
            target.name
        )));
    }
    Ok(value.to_string())
}

/// py: `sql/relations.py:1132`: one sorting item, by its SELECT list position when given.
pub fn _render_order_item(item: &OrderItemIR, position: Option<usize>) -> SqlResultOf<String> {
    render_order_item(item, position, &POSTGRESQL)
}

/// `_render_order_item` of the PostgreSQL and MySQL modules.
pub fn render_order_item(
    item: &OrderItemIR,
    position: Option<usize>,
    target: &JoinTarget,
) -> SqlResultOf<String> {
    let key = match (position, &item.expression) {
        (Some(position), _) => position.to_string(),
        (None, ExpressionIR::FieldRefIR(_)) => (target.render)(&item.expression)?,
        // A constant, such as a constant group key, is a value here as in GROUP BY.
        (None, key) => render_group_key(key, target)?,
    };
    order_key_sql(
        target.null_order,
        &item.expression,
        &key,
        false,
        item.direction,
        item.nulls_first,
    )
}
