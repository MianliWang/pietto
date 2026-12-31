//! What a statement leaves out: a column of a stage or a JOIN that no later stage, JOIN, test, key,
//! order or output reads. The query keeps every unit complete, and the statement writes the units of
//! `written_units`: what the query would be without those columns and the relations that only they
//! read. A relation whose rows are
//! compared or counted whole (DISTINCT, a set operation, VALUES) keeps all of its columns, and a
//! column that binds a parameter stays, so that the statement binds what the query binds.
#![allow(clippy::mutable_key_type)] // units hash by identity (their address), not by interior state

use super::project_sql_emission_aggregation::{
    AggregateStage, AggregateValueColumn, ORDERED_VALUE_FUNCTIONS, QUANTILE_FUNCTIONS,
    SPREAD_FUNCTIONS, StageKey, SumOperands,
};
use super::project_sql_emission_ast::{
    Lost, Producer, RowBody, RowColumn, RowJoinUse, RowNamedUse, RowPredicate, RowStageUse,
    RowValueColumn, SQLCTE, SQLNamedUse, SQLSelect, SQLSymbol, Scan, Unit, ValueRoot, inline_body,
    inline_values, row_value_roots, value_parameters,
};
use super::project_sql_emission_contract::BoundSource;
use super::project_sql_emission_durations as durations;
use super::project_sql_emission_guards::postgres_guards;
use super::project_sql_emission_inputs::{input_alias, input_apart, key_named_as_output};
use super::project_sql_emission_joins::{JoinBody, JoinInput, JoinOutput};
use super::project_sql_emission_nested::{CollectColumn, CollectLateral, CollectOrdinal};
use super::project_sql_emission_orphans::{lacks, narrowed_joins};
use super::project_sql_emission_pushed::extended;
use super::project_sql_emission_rendering::{
    null_extensions, nullable_units, reads_only, searched_units,
};
use super::project_sql_emission_results::{RowResultBody, RowResultUse};
use super::project_sql_emission_rows::{
    self as rows, PlanRef, RowValue, SQLBlockRead, SQLBlockTarget, SQLListOperation, SQLOperation,
    StageColumn, field_realization,
};
use super::project_sql_emission_sets::{SetBody, SetOperandBody};
use super::project_sql_emission_windows::{
    WindowColumn, WindowDefinition, WindowSpecification, WindowStage, checked_outside,
    reads_parameter,
};
use crate::py::{BoolOrStr, ResultColumnOrResultGroupColumn as R, StageColumnOrNestedRead};
use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind, SetOperationKind};
use pietto_plan::_project::project_sql_emission_parameters::{ValueNode, value_nodes};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// `units` without the columns that nothing reads, and without the relations that only these read.
/// `marks` gives the port of a value that a JOIN reads from a missing row the column that tells
/// such a row (MySQL's `IF`), and `cut` the names of the relations that the finished statement of some
/// units keeps apart from the tests of their readers.
pub(super) fn written_units(
    ast: &Ast,
    family: &str,
    units: &[Unit],
    marks: &HashMap<PlanRef, Arc<StageColumn>>,
    cut: impl Fn(&[Unit]) -> HashSet<String>,
) -> Vec<Unit> {
    let mysql = family == "mysql";
    let name = |unit: &Unit| unit.symbol().map(|symbol| symbol.name.clone());
    let walk = walk(ast, family, units, marks);
    let mut written = without(units, walk.kept.clone());
    // Those that MySQL would merge for want of a column, where it then searches their tables.
    let lost = |unit| {
        let name = name(unit)?;
        let twice = walk.named.get(&name).is_some_and(|times| *times > 1);
        let found = lost(unit, walk.kept.get(unit)?, twice)?;
        Some((name, found))
    };
    let lost: HashMap<_, _> = (units.iter().filter(|_| mysql).filter_map(lost)).collect();
    while !lost.is_empty() {
        let mut merged = searched_units(ast, &written);
        merged.retain(|unit| name(unit).is_some_and(|name| lost.contains_key(&name)));
        // Of stages that read one another alone, the last apart is enough.
        let below = |unit| std::iter::successors(read_unit(unit), read_unit);
        let below: HashSet<_> = merged.iter().flat_map(below).collect();
        merged.retain(|unit| !below.contains(unit));
        if merged.is_empty() {
            break;
        }
        let apart = |unit: Unit| Some((unit.clone(), *lost.get(&name(&unit)?)?));
        let mut stored = Written {
            stored: merged.into_iter().filter_map(apart).collect(),
            ..Written::default()
        };
        written = written.iter().map(|unit| stored.unit(unit)).collect();
    }
    let names = named_units(units);
    let exposed: HashSet<_> = (walk.exposed().iter())
        .filter_map(|unit| names.get(unit).cloned())
        .collect();
    let twice = mysql && walk.named.values().any(|times| *times > 1);
    if exposed.is_empty() && !twice || written == units {
        return written;
    }
    // A relation is stored or kept apart for what reads it, too, each here with what ends its SELECT.
    let apart = |units: &[Unit]| -> HashMap<String, Lost> {
        if !mysql {
            // PostgreSQL stores a CTE that is read twice.
            let named = Reads::whole(Some(ast), family, marks, units).named;
            let twice = named.into_iter().filter(|(_, times)| *times > 1);
            return twice.map(|(name, _)| (name, Lost::Value)).collect();
        }
        let (nullable, none) = (nullable_units(units), HashSet::new());
        let (_, stored, apart) = null_extensions(ast, units, &nullable, &none, &none, &none, &none);
        let names = named_units(units);
        let limited = stored.iter().map(|unit| (unit, Lost::Value));
        (apart.keys().map(|unit| (unit, Lost::Window)).chain(limited))
            .filter_map(|(unit, end)| Some((names.get(unit)?.clone(), end)))
            .collect()
    };
    let (before, mut after) = (apart(units), apart(&written));
    let gone = |name: &String, after: &HashMap<String, Lost>| {
        (before.get(name).copied()).filter(|_| exposed.contains(name) && !after.contains_key(name))
    };
    // One of MySQL's that a column kept apart which nothing reads ends as with it.
    let stored: HashMap<_, _> = (named_units(&written).into_iter())
        .filter(|(unit, _)| mysql && matches!(unit, Unit::Row(_)))
        .filter_map(|(unit, name)| Some((unit, gone(&name, &after)?)))
        .collect();
    if !stored.is_empty() {
        let mut stored = Written {
            stored,
            ..Written::default()
        };
        written = written.iter().map(|unit| stored.unit(unit)).collect();
        after = apart(&written);
    }
    let merges = before.keys().any(|name| gone(name, &after).is_some())
        || !exposed.is_empty() && {
            let cuts = &cut(units) & &exposed;
            !cuts.is_empty() && !cuts.is_subset(&cut(&written))
        };
    // MySQL merges a stage that lost its window or its LIMIT into each of its readers, which then
    // read for themselves what it reads, and stores one that lost only the `sum` window of an Int.
    let repeats = |units: &[Unit], limited: &HashMap<String, Lost>| {
        let mut reads = Reads::new(Some(ast), family, marks);
        reads.every = true;
        reads.limited = limited.keys().cloned().collect();
        reads.units(units);
        reads.repeats_read()
    };
    let repeats = mysql && repeats(&written, &after);
    if merges || repeats {
        units.to_vec()
    } else {
        written
    }
}

/// `units` with their names, and the LATERAL body of a JOIN with one by that of the JOIN.
fn named_units(units: &[Unit]) -> HashMap<Unit, String> {
    let named = |unit: &Unit| {
        let name = unit.symbol()?.name.clone();
        let body = match unit {
            Unit::Join(join) => match &join.inputs.1.producer {
                Producer::Unit(body) if inline_body(body) => Some(body.clone()),
                _ => None,
            },
            _ => None,
        };
        let body = body.map(|body| (body, format!("{name} let")));
        Some(body.into_iter().chain([(unit.clone(), name)]))
    };
    units.iter().filter_map(named).flatten().collect()
}

/// The stage or relation that a stage reads.
fn read_unit(unit: &Unit) -> Option<Unit> {
    match unit {
        Unit::Row(body) => match scanned(&body.scan) {
            Producer::Unit(unit) => Some(unit),
            _ => None,
        },
        _ => None,
    }
}

/// What keeps MySQL from merging this stage, which is read `twice` or once, where the statement keeps
/// nothing of it: `kept`.
fn lost(unit: &Unit, kept: &[bool], twice: bool) -> Option<Lost> {
    let Unit::Row(body) = unit else { return None };
    // MySQL merges a stage with a subquery that reads no column of it, but for one that is read
    // twice, whose reads end in a LIMIT.
    let apart = |column: &RowColumn| match column {
        RowColumn::Value(c) => twice || !reads_only(&c.symbol, std::iter::once(&c.value)),
        _ => true,
    };
    let columns = body.columns.iter().zip(kept);
    let mut columns = columns
        .filter(|(column, _)| separates("mysql", column) && apart(column))
        .peekable();
    let found = body
        .window
        .as_ref()
        .map_or(Lost::Subquery, |_| Lost::Window);
    let merges = body.aggregation.is_none() && columns.peek().is_some();
    (merges && columns.all(|(_, kept)| !kept)).then_some(found)
}

/// Write each outer JOIN of a guarded PostgreSQL statement as the JOIN its later conditions leave.
pub(super) fn without_orphans(ast: &Ast, units: &[Unit]) -> Vec<Unit> {
    let outer =
        |unit: &Unit| matches!(unit, Unit::Join(join) if lacks(join.kind()).contains(&true));
    if !units.iter().any(outer) || postgres_guards(ast, units).is_empty() {
        return units.to_vec();
    }
    let mut written = Written {
        narrowed: narrowed_joins(ast, units, &unit_readers(units)),
        ..Written::default()
    };
    units.iter().map(|unit| written.unit(unit)).collect()
}

/// The readers of each unit of a PostgreSQL statement, once for each input or subquery.
pub(super) fn unit_readers(units: &[Unit]) -> HashMap<Unit, Vec<Unit>> {
    Reads::whole(None, "postgres", &HashMap::new(), units).readers
}

/// Which columns of each unit stay, those of the relations that a unit writes in its own SQL too.
/// A unit that nothing reads any more is not there.
pub fn kept_columns(
    ast: &Ast,
    family: &str,
    units: &[Unit],
    marks: &HashMap<PlanRef, Arc<StageColumn>>,
) -> HashMap<Unit, Vec<bool>> {
    walk(ast, family, units, marks).kept
}

/// The units and the tables that `units` read, those of the relations that a unit writes in its own
/// SQL too.
pub fn relations(units: &[Unit]) -> (HashSet<Unit>, Vec<Arc<BoundSource>>) {
    let marks = HashMap::new();
    let reads = Reads::whole(None, "", &marks, units);
    (reads.kept.into_keys().collect(), reads.tables)
}

/// The Decimal operations of a PostgreSQL statement whose type nothing shows: `+`, `-` and `*`, a
/// quotient, a rounding and a branch that fit their type, where what reads them, through any
/// columns, takes the value alone. The server computes each exactly, so its CAST changes nothing.
/// Above a `limit` it computes the outputs that cost more than some bound last, for the rows that
/// stay. Those of a statement with one keep every CAST, or a value that a dropped row cannot have
/// could fail it.
pub(super) fn untyped_operations(
    ast: &Ast,
    family: &str,
    units: &[Unit],
) -> HashSet<Arc<SQLOperation>> {
    if family != "postgres" {
        return HashSet::new();
    }
    let marks = HashMap::new();
    let mut reads = Reads::new(Some(ast), family, &marks);
    reads.every = true;
    reads.capped =
        (units.iter()).any(|unit| matches!(unit, Unit::Result(body) if body.limit.is_some()));
    reads.units(units);
    let operations = reads.operations;
    (operations.into_iter())
        .filter_map(|(operation, shown)| (!shown).then_some(operation))
        .collect()
}

/// Whether the SQL of a value of the type `tag` shows the type of what it reads: not one that is
/// `converted` or computed, and one that hands a value on as its reader does.
fn shows(tag: Option<&str>, converted: bool, shown: bool) -> bool {
    match tag {
        Some("Decimal") => shown && !converted,
        Some("Bool" | "Int" | "Float") => false,
        _ => true,
    }
}

/// The walk over `units` that keeps apart what has to stay apart: a server merges a stage without
/// its window, and MySQL one without a subquery among its columns, into what reads it, and MySQL a
/// GROUP BY without a quantile into what it reads. A later test
/// or key could then compute a value that fails for a row that an earlier JOIN or test drops, in a
/// statement that did not fail with that column. Such a stage keeps the column.
fn walk<'a>(
    ast: &'a Ast,
    family: &'a str,
    units: &[Unit],
    marks: &'a HashMap<PlanRef, Arc<StageColumn>>,
) -> Reads<'a> {
    let mut bound = HashSet::new();
    if units.iter().any(|unit| parameters(&unit)) {
        let whole = Reads::whole(Some(ast), family, marks, units);
        bound = whole.above(units.iter().filter(parameters), |_| true);
    }
    let (mut held, mut fallible) = (HashSet::new(), HashSet::new());
    loop {
        let mut reads = Reads::new(Some(ast), family, marks);
        reads.held.clone_from(&held);
        reads.fallible.clone_from(&fallible);
        reads.bound.clone_from(&bound);
        reads.units(units);
        let before = (held.len(), fallible.len());
        held.extend(reads.opened.intersection(&reads.exposed()).cloned());
        if !reads.runs.is_empty() {
            fallible.extend(reads.above(reads.failed.iter(), |_| true));
        }
        if (held.len(), fallible.len()) == before {
            return reads;
        }
    }
}

/// Whether a unit binds a parameter by itself.
fn parameters(unit: &&Unit) -> bool {
    (row_value_roots(std::slice::from_ref(*unit)).iter()).any(|root| match root {
        ValueRoot::Value(value) | ValueRoot::Again(value) => !value_parameters(value).is_empty(),
        ValueRoot::Window(argument) => argument.parameter.is_some(),
    })
}

/// Whether a server merges no stage with this column into what reads it.
fn separates(family: &str, column: &RowColumn) -> bool {
    match column {
        RowColumn::Window(_) => true,
        RowColumn::Value(c) => {
            family == "mysql" && rows::value_nodes(&c.value).iter().any(rows::mysql_subquery)
        }
        // MySQL reads these from a derived table that ranks the rows.
        RowColumn::AggregateValue(c) => {
            family == "mysql"
                && [QUANTILE_FUNCTIONS, ORDERED_VALUE_FUNCTIONS]
                    .iter()
                    .any(|functions| functions.contains(&c.function.as_str()))
        }
        _ => false,
    }
}

/// The columns by which each window among `columns` partitions, None without a window.
pub(super) fn partitions<'a>(
    columns: &mut dyn Iterator<Item = &'a RowColumn>,
) -> Option<HashSet<&'a str>> {
    let keys = |window: &'a WindowColumn| -> HashSet<&'a str> {
        let chain = std::iter::successors(Some(&window.specification), |specification| {
            specification.parent.as_ref()
        });
        (chain.flat_map(|specification| &specification.partitions))
            .map(|(_, key)| &*key.name)
            .collect()
    };
    let windows = columns.filter_map(|column| match column {
        RowColumn::Window(window) => Some(keys(window)),
        _ => None,
    });
    windows.reduce(|every, keys| &every & &keys)
}

/// Whether the server can fail a statement in this operation for the values of a row.
pub(super) fn fails(ast: &Ast, family: &str, operation: &SQLOperation) -> bool {
    if rows::checks_digits(ast, operation) {
        return true;
    }
    if let Some(fails) = durations::can_fail(ast, family, operation) {
        return fails;
    }
    rows::can_fail(ast, family, operation)
        || super::project_sql_emission_guards::leaves_calendar(ast, operation)
        || operation.original.callee_name() == Some("lpad")
}

/// Whether an aggregate computes a number that can pass the range of its type.
fn can_overflow(function: &str) -> bool {
    matches!(function, "sum" | "filtered_sum" | "avg")
        || QUANTILE_FUNCTIONS.contains(&function)
        || SPREAD_FUNCTIONS.contains(&function)
}

/// `units`, where each SELECT of MySQL that needs a FROM alias of its own has it.
pub fn inputs_apart(ast: &Ast, units: &[Unit]) -> Vec<Unit> {
    let mut written = Written {
        apart: Some((ast, 0)),
        ..Written::default()
    };
    units.iter().map(|unit| written.unit(unit)).collect()
}

/// The units of `kept` with its columns alone.
pub fn without(units: &[Unit], kept: HashMap<Unit, Vec<bool>>) -> Vec<Unit> {
    let read: Vec<&Unit> = (units.iter())
        .filter(|unit| kept.contains_key(unit))
        .collect();
    if read.len() == units.len() && kept.values().flatten().all(|kept| *kept) {
        return units.to_vec();
    }
    let mut written = Written {
        kept,
        ..Written::default()
    };
    (read.into_iter()).map(|unit| written.unit(unit)).collect()
}

/// The SELECT of a chain of projections without the columns of its CTEs that nothing reads.
pub(super) fn written_select(select: &Arc<SQLSelect>) -> Arc<SQLSelect> {
    use crate::py::{SQLColumnOrSQLLiteralColumn as C, SQLScanOrSQLNamedUse as Scanned};
    let symbol = |column: &C| match column {
        C::SQLColumn(c) => c.symbol.name.clone(),
        C::SQLLiteralColumn(c) => c.symbol.name.clone(),
    };
    let constant = |column: &C| matches!(column, C::SQLLiteralColumn(c) if c.value.is_some());
    let mut read: HashMap<*const SQLCTE, HashSet<String>> = HashMap::new();
    let mut kept = Vec::new();
    let reads = |body: &SQLSelect, columns: &mut dyn Iterator<Item = &C>, of: &mut _| {
        let of: &mut HashMap<*const SQLCTE, HashSet<String>> = of;
        if let Scanned::SQLNamedUse(named) = &body.scan {
            (of.entry(Arc::as_ptr(&named.cte)).or_default())
                .extend(columns.filter(|c| !constant(c)).map(symbol));
        }
    };
    reads(select, &mut select.columns.iter(), &mut read);
    for cte in select.ctes.iter().rev() {
        let names = read.remove(&Arc::as_ptr(cte)).unwrap_or_default();
        let mut keep: Vec<bool> = (cte.columns.iter().zip(&cte.body.columns))
            .map(|(name, column)| {
                // A constant that binds a parameter stays.
                let bound = matches!(column, C::SQLLiteralColumn(c)
                    if c.value.iter().flat_map(value_nodes).any(|node| matches!(node, ValueNode::SQLParameter(_))));
                bound || names.contains(&name.name)
            })
            .collect();
        if !keep.contains(&true) {
            let present = |column: &C| {
                matches!(column, C::SQLColumn(c)
                    if field_realization(&c.source_field)
                        .is_some_and(|r| r.nullable == BoolOrStr::Bool(false)))
            };
            let one = cte.body.columns.iter().position(present).unwrap_or(0);
            keep[one] = true;
        }
        let columns = (cte.body.columns.iter().zip(&keep)).filter(|(_, kept)| **kept);
        reads(&cte.body, &mut columns.map(|(column, _)| column), &mut read);
        kept.push(keep);
    }
    if kept.iter().flatten().all(|kept| *kept) {
        return select.clone();
    }
    let mut ctes: Vec<(*const SQLCTE, Arc<SQLCTE>)> = Vec::new();
    let body = |of: &SQLSelect, columns, ctes: &[(*const SQLCTE, Arc<SQLCTE>)], own| {
        let scan = match &of.scan {
            Scanned::SQLNamedUse(named) => {
                let cte = (ctes.iter()).find(|(old, _)| *old == Arc::as_ptr(&named.cte));
                Scanned::SQLNamedUse(Arc::new(SQLNamedUse {
                    cte: cte.map_or_else(|| named.cte.clone(), |(_, cte)| cte.clone()),
                    r#use: named.r#use.clone(),
                    symbol: named.symbol.clone(),
                    binding: named.binding.clone(),
                }))
            }
            Scanned::SQLScan(_) => of.scan.clone(),
        };
        Arc::new(SQLSelect {
            request: of.request.clone(),
            scan,
            columns,
            definition: of.definition.clone(),
            ctes: own,
            written: Default::default(),
        })
    };
    for (cte, keep) in select.ctes.iter().zip(kept.into_iter().rev()) {
        let columns = remaining(&cte.body.columns, Some(&keep));
        let written = Arc::new(SQLCTE {
            definition: cte.definition.clone(),
            symbol: cte.symbol.clone(),
            columns: remaining(&cte.columns, Some(&keep)),
            body: body(&cte.body, columns, &ctes, Vec::new()),
        });
        ctes.push((Arc::as_ptr(cte), written));
    }
    let own = ctes.iter().map(|(_, cte)| cte.clone()).collect();
    body(select, select.columns.clone(), &ctes, own)
}

/// The names under which a stage writes one of its columns: a nested group has several.
fn labels(column: &RowColumn) -> Vec<&str> {
    let one = |label| vec![label];
    match column {
        RowColumn::Carry(c) => one(c.label.as_str()),
        RowColumn::Value(c) => one(&c.label),
        RowColumn::AggregateKey(c) => one(&c.label),
        RowColumn::AggregateProjection(c) => one(&c.label),
        RowColumn::AggregateValue(c) => one(&c.label),
        RowColumn::Window(c) => one(&c.label),
        RowColumn::WindowProjection(c) => one(&c.label),
        RowColumn::Collect(c) => carried(&c.carriers),
        RowColumn::ResultGroup(c) => carried(&c.carriers),
    }
}

fn carried(carriers: &[(String, String, PlanRef)]) -> Vec<&str> {
    carriers
        .iter()
        .map(|(_, label, _)| label.as_str())
        .collect()
}

fn result_labels(column: &R) -> Vec<&str> {
    match column {
        R::ResultColumn(c) => vec![c.label.as_str()],
        R::ResultGroupColumn(c) => carried(&c.carriers),
    }
}

fn join_labels(column: &JoinOutput) -> Vec<&str> {
    match column {
        JoinOutput::Column(c) => vec![c.label.as_str()],
        JoinOutput::Group(c) => carried(&c.carriers),
        // No SELECT item, so nothing reads it.
        JoinOutput::Withheld(_) => Vec::new(),
    }
}

/// The names of each column of `unit`, in order.
pub(super) fn names(unit: &Unit) -> Vec<Vec<&str>> {
    match unit {
        Unit::Row(body) => body.columns.iter().map(labels).collect(),
        Unit::Result(body) => body.columns.iter().map(result_labels).collect(),
        Unit::Join(body) => body.columns.iter().map(join_labels).collect(),
        Unit::Set(body) => (body.columns.iter())
            .map(|column| vec![column.label.as_str()])
            .collect(),
        Unit::Values(body) => (body.columns.iter())
            .map(|column| vec![column.label.as_str()])
            .collect(),
    }
}

/// Whether a column binds a parameter of the statement, by itself or by a unit of `bound` that it
/// reads.
fn binds(column: &RowColumn, bound: &HashSet<Unit>) -> bool {
    let read =
        |producer: &Producer| matches!(producer, Producer::Unit(unit) if bound.contains(unit));
    let binds = |value: &RowValue| {
        !value_parameters(value).is_empty()
            || !bound.is_empty()
                && rows::value_nodes(value).iter().any(|node| {
                    matches!(node, RowValue::SQLBlockRead(block) if read(&block.target.producer))
                })
    };
    match column {
        RowColumn::Value(c) => binds(&c.value),
        RowColumn::AggregateValue(c) => aggregated(c).any(binds),
        RowColumn::Window(c) => {
            reads_parameter(c) || c.arguments.iter().any(|a| a.parameter.is_some())
        }
        RowColumn::Collect(c) => match &c.lateral.target.producer {
            Producer::Unit(unit) if inline_body(unit) => {
                bound.contains(unit) || inline_values(unit).iter().any(binds)
            }
            producer => read(producer),
        },
        _ => false,
    }
}

fn aggregated(column: &AggregateValueColumn) -> impl Iterator<Item = &RowValue> {
    (column.argument.iter())
        .chain(&column.delimiter)
        .chain(&column.extra_arguments)
        .chain(column.order_by.iter().map(|order| &order.value))
        .chain(
            (column.repeats.iter()).flat_map(|(argument, test)| [argument].into_iter().chain(test)),
        )
}

/// The relation that a scan names.
pub(super) fn scanned(scan: &Scan) -> Producer {
    match scan {
        Scan::Source(scan) => Producer::Source(scan.realization.clone()),
        Scan::Named(scan) => Producer::Unit(scan.body.clone()),
        Scan::Stage(scan) => Producer::Unit(Unit::Row(scan.body.clone())),
        Scan::Join(scan) => Producer::Unit(Unit::Join(scan.body.clone())),
        Scan::Input(input) => input.producer.clone(),
        Scan::Result(scan) => Producer::Unit(Unit::Row(scan.body.clone())),
    }
}

/// The columns that are read, by the relation that writes them.
struct Reads<'a> {
    /// The arena of the operations; None where the walk is for no target and only counts reads:
    /// what an operation converts or fails in depends on both.
    ast: Option<&'a Ast>,
    family: &'a str,
    marks: &'a HashMap<PlanRef, Arc<StageColumn>>,
    /// Every column counts as read.
    every: bool,
    /// The stages that keep the columns that `separates` finds.
    held: HashSet<Unit>,
    /// The units that end in a LIMIT of Pietto.
    limited: HashSet<String>,
    /// The units that bind a parameter, by themselves or by what they read.
    bound: HashSet<Unit>,
    scopes: HashMap<*const SQLSymbol, Producer>,
    /// How often a FROM or a JOIN names each CTE, up to three times. On MySQL a name counts once for
    /// each time that the server computes its SELECT.
    named: HashMap<String, usize>,
    /// How often that is for the SELECT at hand.
    times: usize,
    tables: Vec<Arc<BoundSource>>,
    /// The units that name each unit, once for each input or subquery, and the one at hand.
    readers: HashMap<Unit, Vec<Unit>>,
    reader: Option<Unit>,
    read: HashMap<Unit, HashSet<String>>,
    kept: HashMap<Unit, Vec<bool>>,
    /// Whether what reads the value at hand shows its type, the columns that are read so, and
    /// whether each Decimal operation that fits its type is.
    shown: bool,
    /// Whether an operand of a value that is shown is too.
    capped: bool,
    typed: HashMap<Unit, HashSet<String>>,
    operations: HashMap<Arc<SQLOperation>, bool>,
    /// The columns that a server can read before it has computed the SELECT that reads them, for a
    /// test or a key that goes below it, and whether one is an operand of a value that can fail.
    tested: HashMap<Unit, HashMap<String, bool>>,
    /// The same for the value that is walked, None where the server computes it in its SELECT.
    early: Option<bool>,
    /// The subqueries that a server computes for a row of such a test, and the LATERAL ones, with
    /// whether one can fail: a JOIN or a test can drop the row that it takes a column from.
    runs: HashMap<Unit, bool>,
    /// The units that compute a value that can fail, and these with all that read them, as the
    /// last walk found them.
    failed: HashSet<Unit>,
    fallible: HashSet<Unit>,
    /// Whether an operand of a value that can fail was read so, or such a subquery can fail. What a
    /// test reads beside it, of any relation, decides for which rows the server computes it.
    risky: bool,
    /// Whether any column was read so.
    testing: bool,
    /// The units that a later test or key goes below, and those that it would not with every column.
    below: HashSet<Unit>,
    opened: HashSet<Unit>,
    /// Those that have another tested column, which a server computes there: it can take the test
    /// or the value that can fail before that one.
    beside: HashSet<Unit>,
}

impl<'a> Reads<'a> {
    fn new(
        ast: Option<&'a Ast>,
        family: &'a str,
        marks: &'a HashMap<PlanRef, Arc<StageColumn>>,
    ) -> Self {
        Self {
            ast,
            family,
            marks,
            every: false,
            held: HashSet::new(),
            limited: HashSet::new(),
            bound: HashSet::new(),
            scopes: HashMap::new(),
            named: HashMap::new(),
            times: 1,
            tables: Vec::new(),
            readers: HashMap::new(),
            reader: None,
            read: HashMap::new(),
            kept: HashMap::new(),
            shown: true,
            capped: false,
            typed: HashMap::new(),
            operations: HashMap::new(),
            tested: HashMap::new(),
            early: None,
            runs: HashMap::new(),
            failed: HashSet::new(),
            fallible: HashSet::new(),
            risky: false,
            testing: false,
            below: HashSet::new(),
            opened: HashSet::new(),
            beside: HashSet::new(),
        }
    }

    /// The walk over `units` with every column.
    fn whole(
        ast: Option<&'a Ast>,
        family: &'a str,
        marks: &'a HashMap<PlanRef, Arc<StageColumn>>,
        units: &[Unit],
    ) -> Self {
        let mut reads = Self::new(ast, family, marks);
        reads.every = true;
        reads.units(units);
        reads
    }

    /// Walks the units of a statement, of which each follows what it reads. One that no unit names
    /// is left out.
    fn units(&mut self, units: &[Unit]) {
        for (after, unit) in units.iter().rev().enumerate() {
            let named = |symbol: &Arc<SQLSymbol>| self.named.contains_key(&symbol.name);
            if after == 0 {
                let result = names(unit).into_iter().flatten().map(str::to_owned);
                self.typed.insert(unit.clone(), result.collect());
            }
            if after == 0 || unit.symbol().is_some_and(named) {
                self.unit(unit);
            }
        }
    }

    /// The units that a later test or key goes below, on to a JOIN or a test that drops rows, or
    /// past another test, in a statement where a value that such a test reads can fail: the server
    /// can compute it for a row that is dropped.
    fn exposed(&self) -> HashSet<Unit> {
        let drops = |unit: &&Unit| match unit {
            Unit::Join(_) => true,
            Unit::Row(body) => body.predicate.is_some() || self.beside.contains(unit),
            // PostgreSQL takes a test into both sides of an INTERSECT, for rows that it drops.
            Unit::Set(body) => {
                self.family == "postgres" && body.kind == SetOperationKind::Intersect
            }
            _ => false,
        };
        let lower = self.below.iter().filter(|unit| self.risky && drops(unit));
        self.above(lower, |reader| self.below.contains(reader))
    }

    /// `units` and those of `through` that read them, at once or through others.
    fn above<'u>(
        &'u self,
        units: impl Iterator<Item = &'u Unit>,
        through: impl Fn(&Unit) -> bool,
    ) -> HashSet<Unit> {
        let (mut found, mut pending) = (HashSet::new(), units.collect::<Vec<_>>());
        while let Some(unit) = pending.pop() {
            if found.insert(unit.clone()) {
                let readers = self.readers.get(unit).into_iter().flatten();
                pending.extend(readers.filter(|reader| through(reader)));
            }
        }
        found
    }

    /// Whether MySQL reads an INTERSECT or EXCEPT of its own twice (`mysql_repeated_read`), as far as
    /// the units tell.
    fn repeats_read(&self) -> bool {
        self.kept.keys().any(|unit| {
            let native = matches!(unit, Unit::Set(body) if matches!(body.kind, SetOperationKind::Intersect | SetOperationKind::Except));
            let named = (unit.symbol()).and_then(|symbol| self.named.get(&symbol.name));
            native && named.is_some_and(|named| *named > 1)
        })
    }

    /// `mysql_stored` of `unit` with the columns of `kept` alone.
    fn stored(&self, unit: &Unit, kept: &[bool]) -> bool {
        let limited = |symbol: &Arc<SQLSymbol>| self.limited.contains(&symbol.name);
        match unit {
            _ if unit.symbol().is_some_and(limited) => true,
            Unit::Row(body) => {
                let columns = || (body.columns.iter().zip(kept)).filter(|(_, kept)| **kept);
                let summed = |(column, _): (&RowColumn, _)| matches!(column, RowColumn::Window(c) if checked_outside(c));
                let sums = columns().any(summed);
                body.aggregation.is_some()
                    || columns().any(|(column, _)| {
                        separates(self.family, column)
                            && !(sums && matches!(column, RowColumn::Window(_)))
                    })
            }
            Unit::Result(body) => body.distinct.is_some() || body.limit.is_some(),
            Unit::Join(body) => body.kind() == AuthoredJoinKind::Full,
            Unit::Set(_) | Unit::Values(_) => true,
        }
    }

    /// Whether a later test or key reads one of the columns `names` of `unit`: `early`.
    fn tested(&self, unit: &Unit, names: &[&str]) -> Option<bool> {
        let tested = self.tested.get(unit)?;
        names
            .iter()
            .filter_map(|name| tested.get(*name))
            .copied()
            .max()
    }

    /// Whether a reader shows the type of the column `names` of `unit`.
    fn shows(&self, unit: &Unit, names: &[&str]) -> bool {
        let typed = self.typed.get(unit);
        names
            .iter()
            .any(|name| typed.is_some_and(|typed| typed.contains(*name)))
    }

    /// Ends the columns of `unit`, whose tests, keys and order show no type.
    fn passed(&mut self, unit: &Unit) {
        self.shown = false;
        self.early = None;
        if std::mem::take(&mut self.testing) {
            self.below.insert(unit.clone());
        }
    }

    fn names(&mut self, producer: &Producer) {
        match producer {
            Producer::Unit(unit) => {
                let readers = self.readers.entry(unit.clone()).or_default();
                readers.extend(self.reader.clone());
                self.computed(unit);
                self.run(producer, self.running());
            }
            Producer::Source(table) => self.tables.push(table.clone()),
            Producer::Unnest(_) => {}
        }
    }

    /// Counts one more computation of `unit` for each of the SELECT at hand.
    fn computed(&mut self, unit: &Unit) {
        if let Some(symbol) = unit.symbol() {
            let named = self.named.entry(symbol.name.clone()).or_default();
            *named = (*named + self.times).min(3);
        }
    }

    /// A subquery over `producer`, or a LATERAL one, is one of `runs`.
    fn run(&mut self, producer: &Producer, run: Option<bool>) {
        if let (Producer::Unit(unit), Some(fails)) = (producer, run) {
            *self.runs.entry(unit.clone()).or_default() |= fails;
        }
    }

    /// What `runs` says of the unit at hand.
    fn running(&self) -> Option<bool> {
        self.runs.get(self.reader.as_ref()?).copied()
    }

    /// Whether the server can fail the statement as it computes this relation.
    fn can_fail(&self, producer: &Producer) -> bool {
        matches!(producer, Producer::Unit(unit) if self.fallible.contains(unit))
    }

    /// Whether it can as it computes the predicate of `read`.
    fn tests_fail(&self, read: &SQLBlockRead) -> bool {
        (read.predicate.iter().flat_map(rows::value_nodes)).any(|node| match node {
            RowValue::SQLOperation(operation) => self.fails(&operation),
            RowValue::SQLBlockRead(read) => self.can_fail(&read.target.producer),
            _ => false,
        })
    }

    fn fails(&self, operation: &SQLOperation) -> bool {
        (self.ast).is_some_and(|ast| fails(ast, self.family, operation))
    }

    fn scope(&mut self, symbol: &Arc<SQLSymbol>, producer: &Producer) {
        self.names(producer);
        self.scopes.insert(Arc::as_ptr(symbol), producer.clone());
    }

    fn read(&mut self, producer: &Producer, name: &str) {
        self.risky |= self.early == Some(true);
        self.testing |= self.early.is_some();
        if let Producer::Unit(unit) = producer {
            if let Some(early) = self.early {
                self.test_reads(unit, name, early);
            }
            if self.shown {
                let typed = self.typed.entry(unit.clone()).or_default();
                typed.insert(name.to_owned());
            }
            let read = self.read.entry(unit.clone()).or_default();
            if !read.contains(name) {
                read.insert(name.to_owned());
            }
        }
    }

    /// A later test or key reads this column: `tested`.
    fn test_reads(&mut self, unit: &Unit, name: &str, early: bool) {
        let tested = self.tested.entry(unit.clone()).or_default();
        *tested.entry(name.to_owned()).or_default() |= early;
    }

    fn read_in(&mut self, scope: Option<&Arc<SQLSymbol>>, name: &str) {
        if let Some(producer) =
            scope.and_then(|scope| self.scopes.get(&Arc::as_ptr(scope)).cloned())
        {
            self.read(&producer, name);
        }
    }

    /// Which columns `unit` keeps for the reads so far.
    fn keeps(&self, unit: &Unit) -> Vec<bool> {
        let whole = match unit {
            Unit::Result(body) => body.r#final || body.distinct.is_some(),
            Unit::Set(_) | Unit::Values(_) => true,
            _ => unit.r#final(),
        };
        let names = names(unit);
        if whole || self.every {
            return vec![true; names.len()];
        }
        let read = self.read.get(unit);
        let read = |names: &Vec<&str>| read.is_some_and(|r| names.iter().any(|n| r.contains(*n)));
        let mut kept: Vec<bool> = names.iter().map(read).collect();
        // The first of `columns` that is never None, else the first.
        let first = |columns: &mut dyn Iterator<Item = (usize, bool)>| {
            let columns: Vec<_> = columns.collect();
            (columns.iter().find(|(_, present)| *present))
                .or(columns.first())
                .map(|(at, _)| *at)
        };
        let present = |column: &StageColumn| {
            (column.realization.as_ref()).is_some_and(|r| r.nullable == BoolOrStr::Bool(false))
        };
        let one = match unit {
            Unit::Row(body) => {
                let held = self.held.contains(unit);
                for (kept, column) in kept.iter_mut().zip(&body.columns) {
                    *kept |= binds(column, &self.bound) || held && separates(self.family, column);
                }
                // Without a key, only an aggregate makes the rows one.
                let whole = (body.aggregation.as_ref()).is_some_and(|stage| stage.keys.is_empty());
                let plain =
                    (body.columns.iter().enumerate()).filter_map(|(at, column)| match column {
                        RowColumn::Carry(c) if !whole => Some((at, present(&c.read))),
                        RowColumn::AggregateKey(c) => Some((at, present(&c.read))),
                        _ => None,
                    });
                let any = (body.columns.iter().enumerate())
                    .filter(|(_, c)| !whole || matches!(c, RowColumn::AggregateValue(_)))
                    .map(|(at, _)| (at, false));
                first(&mut { plain }).or_else(|| first(&mut { any }))
            }
            Unit::Result(body) => first(
                &mut (body.columns.iter().enumerate())
                    .map(|(at, c)| (at, matches!(c, R::ResultColumn(c) if present(&c.read)))),
            ),
            Unit::Join(body) => {
                // The window of an asof JOIN holds a column of the earlier relation.
                let earlier = &body.inputs.0.symbol;
                first(
                    &mut (body.columns.iter().enumerate()).filter_map(|(at, column)| {
                        let JoinOutput::Column(c) = column else {
                            return None;
                        };
                        let own =
                            (c.scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, earlier));
                        (own || body.latest.is_none()).then(|| (at, present(&c.read)))
                    }),
                )
            }
            Unit::Set(_) | Unit::Values(_) => None,
        };
        let enough = match unit {
            Unit::Join(body) if body.latest.is_some() => {
                (kept.iter().zip(&body.columns)).any(|(kept, column)| {
                    *kept
                        && matches!(column, JoinOutput::Column(c)
                            if (c.scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, &body.inputs.0.symbol)))
                })
            }
            _ => kept.contains(&true),
        };
        if !enough {
            match one {
                Some(at) => kept[at] = true,
                None => return vec![true; names.len()],
            }
        }
        kept
    }

    /// The reads of `unit`, and then those of the relations that it writes in its own SQL.
    fn unit(&mut self, unit: &Unit) {
        let kept = self.keeps(unit);
        let mut inline = Vec::new();
        (self.testing, self.shown) = (false, true);
        self.reader = Some(unit.clone());
        // A relation without a name stands in the SELECT that reads it. MySQL computes one that it
        // merges for each read, and one that it stores once.
        if let Some(symbol) = unit.symbol() {
            let named = self.named.get(&symbol.name).copied().unwrap_or(1);
            self.times = match named {
                _ if self.family != "mysql" => 1,
                _ if self.stored(unit, &kept) => 1,
                named => named,
            };
        }
        match unit {
            Unit::Row(body) => self.row(unit, body, &kept, &mut inline),
            Unit::Result(body) => self.result(unit, body, &kept, &mut inline),
            Unit::Join(body) => self.join(unit, body, &kept, &mut inline),
            Unit::Set(body) => {
                for operand in &body.operands {
                    self.names(&operand.producer);
                    for (column, result) in operand.columns.iter().zip(&body.columns) {
                        self.early = self.tested(unit, &[&*result.label]);
                        self.shown = self.shows(unit, &[&*result.label]);
                        self.read(&operand.producer, &column.name);
                    }
                }
                self.passed(unit);
            }
            Unit::Values(_) => {}
        }
        self.kept.insert(unit.clone(), kept);
        for unit in inline {
            self.unit(&unit);
        }
    }

    fn row(&mut self, unit: &Unit, body: &RowBody, kept: &[bool], inline: &mut Vec<Unit>) {
        let own = scanned(&body.scan);
        self.scope(body.scan.symbol(), &own);
        let columns = || (body.columns.iter().zip(kept)).filter_map(|(c, kept)| kept.then_some(c));
        // A server takes a test below windows by a column that each of them partitions by, and below
        // a GROUP BY by its keys.
        let now = partitions(&mut columns());
        let before = partitions(&mut body.columns.iter());
        let subquery = |column: &RowColumn| {
            !matches!(column, RowColumn::Window(_)) && separates(self.family, column)
        };
        // Not every test goes below a window by its key: that of a JOIN does not.
        let merged = body.columns.iter().any(subquery) && !columns().any(subquery)
            || before.is_some() && now.is_none();
        let postgres = self.family == "postgres";
        let passes = |column: &RowColumn, partitions: &Option<HashSet<&str>>| match column {
            RowColumn::Carry(c) => {
                (partitions.as_ref()).is_none_or(|keys| keys.contains(&*c.read.name))
            }
            RowColumn::AggregateValue(_) | RowColumn::Window(_) => false,
            RowColumn::Value(_) => partitions.is_none() && body.aggregation.is_none(),
            // A test on a key that some grouping set totals stays above the totals, and MySQL takes
            // none below several sets.
            RowColumn::AggregateKey(c) => (body.aggregation.as_ref()).is_none_or(|stage| {
                stage.sets.is_empty()
                    || postgres
                        && usize::try_from(c.ordinal).is_ok_and(|place| !stage.totals(place))
            }),
            _ => true,
        };
        let (mut operands, mut others) = (Vec::new(), Vec::new());
        let (mut sinks, mut stays) = (false, false);
        let (mut totals, mut ranks) = (Vec::new(), Vec::new());
        for (at, column) in columns().enumerate() {
            let (tested, below) = (self.tested(unit, &labels(column)), passes(column, &now));
            if below && tested == Some(true) {
                operands.push(at);
            }
            if tested.is_some() {
                (sinks, stays) = (sinks || below, stays || !below);
                if matches!(column, RowColumn::Value(_)) {
                    others.push(at);
                }
            }
            if let RowColumn::Window(c) = column {
                if matches!(&*c.function, "sum" | "avg") {
                    totals.push(at);
                }
                if tested.is_some() {
                    ranks.push(at);
                }
            }
            self.early = tested.filter(|_| below);
            if self.early.is_some() && (merged || !passes(column, &before)) {
                self.opened.insert(unit.clone());
            }
            // MySQL checks the total of an Int where it reads it, after the windows.
            if tested.is_some()
                && self.family == "mysql"
                && matches!(column, RowColumn::Window(c) if checked_outside(c))
            {
                (self.risky, self.testing) = (true, true);
            }
            let shown = self.shows(unit, &labels(column));
            // A sum or an average computes a number of its own; an extreme hands one on.
            let hands_on = |column: &StageColumn, cast: &Option<String>, function: &str| {
                let tag = column.realization.as_ref().map(|r| r.tag.as_str());
                let totals = matches!(function, "sum" | "avg" | "filtered_sum");
                shows(tag, totals || cast.is_some(), shown)
            };
            self.shown = match column {
                RowColumn::AggregateValue(c) => hands_on(&c.column, &c.result_cast, &c.function),
                RowColumn::Window(c) => hands_on(&c.column, &c.result_cast, &c.function),
                RowColumn::Collect(_) | RowColumn::ResultGroup(_) => true,
                _ => shown,
            };
            match column {
                RowColumn::Carry(c) => self.read(&own, &c.read.name),
                RowColumn::AggregateKey(c) => self.read(&own, &c.read.name),
                RowColumn::AggregateProjection(c) => self.read(&own, &c.read.name),
                RowColumn::WindowProjection(c) => self.read(&own, &c.read.name),
                RowColumn::Value(c) => self.value(&c.value, Some(&own), inline),
                RowColumn::AggregateValue(c) => {
                    if can_overflow(&c.function) {
                        self.failed.insert(unit.clone());
                    }
                    for value in aggregated(c) {
                        self.value(value, Some(&own), inline);
                    }
                }
                RowColumn::Window(c) => {
                    if can_overflow(&c.function) {
                        self.failed.insert(unit.clone());
                    }
                    for argument in &c.arguments {
                        if let Some(read) = &argument.read {
                            self.read(&own, &read.name);
                        }
                    }
                    self.shown = false;
                    self.specification(&c.specification, &own);
                }
                RowColumn::Collect(c) => self.collect(&c.lateral, inline),
                RowColumn::ResultGroup(c) => self.carriers(&c.carriers, &own),
            }
        }
        let differ = |one: &[usize], other: &[usize]| {
            one.iter().any(|one| other.iter().any(|other| one != other))
        };
        if sinks && stays || differ(&operands, &others) {
            self.beside.insert(unit.clone());
        }
        // PostgreSQL can drop the rows that fail a test of one window before it computes the total
        // of another, by the order in which it computes the windows, and one less can change it.
        let windows = |of: &mut dyn Iterator<Item = &RowColumn>| {
            of.filter(|column| matches!(column, RowColumn::Window(_)))
                .count()
        };
        if self.family == "postgres"
            && windows(&mut columns()) < windows(&mut body.columns.iter())
            && differ(&totals, &ranks)
        {
            self.opened.insert(unit.clone());
            self.beside.insert(unit.clone());
            (self.risky, self.testing) = (true, true);
        }
        self.passed(unit);
        self.early = Some(false);
        for key in body.aggregation.iter().flat_map(|stage| &stage.keys) {
            match key {
                StageKey::Key(key) => self.read(&own, &key.read.name),
                StageKey::Group(group) => self.carriers(&group.carriers, &own),
            }
        }
        if let Some(predicate) = &body.predicate {
            self.value(&predicate.value, Some(&own), inline);
        }
        self.early = None;
        written_here(&own, inline);
    }

    fn carriers(&mut self, carriers: &[(String, String, PlanRef)], producer: &Producer) {
        for (name, ..) in carriers {
            self.read(producer, name);
        }
    }

    fn specification(&mut self, specification: &WindowSpecification, own: &Producer) {
        for (_, read) in &specification.partitions {
            self.read(own, &read.name);
        }
        for item in &specification.orders {
            self.read(own, &item.read.name);
        }
        if let Some(parent) = &specification.parent {
            self.specification(parent, own);
        }
    }

    fn collect(&mut self, lateral: &CollectLateral, inline: &mut Vec<Unit>) {
        let producer = &lateral.target.producer;
        self.scope(&lateral.target.symbol, producer);
        self.lateral(producer);
        for (_, read, order, _) in &lateral.arrays {
            self.read(producer, read);
            self.read(producer, order);
        }
        if let Some(wrapper) = &lateral.wrapper {
            (self.scopes).insert(Arc::as_ptr(wrapper), producer.clone());
            for source in &lateral.sources {
                self.read(producer, source);
            }
            self.ordinal(&lateral.ordinal, producer);
        }
        written_here(producer, inline);
    }

    /// A server can compute a LATERAL subquery before it has joined the row that it reads: MySQL
    /// before another LATERAL one (`laterals_apart` keeps other JOINs from it).
    fn lateral(&mut self, producer: &Producer) {
        if matches!(producer, Producer::Unit(unit) if inline_body(unit)) {
            self.run(producer, Some(self.can_fail(producer)));
        }
    }

    fn ordinal(&mut self, ordinal: &CollectOrdinal, producer: &Producer) {
        for (_, name, _) in &ordinal.keys {
            self.read(producer, name);
        }
    }

    fn result(&mut self, unit: &Unit, body: &RowResultBody, kept: &[bool], inline: &mut Vec<Unit>) {
        let own = Producer::Unit(Unit::Row(body.scan.body.clone()));
        self.scope(&body.scan.symbol, &own);
        for (column, _) in body.columns.iter().zip(kept).filter(|(_, kept)| **kept) {
            // No test goes below a LIMIT.
            let below = body.limit.is_none();
            self.early = (below.then(|| self.tested(unit, &result_labels(column)))).flatten();
            self.shown = body.limit.is_some() || self.shows(unit, &result_labels(column));
            match column {
                R::ResultColumn(c) => self.read(&own, &c.read.name),
                R::ResultGroupColumn(c) => self.carriers(&c.carriers, &own),
            }
        }
        self.passed(unit);
        self.early = Some(false);
        // A page of recovery reads the order keys of the result as columns of their type.
        self.shown = body.r#final;
        for item in body.order.iter().flat_map(|order| &order.items) {
            self.read(&own, &item.read.name);
        }
        self.shown = false;
        if let Some(ordinal) = &body.ordinal {
            self.ordinal(ordinal, &own);
        }
        self.early = None;
        written_here(&own, inline);
    }

    fn join(&mut self, unit: &Unit, body: &JoinBody, kept: &[bool], inline: &mut Vec<Unit>) {
        let (left, right) = &body.inputs;
        for input in [left, right] {
            self.scope(&input.symbol, &input.producer);
            // MySQL reads both sides in each of the two SELECTs of a FULL JOIN.
            if self.family == "mysql"
                && body.kind() == AuthoredJoinKind::Full
                && let Producer::Unit(input) = &input.producer
            {
                self.computed(input);
            }
        }
        self.lateral(&right.producer);
        let extends = extended(body);
        for (column, _) in body.columns.iter().zip(kept).filter(|(_, kept)| **kept) {
            // PostgreSQL computes an asof JOIN apart, and MySQL joins the later relation in the
            // SELECT that it merges.
            let below = body.latest.is_none() || self.family == "mysql";
            self.early = (below.then(|| self.tested(unit, &join_labels(column)))).flatten();
            self.shown = self.shows(unit, &join_labels(column));
            // PostgreSQL computes a value of a relation that an outer JOIN NULL-extends, such as a
            // `coalesce`, before the JOIN.
            let joined = matches!(column, JoinOutput::Column(c)
                if (c.scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, &right.symbol)));
            let extends = if joined { extends.1 } else { extends.0 };
            if self.family == "postgres" && below && extends {
                self.early = self.early.or(Some(false));
            }
            match column {
                JoinOutput::Column(c) => {
                    self.read_in(c.scope.as_ref(), &c.read.name);
                    if let Some(mark) = self.marks.get(&c.r#match.r#ref()) {
                        self.read_in(c.scope.as_ref(), &mark.name);
                    }
                }
                JoinOutput::Group(group) => {
                    for (name, ..) in &group.carriers {
                        self.read_in(group.scope(), name);
                    }
                }
                JoinOutput::Withheld(_) => {}
            }
        }
        self.passed(unit);
        self.early = Some(false);
        // MySQL's FULL JOIN tests its left key once more, or what tells a missing row beside it.
        if body.kind() == AuthoredJoinKind::Full
            && let Some((port, _)) = body.mysql_full_left_key()
            && let Some(mark) = self.marks.get(port)
        {
            self.read_in(Some(&left.symbol), &mark.name);
        }
        for pair in &body.equalities {
            self.read_in(pair.left_scope.as_ref(), &pair.left.name);
            self.read_in(pair.right_scope.as_ref(), &pair.right.name);
        }
        if let Some(predicate) = &body.predicate {
            self.value(predicate, None, inline);
        }
        self.early = None;
        self.shown = true;
        if let Producer::Unnest(rows) = &right.producer {
            for array in &rows.arrays {
                self.read_in(Some(&rows.scope), array);
            }
        }
        written_here(&right.producer, inline);
        written_here(&left.producer, inline);
    }

    /// The columns that `value` reads. A reference without a scope reads `own`.
    fn value(&mut self, value: &RowValue, own: Option<&Producer>, inline: &mut Vec<Unit>) {
        match value {
            RowValue::SQLNull(_)
            | RowValue::SQLAnchor(_)
            | RowValue::SQLUnary(_)
            | RowValue::SQLParameterRead(_) => {}
            RowValue::SQLStageReference(read) => match (&read.scope, own) {
                (Some(scope), _) => self.read_in(Some(scope), &read.column.name),
                (None, Some(own)) => self.read(own, &read.column.name),
                (None, None) => {}
            },
            RowValue::SQLCapturedReference(read) => {
                self.read_in(Some(&read.scope), &read.column.name);
                if let Some(fails) = self.running()
                    && let Some(Producer::Unit(unit)) = self.scopes.get(&Arc::as_ptr(&read.scope))
                {
                    self.test_reads(&unit.clone(), &read.column.name, fails);
                }
            }
            RowValue::SQLOperation(operation) => {
                let early = self.early;
                if !self.every && self.fails(operation) {
                    self.failed.extend(self.reader.clone());
                    self.early = early.map(|_| true);
                }
                let shown = self.shown;
                // Only PostgreSQL's SQL depends on it: `untyped_operations`.
                let computed = (self.ast)
                    .filter(|_| self.family == "postgres")
                    .and_then(|ast| rows::decimal_conversion(ast, self.family, operation));
                // `Decimal(...)` is written as it stands: it makes a number of an Int.
                if operation.kind != "cast" && computed.is_some_and(|computed| !computed.checked) {
                    *self.operations.entry(operation.clone()).or_default() |= shown;
                }
                self.shown = shown && self.capped
                    || shows(Some(&operation.realization.tag), computed.is_some(), shown);
                for operand in operation.operands.iter().chain(&operation.repeats) {
                    self.value(operand, own, inline);
                }
                (self.early, self.shown) = (early, shown);
            }
            RowValue::SQLListOperation(operation) => {
                let read = &operation.read;
                for name in read.arrays.iter().chain([&read.count]) {
                    match (&read.scope, own) {
                        (Some(scope), _) => self.read_in(Some(scope), name),
                        (None, Some(own)) => self.read(own, name),
                        (None, None) => {}
                    }
                }
                for operand in &operation.operands {
                    self.value(operand, own, inline);
                }
            }
            RowValue::SQLBlockRead(read) => {
                let producer = &read.target.producer;
                self.scope(&read.target.symbol, producer);
                let early = self.early;
                // The server computes the subquery for the row of a test.
                let run =
                    early.map(|fails| fails || self.can_fail(producer) || self.tests_fail(read));
                self.run(producer, run);
                self.testing |= run.is_some();
                self.risky |= run == Some(true);
                // A test of the relation: an `in` compares its column, and the predicate reads it.
                let tested = (read.kind != "scalar").then_some(false);
                self.early = tested;
                let shown = self.shown;
                self.shown = shown && read.kind == "scalar";
                if let Producer::Unit(unit) = producer {
                    // The one column that a membership compares, or that of a scalar read.
                    let at = match read.kind.as_str() {
                        "exists" => None,
                        _ => Some(read.column.unwrap_or(0)),
                    };
                    let names = names(unit);
                    let read = at.and_then(|at| names.get(usize::try_from(at).ok()?));
                    for name in read.into_iter().flatten() {
                        self.read(producer, name);
                    }
                }
                self.early = tested.max(run);
                self.shown = false;
                if let Some(predicate) = &read.predicate {
                    self.value(predicate, own, inline);
                }
                self.early = early;
                for operand in &read.operands {
                    self.value(operand, own, inline);
                }
                self.shown = shown;
                written_here(producer, inline);
            }
        }
    }
}

/// A relation that its reader writes in its own SQL, to be read after the reader.
fn written_here(producer: &Producer, inline: &mut Vec<Unit>) {
    if let Producer::Unit(unit) = producer
        && inline_body(unit)
    {
        inline.push(unit.clone());
    }
}

/// What `project_sql_emission_first` moves: the new condition of a stage or a JOIN, the stage that an
/// asof JOIN reads in place of its left input, and the condition of a stage that has none.
#[derive(Default)]
pub(super) struct Changes {
    pub tests: HashMap<Unit, Option<RowValue>>,
    pub first: HashMap<Unit, Unit>,
    pub copies: HashMap<Unit, Arc<RowPredicate>>,
}

/// `units` with these changes.
pub(super) fn changed(units: &[Unit], changes: Changes) -> Vec<Unit> {
    changed_apart(units, changes, HashMap::new())
}

/// `changed`, where MySQL has to store the stages `stored`.
pub(super) fn changed_apart(
    units: &[Unit],
    changes: Changes,
    stored: HashMap<Unit, Lost>,
) -> Vec<Unit> {
    let mut written = Written {
        changes,
        stored,
        ..Written::default()
    };
    units.iter().map(|unit| written.unit(unit)).collect()
}

/// The units that the statement writes, each once.
#[derive(Default)]
struct Written<'a> {
    changes: Changes,
    kept: HashMap<Unit, Vec<bool>>,
    /// The kind of each outer JOIN that is written as another one.
    narrowed: HashMap<Unit, AuthoredJoinKind>,
    /// The stages that MySQL has to store without the column that kept it from merging them.
    stored: HashMap<Unit, Lost>,
    /// Where `inputs_apart` gives aliases, how many so far.
    apart: Option<(&'a Ast, usize)>,
    units: HashMap<Unit, Unit>,
    laterals: HashMap<*const CollectLateral, Arc<CollectLateral>>,
}

impl Written<'_> {
    fn unit(&mut self, unit: &Unit) -> Unit {
        if let Some(written) = self.units.get(unit) {
            return written.clone();
        }
        let written = match unit {
            Unit::Row(body) => Unit::Row(self.row(body, unit)),
            Unit::Result(body) => Unit::Result(self.result(body, unit)),
            Unit::Join(body) => Unit::Join(self.join(body, unit)),
            Unit::Set(body) => Unit::Set(self.set(body)),
            Unit::Values(_) => unit.clone(),
        };
        let alias = match &written {
            Unit::Row(body) => Some(body.scan.symbol()),
            Unit::Result(body) => Some(&body.scan.symbol),
            _ => None,
        };
        let written = if let (Some((ast, apart)), Some(alias)) = (&mut self.apart, alias)
            && key_named_as_output(ast, &written, &alias.name)
        {
            *apart += 1;
            let alias = input_alias(*apart, &written);
            input_apart(written, &alias)
        } else {
            written
        };
        self.units.insert(unit.clone(), written.clone());
        written
    }

    /// Which columns of `unit` stay, or None when all do.
    fn left(&self, unit: &Unit) -> Option<Vec<bool>> {
        (self.kept.get(unit))
            .filter(|kept| kept.contains(&false))
            .cloned()
    }

    fn producer(&mut self, producer: &Producer) -> Producer {
        match producer {
            Producer::Unit(unit) => Producer::Unit(self.unit(unit)),
            other => other.clone(),
        }
    }

    fn body(&mut self, body: &Arc<RowBody>) -> Arc<RowBody> {
        match self.unit(&Unit::Row(body.clone())) {
            Unit::Row(written) => written,
            _ => body.clone(),
        }
    }

    fn row(&mut self, body: &Arc<RowBody>, unit: &Unit) -> Arc<RowBody> {
        let left = self.left(unit);
        let scan = match &body.scan {
            Scan::Source(_) | Scan::Result(_) => body.scan.clone(),
            Scan::Named(scan) => {
                let named = self.unit(&scan.body);
                if named == scan.body {
                    body.scan.clone()
                } else {
                    Scan::Named(Arc::new(RowNamedUse {
                        body: named,
                        ..(**scan).clone()
                    }))
                }
            }
            Scan::Stage(scan) => {
                let stage = self.body(&scan.body);
                if stage == scan.body {
                    body.scan.clone()
                } else {
                    Scan::Stage(Arc::new(RowStageUse {
                        body: stage,
                        ..(**scan).clone()
                    }))
                }
            }
            Scan::Input(input) => {
                let written = self.input(input);
                if written == *input {
                    body.scan.clone()
                } else {
                    Scan::Input(written)
                }
            }
            Scan::Join(scan) => match self.unit(&Unit::Join(scan.body.clone())) {
                Unit::Join(join) if join != scan.body => Scan::Join(Arc::new(RowJoinUse {
                    body: join,
                    ..(**scan).clone()
                })),
                _ => body.scan.clone(),
            },
        };
        let laterals: Vec<_> = (body.laterals.iter())
            .map(|lateral| self.lateral(lateral))
            .collect();
        let mut columns: Vec<RowColumn> = Vec::with_capacity(body.columns.len());
        for (at, column) in body.columns.iter().enumerate() {
            if left.as_ref().is_none_or(|left| left[at]) {
                columns.push(self.column(column));
            }
        }
        let test = self.changes.tests.remove(unit);
        let tests = (body.predicate.as_ref()).filter(|_| !matches!(test, Some(None)));
        let predicate = tests.map(|predicate| {
            let value = self.value(test.iter().flatten().next().unwrap_or(&predicate.value));
            if test.is_none() && same(&value, &predicate.value) {
                return predicate.clone();
            }
            Arc::new(RowPredicate {
                value,
                ..(**predicate).clone()
            })
        });
        let predicate = predicate.or_else(|| self.changes.copies.remove(unit));
        let apart = self.stored.get(unit).copied().or(body.apart);
        if left.is_none()
            && apart == body.apart
            && scan == body.scan
            && columns == body.columns
            && laterals == body.laterals
            && predicate == body.predicate
        {
            return body.clone();
        }
        let laterals = (laterals.into_iter())
            .filter(|lateral| {
                (columns.iter())
                    .any(|c| matches!(c, RowColumn::Collect(c) if Arc::ptr_eq(&c.lateral, lateral)))
            })
            .collect();
        let values = |column: &RowColumn| match column {
            RowColumn::AggregateValue(value) => Some(value.clone()),
            _ => None,
        };
        let windows = |column: &RowColumn| match column {
            RowColumn::Window(window) => Some(window.clone()),
            _ => None,
        };
        let aggregation = body.aggregation.as_ref().map(|stage| {
            Arc::new(AggregateStage {
                values: columns.iter().filter_map(values).collect(),
                ..(**stage).clone()
            })
        });
        let window = body.window.as_ref().and_then(|stage| {
            let columns: Vec<_> = columns.iter().filter_map(windows).collect();
            // A window that no remaining call names goes with its last call.
            let named = |definition: &&Arc<WindowDefinition>| {
                (columns
                    .iter()
                    .filter_map(|c| c.specification.symbol.as_ref()))
                .any(|symbol| Arc::ptr_eq(symbol, &definition.symbol))
            };
            let definitions = stage.definitions.iter().filter(named).cloned().collect();
            (!columns.is_empty()).then(|| {
                Arc::new(WindowStage {
                    r#ref: stage.r#ref.clone(),
                    definitions,
                    columns,
                })
            })
        });
        Arc::new(RowBody {
            scan,
            terminals: remaining(&body.terminals, left.as_deref()),
            cte_columns: written_columns(unit, left.as_deref()),
            columns,
            predicate,
            aggregation,
            window,
            laterals,
            apart,
            ..(**body).clone()
        })
    }

    fn column(&mut self, column: &RowColumn) -> RowColumn {
        match column {
            RowColumn::Value(c) => {
                let value = self.value(&c.value);
                if same(&value, &c.value) {
                    return column.clone();
                }
                RowColumn::Value(Arc::new(RowValueColumn {
                    value,
                    ..(**c).clone()
                }))
            }
            RowColumn::Collect(c) => {
                let lateral = self.lateral(&c.lateral);
                if Arc::ptr_eq(&lateral, &c.lateral) {
                    return column.clone();
                }
                RowColumn::Collect(Arc::new(CollectColumn {
                    lateral,
                    ..(**c).clone()
                }))
            }
            RowColumn::AggregateValue(c) => {
                let mut all = |values: &[RowValue]| self.values(values);
                let argument = c.argument.as_ref().map(|v| all(std::slice::from_ref(v)));
                let delimiter = c.delimiter.as_ref().map(|v| all(std::slice::from_ref(v)));
                let extra = all(&c.extra_arguments);
                let order: Vec<_> = c.order_by.iter().map(|o| o.value.clone()).collect();
                let order = all(&order);
                let repeats: Vec<_> = (c.repeats.iter())
                    .map(|(argument, test)| {
                        let test = test.as_ref().map(|test| self.value(test));
                        (self.value(argument), test)
                    })
                    .collect();
                // The writings of the further SELECTs of grouping sets.
                let selects: Vec<_> = (c.again.iter())
                    .map(
                        |own| match self.column(&RowColumn::AggregateValue(own.clone())) {
                            RowColumn::AggregateValue(own) => own,
                            _ => own.clone(),
                        },
                    )
                    .collect();
                let again = |(old, new): (&SumOperands, &SumOperands)| {
                    same(&old.0, &new.0)
                        && old.1.iter().zip(&new.1).all(|(old, new)| same(old, new))
                };
                if argument
                    .iter()
                    .chain(&delimiter)
                    .chain([&extra, &order])
                    .all(Option::is_none)
                    && c.repeats.iter().zip(&repeats).all(again)
                    && (c.again.iter().zip(&selects)).all(|(old, new)| Arc::ptr_eq(old, new))
                {
                    return column.clone();
                }
                let one = |new: Option<Option<Vec<RowValue>>>, old: &Option<RowValue>| {
                    new.flatten()
                        .and_then(|new| new.into_iter().next())
                        .or(old.clone())
                };
                let mut written = (**c).clone();
                written.argument = one(argument, &c.argument);
                written.delimiter = one(delimiter, &c.delimiter);
                written.extra_arguments = extra.unwrap_or(written.extra_arguments);
                written.repeats = repeats;
                written.again = selects;
                for (item, value) in written.order_by.iter_mut().zip(order.into_iter().flatten()) {
                    *item = Arc::new(
                        super::project_sql_emission_aggregation::AggregateOrderItem {
                            value,
                            direction: item.direction.clone(),
                            nulls: item.nulls,
                        },
                    );
                }
                RowColumn::AggregateValue(Arc::new(written))
            }
            _ => column.clone(),
        }
    }

    /// `values` with the relations that the statement writes, or None when they are the same.
    fn values(&mut self, values: &[RowValue]) -> Option<Vec<RowValue>> {
        let written: Vec<_> = values.iter().map(|value| self.value(value)).collect();
        let changed = written.iter().zip(values).any(|(new, old)| !same(new, old));
        changed.then_some(written)
    }

    fn value(&mut self, value: &RowValue) -> RowValue {
        match value {
            RowValue::SQLOperation(operation) => {
                let operands = self.values(&operation.operands);
                let repeats = self.values(&operation.repeats);
                if operands.is_none() && repeats.is_none() {
                    return value.clone();
                }
                RowValue::SQLOperation(Arc::new(SQLOperation {
                    operands: operands.unwrap_or_else(|| operation.operands.clone()),
                    repeats: repeats.unwrap_or_else(|| operation.repeats.clone()),
                    ..(**operation).clone()
                }))
            }
            RowValue::SQLListOperation(operation) => match self.values(&operation.operands) {
                Some(operands) => RowValue::SQLListOperation(Arc::new(SQLListOperation {
                    operands,
                    ..(**operation).clone()
                })),
                None => value.clone(),
            },
            RowValue::SQLBlockRead(read) => {
                let target = self.target(&read.target);
                let operands = self.values(&read.operands);
                let predicate = (read.predicate.as_ref()).map(|p| self.value(p));
                let kept = (read.predicate.iter().zip(&predicate)).all(|(old, new)| same(new, old));
                if Arc::ptr_eq(&target, &read.target) && operands.is_none() && kept {
                    return value.clone();
                }
                // The place of the column among those that its relation writes.
                let left = match &read.target.producer {
                    Producer::Unit(unit) => self.left(unit),
                    _ => None,
                };
                let column = read.column.map(|at| {
                    let before = usize::try_from(at).unwrap_or(0);
                    let gone = (left.iter().flatten().take(before))
                        .filter(|kept| !**kept)
                        .count();
                    at - gone as i64
                });
                RowValue::SQLBlockRead(Arc::new(SQLBlockRead {
                    target,
                    operands: operands.unwrap_or_else(|| read.operands.clone()),
                    predicate,
                    column,
                    ..(**read).clone()
                }))
            }
            _ => value.clone(),
        }
    }

    fn target(&mut self, target: &Arc<SQLBlockTarget>) -> Arc<SQLBlockTarget> {
        let producer = self.producer(&target.producer);
        if producer == target.producer {
            return target.clone();
        }
        Arc::new(SQLBlockTarget {
            producer,
            ..(**target).clone()
        })
    }

    fn lateral(&mut self, lateral: &Arc<CollectLateral>) -> Arc<CollectLateral> {
        if let Some(written) = self.laterals.get(&Arc::as_ptr(lateral)) {
            return written.clone();
        }
        let target = self.target(&lateral.target);
        let written = if Arc::ptr_eq(&target, &lateral.target) {
            lateral.clone()
        } else {
            Arc::new(CollectLateral {
                target,
                ..(**lateral).clone()
            })
        };
        self.laterals.insert(Arc::as_ptr(lateral), written.clone());
        written
    }

    fn result(&mut self, body: &Arc<RowResultBody>, unit: &Unit) -> Arc<RowResultBody> {
        let left = self.left(unit);
        let stage = self.body(&body.scan.body);
        if left.is_none() && stage == body.scan.body {
            return body.clone();
        }
        Arc::new(RowResultBody {
            scan: Arc::new(RowResultUse {
                body: stage,
                ..(*body.scan).clone()
            }),
            columns: remaining(&body.columns, left.as_deref()),
            terminals: remaining(&body.terminals, left.as_deref()),
            cte_columns: written_columns(unit, left.as_deref()),
            ..(**body).clone()
        })
    }

    fn join(&mut self, body: &Arc<JoinBody>, unit: &Unit) -> Arc<JoinBody> {
        let left = self.left(unit);
        let mut inputs = (self.input(&body.inputs.0), self.input(&body.inputs.1));
        if let Some(first) = self.changes.first.remove(unit) {
            inputs.0 = Arc::new(JoinInput {
                producer: Producer::Unit(first),
                source: None,
                ..(*inputs.0).clone()
            });
        }
        let test = self.changes.tests.remove(unit).flatten();
        let predicate = (test.as_ref().or(body.predicate.as_ref())).map(|p| self.value(p));
        let read = test.is_none()
            && (body.predicate.iter().zip(&predicate)).all(|(old, new)| same(new, old));
        let narrowed = self.narrowed.get(unit).copied().or(body.narrowed);
        if left.is_none() && inputs == body.inputs && read && narrowed == body.narrowed {
            return body.clone();
        }
        Arc::new(JoinBody {
            narrowed,
            inputs,
            predicate,
            columns: remaining(&body.columns, left.as_deref()),
            cte_columns: written_columns(unit, left.as_deref()),
            ..(**body).clone()
        })
    }

    fn input(&mut self, input: &Arc<JoinInput>) -> Arc<JoinInput> {
        let producer = self.producer(&input.producer);
        if producer == input.producer {
            return input.clone();
        }
        let named: HashSet<&str> = match &producer {
            Producer::Unit(unit) => names(unit).into_iter().flatten().collect(),
            _ => HashSet::new(),
        };
        let kept: Vec<bool> = (input.columns.iter())
            .map(|column| match column {
                StageColumnOrNestedRead::StageColumn(column) => named.contains(&*column.name),
                StageColumnOrNestedRead::NestedRead(read) => named.contains(&*read.count),
            })
            .collect();
        let valued = |column: &StageColumnOrNestedRead| match column {
            // A test makes the type of a field narrower, not what a row that it drops holds.
            StageColumnOrNestedRead::StageColumn(column) => {
                let own = (column.field.as_ref()).and_then(|field| field_realization(field));
                rows::mysql_field_column(column)
                    && (own.iter().chain(&column.realization))
                        .all(|of| of.nullable == BoolOrStr::Bool(false))
            }
            StageColumnOrNestedRead::NestedRead(_) => false,
        };
        let mut columns = input.columns.iter().zip(&kept);
        Arc::new(JoinInput {
            lost_field: input.lost_field || columns.any(|(column, kept)| !kept && valued(column)),
            columns: remaining(&input.columns, Some(&kept)),
            ports: remaining(&input.ports, Some(&kept)),
            producer,
            ..(**input).clone()
        })
    }

    fn set(&mut self, body: &Arc<SetBody>) -> Arc<SetBody> {
        let operands: Vec<_> = (body.operands.iter())
            .map(|operand| {
                let producer = self.producer(&operand.producer);
                if producer == operand.producer {
                    return operand.clone();
                }
                Arc::new(SetOperandBody {
                    producer,
                    ..(**operand).clone()
                })
            })
            .collect();
        if operands == body.operands {
            return body.clone();
        }
        Arc::new(SetBody {
            operands,
            ..(**body).clone()
        })
    }
}

/// `items`, one for each column, without those of the columns that are left out.
fn remaining<T: Clone>(items: &[T], left: Option<&[bool]>) -> Vec<T> {
    match left {
        Some(left) if left.len() == items.len() => (items.iter().zip(left))
            .filter(|(_, kept)| **kept)
            .map(|(item, _)| item.clone())
            .collect(),
        _ => items.to_vec(),
    }
}

/// The CTE columns of `unit` without those of the columns that are left out.
fn written_columns(unit: &Unit, left: Option<&[bool]>) -> Vec<Arc<SQLSymbol>> {
    let gone: HashSet<&str> = (names(unit).into_iter().zip(left.unwrap_or_default()))
        .filter(|(_, kept)| !**kept)
        .flat_map(|(names, _)| names)
        .collect();
    (unit.cte_columns().iter())
        .filter(|symbol| !gone.contains(&*symbol.name))
        .cloned()
        .collect()
}

/// Whether two values are one node.
fn same(one: &RowValue, other: &RowValue) -> bool {
    match (one, other) {
        (RowValue::SQLOperation(a), RowValue::SQLOperation(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLListOperation(a), RowValue::SQLListOperation(b)) => Arc::ptr_eq(a, b),
        (RowValue::SQLBlockRead(a), RowValue::SQLBlockRead(b)) => Arc::ptr_eq(a, b),
        // `Written::value` passes every other value on.
        _ => true,
    }
}
