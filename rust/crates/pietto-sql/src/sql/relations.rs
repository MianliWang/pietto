//! Mirror of `pietto.sql.relations` (`src/pietto/sql/relations.py`, 1139 lines; Pietto 191f0eed):
//! PostgreSQL rendering for minimal relation SELECT statements.
//!
//! Python's generic `fields()` walks become typed walks over `RelationIR::field_expressions`
//! and `ExpressionIR::nested_expressions` / `expression_fields`; a walk that pops the last
//! pending value first ("mirrored") is kept where the first error or match depends on it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ir::ir::model::{
    ConnectorIR, ExistsIR, ExpressionIR, FieldId, FieldRefIR, FileRelationsIR,
    NamedWindowDeclarationIR, NamedWindowOccurrenceIR, OrderItemIR, ProjectionIR, RelationIR,
    SourceIR, SourceSpan, StaticValue, SymbolId, TypeKindIR, WindowOrderItemIR, WindowUseKindIR,
    aggregate_composition_leaves,
};
use pietto_semantic::_generated_names::generated_name;
use pietto_semantic::semantic::source_connectors::FILE_VALUES;

use crate::sql::expressions::{
    expression_uses_qualified_field, is_untyped_null, output_sql, refuse_text_null_condition,
    render_aggregate_window_call_sql, render_expression_sql, render_window_call_sql,
    render_window_components_sql,
};
use crate::sql::joins::{JoinTarget, POSTGRESQL, render_conjunction_sql, render_join_sql};
use crate::sql::render::{
    SqlResultOf, dropped, from_py_error, quote_identifier, quote_qualified_identifier,
    render_literal, value_error,
};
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
        StaticValue::Decimal(value) => pyvalue::float::repr(value.to_f64()),
        StaticValue::Date(year, month, day) => StaticValue::date_isoformat(*year, *month, *day),
        StaticValue::DateTime(value) => StaticValue::datetime_str(value),
        StaticValue::Str(value) => value.to_string(),
    }
}

/// Every expression of the relation's fields, flattened in field order.
pub fn relation_expressions(relation: &RelationIR) -> Vec<ExpressionIR> {
    relation
        .field_expressions()
        .into_iter()
        .flat_map(|(_, values)| values)
        .collect()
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
    )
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
        types.push(match field.type_ref.canonical_name.as_str() {
            "Int" => "BIGINT",
            "Text" => "TEXT",
            "Float" => "DOUBLE PRECISION",
            "Bool" => "BOOLEAN",
            _ => return Err(value_error("Unsupported PostgreSQL VALUES column type")),
        });
    }
    if rows.is_empty() {
        let columns = types
            .iter()
            .zip(names)
            .map(|(ty, name)| format!("CAST(NULL AS {ty}) AS {name}"))
            .collect::<Vec<_>>();
        return Ok(format!("SELECT {} WHERE FALSE", columns.join(", ")));
    }
    let mut tuples = Vec::with_capacity(rows.len());
    for row in rows {
        if row.len() != types.len() {
            return Err(value_error("VALUES row does not match the declared width"));
        }
        let mut cells = Vec::with_capacity(row.len());
        for (value, ty) in row.iter().zip(&types) {
            let literal = render_literal(value)?;
            // Text input to float8 preserves the sign of negative zero.
            let literal = if matches!(value, StaticValue::Float(_)) {
                format!("'{literal}'")
            } else {
                literal
            };
            cells.push(format!("CAST({literal} AS {ty})"));
        }
        tuples.push(format!("({})", cells.join(", ")));
    }
    Ok(format!(
        "SELECT * FROM (VALUES {}) AS \"v\"({})",
        tuples.join(", "),
        names.join(", ")
    ))
}

pub(crate) fn render_file_relation(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    _include_dependencies: bool,
    blocks: &FileRelationsIR,
) -> SqlResultOf<String> {
    if let Some(rows) = blocks.values.get(&relation.name) {
        return render_values(relation, rows);
    }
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
    let input_name = _relation_input_name(&relation.source.target, sources, relations)?;
    let (join_lines, mut conjuncts) = if relation.joins.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        // Every input name resolves before any is quoted.
        let names = relation
            .inputs
            .iter()
            .map(|item| _relation_input_name(&item.target, sources, relations))
            .collect::<SqlResultOf<Vec<_>>>()?;
        let inputs = relation
            .inputs
            .iter()
            .zip(&names)
            .map(|(item, name)| _render_input(name, Some(&item.binding)))
            .collect::<SqlResultOf<Vec<_>>>()?;
        render_join_sql(relation, &inputs, &POSTGRESQL, None, false, false)?
    };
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
    let named_decision = decide_named_window_lowering(relation, WindowTargetDialect::Postgresql)?;
    if let Some(decision) = &named_decision
        && decision.strategy == NamedWindowLoweringStrategy::NotLowerable
    {
        return Err(value_error(decision.reason.clone().unwrap_or_default()));
    }
    let mut relation = relation.clone();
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
        Ok(format!(
            "    {}",
            _render_projection(
                &projection.expression,
                projection.name.as_deref(),
                named_decision.as_deref()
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
        let keys = relation
            .group_keys
            .iter()
            .map(|key| Ok(format!("    {}", _render_group_key(key)?)))
            .collect::<SqlResultOf<Vec<_>>>()?;
        lines.extend(["GROUP BY".to_owned(), keys.join(",\n")]);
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
    _with_dependencies(
        &lines.join("\n"),
        &relation,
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
    let definitions = dependencies
        .iter()
        .zip(alias_cte_outputs(dependencies, relation)?)
        .map(|(item, cte)| {
            if !Arc::ptr_eq(&cte, item) {
                // A relation that refuses an output without an alias refuses here.
                dropped(|| render_relation_sql(item, sources, relations, false))?;
            }
            let sql_text = render_file_relation(&cte, sources, relations, false, blocks)?;
            Ok(format!(
                "{} AS (\n{sql_text}\n)",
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
    Ok(format!("WITH {}\n{sql}", definitions.join(",\n")))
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

/// The private ports of a QUALIFY outer stage (`_qualify_outer_stage`'s closures).
struct QualifyStage {
    derived: String,
    used: BTreeSet<String>,
    hidden: Vec<Arc<ProjectionIR>>,
    /// By object identity, as Python's `id()`.
    windows: HashMap<usize, ExpressionIR>,
    inputs: HashMap<Arc<FieldId>, Arc<FieldRefIR>>,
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

impl QualifyStage {
    fn port(&mut self, expression: &ExpressionIR) -> Arc<FieldRefIR> {
        let alias = generated(
            (0..).map(|n| format!("__pietto_qualify_{n}")),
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

    fn outer(&mut self, expression: &ExpressionIR, nested: bool) -> ExpressionIR {
        if let Some(key) = identity(expression) {
            if let Some(saved) = self.windows.get(&key) {
                return saved.clone();
            }
            let saved = ExpressionIR::FieldRefIR(self.port(expression));
            self.windows.insert(key, saved.clone());
            return saved;
        }
        if let ExpressionIR::FieldRefIR(reference) = expression
            && let Some(field) = &reference.field
        {
            let saved = match self.inputs.get(field) {
                Some(saved) => saved.clone(),
                None => {
                    let saved = self.port(expression);
                    self.inputs.insert(field.clone(), saved.clone());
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
        std::iter::once("__pietto_qualify".to_owned())
            .chain((2..).map(|n| format!("__pietto_qualify{n}"))),
        &mut taken,
    );
    let mut stage = QualifyStage {
        derived,
        used,
        hidden: Vec::new(),
        windows: HashMap::new(),
        inputs: HashMap::new(),
    };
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

/// py: `sql/relations.py:638`: what one relation reads, in order: FROM, each JOIN input, each ANY.
pub fn _read_targets(relation: &RelationIR) -> Vec<Arc<SymbolId>> {
    std::iter::once(relation.source.target.clone())
        .chain(relation.inputs.iter().map(|item| item.target.clone()))
        .chain(
            _exists_reads(relation)
                .iter()
                .map(|item| item.target.clone()),
        )
        .collect()
}

/// py: `sql/relations.py:648`: the tables and queries of the file that a reader's SQL defines,
/// each after the ones it reads (a depth-first walk on an explicit stack).
pub fn _relation_dependencies(
    relation: &RelationIR,
    relations: &Relations,
) -> SqlResultOf<Vec<Arc<RelationIR>>> {
    let mut done: HashSet<Arc<SymbolId>> = HashSet::new();
    let mut active: HashSet<Arc<SymbolId>> = HashSet::from([relation.symbol.clone()]);
    let mut result = Vec::new();
    // A reader (None for the start), what it reads and how far the walk got.
    type Frame = (Option<Arc<RelationIR>>, Vec<Arc<SymbolId>>, usize);
    let mut stack: Vec<Frame> = vec![(None, _read_targets(relation), 0)];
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
                // A zero-input VALUES body reads no physical table.
                Some(connector) if connector.name == FILE_VALUES => continue,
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

/// py: `sql/relations.py:872`: one expression with a stable explicit output alias when present.
pub fn _render_projection(
    expression: &ExpressionIR,
    name: Option<&str>,
    named_decision: Option<&NamedWindowLoweringDecision>,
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
    let sql = output_sql(expression, sql);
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
    let mut value = key;
    while let ExpressionIR::UnaryIR(unary) = value {
        value = &unary.operand;
    }
    // A test of no option (`x in ()`) is a bare TRUE or FALSE.
    let constant = match value {
        ExpressionIR::LiteralIR(_) => true,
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
    Ok(format!("{key} {}", item.direction.value()))
}
