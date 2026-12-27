//! What an exporter takes of models: the SQL of a path's condition, of a dimension and of a
//! measure, each read from the VERIFIED PostgreSQL of a hidden query that reads it alone.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Definition, DottedNameExpr, Expr, ModelItem, NameExpr, Span,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project::_project::check::RuleInputs;
use pietto_project_base::_project::project_verification_scope::{entry, item};
use pietto_project_core::_project::project_once::model_reads;
use pietto_semantic::semantic::aggregates::expressions_below;
use pietto_semantic::semantic::data_rules::{value_query, values_query};
use pietto_semantic::semantic::inline_functions::_rebuild;
use pietto_semantic::semantic::measure_quotients::none_over_zero;
use pyvalue::PyStr;
use pyvalue::json::Value;

use super::project_export::{ModelLineage, model, model_lineage};
use super::project_sql_emission::EmissionOutcome;
use super::project_sql_emission_cli::{
    _EmissionContext, _emit_owner_at, EMIT_OWNER_FRAMES, module_path, with_scripts,
};
use super::project_sql_emission_rendering::RenderingEvent;
use crate::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;

/// What a hidden query over the relation `relation` of `module` reads, at `span`.
pub(super) struct ModelRead {
    pub(super) lineage: bool,
    pub(super) module: PyStr,
    pub(super) relation: String,
    pub(super) span: Span,
    pub(super) of: ReadOf,
}

pub(super) enum ReadOf {
    /// The dimension or measure of this name.
    Member(String),
    /// A calculation over measures of different models, and each measure by its path and name.
    Calculation(String, Vec<Vec<String>>),
    /// The path of this name, by this field of its target; whether it reaches several rows.
    Path(String, String, bool),
}

/// A part of an expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Piece {
    /// SQL that reads no column.
    Text(String),
    /// A column of the relation that the paths `chain` lead to: its physical name, or, of a table
    /// or query, the name `c` with its place among the outputs or their label.
    Column { chain: Vec<String>, name: String },
    /// A CASE that can supply the filter of a typed aggregate.
    Filter {
        otherwise: &'static str,
        condition: Vec<Piece>,
        value: Vec<Piece>,
    },
    /// `function(argument)`; the argument of `COUNT(*)` is empty.
    Aggregate {
        function: &'static str,
        distinct: bool,
        argument: Vec<Piece>,
    },
}

/// One path that a query follows.
#[derive(Clone)]
pub(super) struct Step {
    /// The paths that lead to its relation.
    pub(super) chain: Vec<String>,
    /// The table of the database, quoted; `None` for a table or query of the project.
    pub(super) table: Option<String>,
    pub(super) condition: Vec<Piece>,
}

/// One hidden query's value: its expression, its representation, and each path that it follows, the
/// last first.
pub(super) struct ModelSql {
    pub(super) value: Vec<Piece>,
    pub(super) representation: Value,
    pub(super) lineage: Option<ModelLineage>,
    pub(super) steps: Vec<Step>,
}

/// The SQL of each of `reads`, or why it has none. A query that the check refuses stops the others
/// of its analysis, so a refused half is analysed again in halves.
pub(super) fn read_models(
    context: &_EmissionContext,
    reads: &[ModelRead],
) -> Vec<Result<ModelSql, String>> {
    let mut found: Vec<Result<ModelSql, String>> =
        reads.iter().map(|_| Err(NOT_READ.to_owned())).collect();
    let Some(rules) = &context.rules else {
        return found;
    };
    if reads.is_empty() {
        return found;
    }
    let mut pending: Vec<Vec<usize>> = vec![(0..reads.len()).collect()];
    while let Some(places) = pending.pop() {
        match analysed(context, rules, reads, &places) {
            Ok(with) => {
                for place in places {
                    if let (Some(read), Some(slot)) = (reads.get(place), found.get_mut(place)) {
                        *slot = emitted(&with, read, place);
                    }
                }
            }
            Err(_) if places.len() > 1 => {
                let (first, second) = places.split_at(places.len() / 2);
                pending.extend([second.to_vec(), first.to_vec()]);
            }
            Err(failed) => {
                for place in places {
                    if let Some(slot) = found.get_mut(place) {
                        *slot = Err(reason(&failed));
                    }
                }
            }
        }
    }
    found
}

/// The reason of a value that no single SELECT computes, or none over aggregates of known functions.
pub(super) const NOT_READ: &str = "Pietto has no single SQL expression for it";

/// No program has a name with a space.
fn query_name(place: usize) -> String {
    format!("export {place}")
}

fn analysed(
    context: &_EmissionContext,
    rules: &RuleInputs,
    reads: &[ModelRead],
    places: &[usize],
) -> Result<_EmissionContext, Arc<EmissionOutcome>> {
    let mut ast = (*context.ast).clone();
    let mut scripts = IndexMap::new();
    for &place in places {
        let Some(read) = reads.get(place) else {
            continue;
        };
        let Some(script) =
            (scripts.get(&read.module).copied()).or_else(|| rules.parsed(&read.module))
        else {
            continue;
        };
        let mut script = ast.get(script).clone();
        let relation = &read.relation;
        let name = |parts: Vec<String>| DottedNameExpr {
            span: read.span.clone(),
            parts,
        };
        let value = match &read.of {
            ReadOf::Calculation(member, parts) => {
                let Some(expression) = normalized(context, read, member) else {
                    continue;
                };
                let Some(queries) = calculation(&mut ast, read, expression, parts, place) else {
                    continue;
                };
                script.definitions.extend(queries);
                scripts.insert(read.module.clone(), ast.push(script));
                continue;
            }
            ReadOf::Member(member) => {
                Expr::DottedNameExpr(ast.push(name(vec![relation.clone(), member.clone()])))
            }
            ReadOf::Path(path, field, false) => Expr::DottedNameExpr(ast.push(name(vec![
                relation.clone(),
                path.clone(),
                field.clone(),
            ]))),
            // Of a path to many rows only an aggregate reads a field.
            ReadOf::Path(path, field, true) => {
                let field = ast.push(name(vec![relation.clone(), path.clone(), field.clone()]));
                let count = ast.push(NameExpr {
                    span: read.span.clone(),
                    name: "count".to_owned(),
                });
                Expr::CallExpr(ast.push(CallExpr {
                    span: read.span.clone(),
                    callee: count.into(),
                    arguments: vec![Expr::DottedNameExpr(field)],
                    aggregate_order_by: Vec::new(),
                    by: None,
                }))
            }
        };
        let query = value_query(&mut ast, query_name(place), relation, value, &read.span);
        script.definitions.push(query);
        scripts.insert(read.module.clone(), ast.push(script));
    }
    with_scripts(context, rules, ast, &scripts)
}

/// A divisor may be inside a def, so use the query reader's expression with each def and
/// constant expanded before applying the zero-divisor rule.
fn normalized(context: &_EmissionContext, read: &ModelRead, member: &str) -> Option<Expr> {
    let ast = &context.ast;
    let module = context
        .parsed
        .parsed_inputs
        .iter()
        .find(|input| input.path == read.module)?;
    let (id, _) = module
        .models
        .iter()
        .find(|(id, _)| ast.get(*id).name == read.relation)?;
    ast.get(*id).items.iter().find_map(|item| match *item {
        ModelItem::ModelMemberDef(id) if ast.get(id).name == member => Some(ast.get(id).expression),
        _ => None,
    })
}

/// Project the measures first, then read them by name. Their aggregate plan may contain
/// several branches; only the verified expression above the merge belongs in the calculation.
fn calculation(
    ast: &mut Ast,
    read: &ModelRead,
    expression: Expr,
    parts: &[Vec<String>],
    place: usize,
) -> Option<[Definition; 2]> {
    let query = query_name(place);
    let input = format!("{query} parts");
    let occurrence = Cell::new(0);
    let span = || {
        occurrence.set(occurrence.get() + 1);
        Span {
            occurrence: occurrence.get(),
            ..read.span.clone()
        }
    };
    let mut names = HashMap::new();
    for (at, member) in parts.iter().enumerate() {
        let path = [std::slice::from_ref(&read.relation), member].concat();
        names.insert(path, at);
        names.insert(member.clone(), at);
    }
    let mut reads = HashMap::new();
    let mut sites = HashMap::new();
    for value in expressions_below(ast, expression) {
        let words = match value {
            Expr::NameExpr(id) => std::slice::from_ref(&ast.get(id).name),
            Expr::DottedNameExpr(id) => ast.get(id).parts.as_slice(),
            _ => continue,
        };
        if let Some(&at) = names.get(words) {
            reads.insert(value.raw(), at);
            sites
                .entry(at)
                .or_insert(ast.node(value.raw()).span()?.clone());
        }
    }
    // Lineage finds the keys of a measure by line and column. Project each
    // operand at its own read, so a local measure never inherits a path's keys.
    let mut items = Vec::new();
    for (at, member) in parts.iter().enumerate() {
        let value = ast.push(DottedNameExpr {
            span: sites.remove(&at)?,
            parts: [std::slice::from_ref(&read.relation), member].concat(),
        });
        items.push((format!("c{at}"), Expr::DottedNameExpr(value)));
    }
    let value = _rebuild(
        ast,
        expression.raw(),
        &mut |ast, before, after| match reads.get(&before) {
            None => after,
            Some(at) => ast
                .push(DottedNameExpr {
                    span: span(),
                    parts: vec![input.clone(), format!("c{at}")],
                })
                .raw(),
        },
        None,
    );
    let computed = |ast: &Ast, value| {
        expressions_below(ast, value).any(|node| {
            matches!(node, Expr::DottedNameExpr(id) if ast.get(id).parts.first() == Some(&input))
        })
    };
    let value = none_over_zero(ast, Expr::of(ast, value)?, &computed, &span);
    Some([
        values_query(ast, input.clone(), &read.relation, items, &span()),
        value_query(ast, query, &input, value, &span()),
    ])
}

fn emitted(context: &_EmissionContext, read: &ModelRead, place: usize) -> Result<ModelSql, String> {
    let name = query_name(place);
    let owner = (context.owners.iter())
        .find(|owner| {
            owner.identity.declared_name == name
                && *module_path(&context.modules, owner) == read.module
        })
        .ok_or(NOT_READ)?;
    entry(|| {
        item(|| {
            let outcome = _emit_owner_at(
                EMIT_OWNER_FRAMES - 1,
                context,
                owner,
                "postgres",
                ProjectSQLLiteralPolicy::PreserveLiterals,
                "off",
                false,
            );
            let Outcome::EmissionOutcome(emission) = &outcome else {
                return Err(NOT_READ.to_owned());
            };
            if emission.status != "VERIFIED" {
                return Err(reason(emission));
            }
            let completion = &context.completed.effective_outputs.base;
            let reads = model_reads(completion, owner);
            let paths: Vec<Vec<String>> = (reads.queries.iter())
                .filter(|query| query.name == name)
                .flat_map(|query| query.paths.iter().map(|path| path.path.clone()))
                .collect();
            let artifact = emission.artifact.as_ref().and_then(|held| held.base());
            let rendered = &artifact.ok_or(NOT_READ)?.rendered;
            let sql = std::str::from_utf8(&rendered.sql).map_err(|_| NOT_READ)?;
            let output = model(emission);
            let lineage = read
                .lineage
                .then(|| {
                    model_lineage(context, owner, &output)
                        .ok_or("its column lineage is unavailable")
                })
                .transpose()?;
            let mut columns = output.columns.into_iter();
            let (Some((_, representation)), None) = (columns.next(), columns.next()) else {
                return Err(NOT_READ.to_owned());
            };
            let (value, steps) = Statement::new(sql, &rendered.events, paths)
                .and_then(|statement| statement.value())
                .ok_or(NOT_READ)?;
            Ok(ModelSql {
                value,
                representation,
                lineage,
                steps,
            })
        })
    })
}

/// The first thing that `outcome` refuses, in its own words.
fn reason(outcome: &EmissionOutcome) -> String {
    let error =
        |severity: pietto_diag::errors::Severity| severity == pietto_diag::errors::Severity::Error;
    let diagnostic = (outcome.diagnostics.iter()).find(|found| error(found.severity));
    if let Some(found) = diagnostic {
        // What follows tells the author of a query what to write.
        let message = found.message.as_str().unwrap_or(NOT_READ);
        let what = message.split_once("; ").map_or(message, |(what, _)| what);
        return format!("{}: {what}", found.code);
    }
    let blocker = outcome.blockers.first();
    blocker.map_or_else(
        || NOT_READ.to_owned(),
        |found| format!("{} {}", found.code, found.detail),
    )
}

/// The tokens of a statement of SELECTs, each over one input or one JOIN.
struct Statement<'a> {
    sql: &'a str,
    tokens: &'a [Arc<RenderingEvent>],
    /// The tokens of each CTE's SELECT.
    named: HashMap<String, Range<usize>>,
    last: Range<usize>,
    /// The chain of each LEFT JOIN, in order.
    paths: Vec<Vec<String>>,
}

struct Select {
    items: Vec<(String, Range<usize>)>,
    inputs: Vec<Input>,
    /// The condition of its JOIN.
    on: Option<Range<usize>>,
}

struct Input {
    alias: String,
    /// The CTE that it reads; `None` for a table of the database.
    named: Option<String>,
    /// The SQL of what it reads.
    table: String,
    /// Another relation of the project, whose SELECT is not the query's own.
    other: bool,
}

impl<'a> Statement<'a> {
    fn new(
        sql: &'a str,
        tokens: &'a [Arc<RenderingEvent>],
        paths: Vec<Vec<String>>,
    ) -> Option<Self> {
        let mut statement = Self {
            sql,
            tokens,
            named: HashMap::new(),
            last: 0..tokens.len(),
            paths,
        };
        let mut open: Option<(String, usize)> = None;
        for (at, token) in tokens.iter().enumerate() {
            match token.role.as_str() {
                "cte_name" => open = Some((statement.identifier(at)?, 0)),
                "cte_body_open" => open.as_mut()?.1 = at + 1,
                "cte_body_close" => {
                    let (name, start) = open.take()?;
                    statement.named.insert(name, start..at);
                }
                "with_body" => statement.last = at + 1..tokens.len(),
                _ => {}
            }
        }
        Some(statement)
    }

    fn text(&self, at: usize) -> Option<&'a str> {
        let token = self.tokens.get(at)?;
        (self.sql).get(usize::try_from(token.start).ok()?..usize::try_from(token.end).ok()?)
    }

    fn role(&self, at: usize) -> &str {
        self.tokens.get(at).map_or("", |token| &token.role)
    }

    fn identifier(&self, at: usize) -> Option<String> {
        let quoted = (self.tokens.get(at)).filter(|token| token.kind == "identifier");
        quoted?;
        let inner = self.text(at)?.strip_prefix('"')?.strip_suffix('"')?;
        Some(inner.replace("\"\"", "\""))
    }

    /// The SELECT in `range`, `None` where it has any clause but FROM and one JOIN.
    fn select(&self, range: Range<usize>) -> Option<Select> {
        let mut at = range.start;
        if self.role(at) != "select" || self.text(at)? != "SELECT " {
            return None;
        }
        let mut select = Select {
            items: Vec::new(),
            inputs: Vec::new(),
            on: None,
        };
        loop {
            let start = at + 1;
            at = (start..range.end).find(|&at| matches!(self.role(at), "label" | "select"))?;
            if self.role(at) != "label" || self.role(at - 1) != "alias" {
                return None;
            }
            select.items.push((self.identifier(at)?, start..at - 1));
            at += 1;
            if self.role(at) != "separator" {
                break;
            }
        }
        if self.text(at)? != " FROM " {
            return None;
        }
        at = self.input(at + 1, &mut select)?;
        if at < range.end && self.role(at) == "join_kind" {
            if !matches!(self.text(at)?, " LEFT JOIN " | " INNER JOIN ") {
                return None;
            }
            at = self.input(at + 1, &mut select)?;
            if self.role(at) != "join_on" {
                return None;
            }
            select.on = Some(at + 1..range.end);
            at = range.end;
        }
        (at == range.end).then_some(select)
    }

    /// Reads one input of a FROM, and gives the place behind it.
    fn input(&self, at: usize, select: &mut Select) -> Option<usize> {
        let first = self.identifier(at)?;
        let (named, scope) = match self.role(at) {
            "namespace" | "join_namespace" => (None, at + 4),
            "cte_reference" | "stage_reference" | "join_reference" => (Some(first), at + 2),
            _ => return None,
        };
        if self.text(scope - 1)? != " AS " {
            return None;
        }
        // Another relation ends in a SELECT without a JOIN, which a JOIN of the query's own reads.
        let other = match (&named, self.role(at)) {
            (Some(_), "cte_reference") => true,
            (Some(name), "join_reference") => {
                let range = self.named.get(name)?.clone();
                !range.clone().any(|at| self.role(at) == "join_on")
                    || self.select(range).is_none_or(|select| select.on.is_none())
            }
            _ => false,
        };
        select.inputs.push(Input {
            alias: self.identifier(scope)?,
            table: (at..scope - 1)
                .map(|at| self.text(at))
                .collect::<Option<_>>()?,
            named,
            other,
        });
        Some(scope + 1)
    }

    /// How many JOINs stand at and below `select`, each the left input of the next.
    fn joins(&self, select: &Select) -> Option<usize> {
        let below = match select.inputs.first() {
            Some(Input {
                named: Some(name),
                other: false,
                ..
            }) => self.joins(&self.select(self.named.get(name)?.clone())?)?,
            _ => 0,
        };
        Some(below + usize::from(select.on.is_some()))
    }

    /// The one output of the statement, and each path.
    fn value(&self) -> Option<(Vec<Piece>, Vec<Step>)> {
        let last = self.select(self.last.clone())?;
        let [(_, item)] = last.items.as_slice() else {
            return None;
        };
        let value = self.pieces(&last, item.clone())?;
        let mut steps = Vec::new();
        let mut below = Some(last);
        while let Some(select) = below.take() {
            if let Some(on) = select.on.clone() {
                let chain = self.paths.get(self.joins(&select)?.checked_sub(1)?)?;
                let target = select.inputs.get(1)?;
                steps.push(Step {
                    chain: chain.clone(),
                    table: target.named.is_none().then(|| target.table.clone()),
                    condition: self.pieces(&select, on)?,
                });
            }
            below = match select.inputs.first() {
                Some(Input {
                    named: Some(name),
                    other: false,
                    ..
                }) => Some(self.select(self.named.get(name)?.clone())?),
                _ => None,
            };
        }
        (steps.len() == self.paths.len()).then_some((value, steps))
    }

    // Split a complete CASE only. Other occurrences, including nested
    // conditions, retain their alternative value.
    fn filter(&self, select: &Select, range: Range<usize>) -> Option<Piece> {
        let start = range.start;
        let last = range.end.checked_sub(1)?;
        let (then, end, otherwise) = match (self.role(start), self.role(last)) {
            ("aggregate_filter_open", "aggregate_filter_close") => {
                let then = (start + 1..last).find(|&i| self.role(i) == "aggregate_filter_then")?;
                if self.role(then + 1) == "aggregate_filter_else" {
                    return None;
                }
                (then, last, "NULL")
            }
            ("conditional_open", "conditional_close") => {
                let mut end = None;
                let mut depth = 0u32;
                let mut then = None;
                for i in start + 1..last {
                    match self.role(i) {
                        "conditional_open" => depth += 1,
                        "conditional_close" => depth = depth.checked_sub(1)?,
                        "conditional_then" if depth == 0 => then = Some(i),
                        "conditional_else" if depth == 0 => end = Some(i),
                        _ => {}
                    }
                }
                let end = end?;
                let other = (end + 1..last)
                    .map(|i| self.text(i))
                    .collect::<Option<String>>()?;
                let other = ["NULL", "CAST(0 AS pg_catalog.int8)"]
                    .into_iter()
                    .find(|&v| v == other)?;
                (then?, end, other)
            }
            _ => return None,
        };
        Some(Piece::Filter {
            otherwise,
            condition: self.pieces(select, start + 1..then)?,
            value: self.pieces(select, then + 1..end)?,
        })
    }

    /// The tokens of `range` in `select`, each column as what it stands for.
    fn pieces(&self, select: &Select, range: Range<usize>) -> Option<Vec<Piece>> {
        if let Some(filter) = self.filter(select, range.clone()) {
            return Some(vec![filter]);
        }
        let mut pieces = Vec::new();
        let mut at = range.start;
        while at < range.end {
            let token = self.tokens.get(at)?;
            if token.kind == "identifier" {
                if self.text(at + 1)? != "." || at + 2 >= range.end {
                    return None;
                }
                let (alias, name) = (self.identifier(at)?, self.identifier(at + 2)?);
                let read = self.column(select, &alias, &name)?;
                // More than a column or a call is an expression.
                let whole = matches!(
                    read.as_slice(),
                    [Piece::Column { .. } | Piece::Aggregate { .. } | Piece::Filter { .. }]
                );
                if !whole {
                    push_text(&mut pieces, "(");
                }
                read.into_iter().for_each(|piece| push(&mut pieces, piece));
                if !whole {
                    push_text(&mut pieces, ")");
                }
                at += 3;
            } else if token.role == "aggregate_open" {
                let close = (at + 1..range.end).find(|&at| self.role(at) == "aggregate_close")?;
                let function = ["SUM", "COUNT", "MIN", "MAX", "AVG"]
                    .into_iter()
                    .find(|name| self.text(at) == Some(&format!("{name}(")))?;
                let distinct = self.role(at + 1) == "aggregate_distinct";
                let mut argument = match self.role(at + 1) {
                    "aggregate_row_count" => Vec::new(),
                    _ => self.pieces(select, at + 1 + usize::from(distinct)..close)?,
                };
                // SUM with an explicit zero guard is unchanged if rows
                // contributing zero are absent. AVG still needs those rows.
                if function == "SUM"
                    && !distinct
                    && self.role(at.checked_sub(1)?) == "aggregate_zero_open"
                    && let [Piece::Filter { otherwise, .. }] = argument.as_mut_slice()
                {
                    *otherwise = "NULL";
                }
                let plain = |piece: &Piece| !matches!(piece, Piece::Aggregate { .. });
                if !argument.iter().all(plain)
                    || (at..close).any(|at| self.role(at) == "aggregate_order")
                {
                    return None;
                }
                pieces.push(Piece::Aggregate {
                    function,
                    distinct,
                    argument,
                });
                at = close + 1;
            } else if token.role == "select" {
                return None;
            } else {
                push_text(&mut pieces, self.text(at)?);
                at += 1;
            }
        }
        Some(pieces)
    }

    fn column(&self, select: &Select, alias: &str, name: &str) -> Option<Vec<Piece>> {
        let place = (select.inputs.iter()).position(|input| input.alias == alias)?;
        let input = select.inputs.get(place)?;
        if let (Some(named), false) = (&input.named, input.other) {
            let below = self.select(self.named.get(named)?.clone())?;
            let (_, item) = below.items.iter().find(|(label, _)| label == name)?;
            return self.pieces(&below, item.clone());
        }
        let chain = match place {
            0 => Vec::new(),
            _ => (self.paths.get(self.joins(select)?.checked_sub(1)?)?).clone(),
        };
        Some(vec![Piece::Column {
            chain,
            name: name.to_owned(),
        }])
    }
}

fn push_text(pieces: &mut Vec<Piece>, text: &str) {
    if let Some(Piece::Text(before)) = pieces.last_mut() {
        before.push_str(text);
    } else {
        pieces.push(Piece::Text(text.to_owned()));
    }
}

fn push(pieces: &mut Vec<Piece>, piece: Piece) {
    match piece {
        Piece::Text(text) => push_text(pieces, &text),
        piece => pieces.push(piece),
    }
}
