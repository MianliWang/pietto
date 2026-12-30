//! The backward asof JOIN as project analysis lowers it, read off the plan for each
//! dialect's latest-row form (`docs/language.md`, Backward asof JOIN).
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind};
use pietto_plan::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef as Ref};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
use pietto_plan::_project::project_sql_plan_expressions::{ProjectSQLAny, ProjectSQLComparison};
use pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoin;

use crate::_project::project_sql_emission_ast::{Producer, ResourceLimits, RowColumn, Scan, Unit};
use crate::_project::project_sql_emission_joins::{JoinBody, JoinColumn, JoinInput, JoinOutput};
use crate::_project::project_sql_emission_rendering::{RenderingEvent, WriterRequest};
use crate::_project::project_sql_emission_results::{
    LimitValue, ResultLimit, ResultOrderItem, strict_key,
};
use crate::_project::project_sql_emission_rows::{
    _decimal_domain, PlanRef, RowValue, SQLBlockRead, SQLOperation, SQLStageReference, constant_of,
    get, int_of, reads_placeholder,
};

/// An `inner` or `left` asof JOIN: its authored tests and the latest-row `any(...)` that
/// project analysis adds to them.
pub(crate) struct LatestRow {
    /// The equality keys, then the time test, in written order.
    pub(crate) tests: Vec<Arc<ProjectSQLComparison>>,
    /// Each test's ports: the earlier input's, then the joined input's.
    pub(crate) sides: Vec<(Arc<Ref>, Arc<Ref>)>,
    /// Whether each test writes the earlier input's operand first.
    pub(crate) earlier_first: Vec<bool>,
    /// The `any(...)` over a second read of the joined input's producer.
    pub(crate) any: Arc<ProjectSQLAny>,
    /// Its comparisons: each test again with the second read, then the later time.
    pub(crate) later: Vec<Arc<ProjectSQLComparison>>,
}

/// The latest-row JOIN that `join` is, else None. Its `on` is `<tests> and not any(...)`:
/// each test compares a port of each input, `==` but the last, which compares the times with
/// `>=` written from the earlier input (`<=` from the joined one), and the `any(...)` reads the
/// joined input's producer again, comparing each earlier operand with its joined field read
/// again (`==`, then `>=`) and then `later.time > joined.time`. `same` says whether two ports
/// hold one value, as the caller reads them.
pub(crate) fn latest_row(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    join: &ProjectSQLJoin,
    same: impl Fn(&Arc<Ref>, &Arc<Ref>) -> bool,
) -> Option<LatestRow> {
    let expression = |r: &Ref| plan.expressions.get(usize::try_from(r.position).ok()?);
    let input = |r: &Arc<Ref>| plan.join_inputs.iter().find(|i| i.r#ref == *r);
    if !ast.get(join.source.source.r#use.clause).asof
        || !matches!(join.kind.value(), "inner" | "left")
    {
        return None;
    }
    let (earlier, joined) = (input(&join.inputs.0)?, input(&join.inputs.1)?);
    let Some(E::ProjectSQLBinary(both)) = expression(join.on.as_ref()?) else {
        return None;
    };
    let Some(E::ProjectSQLUnary(not)) = expression(&both.right) else {
        return None;
    };
    let Some(E::ProjectSQLAny(any)) = expression(&not.operand) else {
        return None;
    };
    let usage = plan
        .expression_block_uses
        .iter()
        .find(|u| u.r#ref == any.r#use)?;
    if ast.get(both.expression).operator != "and"
        || ast.get(not.expression).operator != "not"
        || Some(&usage.producer) != joined.producer.as_ref()
    {
        return None;
    }
    let tests = comparisons(ast, plan, &both.left)?;
    let later = comparisons(ast, plan, &any.predicate)?;
    if tests.is_empty() || later.len() != tests.len() + 1 {
        return None;
    }
    let (mut sides, mut earlier_first) = (Vec::new(), Vec::new());
    for (n, test) in tests.iter().enumerate() {
        let port = |operand: &Ref| match expression(operand)? {
            E::ProjectSQLMatchReference(m) => Some(m.port.clone()),
            _ => None,
        };
        let (a, b) = (port(&test.left)?, port(&test.right)?);
        let first = earlier.ports.contains(&a) && joined.ports.contains(&b);
        if !first && !(earlier.ports.contains(&b) && joined.ports.contains(&a)) {
            return None;
        }
        let time = n + 1 == tests.len();
        let operator = match (time, first) {
            (false, _) => "==",
            (true, true) => ">=",
            (true, false) => "<=",
        };
        if ast.get(test.expression).operator != operator {
            return None;
        }
        sides.push(if first { (a, b) } else { (b, a) });
        earlier_first.push(first);
    }
    // The second read of the joined input's field at `port`, through the `any(...)`'s use.
    let again = |operand: &Ref, port: &Arc<Ref>| match expression(operand)? {
        E::ProjectSQLAnyReference(r) => (r.r#use.as_ref() == Some(&any.r#use)
            && joined.ports.get(usize::try_from(r.position?).ok()?) == Some(port))
        .then_some(()),
        _ => None,
    };
    // An outer read of the value at `port`.
    let outer = |operand: &Ref, port: &Arc<Ref>| match expression(operand)? {
        E::ProjectSQLAnyReference(r) => same(r.port.as_ref()?, port).then_some(()),
        _ => None,
    };
    for (n, test) in later.iter().enumerate() {
        let operator = ast.get(test.expression).operator.as_str();
        match sides.get(n) {
            Some((e, j)) => {
                let expected = if n + 1 == tests.len() { ">=" } else { "==" };
                if operator != expected {
                    return None;
                }
                outer(&test.left, e)?;
                again(&test.right, j)?;
            }
            None => {
                let (_, time) = sides.last()?;
                if operator != ">" {
                    return None;
                }
                again(&test.left, time)?;
                outer(&test.right, time)?;
            }
        }
    }
    Some(LatestRow {
        tests,
        sides,
        earlier_first,
        any: any.clone(),
        later,
    })
}

/// One authored test of a latest-row JOIN as the JOIN's SQL reads it.
#[derive(Clone)]
pub struct LatestTest {
    pub(crate) comparison: Arc<SQLOperation>,
    pub(crate) earlier: Arc<SQLStageReference>,
    pub(crate) joined: Arc<SQLStageReference>,
}

/// What the window of a latest-row JOIN reads.
#[derive(Clone)]
pub struct LatestRows {
    /// The equality keys, then the time test, in written order.
    pub(crate) tests: Vec<LatestTest>,
    /// The `any(...)` whose second read of the joined source the window's other side makes.
    pub(crate) any: Arc<SQLBlockRead>,
}

/// A final page ordered by a key of the earlier table. Each order item reads its
/// source field unchanged through the projection and the JOIN.
pub(super) struct AsofPage {
    pub order: Vec<(Arc<ResultOrderItem>, Arc<JoinColumn>)>,
    pub limit: Arc<ResultLimit>,
}

/// In this shape each earlier row with a match contributes at least one result row.
/// Taking the first N such rows before the window cannot exclude any of the final N.
/// Keep the outer LIMIT too, so even tied latest prices count as separate rows.
pub(super) fn mysql_page(request: WriterRequest<'_>, units: &[Unit]) -> Option<AsofPage> {
    let [Unit::Join(join), Unit::Row(row), Unit::Result(result)] = units else {
        return None;
    };
    let tests = &join.latest.as_ref()?.tests;
    let (time, keys) = tests.split_last()?;
    let (left, right) = &join.inputs;
    let limit = result.limit.as_ref()?;
    let order = &result.order.as_ref()?.items;
    // A compiled query has no size retry. Keep both renderings on the shorter
    // form when the contract lowers the byte budget.
    let premises = match request {
        WriterRequest::Project(r) if r.family == "mysql" && r.early => &r.premises,
        WriterRequest::Compiled(r) if r.family == "mysql" => &r.premises,
        _ => return None,
    };
    let defaults = ResourceLimits::for_server("mysql");
    let budget = defaults.checked(premises)?;
    if join.kind() != AuthoredJoinKind::Inner
        || budget.sql_bytes < defaults.sql_bytes
        || budget.artifact_bytes < defaults.artifact_bytes
        || !matches!(left.producer, Producer::Source(_))
        || !matches!(right.producer, Producer::Source(_))
        || tests.iter().any(|test| {
            test.earlier.column.char_source().is_some()
                || test.joined.column.char_source().is_some()
        })
        || keys.is_empty()
        || keys
            .iter()
            .any(|key| key.earlier.realization.tag != "Int" || key.joined.realization.tag != "Int")
        || !matches!(time.earlier.realization.tag.as_str(), "Date" | "Timestamp")
        || time.earlier.realization.tag != time.joined.realization.tag
        || !matches!(&row.scan, Scan::Join(scan) if Arc::ptr_eq(&scan.body, join))
        || !Arc::ptr_eq(&result.scan.body, row)
        || row.predicate.is_some()
        || row.aggregation.is_some()
        || row.window.is_some()
        || !row.laterals.is_empty()
        || result.distinct.is_some()
        || !result.r#final
        || !matches!(limit.value, LimitValue::Static(1..=1000))
        || order.is_empty()
    {
        return None;
    }
    // No expression, cast or other computation may fail on a row left off the page.
    let mut projection = HashMap::new();
    for column in &row.columns {
        if !matches!(column, RowColumn::Carry(_) | RowColumn::Value(_)) {
            return None;
        }
        let read = column.copied()?;
        if !matches!(
            read.realization.as_ref()?.tag.as_str(),
            "Int" | "Date" | "Timestamp"
        ) {
            return None;
        }
        projection.insert(&column.column().name, read);
    }
    let mut earlier = HashMap::new();
    for column in &join.columns {
        let JoinOutput::Column(column) = column else {
            return None;
        };
        if column.read.char_source().is_some() {
            return None;
        }
        if column
            .scope
            .as_ref()
            .is_some_and(|scope| Arc::ptr_eq(scope, &left.symbol))
        {
            earlier.insert(&column.label, column);
        }
    }
    let mut fields = Vec::new();
    let mut page = AsofPage {
        order: Vec::new(),
        limit: limit.clone(),
    };
    for item in order {
        let read = projection.get(&item.read.name)?;
        let column = *earlier.get(&read.name)?;
        let kind = column.read.realization.as_ref()?;
        if column.column.terminal != read.terminal || kind.tag != "Int" || !kind.nullable_false() {
            return None;
        }
        fields.push(column.read.field.as_ref()?.ordinal);
        page.order.push((item.clone(), column.clone()));
    }
    let source = left.source.as_ref()?;
    let holds = match (request, source) {
        (WriterRequest::Project(r), PlanRef::Project(id)) => {
            let plan = r.plan().ok()?;
            let source = plan.sources.iter().find(|s| Arc::ptr_eq(&s.r#ref, id))?;
            strict_key(
                &source.source.active_properties.relational.keys,
                fields.into_iter(),
            )
        }
        (WriterRequest::Compiled(r), PlanRef::Compiled(id)) => {
            let source = r
                .plan()
                .sources
                .iter()
                .find(|s| Arc::ptr_eq(&s.r#ref, id))?;
            strict_key(
                &source.source.properties.relational.keys,
                fields.into_iter(),
            )
        }
        _ => false,
    };
    holds.then_some(page)
}

/// The most bytes of a value that MySQL sorts with its row (a BLOB or a TEXT).
const BLOB: i64 = 65_536;

impl JoinBody {
    /// Whether this asof JOIN keeps the latest-row test on MySQL: that of values of two types, or of
    /// decimals of other digits. MySQL rounds a value of one to look it up among the other's, and the
    /// window compares its keys as they are, where the comparisons of the test have the casts.
    // server fault: rounded-index-key
    pub(crate) fn mysql_keeps_test(&self) -> bool {
        let two_types = |test: &LatestTest| {
            let [a, b] = [&test.earlier, &test.joined].map(|read| &read.realization);
            a.tag != b.tag || a.tag == "Decimal" && _decimal_domain(a) != _decimal_domain(b)
        };
        (self.latest.as_ref()).is_some_and(|latest| latest.tests.iter().any(two_types))
    }

    /// Whether a row of the window can be larger than MySQL's sort buffer, 256 KiB (error 1038): with
    /// a document, which has no bound, or with more than three times the 64 KiB of the longest BLOB
    /// or TEXT that MySQL sorts with its row. Such a window sorts its rows by their position.
    pub(crate) fn mysql_sorts_wide_rows(&self) -> bool {
        let bytes = |column: &JoinOutput| {
            let JoinOutput::Column(field) = column else {
                return 0;
            };
            let earlier = (field.scope.as_ref())
                .is_some_and(|scope| Arc::ptr_eq(scope, &self.inputs.0.symbol));
            let Some(read) = field.read.realization.as_ref().filter(|_| earlier) else {
                return 0;
            };
            let declared = get(&read.storage, "length").and_then(int_of);
            match (read.tag.as_str(), declared) {
                ("Json", _) => 4 * BLOB,
                ("Bytes", Some(bytes)) => bytes,
                ("Text", Some(characters)) => characters.saturating_mul(4),
                ("Bytes" | "Text", None) => BLOB,
                _ => 0,
            }
        };
        self.columns.iter().map(bytes).fold(0, i64::saturating_add) > 3 * BLOB
    }

    /// The first earlier relation of a chain of asof JOINs, with the tests of this JOIN as they read
    /// it: the earlier relation of a JOIN below, whose keys and time come up unchanged, so that it
    /// holds each pair of them that the earlier relation of this JOIN has. The walk ends where a
    /// query computes one of them, takes them from two inputs or from the joined one of an asof JOIN,
    /// or is a set or has a `limit`: None where it has found no such relation before.
    pub(crate) fn first_of_chain(&self) -> Option<(Arc<JoinInput>, Vec<LatestTest>)> {
        let tests = &self.latest.as_ref()?.tests;
        let name = |test: &LatestTest| test.earlier.column.name.clone();
        let mut names: Vec<String> = tests.iter().map(name).collect();
        let mut next = self.inputs.0.producer.clone();
        let mut found = None;
        loop {
            let unit = match next {
                Producer::Unit(unit) => unit,
                Producer::Source(_) => return found,
                Producer::Unnest(_) => return found,
            };
            let place = |name: &String| (unit.cte_columns().iter()).position(|c| c.name == *name);
            next = match &unit {
                Unit::Values(_) => return found,
                Unit::Row(row) => {
                    let below = match &row.scan {
                        Scan::Source(_) => return found,
                        Scan::Named(scan) => Producer::Unit(scan.body.clone()),
                        Scan::Stage(scan) => Producer::Unit(Unit::Row(scan.body.clone())),
                        Scan::Join(scan) => Producer::Unit(Unit::Join(scan.body.clone())),
                        Scan::Input(input) => input.producer.clone(),
                        Scan::Result(_) => return found,
                    };
                    let copied = |name| Some(row.columns.get(place(name)?)?.copied()?.name.clone());
                    let Some(copied) = names.iter().map(copied).collect() else {
                        return found;
                    };
                    names = copied;
                    below
                }
                Unit::Join(join) => {
                    let published = (join.columns.iter())
                        .filter(|column| !matches!(column, JoinOutput::Withheld(_)));
                    let field = |name| match published.clone().nth(place(name)?)? {
                        JoinOutput::Column(field) => Some(field),
                        _ => None,
                    };
                    let Some(fields) = names.iter().map(field).collect::<Option<Vec<_>>>() else {
                        return found;
                    };
                    let one = [&join.inputs.0, &join.inputs.1].into_iter().find(|input| {
                        (fields.iter()).all(|field| {
                            (field.scope.as_ref())
                                .is_some_and(|scope| Arc::ptr_eq(scope, &input.symbol))
                        })
                    });
                    let Some(input) = one else {
                        return found;
                    };
                    if join.latest.is_some() {
                        if !Arc::ptr_eq(&input.symbol, &join.inputs.0.symbol) {
                            return found;
                        }
                        let read = |(test, field): (&LatestTest, &&Arc<JoinColumn>)| {
                            Some(LatestTest {
                                earlier: Arc::new(SQLStageReference {
                                    original: test.earlier.original.clone(),
                                    port: field.r#match.r#ref(),
                                    column: field.read.clone(),
                                    realization: field.read.realization.clone()?,
                                    scope: Some(input.symbol.clone()),
                                }),
                                ..test.clone()
                            })
                        };
                        let tests = tests.iter().zip(&fields).map(read);
                        found = Some((input.clone(), tests.collect::<Option<_>>()?));
                    }
                    names = fields.iter().map(|field| field.read.name.clone()).collect();
                    input.producer.clone()
                }
                Unit::Result(_) | Unit::Set(_) => return found,
            };
        }
    }

    /// The tests with constants that the rows of the earlier relation have passed by a key of this
    /// JOIN, as tests of the column that this JOIN reads: those of each query, and of each INNER
    /// JOIN, through which the key comes up unchanged. An outer JOIN can make it None, which has no
    /// match.
    pub(crate) fn key_tests(&self, ast: &Ast) -> Vec<RowValue> {
        let tests = self.latest.as_ref().map_or(&[][..], |latest| &latest.tests);
        let keys = tests.split_last().map_or(&[][..], |(_, keys)| keys);
        let mut found = Vec::new();
        for key in keys {
            let (mut name, mut next) = (
                key.earlier.column.name.clone(),
                Some(self.inputs.0.producer.clone()),
            );
            while let Some(Producer::Unit(unit)) = next.take() {
                let place = (unit.cte_columns().iter()).position(|column| column.name == name);
                let Some(place) = place else { break };
                // A JOIN of a source to itself reads one column under two names.
                let (read, scope, condition) = match &unit {
                    Unit::Row(row) => {
                        let Some(read) = row.columns.get(place).and_then(|c| c.copied()) else {
                            break;
                        };
                        next = match &row.scan {
                            Scan::Named(scan) => Some(Producer::Unit(scan.body.clone())),
                            Scan::Stage(scan) => Some(Producer::Unit(Unit::Row(scan.body.clone()))),
                            Scan::Join(scan) => Some(Producer::Unit(Unit::Join(scan.body.clone()))),
                            Scan::Input(input) => Some(input.producer.clone()),
                            Scan::Source(_) | Scan::Result(_) => None,
                        };
                        (read, None, row.predicate.as_ref().map(|test| &test.value))
                    }
                    Unit::Join(join) => {
                        let mut published = (join.columns.iter())
                            .filter(|column| !matches!(column, JoinOutput::Withheld(_)));
                        let Some(JoinOutput::Column(field)) = published.nth(place) else {
                            break;
                        };
                        next = [&join.inputs.0, &join.inputs.1]
                            .into_iter()
                            .find_map(|input| {
                                (field.scope.as_ref())
                                    .is_some_and(|scope| Arc::ptr_eq(scope, &input.symbol))
                                    .then(|| input.producer.clone())
                            });
                        let inner = join.kind() == AuthoredJoinKind::Inner;
                        let condition = join.predicate.as_ref().filter(|_| inner);
                        (&*field.read, field.scope.as_ref(), condition)
                    }
                    Unit::Values(_) | Unit::Result(_) | Unit::Set(_) => break,
                };
                let mut pending = Vec::from_iter(condition);
                while let Some(test) = pending.pop() {
                    if let Some(both) = operands(ast, test, "and") {
                        pending.extend(both.iter().rev());
                    } else if let RowValue::SQLOperation(test) = test {
                        let reads = |column: &SQLStageReference| {
                            column.column.terminal == read.terminal
                                && column.scope.as_ref().map(Arc::as_ptr) == scope.map(Arc::as_ptr)
                        };
                        found.extend(of_column(test, reads, &key.earlier));
                    }
                }
                name = read.name.clone();
            }
        }
        found
    }
}

/// `test` as one of `column`, where it compares a column that `reads` accepts with constants.
fn of_column(
    test: &SQLOperation,
    reads: impl Fn(&SQLStageReference) -> bool,
    column: &Arc<SQLStageReference>,
) -> Option<RowValue> {
    if !matches!(test.kind.as_str(), "comparison" | "between" | "membership") {
        return None;
    }
    let mut found = 0;
    let operands = (test.operands.iter()).map(|operand| match operand {
        RowValue::SQLStageReference(read) if reads(read) => {
            found += 1;
            Some(RowValue::SQLStageReference(Arc::new(SQLStageReference {
                original: read.original.clone(),
                port: column.port.clone(),
                column: column.column.clone(),
                realization: column.realization.clone(),
                scope: None,
            })))
        }
        _ => {
            (constant_of(operand).is_some() && !reads_placeholder(operand)).then(|| operand.clone())
        }
    });
    let operands = operands.collect::<Option<Vec<_>>>()?;
    (found == 1).then(|| {
        RowValue::SQLOperation(Arc::new(SQLOperation {
            operands,
            ..test.clone()
        }))
    })
}

/// The asof JOINs of a PostgreSQL statement that no JOIN and no subquery after them can read: the
/// text after the CTE of one has a single SELECT for each unit, and no JOIN. PostgreSQL computes
/// such a relation once however it plans, and each other one because its CTE is stored.
#[allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
pub(crate) fn only_scanned(
    units: &[Unit],
    sql: &[u8],
    events: &[Arc<RenderingEvent>],
) -> HashSet<Unit> {
    let ends = (events.iter())
        .filter(|event| event.role == "cte_body_close")
        .map(|event| {
            usize::try_from(event.end)
                .ok()
                .and_then(|end| sql.get(end..))
        });
    let scanned = |(at, (unit, rest)): (usize, (&Unit, Option<&[u8]>))| {
        let count = |word: &[u8]| {
            let words = rest.map(|rest| rest.windows(word.len()).filter(|text| *text == word));
            words.map(Iterator::count)
        };
        (matches!(unit, Unit::Join(join) if join.latest.is_some())
            && count(b"SELECT ") == Some(units.len() - at - 1)
            && count(b" JOIN ") == Some(0))
        .then(|| unit.clone())
    };
    units
        .iter()
        .zip(ends)
        .enumerate()
        .filter_map(scanned)
        .collect()
}

/// The latest-row JOIN of `earlier` and `joined` on `predicate`, or None for another condition.
/// The shape is that of `latest_row`, read off the realized condition, which a compiled query has
/// too.
pub(crate) fn latest_tests(
    ast: &Ast,
    earlier: &JoinInput,
    joined: &JoinInput,
    predicate: &RowValue,
) -> Option<LatestRows> {
    let [written, RowValue::SQLOperation(not)] = operands(ast, predicate, "and")? else {
        return None;
    };
    let [RowValue::SQLBlockRead(any)] = not.operands.as_slice() else {
        return None;
    };
    if not.kind != "not"
        || any.kind != "exists"
        || !matches!(joined.producer, Producer::Source(_))
        || any.target.producer != joined.producer
    {
        return None;
    }
    let (mut tests, mut later) = (Vec::new(), Vec::new());
    value_comparisons(ast, written, &mut tests)?;
    value_comparisons(ast, any.predicate.as_ref()?, &mut later)?;
    let latest = later.pop()?;
    if tests.is_empty() || later.len() != tests.len() {
        return None;
    }
    let reads = |test: &SQLOperation| match test.operands.as_slice() {
        [
            RowValue::SQLStageReference(a),
            RowValue::SQLStageReference(b),
        ] => Some((a.clone(), b.clone())),
        _ => None,
    };
    let of = |read: &SQLStageReference, scope| {
        (read.scope.as_ref()).is_some_and(|symbol| Arc::ptr_eq(symbol, scope))
    };
    // Whether `read` reads the column of `column` in `scope`.
    let reads_again = |read: &SQLStageReference, column: &SQLStageReference, scope| {
        of(read, scope) && read.column.terminal == column.column.terminal
    };
    let mut found: Vec<LatestTest> = Vec::new();
    for (n, (test, again)) in tests.iter().zip(&later).enumerate() {
        let (a, b) = reads(test)?;
        let first = of(&a, &earlier.symbol) && of(&b, &joined.symbol);
        if !first && !(of(&b, &earlier.symbol) && of(&a, &joined.symbol)) {
            return None;
        }
        let time = n + 1 == tests.len();
        let operator = match (time, first) {
            (false, _) => "==",
            (true, true) => ">=",
            (true, false) => "<=",
        };
        let (e, j) = if first { (a, b) } else { (b, a) };
        let (outer, inner) = reads(again)?;
        if test.original.operator(ast) != Some(operator)
            || again.original.operator(ast) != Some(if time { ">=" } else { "==" })
            || !reads_again(&outer, &e, &earlier.symbol)
            || !reads_again(&inner, &j, &any.target.symbol)
        {
            return None;
        }
        found.push(LatestTest {
            comparison: test.clone(),
            earlier: e,
            joined: j,
        });
    }
    let time = &found.last()?.joined;
    let (inner, outer) = reads(&latest)?;
    (latest.original.operator(ast) == Some(">")
        && reads_again(&inner, time, &any.target.symbol)
        && reads_again(&outer, time, &joined.symbol))
    .then(|| LatestRows {
        tests: found,
        any: any.clone(),
    })
}

pub(crate) fn operands<'a>(
    ast: &Ast,
    value: &'a RowValue,
    operator: &str,
) -> Option<&'a [RowValue]> {
    match value {
        RowValue::SQLOperation(node)
            if node.kind == "logical" && node.original.operator(ast) == Some(operator) =>
        {
            Some(&node.operands)
        }
        _ => None,
    }
}

/// `comparisons` of a realized condition.
fn value_comparisons(ast: &Ast, root: &RowValue, tests: &mut Vec<Arc<SQLOperation>>) -> Option<()> {
    let mut pending = vec![root];
    while let Some(value) = pending.pop() {
        match value {
            RowValue::SQLOperation(node) if node.kind == "comparison" => tests.push(node.clone()),
            _ => pending.extend(operands(ast, value, "and")?.iter().rev()),
        }
    }
    Some(())
}

/// The comparisons of an `and` tree, in source order; None for any other node.
fn comparisons(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    root: &Ref,
) -> Option<Vec<Arc<ProjectSQLComparison>>> {
    (conjuncts(ast, plan, root)?.into_iter())
        .map(|test| match test {
            E::ProjectSQLComparison(c) => Some(c.clone()),
            _ => None,
        })
        .collect()
}

/// A test of a DuckDB JOIN's `on`: its ref, its operands and its operator, which for a
/// `same_value` call is that name.
pub(crate) struct JoinTest {
    pub r#ref: Arc<Ref>,
    pub left: Arc<Ref>,
    pub right: Arc<Ref>,
    pub operator: String,
}

impl JoinTest {
    pub(crate) fn of(ast: &Ast, test: &ProjectSQLComparison) -> Self {
        Self {
            r#ref: test.r#ref.clone(),
            left: test.left.clone(),
            right: test.right.clone(),
            operator: ast.get(test.expression).operator.clone(),
        }
    }
}

/// The comparisons and `same_value` calls of an `and` tree, in source order; None for any other
/// node.
pub(crate) fn join_tests(ast: &Ast, plan: &ProjectSQLPlan, root: &Ref) -> Option<Vec<JoinTest>> {
    (conjuncts(ast, plan, root)?.into_iter())
        .map(|test| match test {
            E::ProjectSQLComparison(c) => Some(JoinTest::of(ast, c)),
            E::ProjectSQLScalarCall(call) if call.callee_symbol.name == "same_value" => {
                let [left, right] = call.arguments.as_slice() else {
                    return None;
                };
                Some(JoinTest {
                    r#ref: call.r#ref.clone(),
                    left: left.clone(),
                    right: right.clone(),
                    operator: "same_value".to_owned(),
                })
            }
            _ => None,
        })
        .collect()
}

/// The operands of an `and` tree, in source order.
pub(super) fn conjuncts<'p>(
    ast: &Ast,
    plan: &'p ProjectSQLPlan,
    root: &'p Ref,
) -> Option<Vec<&'p E>> {
    let mut tests = Vec::new();
    let mut pending = vec![root];
    while let Some(operand) = pending.pop() {
        match plan
            .expressions
            .get(usize::try_from(operand.position).ok()?)?
        {
            E::ProjectSQLBinary(b) if ast.get(b.expression).operator == "and" => {
                pending.push(&b.right);
                pending.push(&b.left);
            }
            test => tests.push(test),
        }
    }
    Some(tests)
}
