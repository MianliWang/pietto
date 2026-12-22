//! Mirror of `pietto.sql.mysql_relations` (`src/pietto/sql/mysql_relations.py`, 1116 lines;
//! Pietto 191f0eed): MySQL rendering for minimal relation SELECT statements.
//!
//! The grouped, window-boundary, GROUP BY key, LIMIT and ORDER BY item checks are the
//! PostgreSQL module's with the MySQL target (`relations::validate_grouped_relation` and
//! siblings), as the two Python modules differ only in the target they name.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ir::ir::model::{
    _field_refs, AggregateCallIR, ExpressionIR, FieldId, FieldRefIR, FilterIR, JoinEqualityIR,
    JoinHopIR, JoinIR, JoinKindIR, NamedWindowDeclarationIR, OrderItemIR, ProjectionIR, RelationIR,
    RelationInputIR, RelationInputRoleIR, RelationSourceIR, ResultPredicateIR, SourceIR,
    StaticValue, SymbolId, SymbolNamespace, TypeKindIR, WindowUseKindIR, rewrite_local_spec,
};
use pietto_semantic::_generated_names::generated_name;

use crate::sql::joins::{
    _exists_keyword, MYSQL, compared_existence, full_join_key, render_conjunction_sql,
    render_join_sql,
};
use crate::sql::mysql_expressions::{
    has_inexact_float_arithmetic, is_mysql_double, mysql_float_fields, mysql_rounded_float_fields,
    render_mysql_aggregate_window_call, render_mysql_expression, render_mysql_window_call,
    render_mysql_window_components,
};
use crate::sql::mysql_render::{
    MYSQL_ALIAS_MAX_CHARACTERS, MYSQL_IDENTIFIER_MAX_CHARACTERS, mysql_error, quote,
    quote_identifier,
};
use crate::sql::relations::{
    _exists_reads, _qualify_outer_stage, _relation_dependencies, _relation_uses_qualified_fields,
    _validate_exists_targets, Relations, Sources, alias_cte_outputs, casefold,
    has_untyped_result_predicate, hidden_table_read, is_window, order_output_positions,
    qualify_alias_captured_order_fields, relation_expressions, render_group_key, render_limit,
    render_order_item, select_keyword, source_order, unnamed_output_read,
    validate_grouped_relation, validate_window_clause_boundaries,
};
use crate::sql::render::{SqlError, SqlErrorKind, SqlResultOf, from_py_error};
use crate::sql::window_strategy::{
    NamedWindowLoweringDecision, NamedWindowLoweringStrategy, WindowTargetDialect,
    decide_named_window_lowering, named_use_of,
};

/// py: `sql/mysql_relations.py:81`: MySQL's largest LIMIT, which keeps every row.
pub const _EVERY_ROW: &str = "\nLIMIT 18446744073709551615";

/// py: `sql/mysql_relations.py:84`: each emulated FULL JOIN repeats the inputs before it in
/// both UNION ALL branches, so the SQL doubles with each one.
pub const _MAX_FULL_JOINS: usize = 8;

/// A relation output: its relation and name.
pub type OutputKey = (Arc<SymbolId>, String);

/// py: `sql/mysql_relations.py:87`: what one MySQL emission decides once, for each statement
/// it renders.
#[derive(Debug, Default)]
pub struct MySqlEmission {
    /// Each relation output decided so far, or being decided (None), and whether both targets
    /// hold it as a DOUBLE.
    pub proved: HashMap<OutputKey, Option<bool>>,
    /// Each relation rendered as a CTE, by identity and `nullable`, with its SQL or refusal and
    /// whether it refused; holding the relation keeps its identity unique.
    pub ctes: HashMap<(usize, bool), (Arc<RelationIR>, String, bool)>,
    /// Whether the CTE being rendered is one of `nullable_ctes`.
    pub nullable: bool,
    /// `joins.ASOF_BESIDE_FULL`, which `mysql_paired.emit_paired` sets for its emission.
    pub asof_beside_full: bool,
}

impl MySqlEmission {
    pub fn new(asof_beside_full: bool) -> Self {
        Self {
            asof_beside_full,
            ..Self::default()
        }
    }
}

/// `except ValueError as error: raise MySqlRenderError(str(error))`.
fn as_mysql(error: SqlError) -> SqlError {
    match error.kind {
        SqlErrorKind::ValueError | SqlErrorKind::IdentifierTooLongError => {
            mysql_error(error.message)
        }
        _ => error,
    }
}

fn expression_name(field: &ExpressionIR) -> &str {
    match field {
        ExpressionIR::FieldRefIR(field) => &field.name,
        ExpressionIR::AnyFieldIR(field) => &field.name,
        _ => unreachable!("a Float field is a field reference"),
    }
}

/// py: `sql/mysql_relations.py:99`: a minimal relation, defining the relations it reads as
/// CTEs. `_derived` is the SQL of the derived table that a FULL JOIN emulation reads in place
/// of the relation's first input.
pub fn render_mysql_relation(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
    _include_dependencies: bool,
    _derived: Option<&str>,
) -> SqlResultOf<String> {
    // From the whole relation: a QUALIFY outer stage keeps its `any` reads.
    let dependencies = if _include_dependencies {
        _relation_dependencies(relation, relations).map_err(as_mysql)?
    } else {
        Vec::new()
    };
    _validate_exists_targets(relation, sources, relations).map_err(as_mysql)?;
    // A FULL JOIN outer stage reads its derived table's ports in place of the fields that this
    // check already passed in the relation it rewrites.
    if _derived.is_none() {
        for field in mysql_rounded_float_fields(relation_expressions(relation)) {
            if !_is_double_column(
                &field,
                Some(relation),
                sources,
                relations,
                &mut emission.proved,
            ) {
                return Err(mysql_error(format!(
                    "MySQL function round(Float) reads Float field {}, which is not proved a DOUBLE on both targets",
                    expression_name(&field)
                )));
            }
        }
    }
    if relation.qualify.is_some() {
        let sql = _render_mysql_qualify_relation(relation, sources, relations, _derived, emission)?;
        return _with_dependencies(&sql, relation, &dependencies, sources, relations, emission);
    }
    if !relation.joins.is_empty() && _derived.is_none() {
        _refuse_join_aliases(relation)?;
    }
    let full = relation
        .joins
        .iter()
        .find(|join| join.kind == JoinKindIR::Full);
    if full.is_some() && _derived.is_none() {
        // PostgreSQL's checks of each FULL JOIN, in JOIN order, come before the refusals of
        // the emulation.
        render_join_sql(
            relation,
            &_join_inputs(relation, sources, relations, None)?,
            &MYSQL,
            Some(JoinKindIR::Left),
            emission.asof_beside_full,
            false,
        )?;
        if relation
            .joins
            .iter()
            .filter(|join| join.kind == JoinKindIR::Full)
            .count()
            > _MAX_FULL_JOINS
        {
            return Err(mysql_error(format!(
                "MySQL emulates at most {_MAX_FULL_JOINS} FULL JOINs in one relation, as each repeats the inputs before it"
            )));
        }
    }
    if let Some(full) = full {
        let sql = _render_mysql_full_relation(
            relation,
            full,
            sources,
            relations,
            _derived,
            emission.asof_beside_full,
        )?;
        return _with_dependencies(&sql, relation, &dependencies, sources, relations, emission);
    }
    quote(&relation.name, "relation identifier")?;
    let (input_sql, input_reference) = match _derived {
        None => _relation_input_sql(&relation.source.target, sources, relations)?,
        Some(derived) => (format!("(\n{derived}\n)"), relation.source.name.clone()),
    };
    let (join_lines, mut conjuncts) = if relation.joins.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        render_join_sql(
            relation,
            &_join_inputs(relation, sources, relations, _derived)?,
            &MYSQL,
            None,
            emission.asof_beside_full,
            emission.nullable,
        )?
    };
    if relation.projections.is_empty() {
        return Err(mysql_error("MySQL relation emission requires projections"));
    }
    if has_untyped_result_predicate(relation) {
        return Err(mysql_error(
            "MySQL result predicate requires a known Bool type",
        ));
    }
    if relation.result_predicate.is_some() && relation.group_keys.is_empty() {
        return Err(mysql_error("MySQL result predicate requires GROUP BY"));
    }
    validate_window_clause_boundaries(relation, &MYSQL)?;
    if !relation.group_keys.is_empty() {
        validate_grouped_relation(relation, &MYSQL)?;
    }
    let named_decision = decide_named_window_lowering(relation, WindowTargetDialect::Mysql)?;
    if let Some(decision) = &named_decision
        && decision.strategy == NamedWindowLoweringStrategy::NotLowerable
    {
        return Err(mysql_error(decision.reason.clone().unwrap_or_default()));
    }
    let mut relation = read_group_keys(relation);
    let mut alias = None;
    if relation.joins.is_empty() {
        // A qualified field already aliases the input with its Pietto name; else a captured
        // key is qualified with the table's own name and FROM is kept. A derived table always
        // takes its alias.
        alias = (_derived.is_some() || _relation_uses_qualified_fields(&relation))
            .then(|| relation.source.name.clone());
        let qualifier = match &alias {
            Some(alias) if !alias.is_empty() => alias.clone(),
            _ => input_reference.clone(),
        };
        relation = qualify_alias_captured_order_fields(&relation, &qualifier, true)?;
    }
    let positions = order_output_positions(&relation, true);
    let projection_sql = relation
        .projections
        .iter()
        .map(|projection| {
            Ok(format!(
                "    {}",
                _render_projection(
                    &projection.expression,
                    projection.name.as_deref(),
                    named_decision.as_deref()
                )?
            ))
        })
        .collect::<SqlResultOf<Vec<_>>>()?
        .join(",\n");
    let mut lines = vec![select_keyword(&relation).to_owned(), projection_sql];
    if join_lines.is_empty() {
        lines.push(format!(
            "FROM {}",
            _render_input(&input_sql, alias.as_deref())?
        ));
    } else {
        lines.extend(join_lines);
    }
    if let Some(filter) = &relation.filter {
        conjuncts.push(if emission.nullable {
            render_mysql_expression(&compared_existence(&filter.expression, false))?
        } else {
            render_mysql_expression(&filter.expression)?
        });
    }
    if !conjuncts.is_empty() {
        lines.push(format!("WHERE {}", render_conjunction_sql(&conjuncts)));
    }
    if !relation.group_keys.is_empty() {
        let keys = relation
            .group_keys
            .iter()
            .map(|key| Ok(format!("    {}", render_group_key(key, &MYSQL)?)))
            .collect::<SqlResultOf<Vec<_>>>()?;
        lines.extend(["GROUP BY".to_owned(), keys.join(",\n")]);
    }
    if let Some(predicate) = &relation.result_predicate {
        lines.extend([
            "HAVING".to_owned(),
            format!("    {}", render_mysql_expression(&predicate.expression)?),
        ]);
    }
    if let Some(decision) = &named_decision
        && matches!(
            decision.strategy,
            NamedWindowLoweringStrategy::NativePreserve
                | NamedWindowLoweringStrategy::NativeReorder
        )
    {
        let declarations = decision
            .emission_declarations
            .iter()
            .map(|declaration| Ok(format!("    {}", _render_named_declaration(declaration)?)))
            .collect::<SqlResultOf<Vec<_>>>()?;
        lines.extend(["WINDOW".to_owned(), declarations.join(",\n")]);
    }
    if !relation.order_by.is_empty() {
        let items = relation
            .order_by
            .iter()
            .enumerate()
            .map(|(index, item)| {
                Ok(format!(
                    "    {}",
                    render_order_item(item, positions.get(&index).copied(), &MYSQL)?
                ))
            })
            .collect::<SqlResultOf<Vec<_>>>()?;
        lines.extend(["ORDER BY".to_owned(), items.join(",\n")]);
    }
    if let Some(limit) = &relation.limit {
        lines.push(format!("LIMIT {}", render_limit(limit.value, &MYSQL)?));
    }
    _with_dependencies(
        &lines.join("\n"),
        &relation,
        &dependencies,
        sources,
        relations,
        emission,
    )
}

/// native: the relation with each computed GROUP BY key read by MIN where MySQL does not know it.
/// MySQL knows such a key only as a whole SELECT or ORDER BY item, and one with `any(...)` not even
/// there: else it misses the fields that the key reads (errors 1055 and 1054), unless each is a key
/// too. Every row of a group has the same key, so MIN is that key.
fn read_group_keys(relation: &Arc<RelationIR>) -> Arc<RelationIR> {
    let is_key = |field: &Arc<FieldRefIR>| {
        (relation.group_keys.iter())
            .any(|key| matches!(key, ExpressionIR::FieldRefIR(key) if key.field == field.field))
    };
    let keys: Vec<&ExpressionIR> = (relation.group_keys.iter())
        .filter(|key| !_field_refs(&[key]).iter().all(is_key))
        .collect();
    if keys.is_empty() {
        return relation.clone();
    }
    let has_any = |key: &ExpressionIR| {
        (source_order(vec![key.clone()]).iter())
            .any(|item| matches!(item, ExpressionIR::ExistsIR(_)))
    };
    let item = |expression: &ExpressionIR| {
        if keys.contains(&expression) && !has_any(expression) {
            expression.clone()
        } else {
            read_keys(expression, &keys)
        }
    };
    let mut read = (**relation).clone();
    for projection in &mut read.projections {
        Arc::make_mut(projection).expression = item(&projection.expression);
    }
    if let Some(predicate) = &mut read.result_predicate {
        Arc::make_mut(predicate).expression = read_keys(&predicate.expression, &keys);
    }
    for order in &mut read.order_by {
        Arc::make_mut(order).expression = item(&order.expression);
    }
    Arc::new(read)
}

/// An expression over groups with each of `keys` in it read by MIN.
fn read_keys(expression: &ExpressionIR, keys: &[&ExpressionIR]) -> ExpressionIR {
    if keys.contains(&expression) {
        return ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
            span: expression.span().clone(),
            value_type: expression.value_type().clone(),
            function: "group_key".to_owned(),
            arguments: vec![expression.clone()],
            order_by: Vec::new(),
        }));
    }
    match expression {
        ExpressionIR::AggregateCallIR(_) => expression.clone(),
        _ => expression.map_expression_fields(|item| read_keys(item, keys)),
    }
}

/// py: `sql/mysql_relations.py:305`: define each relation the statement reads as a CTE before
/// its SQL.
pub fn _with_dependencies(
    sql: &str,
    relation: &Arc<RelationIR>,
    dependencies: &[Arc<RelationIR>],
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    if dependencies.is_empty() {
        return Ok(sql.to_owned());
    }
    // A QUALIFY runs its windows in a derived table, so MySQL may merge its CTE into each read
    // and run them once per read, and ties may pick different rows each time. MySQL's largest
    // LIMIT keeps every row and stops the merge, so the CTE is materialized once.
    // A grouped reader can need the same (`group_read_ctes`).
    let read = group_read_ctes(dependencies.iter().chain([relation]), relations);
    let nullable = nullable_ctes(dependencies.iter().chain([relation]), relations);
    let mut definitions = Vec::new();
    for (item, cte) in dependencies
        .iter()
        .zip(alias_cte_outputs(dependencies, relation)?)
    {
        emission.nullable = nullable.contains(&item.symbol);
        // A relation that refuses an output without an alias refuses here.
        let mut sql_text = _cte_sql(item, sources, relations, emission)?;
        if !Arc::ptr_eq(&cte, item) {
            sql_text = render_mysql_relation(&cte, sources, relations, emission, false, None)?;
        }
        if (item.qualify.is_some() || read.contains(&item.symbol)) && item.limit.is_none() {
            sql_text.push_str(_EVERY_ROW);
        }
        let name = quote(&item.name, "relation identifier")?;
        definitions.push(format!("{name} AS (\n{sql_text}\n)"));
    }
    emission.nullable = false;
    if let Some((cte, table)) = hidden_table_read(relation, dependencies, sources, relations, true)
    {
        return Err(mysql_error(format!(
            "Its SQL defines relation {cte} as a CTE, which would hide table {table} read in the same SQL; rename the relation or read the table with its schema"
        )));
    }
    // MySQL may compare CTE names without case: one WITH cannot hold both.
    let mut names: HashMap<String, &str> = HashMap::new();
    for item in dependencies {
        let other = *names.entry(casefold(&item.name)).or_insert(&item.name);
        if other != item.name {
            return Err(mysql_error(format!(
                "Its SQL defines relations {other} and {} as CTEs, whose names MySQL may compare without case; rename one of them",
                item.name
            )));
        }
    }
    // MySQL compares column names without case; a CTE's must be unique.
    for item in dependencies {
        if let Some((first, second)) = _caseless_duplicate_outputs(item) {
            return Err(mysql_error(format!(
                "Its SQL defines relation {} as a CTE with outputs {first} and {second}, whose names MySQL compares without case; rename one of them",
                item.name
            )));
        }
    }
    if let Some(unnamed) = unnamed_output_read(relation, dependencies, true) {
        return Err(mysql_error(unnamed));
    }
    Ok(format!("WITH {}\n{sql}", definitions.join(",\n")))
}

/// py: `sql/mysql_relations.py:369`: a relation as a CTE, or its refusal, once per emission.
pub fn _cte_sql(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    let key = (Arc::as_ptr(relation).addr(), emission.nullable);
    let (sql, refused) = match emission.ctes.get(&key) {
        Some((_, sql, refused)) => (sql.clone(), *refused),
        None => {
            let (sql, refused) =
                match render_mysql_relation(relation, sources, relations, emission, false, None) {
                    Ok(sql) => (sql, false),
                    Err(error) if error.kind == SqlErrorKind::MySqlRenderError => {
                        (error.message, true)
                    }
                    Err(error) => return Err(error),
                };
            emission
                .ctes
                .insert(key, (relation.clone(), sql.clone(), refused));
            (sql, refused)
        }
    };
    if refused {
        return Err(mysql_error(sql));
    }
    Ok(sql)
}

/// native: the CTEs that MySQL may merge into the NULL-extended side of an outer JOIN of one of
/// `readers`, at once or through another such CTE. Each reader comes after the CTEs it reads.
fn nullable_ctes<'a>(
    readers: impl DoubleEndedIterator<Item = &'a Arc<RelationIR>>,
    relations: &Relations,
) -> HashSet<Arc<SymbolId>> {
    let outer = |kind| matches!(kind, JoinKindIR::Right | JoinKindIR::Full);
    let mut found = HashSet::new();
    for reader in readers.rev() {
        let nullable = found.contains(&reader.symbol);
        let from = std::iter::once((&reader.source.target, None));
        let joined = reader.joins.iter().map(|join| {
            let input = &reader.inputs[join.target_input as usize];
            (&input.target, Some(join.kind))
        });
        for (position, (target, kind)) in from.chain(joined).enumerate() {
            let extended = kind == Some(JoinKindIR::Left)
                || kind == Some(JoinKindIR::Full)
                || reader.joins[position..].iter().any(|join| outer(join.kind));
            let row = kind.is_none_or(|kind| _exists_keyword(kind).is_none());
            if row && (nullable || extended) && relations.get(target).is_some_and(|cte| merges(cte))
            {
                found.insert(target.clone());
            }
        }
    }
    found
}

/// native: the CTEs that a grouped relation among `readers` needs materialized. MySQL may merge
/// a CTE into its reader, where the CTE's columns are no columns. An output that takes the name
/// of another group key then replaces it in GROUP BY. A HAVING finds a computed key only as a
/// SELECT item of the same name: else MySQL refuses it (1054), or beside an aggregate reads it
/// from another row and keeps the wrong groups.
fn group_read_ctes<'a>(
    readers: impl Iterator<Item = &'a Arc<RelationIR>>,
    relations: &Relations,
) -> HashSet<Arc<SymbolId>> {
    let mut found = HashSet::new();
    for reader in readers {
        let reader = &read_group_keys(reader);
        // The output that MySQL reads for a bare `key`: its field, or the one that hides it.
        let output = |key: &FieldRefIR| {
            (reader.projections.iter())
                .filter(|_| key.qualifier.is_empty())
                .find(|item| {
                    (item.name.as_deref()).is_some_and(|n| casefold(n) == casefold(&key.name))
                })
                .map(|item| {
                    matches!(&item.expression, ExpressionIR::FieldRefIR(output)
                        if output.field == key.field && output.name == key.name)
                })
        };
        for key in &reader.group_keys {
            if let ExpressionIR::FieldRefIR(key) = key
                && output(key) == Some(false)
            {
                found.insert(input_of(key, reader).clone());
            }
        }
        let mut pending: Vec<&ExpressionIR> = (reader.result_predicate.iter())
            .map(|item| &item.expression)
            .collect();
        while let Some(expression) = pending.pop() {
            match expression {
                ExpressionIR::AggregateCallIR(_) => {}
                ExpressionIR::FieldRefIR(key) => {
                    let cte = input_of(key, reader);
                    if output(key) != Some(true) && is_computed(cte, &key.name, relations) {
                        found.insert(cte.clone());
                    }
                }
                _ => pending.extend(expression.expression_fields()),
            }
        }
    }
    found.retain(|cte| relations.get(cte).is_some_and(|cte| merges(cte)));
    found
}

/// The relation or source that a field of `reader` reads: its owner, or for a field of a row of
/// unknown type the FROM input.
fn input_of<'a>(field: &'a FieldRefIR, reader: &'a RelationIR) -> &'a Arc<SymbolId> {
    (field.field.as_ref())
        .and_then(|field| field.owner.as_ref())
        .unwrap_or(&reader.source.target)
}

/// Whether MySQL can merge a relation's CTE into a reader: it has no DISTINCT, GROUP BY, LIMIT
/// or FULL JOIN (a UNION ALL) and, in its outputs, no aggregate, window or subquery.
fn merges(relation: &RelationIR) -> bool {
    let outputs = relation.projections.iter().map(|item| &item.expression);
    relation.distinct.is_none()
        && relation.limit.is_none()
        && relation.qualify.is_none()
        && relation.group_keys.is_empty()
        && !relation.joins.iter().any(|j| j.kind == JoinKindIR::Full)
        && !source_order(outputs.cloned().collect()).iter().any(|item| {
            is_window(item)
                || matches!(
                    item,
                    ExpressionIR::AggregateCallIR(_) | ExpressionIR::ExistsIR(_)
                )
        })
}

/// Whether the column `name` of `input` is computed, by it or by a CTE merged into it, and not
/// a stored column.
fn is_computed(input: &Arc<SymbolId>, name: &str, relations: &Relations) -> bool {
    let (mut input, mut name) = (input, name);
    while let Some(relation) = relations.get(input).filter(|relation| merges(relation)) {
        let output = (relation.projections.iter())
            .find(|item| item.name.as_deref() == Some(name))
            .map(|item| &item.expression);
        let Some(ExpressionIR::FieldRefIR(field)) = output else {
            return output.is_some();
        };
        (input, name) = (input_of(field, relation), &field.name);
    }
    false
}

/// py: `sql/mysql_relations.py:398`: whether both targets hold a Float field as a DOUBLE,
/// proving each relation output once (`proved`) on an explicit stack.
pub fn _is_double_column(
    field: &ExpressionIR,
    reader: Option<&RelationIR>,
    sources: &Sources,
    relations: &Relations,
    proved: &mut HashMap<OutputKey, Option<bool>>,
) -> bool {
    let owner = _float_field_owner(field);
    if owner
        .as_ref()
        .is_some_and(|owner| sources.contains_key(owner))
    {
        return true;
    }
    let name = expression_name(field);
    let reads = match owner {
        Some(owner) => Some(vec![(owner, name.to_owned())]),
        None => {
            let target = match field {
                ExpressionIR::FieldRefIR(reference) if reference.qualifier.is_empty() => reader,
                _ => None,
            };
            _double_output_reads(target, name, sources)
        }
    };
    let Some(reads) = reads else {
        return false;
    };
    let mut pending = reads.clone();
    while let Some(current) = pending.last().cloned() {
        if proved.get(&current).copied().flatten().is_some() {
            pending.pop();
            continue;
        }
        let current_reads = _double_output_reads(
            relations.get(&current.0).map(|relation| &**relation),
            &current.1,
            sources,
        );
        let undecided: Vec<OutputKey> = current_reads
            .iter()
            .flatten()
            .filter(|read| !proved.contains_key(*read))
            .cloned()
            .collect();
        if !undecided.is_empty() {
            proved.insert(current, None);
            pending.extend(undecided);
            continue;
        }
        pending.pop();
        // An output still being decided reads itself: it is not proved.
        let value = current_reads.is_some_and(|reads| {
            reads
                .iter()
                .all(|read| proved.get(read).copied().flatten() == Some(true))
        });
        proved.insert(current, Some(value));
    }
    reads
        .iter()
        .all(|read| proved.get(read).copied().flatten() == Some(true))
}

/// py: `sql/mysql_relations.py:457`: the symbol that owns a field, if it has identity.
pub fn _float_field_owner(field: &ExpressionIR) -> Option<Arc<SymbolId>> {
    match field {
        ExpressionIR::AnyFieldIR(field) => Some(field.relation.clone()),
        ExpressionIR::FieldRefIR(field) => {
            field.field.as_ref().and_then(|field| field.owner.clone())
        }
        _ => None,
    }
}

/// py: `sql/mysql_relations.py:465`: the relation outputs that a DOUBLE output reads, each
/// once; None when the output is not a DOUBLE on both targets, whatever its reads.
pub fn _double_output_reads(
    relation: Option<&RelationIR>,
    name: &str,
    sources: &Sources,
) -> Option<Vec<OutputKey>> {
    let output = relation?
        .projections
        .iter()
        .find(|item| item.name.as_deref() == Some(name))
        .map(|item| &item.expression)?;
    if !is_mysql_double(output) || has_inexact_float_arithmetic(output) {
        return None;
    }
    let mut reads: IndexMap<OutputKey, ()> = IndexMap::new();
    for item in mysql_float_fields(output) {
        let owner = _float_field_owner(&item)?;
        if !sources.contains_key(&owner) {
            reads.insert((owner, expression_name(&item).to_owned()), ());
        }
    }
    Some(reads.into_keys().collect())
}

/// py: `sql/mysql_relations.py:495`: the first two output names that differ only in case.
pub fn _caseless_duplicate_outputs(relation: &RelationIR) -> Option<(String, String)> {
    let mut names: HashMap<String, &str> = HashMap::new();
    for projection in &relation.projections {
        let Some(name) = projection.name.as_deref().filter(|name| !name.is_empty()) else {
            continue;
        };
        let other = *names.entry(casefold(name)).or_insert(name);
        if other != name {
            return Some((other.to_owned(), name.to_owned()));
        }
    }
    None
}

/// py: `sql/mysql_relations.py:508`
pub fn _render_mysql_qualify_relation(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    derived: Option<&str>,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    if relation.qualify.is_none() {
        return Err(mysql_error("MySQL QUALIFY requires an exact predicate"));
    }
    let names: Vec<&str> = relation
        .projections
        .iter()
        .filter_map(|projection| projection.name.as_deref())
        .collect();
    if names.len() != relation.projections.len() || names.iter().any(|name| name.is_empty()) {
        return Err(mysql_error("MySQL QUALIFY requires named selected outputs"));
    }
    let (table, hidden, predicate, order_by) = _qualify_outer_stage(relation).map_err(as_mysql)?;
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
    // A JOIN's alias refusal comes first, as without QUALIFY.
    if !inner.joins.is_empty() && derived.is_none() {
        _refuse_join_aliases(&inner)?;
    }
    // MySQL compares column names without case; a derived table's must be unique.
    if let Some((first, second)) = _caseless_duplicate_outputs(&inner) {
        return Err(mysql_error(format!(
            "Its QUALIFY derived table has outputs {first} and {second}, whose names MySQL compares without case; rename one of them"
        )));
    }
    // The statement defines the relations both stages read, once, at its top.
    let inner_sql = render_mysql_relation(
        &Arc::new(inner),
        sources,
        relations,
        emission,
        false,
        derived,
    )?;
    let selected = names
        .iter()
        .map(|name| Ok(format!("    {}", quote(name, "select-list alias")?)))
        .collect::<SqlResultOf<Vec<_>>>()?
        .join(",\n");
    let mut lines = vec![
        "SELECT".to_owned(),
        selected,
        "FROM (".to_owned(),
        inner_sql,
        format!(") AS {}", quote(&table, "derived table alias")?),
        "WHERE".to_owned(),
        format!("    {}", render_mysql_expression(&predicate)?),
    ];
    if !order_by.is_empty() {
        let items = order_by
            .iter()
            .map(|item| Ok(format!("    {}", render_order_item(item, None, &MYSQL)?)))
            .collect::<SqlResultOf<Vec<_>>>()?;
        lines.extend(["ORDER BY".to_owned(), items.join(",\n")]);
    }
    if let Some(limit) = &relation.limit {
        lines.push(format!("LIMIT {}", render_limit(limit.value, &MYSQL)?));
    }
    Ok(lines.join("\n"))
}

/// py: `sql/mysql_relations.py:582`: alias an input only when qualified field SQL needs its
/// logical name.
pub fn _render_input(input_sql: &str, alias: Option<&str>) -> SqlResultOf<String> {
    match alias {
        None => Ok(input_sql.to_owned()),
        Some(alias) => Ok(format!(
            "{input_sql} AS {}",
            quote(alias, "relation identifier")?
        )),
    }
}

// py: `sql/mysql_relations.py:590` `_relation_uses_qualified_fields` is the PostgreSQL
// module's, line for line.

/// py: `sql/mysql_relations.py:603`: each input's `<table> AS <binding>` SQL, in input order.
pub fn _join_inputs(
    relation: &RelationIR,
    sources: &Sources,
    relations: &Relations,
    derived: Option<&str>,
) -> SqlResultOf<Vec<String>> {
    let tables = relation
        .inputs
        .iter()
        .enumerate()
        .map(|(ordinal, item)| match derived {
            Some(derived) if ordinal == 0 => Ok(format!("(\n{derived}\n)")),
            _ => Ok(_relation_input_sql(&item.target, sources, relations)?.0),
        })
        .collect::<SqlResultOf<Vec<_>>>()?;
    relation
        .inputs
        .iter()
        .zip(tables)
        .map(|(item, table)| {
            Ok(format!(
                "{table} AS {}",
                quote(&item.binding, "relation identifier")?
            ))
        })
        .collect()
}

/// py: `sql/mysql_relations.py:623`: the aliases of a JOIN statement's inputs and `any` reads.
pub fn _join_aliases(relation: &RelationIR) -> Vec<String> {
    relation
        .inputs
        .iter()
        .map(|item| item.binding.clone())
        .chain(
            _exists_reads(relation)
                .iter()
                .map(|item| item.binding.clone()),
        )
        .collect()
}

/// py: `sql/mysql_relations.py:632`: refuse an alias of a JOIN statement that MySQL may
/// confuse with another (lower_case_table_names compares aliases without case).
pub fn _refuse_join_aliases(relation: &RelationIR) -> SqlResultOf<()> {
    let mut names: HashMap<String, String> = HashMap::new();
    for binding in _join_aliases(relation) {
        let other = names
            .entry(casefold(&binding))
            .or_insert_with(|| binding.clone())
            .clone();
        if other != binding {
            return Err(mysql_error(format!(
                "Its SQL aliases inputs {other} and {binding}, whose names MySQL may compare without case; rename one of them"
            )));
        }
    }
    Ok(())
}

/// py: `sql/mysql_relations.py:653`: emulate the relation's first FULL JOIN, which MySQL lacks:
/// the LEFT JOIN of the inputs through it UNION ALL the RIGHT JOIN rows whose first
/// earlier-input key is NULL, as one derived table the rest of the relation reads.
pub fn _render_mysql_full_relation(
    relation: &Arc<RelationIR>,
    full: &JoinIR,
    sources: &Sources,
    relations: &Relations,
    derived: Option<&str>,
    asof_beside_full: bool,
) -> SqlResultOf<String> {
    let ordinal = usize::try_from(full.target_input).expect("an input ordinal");
    let prefix = RelationIR {
        projections: Vec::new(),
        filter: None,
        group_keys: Vec::new(),
        result_predicate: None,
        named_windows: Vec::new(),
        order_by: Vec::new(),
        limit: None,
        inputs: relation.inputs[..=ordinal].to_vec(),
        joins: relation.joins[..ordinal].to_vec(),
        ..(**relation).clone()
    };
    prefix.__post_init__().map_err(from_py_error)?;
    let inputs = _join_inputs(&prefix, sources, relations, derived)?;
    let (left, _) = render_join_sql(
        &prefix,
        &inputs,
        &MYSQL,
        Some(JoinKindIR::Left),
        asof_beside_full,
        false,
    )?;
    let (right, _) = render_join_sql(
        &prefix,
        &inputs,
        &MYSQL,
        Some(JoinKindIR::Right),
        asof_beside_full,
        false,
    )?;
    let key = full_join_key(full).expect("a FULL JOIN has a key");
    let binding = &relation.inputs[ordinal].binding;
    // The derived table's name avoids each alias of the statement, without case; a later FULL
    // JOIN's derived table reads this one and reuses it.
    let name = match derived {
        Some(_) => relation.source.name.clone(),
        None => {
            let mut used: BTreeSet<String> = _join_aliases(relation)
                .iter()
                .map(|alias| casefold(alias))
                .collect();
            generated_name(
                std::iter::once("__pietto_full".to_owned())
                    .chain((2..).map(|n| format!("__pietto_full{n}"))),
                &mut used,
            )
            .expect("an endless candidate list always has a free name")
        }
    };
    let (outer, ports) = _full_outer_stage(relation, ordinal, &name).map_err(as_mysql)?;
    for field in ports.values() {
        let value_type = &field.value_type;
        if value_type.canonical_kind != TypeKindIR::Builtin || value_type.canonical_name == "Any" {
            return Err(mysql_error(format!(
                "MySQL emulates FULL JOIN {binding} with UNION ALL, which keeps the column types of builtin types other than Any only; {}.{} has type {}",
                field.qualifier[0], field.name, value_type.declared_name
            )));
        }
    }
    let ports = if ports.is_empty() {
        IndexMap::from([(format!("{name}_0"), key.clone())])
    } else {
        ports
    };
    let select = format!(
        "SELECT\n{}",
        ports
            .iter()
            .map(|(port, field)| {
                Ok(format!(
                    "    {} AS {}",
                    render_mysql_expression(&ExpressionIR::FieldRefIR(field.clone()))?,
                    quote_identifier(port, MYSQL_IDENTIFIER_MAX_CHARACTERS, "identifier")?
                ))
            })
            .collect::<SqlResultOf<Vec<_>>>()?
            .join(",\n")
    );
    let mut parts = vec![select.clone()];
    parts.extend(left);
    parts.extend(["UNION ALL".to_owned(), select]);
    parts.extend(right);
    parts.push(format!(
        "WHERE {} IS NULL",
        render_mysql_expression(&ExpressionIR::FieldRefIR(key))?
    ));
    let full_sql = parts.join("\n");
    render_mysql_relation(
        &Arc::new(outer),
        sources,
        relations,
        &mut MySqlEmission::new(asof_beside_full),
        false,
        Some(&full_sql),
    )
}

/// The ports of a FULL JOIN outer stage (`_full_outer_stage`'s `rewrite` closure state).
struct FullPorts<'a> {
    ordinal: i64,
    name: &'a str,
    symbol: Arc<SymbolId>,
    later: bool,
    ports: IndexMap<Arc<FieldId>, String>,
    fields_by_port: IndexMap<String, Arc<FieldRefIR>>,
}

impl FullPorts<'_> {
    /// `rewrite` of one field reference: a field of an input through the FULL JOIN becomes a
    /// port of the derived table; a field of a later input is renumbered.
    fn field(&mut self, value: &Arc<FieldRefIR>) -> Option<Arc<FieldRefIR>> {
        let field = value.field.as_ref()?;
        let input = field.input?;
        if input > self.ordinal {
            return Some(Arc::new(FieldRefIR {
                field: Some(Arc::new(FieldId {
                    input: Some(input - self.ordinal),
                    ..(**field).clone()
                })),
                ..(**value).clone()
            }));
        }
        let count = self.ports.len();
        let port = self
            .ports
            .entry(field.clone())
            .or_insert_with(|| format!("{}_{count}", self.name))
            .clone();
        self.fields_by_port
            .entry(port.clone())
            .or_insert_with(|| value.clone());
        Some(Arc::new(FieldRefIR {
            span: value.span.clone(),
            value_type: value.value_type.clone(),
            name: port.clone(),
            qualifier: vec![self.name.to_owned()],
            field: Some(Arc::new(FieldId {
                owner: Some(self.symbol.clone()),
                name: port,
                input: self.later.then_some(0),
            })),
        }))
    }

    fn expression(&mut self, expression: &ExpressionIR) -> ExpressionIR {
        expression.rewrite_field_refs(&mut |reference| self.field(reference))
    }

    fn reference(&mut self, reference: &Arc<FieldRefIR>) -> Arc<FieldRefIR> {
        self.field(reference).unwrap_or_else(|| reference.clone())
    }

    fn renumber(&self, item: i64) -> i64 {
        if item <= self.ordinal {
            0
        } else {
            item - self.ordinal
        }
    }

    fn hop(&mut self, hop: &JoinHopIR) -> Arc<JoinHopIR> {
        let equalities = hop
            .equalities
            .iter()
            .map(|equality| {
                let left = self.reference(&equality.left);
                Arc::new(JoinEqualityIR {
                    left,
                    right: self.reference(&equality.right),
                })
            })
            .collect();
        Arc::new(JoinHopIR {
            equalities,
            left_input: self.renumber(hop.left_input),
            right_input: hop.right_input - self.ordinal,
            ..hop.clone()
        })
    }
}

/// py: `sql/mysql_relations.py:735`: the relation after its FULL JOIN `ordinal`, over its
/// derived table `name`, and each port's field. Ports number in Python's evaluation order:
/// projections, the JOINs from the FULL JOIN on, then filter, GROUP BY keys, HAVING, named
/// windows and ORDER BY.
pub fn _full_outer_stage(
    relation: &RelationIR,
    ordinal: usize,
    name: &str,
) -> SqlResultOf<(RelationIR, IndexMap<String, Arc<FieldRefIR>>)> {
    let symbol = Arc::new(SymbolId {
        namespace: SymbolNamespace::Relation,
        name: name.to_owned(),
    });
    let later = &relation.inputs[ordinal + 1..];
    let offset = ordinal as i64;
    let mut state = FullPorts {
        ordinal: offset,
        name,
        symbol: symbol.clone(),
        later: !later.is_empty(),
        ports: IndexMap::new(),
        fields_by_port: IndexMap::new(),
    };
    let projections = relation
        .projections
        .iter()
        .map(|item| {
            Arc::new(ProjectionIR {
                expression: state.expression(&item.expression),
                ..(**item).clone()
            })
        })
        .collect();
    let mut joins = Vec::new();
    for join in &relation.joins[ordinal..] {
        let hops = join.hops.iter().map(|hop| state.hop(hop)).collect();
        let condition = join.condition.as_ref().map(|item| state.expression(item));
        let latest = join.latest.as_ref().map(|item| state.reference(item));
        let mut null_extends: Vec<i64> = Vec::new();
        for item in join.null_extends.iter().map(|item| state.renumber(*item)) {
            if !null_extends.contains(&item) {
                null_extends.push(item);
            }
        }
        joins.push(Arc::new(JoinIR {
            ordinal: join.ordinal - offset,
            source_input: state.renumber(join.source_input),
            target_input: join.target_input - offset,
            hops,
            condition,
            null_extends,
            latest,
            ..(**join).clone()
        }));
    }
    let filter = relation.filter.as_ref().map(|item| {
        Arc::new(FilterIR {
            expression: state.expression(&item.expression),
            span: item.span.clone(),
        })
    });
    let group_keys = relation
        .group_keys
        .iter()
        .map(|item| state.expression(item))
        .collect();
    let result_predicate = relation.result_predicate.as_ref().map(|item| {
        Arc::new(ResultPredicateIR {
            expression: state.expression(&item.expression),
            span: item.span.clone(),
        })
    });
    let named_windows = relation
        .named_windows
        .iter()
        .map(|item| {
            Arc::new(NamedWindowDeclarationIR {
                local_spec: rewrite_local_spec(&item.local_spec, &mut |reference| {
                    state.field(reference)
                }),
                ..(**item).clone()
            })
        })
        .collect();
    let order_by = relation
        .order_by
        .iter()
        .map(|item| {
            Arc::new(OrderItemIR {
                expression: state.expression(&item.expression),
                ..(**item).clone()
            })
        })
        .collect();
    let source = Arc::new(RelationSourceIR {
        target: symbol.clone(),
        name: name.to_owned(),
        span: relation.source.span.clone(),
    });
    let inputs = if later.is_empty() {
        Vec::new()
    } else {
        std::iter::once(Arc::new(RelationInputIR {
            ordinal: 0,
            role: RelationInputRoleIR::From,
            target: symbol,
            binding: name.to_owned(),
            visible: true,
            span: relation.source.span.clone(),
        }))
        .chain(later.iter().map(|item| {
            Arc::new(RelationInputIR {
                ordinal: item.ordinal - offset,
                ..(**item).clone()
            })
        }))
        .collect()
    };
    let outer = RelationIR {
        source,
        projections,
        inputs,
        joins,
        filter,
        group_keys,
        result_predicate,
        named_windows,
        order_by,
        ..relation.clone()
    };
    outer.__post_init__().map_err(from_py_error)?;
    Ok((outer, state.fields_by_port))
}

/// py: `sql/mysql_relations.py:833`: the input's FROM SQL and the name that references it
/// unaliased.
pub fn _relation_input_sql(
    target: &Arc<SymbolId>,
    sources: &Sources,
    relations: &Relations,
) -> SqlResultOf<(String, String)> {
    if let Some(source) = sources.get(target) {
        let parts = _mysql_table_name(source)?;
        let sql = parts
            .iter()
            .map(|part| quote(part, "physical table identifier"))
            .collect::<SqlResultOf<Vec<_>>>()?
            .join(".");
        return Ok((sql, parts.last().cloned().unwrap_or_default()));
    }
    if let Some(upstream) = relations.get(target) {
        return Ok((
            quote(&upstream.name, "relation identifier")?,
            upstream.name.clone(),
        ));
    }
    Err(mysql_error(
        "MySQL relation input does not resolve to SourceIR or RelationIR",
    ))
}

/// py: `sql/mysql_relations.py:858`: the static `<table>` or `<schema>.<table>` name parts.
pub fn _mysql_table_name(source: &SourceIR) -> SqlResultOf<Vec<String>> {
    let connector = &source.connector;
    let table = match connector.arguments.as_slice() {
        [StaticValue::Str(table)] if connector.name == "mysql.table" && !table.is_empty() => table,
        _ => {
            return Err(mysql_error(
                "MySQL relation emission requires mysql.table(Text)",
            ));
        }
    };
    let parts: Vec<String> = table.split('.').map(str::to_owned).collect();
    if parts.len() > 2 || parts.iter().any(String::is_empty) {
        return Err(mysql_error(
            "MySQL table name must be <table> or <schema>.<table>",
        ));
    }
    Ok(parts)
}

/// py: `sql/mysql_relations.py:875`
pub fn _render_projection(
    expression: &ExpressionIR,
    name: Option<&str>,
    named_decision: Option<&NamedWindowLoweringDecision>,
) -> SqlResultOf<String> {
    if is_window(expression) && name.is_none() {
        return Err(mysql_error(
            "MySQL window projections require an explicit alias",
        ));
    }
    let sql = if named_use_of(expression).is_some() {
        let Some(decision) = named_decision else {
            return Err(mysql_error(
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
            ExpressionIR::WindowCallIR(call) => {
                render_mysql_window_call(call, over_sql.as_deref())?
            }
            ExpressionIR::AggregateWindowCallIR(call) => {
                render_mysql_aggregate_window_call(call, over_sql.as_deref())?
            }
            _ => unreachable!("only window calls have a named use"),
        }
    } else {
        render_mysql_expression(expression)?
    };
    match name {
        None => Ok(sql),
        Some(name) => Ok(format!(
            "{sql} AS {}",
            quote_identifier(name, MYSQL_ALIAS_MAX_CHARACTERS, "select-list alias")?
        )),
    }
}

/// py: `sql/mysql_relations.py:912`
pub fn _render_named_over(expression: &ExpressionIR) -> SqlResultOf<String> {
    let Some(named) = named_use_of(expression) else {
        return Err(mysql_error("native named OVER requires named use evidence"));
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
    let components = render_mysql_window_components(&local.partition_by, &local.order_by, frame)?;
    let reference = quote(&named.reference_spelling, "named window identifier")?;
    if components.is_empty() {
        return Ok(if named.occurrence.kind == WindowUseKindIR::NamedExtended {
            format!("({reference})")
        } else {
            reference
        });
    }
    Ok(format!("({reference} {})", components.join(" ")))
}

/// py: `sql/mysql_relations.py:942`
pub fn _render_named_declaration(declaration: &NamedWindowDeclarationIR) -> SqlResultOf<String> {
    let components = render_mysql_window_components(
        &declaration.local_spec.partition_by,
        &declaration.local_spec.order_by,
        declaration.local_spec.frame.as_ref(),
    )?;
    let mut parts = Vec::new();
    if let Some(base) = &declaration.base {
        parts.push(quote(&base.spelling, "named window identifier")?);
    }
    parts.extend(components);
    let name = quote(&declaration.name, "named window identifier")?;
    Ok(format!("{name} AS ({})", parts.join(" ")))
}

// py: `sql/mysql_relations.py:967`-`1116` `_validate_grouped_relation`,
// `_validate_grouped_order_by`, `_validate_window_clause_boundaries`, `_group_key_fields`,
// `_render_group_key`, `_render_limit` and `_render_order_item` are the PostgreSQL module's
// with the MySQL target: `relations::validate_grouped_relation` and siblings with `MYSQL`.
